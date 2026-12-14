//! The pick on the real UI Automation tree: which site's window is under the pointer (plain
//! Win32, no UI Automation), and a worker thread, `voice-notes-uia`, that runs [`find_and_save`].
//!
//! UI Automation calls cross into the browser's process and block until it answers, so they
//! run on one worker with COM initialized multithreaded and its own `IUIAutomation`, as in
//! `vocabulary/capture.rs`. The caller waits for the pick until [`ABANDON_AFTER`] (plus a
//! little grace) and then abandons the worker: the next pick starts a new one, and the old one
//! exits when its call returns, which UIA's own timeouts bound. Past [`ABANDON_AFTER`] the
//! pick itself reads and invokes nothing (see [`find_and_save`]).
//!
//! A sticker, Instagram's player or a Telegram message found by the pick is listened to on
//! this same worker (`listen::worker`), with the elements the pick cached: they never leave
//! this thread. The worker answers the pick once the listen's checks passed, before anything
//! is turned down, and is then marked listening, not busy: the abandon never fires during a
//! listen, and no pick is queued behind it.
//!
//! Elements come with their control type, rectangle and class name cached (a class name is
//! the page's code, never what a user wrote). Only the button and menu item searches, and the
//! direct buttons of Instagram's player, also fetch names, which the pick compares with known
//! labels; the hit, the walks up to the row, the chat's document and the player, the children
//! walked on the way, and the row and slider searches use a cache request without the name,
//! because a chat row's name is its message text and an Instagram bubble's is its message.
//! The only other things read are a slider's value and range. Telegram's pick and its page
//! read no name at all.

use std::cell::{Cell, RefCell};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use log::{info, warn};
use tauri::AppHandle;
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    IUIAutomation, IUIAutomationCacheRequest, IUIAutomationElement,
    IUIAutomationExpandCollapsePattern, IUIAutomationInvokePattern, IUIAutomationRangeValuePattern,
    IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern, IUIAutomationTreeWalker,
    IUIAutomationValuePattern, TreeScope_Children, TreeScope_Descendants,
    UIA_BoundingRectanglePropertyId, UIA_ClassNamePropertyId, UIA_ControlTypePropertyId,
    UIA_ExpandCollapsePatternId, UIA_InvokePatternId, UIA_NamePropertyId, UIA_RangeValuePatternId,
    UIA_SelectionItemPatternId, UIA_TogglePatternId, UIA_ValuePatternId, UIA_PROPERTY_ID,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetCursorPos, GetWindowRect, GetWindowThreadProcessId, InternalGetWindowText,
    WindowFromPoint, GA_ROOT,
};

use super::card::Anchor;
use super::files::{App, Kind};
use super::listen::{self, ListenJob, Page};
use super::pick::{
    find_and_save, is_labelled, listens_in, site_of, telegram_close, telegram_slider,
    telegram_speed_button, telegram_speed_items, telegram_speed_of, Found, Miss, Outcome,
    PressTimings, Site, Stages, Target, TelegramItem, Tree, ABANDON_AFTER, BUTTON, TELEGRAM_SPEEDS,
};
use crate::vocabulary::capture::Rect;

/// How long past [`ABANDON_AFTER`] the caller still waits: an answer the pick sends right at
/// its cutoff is not lost.
const GRACE: Duration = Duration::from_millis(200);
/// Longest window title read, in UTF-16 units.
const MAX_TITLE: usize = 512;

/// Where the pointer is and the WhatsApp, Instagram or Telegram window under it (physical px).
#[derive(Clone, Copy)]
pub(crate) struct Pointer {
    pub x: i32,
    pub y: i32,
    pub window: Rect,
    pub site: Site,
    /// Whether the app can listen to the window's browser ([`listens_in`]).
    pub listens: bool,
    /// The process that owns the root window: the sound to listen to is its sessions'.
    pub pid: u32,
    /// The root window's handle.
    pub root: isize,
}

fn to_rect(r: RECT) -> Rect {
    Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

/// The pointer, when it is over a window of one of our sites ([`site_of`]): WhatsApp's desktop
/// app, a browser whose title says WhatsApp, or a Chromium browser whose title says Instagram.
/// Plain Win32 queries; `InternalGetWindowText` sends no message, so a hung window can't block
/// it. No UI Automation call.
pub(crate) fn at_pointer() -> Option<Pointer> {
    // SAFETY: plain Win32 queries on handles they return; buffers outlive the calls.
    unsafe {
        let mut at = POINT::default();
        GetCursorPos(&mut at).ok()?;
        let hit = WindowFromPoint(at);
        if hit.is_invalid() {
            return None;
        }
        let root = GetAncestor(hit, GA_ROOT);
        if root.is_invalid() {
            return None;
        }
        let exe = crate::selection::windows_desktop::exe_name(root)?;
        let mut buffer = [0u16; MAX_TITLE];
        let len = InternalGetWindowText(root, &mut buffer).max(0) as usize;
        let title = String::from_utf16_lossy(&buffer[..len.min(MAX_TITLE)]);
        let site = site_of(&exe, &title)?;
        let mut pid = 0u32;
        GetWindowThreadProcessId(root, Some(&mut pid));
        let mut window = RECT::default();
        GetWindowRect(root, &mut window).ok()?;
        Some(Pointer {
            x: at.x,
            y: at.y,
            window: to_rect(window),
            site,
            listens: listens_in(&exe),
            pid,
            root: root.0 as isize,
        })
    }
}

struct Job {
    pointer: Pointer,
    pressed: Instant,
    /// For a listen: the app, to reach the module, the card and the settings.
    app: AppHandle,
    /// Ms from the press until the worker took this job, plus one; 0 while it is still queued.
    /// Shared with the caller so an abandoned pick still says whether the worker ever started.
    taken: Arc<AtomicU64>,
    reply: SyncSender<Answer>,
}

/// What the worker answers: the note or video saved, or the listen it runs, and the stages.
struct Answer {
    result: Result<Found, Miss>,
    stages: Stages,
}

/// The running worker. `generation` lets an abandoned worker's finish leave the slot alone.
struct Worker {
    generation: u64,
    jobs: Sender<Job>,
    /// When the pick it is running started; `None` while idle.
    busy_since: Option<Instant>,
}

static WORKER: Mutex<Option<Worker>> = Mutex::new(None);
static GENERATION: Mutex<u64> = Mutex::new(0);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Finds what is under `pointer` and saves it through WhatsApp's menu, or starts listening to
/// it, for the press at `pressed`. Blocks until the worker answers, at most [`ABANDON_AFTER`]
/// from the press (plus [`GRACE`]): call it off the shortcut's thread. A listen answers once its
/// checks passed and goes on after. The timings carry what the worker measured (`checks` and
/// `window` are the caller's to fill in); on an abandon only the worker's start is known.
pub(crate) fn run_pick(
    app: &AppHandle,
    pointer: Pointer,
    pressed: Instant,
) -> (Result<Found, Miss>, PressTimings) {
    let (reply, answer) = mpsc::sync_channel(1);
    let taken = Arc::new(AtomicU64::new(0));
    let job = Job {
        pointer,
        pressed,
        app: app.clone(),
        taken: Arc::clone(&taken),
        reply,
    };
    let queued = || taken.load(Ordering::SeqCst).checked_sub(1).map(u128::from);
    let timings = |stages| PressTimings {
        queued: queued(),
        stages,
        ..PressTimings::default()
    };
    let Some(generation) = submit(job, Instant::now()) else {
        return (Err(Miss::CouldNotSave), timings(Stages::default()));
    };
    let until = pressed + ABANDON_AFTER + GRACE;
    match answer.recv_timeout(until.saturating_duration_since(Instant::now())) {
        Ok(Answer { result, stages }) => (result, timings(stages)),
        Err(RecvTimeoutError::Timeout) => {
            warn!("voice notes: the pick's worker is stuck; abandoned");
            forget(generation);
            (Err(Miss::Slow), timings(Stages::default()))
        }
        Err(RecvTimeoutError::Disconnected) => {
            forget(generation);
            (Err(Miss::CouldNotSave), timings(Stages::default()))
        }
    }
}

/// Starts the worker ahead of the first press, so that press doesn't spend its find budget
/// starting COM and UI Automation.
pub(crate) fn warm() {
    let mut slot = lock(&WORKER);
    if slot.is_none() {
        *slot = spawn_worker();
    }
}

/// Queues `job` on an idle worker, starting one if needed: the worker's generation, or `None`
/// when it can't run. A worker that is listening is neither busy nor abandoned: the pick is
/// skipped.
fn submit(job: Job, now: Instant) -> Option<u64> {
    if listen::listening() {
        info!("voice notes: pick skipped, a listen is running");
        return None;
    }
    let mut slot = lock(&WORKER);
    if let Some(since) = slot.as_ref().and_then(|worker| worker.busy_since) {
        if now.saturating_duration_since(since) < ABANDON_AFTER {
            info!("voice notes: pick skipped, the previous one is still running");
            return None;
        }
        warn!("voice notes: the pick's worker is stuck; starting a new one");
        *slot = None;
    }
    if slot.is_none() {
        *slot = spawn_worker();
    }
    let worker = slot.as_mut()?;
    worker.busy_since = Some(now);
    let generation = worker.generation;
    if worker.jobs.send(job).is_err() {
        *slot = None;
        return None;
    }
    Some(generation)
}

/// Starts a worker without waiting for it: COM and UI Automation start on its thread, and the
/// first job waits there for them (a cold start counts against the find budget).
fn spawn_worker() -> Option<Worker> {
    let generation = {
        let mut counter = lock(&GENERATION);
        *counter += 1;
        *counter
    };
    let (jobs, inbox) = mpsc::channel();
    match thread::Builder::new()
        .name("voice-notes-uia".into())
        .spawn(move || run(generation, inbox))
    {
        Ok(_) => Some(Worker {
            generation,
            jobs,
            busy_since: None,
        }),
        Err(_) => {
            warn!("voice notes: the pick's thread could not start");
            None
        }
    }
}

/// The worker `generation` finished a pick.
fn finish(generation: u64) {
    if let Some(worker) = lock(&WORKER).as_mut() {
        if worker.generation == generation {
            worker.busy_since = None;
        }
    }
}

/// The worker `generation` can't run picks, or was abandoned: the next pick starts a new one.
fn forget(generation: u64) {
    let mut slot = lock(&WORKER);
    if slot.as_ref().map(|worker| worker.generation) == Some(generation) {
        *slot = None;
    }
}

fn run(generation: u64, inbox: Receiver<Job>) {
    let started = Instant::now();
    // SAFETY: COM is initialized once on this thread, which owns no windows, and uninitialized
    // below after every COM object is dropped.
    if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .is_err()
    {
        warn!("voice notes: COM initialization failed; no pick");
        // Dropping the queued jobs' reply senders tells their callers.
        forget(generation);
        return;
    }
    // SAFETY: COM is initialized on this thread.
    match unsafe { UiaTree::new() } {
        Some(tree) => {
            info!(
                "voice notes: UI Automation ready in {} ms",
                started.elapsed().as_millis()
            );
            for job in inbox.iter() {
                let taken = job.pressed.elapsed().as_millis();
                job.taken.store(
                    u64::try_from(taken).map_or(u64::MAX, |ms| ms.saturating_add(1)),
                    Ordering::SeqCst,
                );
                let (reached, stages) = catch_unwind(AssertUnwindSafe(|| {
                    let (result, stages) = find_and_save(
                        &tree,
                        job.pointer.x,
                        job.pointer.y,
                        job.pointer.site,
                        job.pointer.listens,
                        job.pressed,
                        Instant::now,
                        thread::sleep,
                    );
                    // Stamped as soon as the Download invoke returned.
                    let reached = match result {
                        Ok(Outcome::Saved { saved, kind }) => {
                            Reached::Answer(Ok(Found::Saved(saved, kind, SystemTime::now())))
                        }
                        Ok(Outcome::Listen(target)) => Reached::Listen(target),
                        Err(miss) => Reached::Answer(Err(miss)),
                    };
                    (reached, stages)
                }))
                .unwrap_or_else(|_| {
                    warn!("voice notes: the pick panicked");
                    (Reached::Answer(Err(Miss::CouldNotSave)), Stages::default())
                });
                match reached {
                    Reached::Answer(result) => {
                        // Idle before the caller hears back, so its next pick finds the worker
                        // free.
                        finish(generation);
                        let _ = job.reply.send(Answer { result, stages });
                    }
                    Reached::Listen(target) => listen_here(&tree, generation, job, target, stages),
                }
            }
            drop(tree);
        }
        None => {
            warn!("voice notes: could not create UI Automation; no pick");
            forget(generation);
        }
    }
    // SAFETY: balances CoInitializeEx above; nothing COM is alive here.
    unsafe { CoUninitialize() };
}

/// What a pick reached on the worker: an answer for the caller, or something to listen to.
enum Reached {
    Answer(Result<Found, Miss>),
    Listen(Target<IUIAutomationElement>),
}

/// Listens to the sticker, Instagram player or Telegram message the pick found, here on the
/// worker that holds its elements. The pick hears back once the listen's checks passed (or at
/// the end when they didn't), with the worker already idle and marked listening.
fn listen_here(
    tree: &UiaTree,
    generation: u64,
    job: Job,
    target: Target<IUIAutomationElement>,
    stages: Stages,
) {
    let (kind, app, bubble, area, page) = match target {
        Target::Sticker(sticker) => (
            Kind::Sticker,
            App::WhatsApp,
            sticker.bubble,
            Some(sticker.area),
            UiaPage {
                tree,
                button: sticker.sound,
                slider: None,
                picture: Some(sticker.picture),
                pressed: Cell::new(false),
            },
        ),
        Target::Player(player) => (
            Kind::VoiceMessage,
            App::Instagram,
            player.bubble,
            None,
            UiaPage {
                tree,
                button: player.play,
                slider: Some(player.slider),
                picture: None,
                pressed: Cell::new(false),
            },
        ),
        Target::Telegram(item) => return listen_telegram(tree, generation, job, item, stages),
        // Never offered to listen: saved notes come back as `Outcome::Saved`.
        Target::VoiceNote(_) | Target::Video(_) => {
            finish(generation);
            let _ = job.reply.send(Answer {
                result: Err(Miss::NotANote),
                stages,
            });
            return;
        }
    };
    run_listen(generation, job, stages, kind, app, bubble, area, &page);
}

/// Listens to a Telegram round video or voice message, with the page that finds Telegram's
/// player bar once it plays.
fn listen_telegram(
    tree: &UiaTree,
    generation: u64,
    job: Job,
    item: TelegramItem<IUIAutomationElement>,
    stages: Stages,
) {
    let page = TelegramPage {
        tree,
        press: item.press,
        document: item.document,
        slider: RefCell::new(None),
        seen: Cell::new(false),
        picture: item.area.is_some(),
        owner_speed: Cell::new(None),
    };
    run_listen(
        generation,
        job,
        stages,
        item.kind,
        App::Telegram,
        item.bubble,
        item.area,
        &page,
    );
}

/// The listen itself, once the target is known: the card item, then `listen::worker::run`.
#[allow(clippy::too_many_arguments)]
fn run_listen(
    generation: u64,
    job: Job,
    stages: Stages,
    kind: Kind,
    app: App,
    bubble: Rect,
    area: Option<Rect>,
    page: &impl Page,
) {
    let card_id = super::next_card_id();
    let pressed_at = SystemTime::now()
        .checked_sub(job.pressed.elapsed())
        .unwrap_or_else(SystemTime::now);
    let listen_job = ListenJob {
        kind,
        app,
        pid: job.pointer.pid,
        root: job.pointer.root,
        point: (job.pointer.x, job.pointer.y),
        card_id,
        anchor: Anchor::Bubble {
            bubble,
            window: job.pointer.window,
        },
        area,
        since_ms: pressed_at
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX)),
        describe_on: super::describe_on(&job.app),
    };
    let reply = job.reply;
    listen::worker::run(&job.app, listen_job, page, move || {
        finish(generation);
        reply
            .send(Answer {
                result: Ok(Found::Listening { card_id }),
                stages,
            })
            .is_ok()
    });
}

/// The listen's view of the page: the button it presses, Instagram's slider, and the sticker's
/// picture, read afresh (not from the cache) to see whether it moved.
struct UiaPage<'a> {
    tree: &'a UiaTree,
    button: IUIAutomationElement,
    slider: Option<IUIAutomationElement>,
    picture: Option<IUIAutomationElement>,
    /// Whether the first press was made.
    pressed: Cell<bool>,
}

/// After switching a toggle off before the first press, the pause before switching it on.
const TOGGLE_RESET: Duration = Duration::from_millis(150);

impl Page for UiaPage<'_> {
    /// A click. The first press of a toggle that is already on (WhatsApp's sticker sound, left
    /// on) switches it off first, so the press starts the sound instead of stopping it.
    fn press(&self) -> bool {
        if !self.pressed.replace(true) {
            let on = self.tree.toggled_on(&self.button);
            log::info!(
                "voice notes: first press, toggle {}",
                match on {
                    Some(true) => "on",
                    Some(false) => "off",
                    None => "none",
                }
            );
            if on == Some(true) {
                let _ = self.tree.invoke(&self.button);
                thread::sleep(TOGGLE_RESET);
            }
        }
        self.tree.invoke(&self.button)
    }

    fn slider(&self) -> Option<(f64, f64)> {
        self.tree.range(self.slider.as_ref()?)
    }

    fn area_now(&self) -> Option<Rect> {
        // SAFETY: an element of this worker's tree, on its thread.
        unsafe { self.picture.as_ref()?.CurrentBoundingRectangle() }
            .ok()
            .map(to_rect)
    }
}

/// A Telegram message's page: what plays it, and the player bar Telegram shows once it plays,
/// found under the chat's document then and kept (found again if it stops answering). The
/// listen's stop is the bar's Close, which stops whatever plays; it never presses the message
/// again. Reads control types, rectangles, class names and the slider's range; no name.
struct TelegramPage<'a> {
    tree: &'a UiaTree,
    press: IUIAutomationElement,
    document: IUIAutomationElement,
    slider: RefCell<Option<IUIAutomationElement>>,
    /// Whether the bar was ever found, for the log.
    seen: Cell<bool>,
    /// A round's frames come from the element pressed, its canvas.
    picture: bool,
    /// The speed the owner had, as an index into [`TELEGRAM_SPEEDS`], while the listen's own
    /// speed is set: put back before the bar closes.
    owner_speed: Cell<Option<usize>>,
}

/// The speed a Telegram listen plays at: 2x, the last of [`TELEGRAM_SPEEDS`].
const FAST: usize = 3;
/// How long the speed menu, or the speed button's change, may take to show.
const SPEED_SHOWS: Duration = Duration::from_millis(400);
/// How often it is looked for meanwhile.
const SPEED_POLL: Duration = Duration::from_millis(20);

impl TelegramPage<'_> {
    /// The bar's slider: the one kept, else found afresh.
    fn bar_slider(&self) -> Option<IUIAutomationElement> {
        if let Some(slider) = self.slider.borrow().as_ref() {
            if self.tree.range(slider).is_some() {
                return Some(slider.clone());
            }
        }
        let found = telegram_slider(self.tree, &self.document);
        if found.is_some() && !self.seen.replace(true) {
            info!("voice notes: listen: Telegram's player bar found");
        }
        self.slider.replace(found.clone());
        found
    }

    /// Closes the bar, if it shows, after putting the owner's speed back.
    fn close(&self) -> bool {
        let Some(slider) = self.bar_slider() else {
            if self.owner_speed.take().is_some() {
                warn!("voice notes: listen: Telegram's bar went first; its speed stays at 2x");
            }
            return false;
        };
        self.put_speed_back(&slider);
        telegram_close(self.tree, &slider).is_some_and(|close| self.tree.invoke(&close))
    }

    /// The speed menu's items, with the menu opened from the bar's speed button; `None` (and
    /// the menu closed) when it doesn't show in [`SPEED_SHOWS`].
    fn speed_menu(&self, button: &IUIAutomationElement) -> Option<Vec<IUIAutomationElement>> {
        if !self.tree.expand(button, true) {
            return None;
        }
        let started = Instant::now();
        loop {
            if let Some(items) = telegram_speed_items(self.tree, &self.document) {
                return Some(items);
            }
            if started.elapsed() >= SPEED_SHOWS {
                self.tree.expand(button, false);
                return None;
            }
            thread::sleep(SPEED_POLL);
        }
    }

    /// Selects the speed `index` in the menu, through the bar holding `slider`.
    fn select_speed(&self, slider: &IUIAutomationElement, index: usize) -> bool {
        let Some(button) = telegram_speed_button(self.tree, slider) else {
            return false;
        };
        self.speed_menu(&button)
            .is_some_and(|items| self.tree.invoke(&items[index]))
    }

    fn put_speed_back(&self, slider: &IUIAutomationElement) {
        let Some(index) = self.owner_speed.take() else {
            return;
        };
        let started = Instant::now();
        if self.select_speed(slider, index) {
            info!(
                "voice notes: listen: Telegram's speed put back in {} ms",
                started.elapsed().as_millis()
            );
        } else {
            warn!("voice notes: listen: Telegram's speed could not be put back; it stays at 2x");
        }
    }
}

impl Page for TelegramPage<'_> {
    fn press(&self) -> bool {
        self.tree.invoke(&self.press)
    }

    fn stop(&self) -> bool {
        self.close()
    }

    fn slider(&self) -> Option<(f64, f64)> {
        self.tree.range(&self.bar_slider()?)
    }

    fn area_now(&self) -> Option<Rect> {
        if !self.picture {
            return None;
        }
        // SAFETY: an element of this worker's tree, on its thread.
        unsafe { self.press.CurrentBoundingRectangle() }
            .ok()
            .map(to_rect)
    }

    fn finish(&self) {
        if self.close() {
            info!("voice notes: listen: Telegram's player closed at the end");
        } else if !self.seen.get() {
            info!("voice notes: listen: Telegram's player bar was never found");
        }
    }

    /// Sets 2x through the bar's speed menu, remembering the owner's speed to put it back.
    /// From 1x the change is checked (the button's class gains `active`); from 0.5x or 1.5x it
    /// can't be, and is trusted. Nothing changes when the menu or its selection can't be read.
    fn speed_up(&self) -> Option<(f64, f64)> {
        let started = Instant::now();
        let slider = self.bar_slider()?;
        let button = telegram_speed_button(self.tree, &slider)?;
        let items = self.speed_menu(&button)?;
        let selected: Vec<_> = items.iter().map(|i| self.tree.selected(i)).collect();
        let Some(owner) = telegram_speed_of(&selected) else {
            self.tree.expand(&button, false);
            warn!("voice notes: listen: Telegram's speed can't be read; playing as it is");
            return None;
        };
        let was = TELEGRAM_SPEEDS[owner];
        if owner == FAST {
            self.tree.expand(&button, false);
            return Some((was, was));
        }
        if !self.tree.invoke(&items[FAST]) {
            self.tree.expand(&button, false);
            return None;
        }
        // From now on the owner's speed is put back, whatever happens.
        self.owner_speed.set(Some(owner));
        if was == 1.0 && !self.tree.class_now_has(&button, "active", SPEED_SHOWS) {
            warn!("voice notes: listen: Telegram didn't take 2x; playing as it is");
            return Some((1.0, 1.0));
        }
        info!(
            "voice notes: listen: Telegram plays at 2x (was {was}x), set in {} ms",
            started.elapsed().as_millis()
        );
        Some((was, TELEGRAM_SPEEDS[FAST]))
    }
}

impl UiaTree {
    /// Expands (or collapses) a menu button.
    fn expand(&self, e: &IUIAutomationElement, open: bool) -> bool {
        unsafe {
            e.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
                .and_then(|pattern| {
                    if open {
                        pattern.Expand()
                    } else {
                        pattern.Collapse()
                    }
                })
                .is_ok()
        }
    }

    /// Whether an item is selected; `None` when it can't be read.
    fn selected(&self, e: &IUIAutomationElement) -> Option<bool> {
        unsafe {
            let pattern = e
                .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                    UIA_SelectionItemPatternId,
                )
                .ok()?;
            Some(pattern.CurrentIsSelected().ok()?.as_bool())
        }
    }

    /// Whether `e`'s class, read afresh, holds `token` within `wait`.
    fn class_now_has(&self, e: &IUIAutomationElement, token: &str, wait: Duration) -> bool {
        let started = Instant::now();
        loop {
            // SAFETY: an element of this worker's tree, on its thread.
            let class = unsafe { e.CurrentClassName() }.map(|c| c.to_string());
            if class.is_ok_and(|c| c.split_ascii_whitespace().any(|t| t == token)) {
                return true;
            }
            if started.elapsed() >= wait {
                return false;
            }
            thread::sleep(SPEED_POLL);
        }
    }

    /// Whether a toggle button is on; `None` for a button that isn't a toggle.
    fn toggled_on(&self, e: &IUIAutomationElement) -> Option<bool> {
        unsafe {
            let pattern = e
                .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                .ok()?;
            Some(pattern.CurrentToggleState().ok()?.0 == 1)
        }
    }
}

/// The UI Automation tree as [`Tree`]. Elements carry their control type and rectangle in
/// their cache, and buttons and menu items from [`Tree::find_all`] and the buttons of
/// [`Tree::child_buttons`] their name too. Lives on the worker thread that created it.
struct UiaTree {
    automation: IUIAutomation,
    /// Control type, rectangle and class name: the hit, the walk up, and every search but the
    /// labelled ones. No name, so a row's message text never reaches this process. A class
    /// name is the page's code (on the web, the HTML `class`), never what a user wrote.
    plain: IUIAutomationCacheRequest,
    /// Control type, rectangle and name: only the button and menu item searches.
    labelled: IUIAutomationCacheRequest,
    walker: IUIAutomationTreeWalker,
}

/// A cache request for `properties`. Call with COM initialized on this thread.
unsafe fn cache_request(
    automation: &IUIAutomation,
    properties: &[UIA_PROPERTY_ID],
) -> Option<IUIAutomationCacheRequest> {
    let cache = automation.CreateCacheRequest().ok()?;
    for &property in properties {
        cache.AddProperty(property).ok()?;
    }
    Some(cache)
}

impl UiaTree {
    /// Call with COM initialized on this thread.
    unsafe fn new() -> Option<Self> {
        let automation = crate::selection::uia::create_automation().ok()?;
        let plain = cache_request(
            &automation,
            &[
                UIA_ControlTypePropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_ClassNamePropertyId,
            ],
        )?;
        let labelled = cache_request(
            &automation,
            &[
                UIA_ControlTypePropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_NamePropertyId,
            ],
        )?;
        let walker = automation.ControlViewWalker().ok()?;
        Some(Self {
            automation,
            plain,
            labelled,
            walker,
        })
    }
}

// SAFETY (every block below): the tree's COM objects were created on this thread, in its
// multithreaded apartment, and elements come from them.
impl Tree for UiaTree {
    type El = IUIAutomationElement;

    fn at(&self, x: i32, y: i32) -> Option<IUIAutomationElement> {
        unsafe {
            self.automation
                .ElementFromPointBuildCache(POINT { x, y }, &self.plain)
                .ok()
        }
    }

    fn control_type(&self, e: &IUIAutomationElement) -> Option<i32> {
        unsafe { e.CachedControlType().ok().map(|kind| kind.0) }
    }

    /// Only a button's or menu item's; their searches are the only ones that fetch names.
    fn name(&self, e: &IUIAutomationElement) -> Option<String> {
        if !is_labelled(self.control_type(e)?) {
            return None;
        }
        unsafe { e.CachedName().ok().map(|name| name.to_string()) }
    }

    fn rect(&self, e: &IUIAutomationElement) -> Option<Rect> {
        unsafe { e.CachedBoundingRectangle().ok().map(to_rect) }
    }

    fn parent(&self, e: &IUIAutomationElement) -> Option<IUIAutomationElement> {
        unsafe { self.walker.GetParentElementBuildCache(e, &self.plain).ok() }
    }

    fn find_all(
        &self,
        root: &IUIAutomationElement,
        control_type: i32,
    ) -> Vec<IUIAutomationElement> {
        let cache = if is_labelled(control_type) {
            &self.labelled
        } else {
            &self.plain
        };
        unsafe {
            let Ok(condition) = self
                .automation
                .CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(control_type))
            else {
                return Vec::new();
            };
            let Ok(found) = root.FindAllBuildCache(TreeScope_Descendants, &condition, cache) else {
                return Vec::new();
            };
            let count = found.Length().unwrap_or(0);
            (0..count)
                .filter_map(|i| found.GetElement(i).ok())
                .collect()
        }
    }

    fn children(&self, e: &IUIAutomationElement) -> Vec<IUIAutomationElement> {
        unsafe {
            let Ok(all) = self.automation.CreateTrueCondition() else {
                return Vec::new();
            };
            // The plain request: a child's name, in Instagram, is its message.
            let Ok(found) = e.FindAllBuildCache(TreeScope_Children, &all, &self.plain) else {
                return Vec::new();
            };
            let count = found.Length().unwrap_or(0);
            (0..count)
                .filter_map(|i| found.GetElement(i).ok())
                .collect()
        }
    }

    fn child_buttons(&self, e: &IUIAutomationElement) -> Vec<IUIAutomationElement> {
        unsafe {
            let Ok(condition) = self
                .automation
                .CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(BUTTON))
            else {
                return Vec::new();
            };
            let Ok(found) = e.FindAllBuildCache(TreeScope_Children, &condition, &self.labelled)
            else {
                return Vec::new();
            };
            let count = found.Length().unwrap_or(0);
            (0..count)
                .filter_map(|i| found.GetElement(i).ok())
                .collect()
        }
    }

    fn value(&self, e: &IUIAutomationElement) -> Option<String> {
        unsafe {
            let pattern = e
                .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                .ok()?;
            pattern.CurrentValue().ok().map(|value| value.to_string())
        }
    }

    fn class_name(&self, e: &IUIAutomationElement) -> Option<String> {
        unsafe { e.CachedClassName().ok().map(|class| class.to_string()) }
    }

    fn descendants(&self, e: &IUIAutomationElement) -> Vec<IUIAutomationElement> {
        unsafe {
            let Ok(all) = self.automation.CreateTrueCondition() else {
                return Vec::new();
            };
            // The plain request: no name, which in Telegram is a message's text.
            let Ok(found) = e.FindAllBuildCache(TreeScope_Descendants, &all, &self.plain) else {
                return Vec::new();
            };
            let count = found.Length().unwrap_or(0);
            (0..count)
                .filter_map(|i| found.GetElement(i).ok())
                .collect()
        }
    }

    fn range(&self, e: &IUIAutomationElement) -> Option<(f64, f64)> {
        unsafe {
            let pattern = e
                .GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(UIA_RangeValuePatternId)
                .ok()?;
            Some((pattern.CurrentValue().ok()?, pattern.CurrentMaximum().ok()?))
        }
    }

    /// Invoke, or for a toggle button (WhatsApp's "Sonido del sticker" offers only Toggle, seen
    /// on the device) one toggle: both are what a click does.
    fn invoke(&self, e: &IUIAutomationElement) -> bool {
        unsafe {
            e.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                .and_then(|pattern| pattern.Invoke())
                .or_else(|_| {
                    e.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                        .and_then(|pattern| pattern.Toggle())
                })
                .is_ok()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice_notes::pick::find_target;
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, IsWindowVisible};

    /// The first visible top-level window the app takes for Telegram Web.
    fn telegram_window() -> Option<HWND> {
        unsafe extern "system" fn each(hwnd: HWND, found: LPARAM) -> BOOL {
            // SAFETY: `found` points at the `Option<HWND>` below, alive for the enumeration.
            let found = unsafe { &mut *(found.0 as *mut Option<HWND>) };
            let mut buffer = [0u16; MAX_TITLE];
            // SAFETY: plain Win32 queries on a handle the enumeration gave.
            let (visible, len, exe) = unsafe {
                (
                    IsWindowVisible(hwnd).as_bool(),
                    InternalGetWindowText(hwnd, &mut buffer).max(0) as usize,
                    crate::selection::windows_desktop::exe_name(hwnd),
                )
            };
            let title = String::from_utf16_lossy(&buffer[..len.min(MAX_TITLE)]);
            let telegram = exe.is_some_and(|exe| site_of(&exe, &title) == Some(Site::Telegram));
            if visible && telegram {
                *found = Some(hwnd);
                return false.into();
            }
            true.into()
        }
        let mut found: Option<HWND> = None;
        // SAFETY: the callback only writes `found`, which outlives the call.
        let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut found as *mut _ as isize)) };
        found
    }

    /// Reads, never invokes. With a Telegram Web chat open in Chrome, Edge or Brave, unobscured:
    /// for every round video and voice message on screen, the pick is run at its centre, as a
    /// press of Win+Alt+V there would, and must find it with the right kind and press target.
    /// Prints counts and kinds only. Run with
    /// `cargo test --lib -- voice_notes::pick_uia::tests::telegram_pick_on_device --ignored --exact --nocapture`.
    #[test]
    #[ignore = "device: reads a Telegram Web chat the owner has open; invokes nothing"]
    fn telegram_pick_on_device() {
        // SAFETY: COM for this test thread, balanced below.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .unwrap();
        {
            let tree = unsafe { UiaTree::new() }.expect("UI Automation");
            let hwnd = telegram_window().expect("no Telegram Web window");
            let root = unsafe {
                tree.automation
                    .ElementFromHandleBuildCache(hwnd, &tree.plain)
            }
            .expect("the window's element");
            let mut checked = 0;
            for element in tree.descendants(&root) {
                let class = tree.class_name(&element).unwrap_or_default();
                let tokens: Vec<&str> = class.split_ascii_whitespace().collect();
                let want = if tokens.contains(&"video-round-canvas") {
                    Kind::Video
                } else if tokens.contains(&"audio-toggle") {
                    Kind::VoiceMessage
                } else {
                    continue;
                };
                let Some(r) = tree.rect(&element) else {
                    continue;
                };
                let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                // Only what a press could reach: the point must be in this window, on top.
                let on_top = unsafe {
                    let hit = WindowFromPoint(POINT { x, y });
                    !hit.is_invalid() && GetAncestor(hit, GA_ROOT) == hwnd
                };
                if !on_top {
                    println!("{want:?}: not on screen, skipped");
                    continue;
                }
                match find_target(&tree, x, y, Site::Telegram, true) {
                    Ok(Target::Telegram(item)) => {
                        let pressed = tree.class_name(&item.press).unwrap_or_default();
                        println!(
                            "{want:?}: found {:?}, press on {}, area {}",
                            item.kind,
                            if pressed.contains("video-round-canvas") {
                                "the canvas"
                            } else if pressed.contains("audio-toggle") {
                                "the toggle"
                            } else {
                                "SOMETHING ELSE"
                            },
                            item.area.is_some()
                        );
                        assert_eq!(item.kind, want);
                        assert_eq!(pressed, class);
                        checked += 1;
                    }
                    Ok(_) => panic!("{want:?}: not a Telegram item"),
                    Err(miss) => panic!("{want:?}: missed, {miss:?}"),
                }
            }
            let document = root;
            let slider = telegram_slider(&tree, &document);
            println!(
                "checked {checked}; player bar {}",
                if slider.is_some() {
                    "showing"
                } else {
                    "hidden"
                }
            );
            if let Some(slider) = slider {
                println!(
                    "bar: range {:?}, close found {}",
                    tree.range(&slider),
                    telegram_close(&tree, &slider).is_some()
                );
            }
            assert!(checked > 0, "no round video or voice message on screen");
        }
        unsafe { CoUninitialize() };
    }
}
