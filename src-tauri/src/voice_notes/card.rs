//! The card: a small window of our own that shows the voice notes and their text (spec §5.6).
//!
//! [`create`] builds it hidden at start; it never takes focus. [`show`] resolves where it goes
//! (the monitor, its work area and scales, once per new note, so the card doesn't follow the
//! pointer around) and waits for the page's height before showing it: a transparent area
//! would still catch clicks meant for the app below, so the window is exactly as tall as its
//! content. The page reports its height through [`voice_notes_card_height`] when the list
//! changes and when its content resizes; the first report after [`show`] reveals the window,
//! or [`SHOW_WITHOUT_HEIGHT`] does at the last height reported (72 px before any). Each
//! report re-places the window keeping its bottom edge, so the card grows upward.
//!
//! Every window call runs on the main thread (`run_on_main_thread`), so [`show`] returns at
//! once on the module thread and the card's state is only touched there.
//!
//! While the card shows, an [`OutsideHook`] watches for a press off it (see [`super::outside`]):
//! started when the card is revealed, stopped when it hides. Each placement copies the
//! window's real rectangle (`GetWindowRect`, physical px) to [`Card::rect`] for it.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use log::{debug, warn};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_clipboard_manager::ClipboardExt;

use super::files::{App, Kind};
use super::outside::{CardRect, OutsideHook};
use super::{has_text, history_text, lock, DescribeState, Msg, NoteState, VoiceNote, VoiceNotes};
use crate::vocabulary::capture::Rect;

/// The card window's label.
const LABEL: &str = "voice_notes_card";
/// Sizes in logical px; the size also follows the text scale, gaps and margins don't.
const WIDTH: f64 = 360.0;
const MIN_HEIGHT: f64 = 72.0;
const MAX_HEIGHT: f64 = 360.0;
/// Between the bubble and the card.
const GAP: f64 = 8.0;
/// From the work area's edges, in the corner.
const MARGIN: f64 = 12.0;
/// The bottom of WhatsApp's window, where the user types: never covered. The corner is lifted
/// by it too, for a messenger maximized on that monitor.
const TYPING_AREA: f64 = 100.0;
/// How long a [`show`] waits for the page's height.
const SHOW_WITHOUT_HEIGHT: Duration = Duration::from_millis(500);

/// Where the card goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Anchor {
    /// Beside a voice note's bubble inside WhatsApp's window (physical px).
    Bubble { bubble: Rect, window: Rect },
    /// The bottom-right corner of the work area of the monitor the pointer is on, lifted
    /// above the typing area of a maximized messenger.
    Corner,
}

/// The card's rectangle in the monitor's physical px. Width 360 logical px; height
/// `height_logical` clamped to 72..360; both times `scale` and `text_scale`, the height
/// rounded up and never taller than the work area.
///
/// Beside a bubble: on its right (incoming notes) when the card fits inside `window` there,
/// else on its left (outgoing notes at the right edge). Its bottom is the bubble's bottom,
/// never lower than `window`'s bottom less 100 logical px (the typing area). Pulled inside
/// `work_area`, it must still leave the bubble and the typing area free; when it can't, or
/// neither side has room, it goes to the corner: bottom-right of `work_area`, 12 logical px in
/// from the right and 12 + 100 logical px up from the bottom, so a messenger maximized on that
/// monitor keeps its typing box and send button free.
pub(crate) fn card_bounds(
    anchor: &Anchor,
    work_area: Rect,
    scale: f64,
    text_scale: f64,
    height_logical: f64,
) -> Rect {
    let content = scale * text_scale;
    let height_logical = if height_logical.is_finite() {
        height_logical.clamp(MIN_HEIGHT, MAX_HEIGHT)
    } else {
        MIN_HEIGHT
    };
    let width = px(WIDTH * content);
    // Up: a fraction of a pixel short would give the list a scrollbar.
    let height = px_up(height_logical * content).min(work_area.bottom - work_area.top);
    let corner = || {
        let margin = px(MARGIN * scale);
        inside(
            work_area,
            work_area.right - margin - width,
            work_area.bottom - margin - px(TYPING_AREA * scale),
            width,
            height,
        )
    };
    match anchor {
        Anchor::Bubble { bubble, window } => beside(bubble, window, width, scale)
            .map(|(left, bottom)| inside(work_area, left, bottom, width, height))
            .filter(|card| leaves_free(card, bubble, window, scale))
            .unwrap_or_else(corner),
        Anchor::Corner => corner(),
    }
}

/// The card's left and bottom beside the bubble, or `None` when neither side has room.
fn beside(bubble: &Rect, window: &Rect, width: i32, scale: f64) -> Option<(i32, i32)> {
    let gap = px(GAP * scale);
    let right_side = bubble.right + gap;
    let left_side = bubble.left - gap - width;
    let left = if right_side + width <= window.right {
        right_side
    } else if left_side >= window.left {
        left_side
    } else {
        return None;
    };
    let bottom = bubble.bottom.min(window.bottom - px(TYPING_AREA * scale));
    Some((left, bottom))
}

/// The card pulled inside the work area; if it is bigger, its top-left edges win.
fn inside(work_area: Rect, left: i32, bottom: i32, width: i32, height: i32) -> Rect {
    let left = left.min(work_area.right - width).max(work_area.left);
    let top = (bottom - height)
        .min(work_area.bottom - height)
        .max(work_area.top);
    Rect {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

/// The card covers neither the bubble nor the window's typing area.
fn leaves_free(card: &Rect, bubble: &Rect, window: &Rect, scale: f64) -> bool {
    let covers_bubble = card.left < bubble.right
        && bubble.left < card.right
        && card.top < bubble.bottom
        && bubble.top < card.bottom;
    !covers_bubble && card.bottom <= window.bottom - px(TYPING_AREA * scale)
}

fn px(value: f64) -> i32 {
    value.round() as i32
}

/// Rounded up, ignoring float noise (72 · 1.5 · 1.25 must stay 135).
fn px_up(value: f64) -> i32 {
    (value - 1e-6).ceil() as i32
}

/// Where the card goes, resolved when a note asks for it.
#[derive(Clone, Copy)]
struct Target {
    anchor: Anchor,
    work_area: Rect,
    scale: f64,
    text_scale: f64,
}

/// The card's state; touched only on the main thread.
#[derive(Default)]
struct CardState {
    target: Option<Target>,
    /// The page's last height report, in logical px.
    height: Option<f64>,
    visible: bool,
    /// A [`show`] waiting for the page's height: its generation.
    waiting: Option<u64>,
    generation: u64,
}

impl CardState {
    fn height(&self) -> f64 {
        self.height.unwrap_or(MIN_HEIGHT)
    }

    /// Ends a wait for the page's height: where to reveal the card, if anywhere.
    fn take_reveal(&mut self) -> Next {
        self.waiting = None;
        match self.target {
            Some(target) => Next::Reveal(target, self.height()),
            None => Next::Nothing,
        }
    }

    /// Records a height report and says what it does to the window.
    fn on_height(&mut self, height: f64) -> Next {
        let changed = self.height != Some(height);
        self.height = Some(height);
        if self.visible {
            match self.target {
                Some(target) if changed => Next::Place(target, height),
                _ => Next::Nothing,
            }
        } else if self.waiting.is_some() {
            self.take_reveal()
        } else {
            Next::Nothing
        }
    }
}

/// What to do to the window, decided under the state's lock and done after it.
#[derive(Clone, Copy)]
enum Next {
    Nothing,
    Place(Target, f64),
    Reveal(Target, f64),
}

fn act(card: &Card, window: &WebviewWindow, next: Next) {
    match next {
        Next::Nothing => {}
        Next::Place(target, height) => place(card, window, &target, height),
        Next::Reveal(target, height) => reveal(card, window, &target, height),
    }
}

/// The card's managed state.
struct Card {
    state: Mutex<CardState>,
    /// The window's rectangle while it shows, for the outside-click hook.
    rect: CardRect,
    /// The outside-click hook, while the card shows.
    outside: Mutex<Option<OutsideHook>>,
}

/// Builds the card window, hidden. Called from [`super::start`] during setup, on the main
/// thread: building a window inside a sync command deadlocks on Windows.
pub(crate) fn create(app: &AppHandle) {
    let mut builder = WebviewWindowBuilder::new(
        app,
        LABEL,
        WebviewUrl::App("src/voicenote/index.html".into()),
    )
    .title("Voice notes")
    .resizable(false)
    .inner_size(WIDTH, MIN_HEIGHT)
    .shadow(false)
    .maximizable(false)
    .minimizable(false)
    .closable(false)
    .accept_first_mouse(true)
    .decorations(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .transparent(true)
    .focusable(false)
    .focused(false)
    .visible(false);
    if let Some(data_dir) = crate::portable::data_dir() {
        builder = builder.data_directory(data_dir.join("webview"));
    }
    match builder.build() {
        Ok(_) => {
            app.manage(Card {
                state: Mutex::default(),
                rect: CardRect::default(),
                outside: Mutex::new(None),
            });
            debug!("voice notes: card window created (hidden)");
        }
        Err(_) => warn!("voice notes: the card window could not be created"),
    }
}

/// Shows the card at `anchor`, or moves it there if it's showing. Returns at once.
pub(crate) fn show(app: &AppHandle, anchor: Anchor) {
    let handle = app.clone();
    if app
        .run_on_main_thread(move || show_on_main(&handle, anchor))
        .is_err()
    {
        warn!("voice notes: the card could not be shown");
    }
}

fn show_on_main(app: &AppHandle, anchor: Anchor) {
    let (Some(card), Some(window)) = (app.try_state::<Card>(), app.get_webview_window(LABEL))
    else {
        return;
    };
    let Some(target) = resolve(app, anchor) else {
        warn!("voice notes: no monitor for the card");
        return;
    };
    let waiting = {
        let mut state = lock(&card.state);
        state.target = Some(target);
        if state.visible {
            Err(state.height())
        } else {
            state.generation += 1;
            state.waiting = Some(state.generation);
            Ok(state.generation)
        }
    };
    let generation = match waiting {
        Ok(generation) => generation,
        Err(height) => {
            place(&card, &window, &target, height);
            return;
        }
    };
    let app = app.clone();
    let spawned = thread::Builder::new()
        .name("voice-notes-card".into())
        .spawn(move || {
            thread::sleep(SHOW_WITHOUT_HEIGHT);
            let handle = app.clone();
            let _ = app.run_on_main_thread(move || {
                let (Some(card), Some(window)) =
                    (handle.try_state::<Card>(), handle.get_webview_window(LABEL))
                else {
                    return;
                };
                let next = {
                    let mut state = lock(&card.state);
                    if state.waiting != Some(generation) {
                        return;
                    }
                    state.take_reveal()
                };
                debug!("voice notes: the card shows without a height report");
                act(&card, &window, next);
            });
        });
    if spawned.is_err() {
        warn!("voice notes: the card's timer could not start");
    }
}

/// The monitor for `anchor`: the bubble's, else the pointer's.
fn resolve(app: &AppHandle, anchor: Anchor) -> Option<Target> {
    let at_bubble = match anchor {
        Anchor::Bubble { bubble, .. } => app
            .monitor_from_point(
                (bubble.left + bubble.right) as f64 / 2.0,
                (bubble.top + bubble.bottom) as f64 / 2.0,
            )
            .ok()
            .flatten(),
        Anchor::Corner => None,
    };
    let monitor = at_bubble.or_else(|| crate::overlay::get_monitor_with_cursor(app))?;
    let area = monitor.work_area();
    Some(Target {
        anchor,
        work_area: Rect {
            left: area.position.x,
            top: area.position.y,
            right: area.position.x + area.size.width as i32,
            bottom: area.position.y + area.size.height as i32,
        },
        scale: monitor.scale_factor(),
        text_scale: text_scale(),
    })
}

#[cfg(windows)]
fn text_scale() -> f64 {
    crate::overlay::windows_text_scale_factor()
}

#[cfg(not(windows))]
fn text_scale() -> f64 {
    1.0
}

/// Places, shows, and places again: the first move can cross a DPI boundary, and tao's
/// reflow on showing clobbers it.
fn reveal(card: &Card, window: &WebviewWindow, target: &Target, height: f64) {
    place(card, window, target, height);
    if window.show().is_err() {
        warn!("voice notes: the card window could not be shown");
        return;
    }
    place(card, window, target, height);
    lock(&card.state).visible = true;
    watch_outside(card, window);
}

/// Starts the outside-click hook, unless one runs already.
fn watch_outside(card: &Card, window: &WebviewWindow) {
    let mut outside = lock(&card.outside);
    if outside.is_some() {
        return;
    }
    let Some(state) = window.app_handle().try_state::<VoiceNotes>() else {
        return;
    };
    let on_press = lock(&state.tx).clone();
    *outside = Some(OutsideHook::start(Arc::clone(&card.rect), on_press));
}

/// Moves and sizes the card in the target monitor's physical px, topmost, without
/// activating it, then copies the window's real rectangle to [`Card::rect`].
fn place(card: &Card, window: &WebviewWindow, target: &Target, height: f64) {
    let r = card_bounds(
        &target.anchor,
        target.work_area,
        target.scale,
        target.text_scale,
        height,
    );
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowRect, SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE,
        };
        let Ok(hwnd) = window.hwnd() else {
            warn!("voice notes: no handle for the card window");
            return;
        };
        let placed = unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE,
            )
        };
        if placed.is_err() {
            warn!("voice notes: the card could not be placed");
        }
        let mut real = RECT::default();
        // SAFETY: the card's own window handle, into a local.
        let rect = unsafe { GetWindowRect(hwnd, &mut real) }
            .ok()
            .map(|_| (real.left, real.top, real.right, real.bottom));
        *lock(&card.rect) = rect;
    }
    #[cfg(not(windows))]
    {
        let _ = card;
        let _ = window.set_size(tauri::PhysicalSize::new(
            (r.right - r.left) as u32,
            (r.bottom - r.top) as u32,
        ));
        let _ = window.set_position(tauri::PhysicalPosition::new(r.left, r.top));
    }
}

/// Hides the card, through the same main-thread queue as [`show`], so the two stay in the
/// order they were asked for. Returns at once.
pub(super) fn hide(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let (Some(card), Some(window)) =
            (handle.try_state::<Card>(), handle.get_webview_window(LABEL))
        else {
            return;
        };
        {
            let mut state = lock(&card.state);
            state.visible = false;
            state.waiting = None;
        }
        // The rectangle first, so no press is sent while the hook stops.
        *lock(&card.rect) = None;
        // Taking the hook out drops it: it unhooks and its thread ends.
        lock(&card.outside).take();
        if window.hide().is_err() {
            warn!("voice notes: the card window could not be hidden");
        }
    });
}

/// Tells the module thread `msg`.
pub(crate) fn send(app: &AppHandle, msg: Msg) {
    if let Some(state) = app.try_state::<VoiceNotes>() {
        let _ = lock(&state.tx).send(msg);
    }
}

/// The card's window rectangle while it shows (physical px), for the frames of a sticker
/// being listened to: a frame the card covers is not kept.
pub(crate) fn card_rect(app: &AppHandle) -> Option<Rect> {
    let card = app.try_state::<Card>()?;
    let (left, top, right, bottom) = (*lock(&card.rect))?;
    Some(Rect {
        left,
        top,
        right,
        bottom,
    })
}

/// The page's content height in CSS px (logical px before the text scale).
#[tauri::command]
#[specta::specta]
pub fn voice_notes_card_height(app: AppHandle, height: f64) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let (Some(card), Some(window)) =
            (handle.try_state::<Card>(), handle.get_webview_window(LABEL))
        else {
            return;
        };
        let next = lock(&card.state).on_height(height);
        act(&card, &window, next);
    });
}

/// Copies what a note shows: its description, a blank line, then its words
/// ([`copy_text`]). Through Rust because the card never has focus. An ordinary copy: it shows
/// in Win+V history like any copy the user makes.
#[tauri::command]
#[specta::specta]
pub async fn voice_note_copy(app: AppHandle, id: u64) -> Result<(), String> {
    // Off the main thread and the async workers: a paste can hold the clipboard lock while
    // it waits for the main thread.
    tauri::async_runtime::spawn_blocking(move || copy(&app, id))
        .await
        .map_err(|_| "The copy did not finish".to_string())?
}

/// What Copy copies: the description and the words as History holds them
/// ([`history_text`]), or the words alone; `None` when the note has neither.
fn copy_text(note: &VoiceNote) -> Option<String> {
    let words = note.text.as_deref().unwrap_or_default();
    match note.description.as_deref().filter(|d| has_text(d)) {
        Some(description) => Some(history_text(description, words)),
        None => has_text(words).then(|| words.to_string()),
    }
}

fn copy(app: &AppHandle, id: u64) -> Result<(), String> {
    let text = app
        .try_state::<VoiceNotes>()
        .and_then(|state| {
            lock(&state.notes)
                .iter()
                .find(|note| note.id == id)
                .and_then(copy_text)
        })
        .ok_or_else(|| "The note has no text".to_string())?;
    let _clipboard = crate::selection::clipboard_lock();
    app.clipboard().write_text(text).map_err(|_| {
        warn!("voice note: the text could not be copied");
        "The clipboard could not be written".to_string()
    })
}

/// The card's Cancel on an item: cancels its job and deletes its entry.
#[tauri::command]
#[specta::specta]
pub fn voice_note_cancel(app: AppHandle, id: u64) {
    send(&app, Msg::Cancel(id));
}

/// The card's Stop on a listening item: the listen stops, and what it heard is transcribed.
#[tauri::command]
#[specta::specta]
pub fn voice_note_stop(app: AppHandle, id: u64) {
    let listening = app.try_state::<VoiceNotes>().is_some_and(|state| {
        lock(&state.notes)
            .iter()
            .any(|note| note.id == id && matches!(note.state, NoteState::Listening { .. }))
    });
    if listening {
        super::listen::stop();
    }
}

/// The card's ×: hides it, cancels its unfinished notes (a listen too); finished ones stay in
/// History.
#[tauri::command]
#[specta::specta]
pub fn voice_notes_close(app: AppHandle) {
    hide(&app);
    send(&app, Msg::Close);
}

/// The card's Got it on the download popup tip: it is shown for good and leaves the card.
#[tauri::command]
#[specta::specta]
pub fn voice_notes_tip_seen(app: AppHandle) {
    send(&app, Msg::TipSeen);
}

/// Debug builds: fills the card with one item per state, to look at it. Does nothing in a
/// release build.
#[tauri::command]
#[specta::specta]
pub fn voice_notes_demo(app: AppHandle) {
    if !cfg!(debug_assertions) {
        return;
    }
    send(&app, Msg::Demo);
}

/// One item per state and kind, newest first, without ids: the module gives them. The done
/// voice note carries the download popup tip, so it can be looked at too; the last four show
/// descriptions.
pub(super) fn demo_notes() -> Vec<VoiceNote> {
    let note = |app, kind, length_secs, state: NoteState, text: Option<&str>| VoiceNote {
        id: 0,
        app,
        kind,
        length_secs,
        tip: kind == Kind::VoiceNote && state == NoteState::Done,
        state,
        text: text.map(str::to_string),
        description: None,
        describe: DescribeState::None,
    };
    let (voice, video) = (Kind::VoiceNote, Kind::Video);
    vec![
        note(App::WhatsApp, voice, Some(94), NoteState::Saving, None),
        note(App::WhatsApp, voice, Some(12), NoteState::NotSaved, None),
        note(App::Telegram, voice, None, NoteState::Waiting, None),
        note(
            App::WhatsApp,
            voice,
            Some(3723),
            NoteState::Transcribing { percent: 40 },
            None,
        ),
        note(
            App::WhatsApp,
            voice,
            Some(7),
            NoteState::Done,
            Some(
                "Hi! I'm running a bit late, so start without me. \
                 I'll bring the slides and the printed copies.",
            ),
        ),
        note(App::Signal, voice, None, NoteState::Failed, None),
        note(App::Unknown, voice, None, NoteState::ModelNotReady, None),
        note(App::Telegram, voice, None, NoteState::TooLong, None),
        note(
            App::WhatsApp,
            video,
            Some(48),
            NoteState::Done,
            Some("The meeting moved to Thursday, same room, same time."),
        ),
        note(App::Telegram, video, Some(21), NoteState::Done, Some("")),
        note(App::WhatsApp, video, Some(9), NoteState::NoSound, None),
        note(App::Telegram, video, None, NoteState::TooBig, None),
        note(App::Unknown, video, None, NoteState::Failed, None),
        note(
            App::WhatsApp,
            Kind::Sticker,
            None,
            NoteState::Listening {
                since_ms: super::unix_ms().saturating_sub(4_000),
            },
            None,
        ),
        note(
            App::WhatsApp,
            Kind::Sticker,
            None,
            NoteState::Done,
            Some("Happy birthday!"),
        ),
        note(
            App::WhatsApp,
            Kind::Sticker,
            None,
            NoteState::Done,
            Some(""),
        ),
        note(
            App::WhatsApp,
            Kind::Sticker,
            None,
            NoteState::CouldNotPlay,
            None,
        ),
        note(
            App::Instagram,
            Kind::VoiceMessage,
            Some(15),
            NoteState::Done,
            Some("Call me when you get out, I have news."),
        ),
        note(
            App::Instagram,
            Kind::VoiceMessage,
            Some(4),
            NoteState::Done,
            Some(""),
        ),
        note(
            App::Instagram,
            Kind::VoiceMessage,
            None,
            NoteState::CouldNotPlay,
            None,
        ),
        described(
            note(
                App::WhatsApp,
                Kind::Sticker,
                None,
                NoteState::Done,
                Some(""),
            ),
            Some("A cartoon cat laughs out loud and rolls on the floor."),
            DescribeState::None,
        ),
        described(
            note(
                App::WhatsApp,
                video,
                Some(48),
                NoteState::Done,
                Some("The meeting moved to Thursday, same room, same time."),
            ),
            Some(
                "A woman says the meeting moved to Thursday. \
                 She sits at a desk in an office.",
            ),
            DescribeState::None,
        ),
        described(
            note(
                App::WhatsApp,
                Kind::Sticker,
                None,
                NoteState::Done,
                Some("Happy birthday!"),
            ),
            None,
            DescribeState::Describing,
        ),
        described(
            note(
                App::Telegram,
                video,
                Some(21),
                NoteState::Done,
                Some("See you there."),
            ),
            None,
            DescribeState::Failed,
        ),
    ]
}

/// A demo item with a description, or one on its way or failed.
fn described(mut note: VoiceNote, description: Option<&str>, describe: DescribeState) -> VoiceNote {
    note.description = description.map(str::to_string);
    note.describe = describe;
    note
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    const WORK_AREA: Rect = Rect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1040,
    };
    const WINDOW: Rect = Rect {
        left: 0,
        top: 0,
        right: 1600,
        bottom: 1000,
    };

    fn bubble(bubble: Rect, window: Rect) -> Anchor {
        Anchor::Bubble { bubble, window }
    }

    #[test]
    fn incoming_bubble_gets_the_card_on_its_right() {
        let anchor = bubble(rect(100, 400, 400, 460), WINDOW);
        // 8 px gap, 360 wide, bottom on the bubble's bottom, growing upward.
        assert_eq!(
            card_bounds(&anchor, WORK_AREA, 1.0, 1.0, 120.0),
            rect(408, 340, 768, 460)
        );
    }

    #[test]
    fn outgoing_bubble_at_the_right_edge_gets_it_on_its_left() {
        let anchor = bubble(rect(1200, 400, 1580, 460), WINDOW);
        assert_eq!(
            card_bounds(&anchor, WORK_AREA, 1.0, 1.0, 120.0),
            rect(832, 340, 1192, 460)
        );
    }

    #[test]
    fn card_never_covers_typing_area() {
        // The bubble sits just above the typing area: the card's bottom stays 100 px above
        // the window's bottom.
        let anchor = bubble(rect(100, 920, 400, 980), WINDOW);
        let card = card_bounds(&anchor, WORK_AREA, 1.0, 1.0, 120.0);
        assert_eq!(card, rect(408, 780, 768, 900));
        // At 150 % the typing area is 150 px.
        let card = card_bounds(&anchor, WORK_AREA, 1.5, 1.0, 120.0);
        assert_eq!(card.bottom, 850);
    }

    #[test]
    fn no_room_either_side_falls_back_to_the_corner() {
        let narrow = rect(0, 0, 800, 1000);
        let anchor = bubble(rect(250, 400, 550, 460), narrow);
        // Bottom-right of the work area, 12 px in from the right and 12 + 100 px up from the
        // bottom: a maximized WhatsApp's typing box and send button stay free.
        assert_eq!(
            card_bounds(&anchor, WORK_AREA, 1.0, 1.0, 120.0),
            rect(1548, 808, 1908, 928)
        );
        assert_eq!(
            card_bounds(&Anchor::Corner, WORK_AREA, 1.0, 1.0, 120.0),
            rect(1548, 808, 1908, 928)
        );
        // A maximized window ends at the work area's bottom: the tallest card still ends above
        // its typing area.
        let card = card_bounds(&Anchor::Corner, WORK_AREA, 1.0, 1.0, 360.0);
        assert!(card.bottom <= WORK_AREA.bottom - 100);
        // At 150 % the lift is 18 + 150 px.
        let card = card_bounds(&Anchor::Corner, WORK_AREA, 1.5, 1.0, 120.0);
        assert_eq!(card.bottom, 1040 - 18 - 150);
    }

    #[test]
    fn height_is_clamped() {
        let low = card_bounds(&Anchor::Corner, WORK_AREA, 1.0, 1.0, 10.0);
        assert_eq!(low.bottom - low.top, 72);
        let high = card_bounds(&Anchor::Corner, WORK_AREA, 1.0, 1.0, 1000.0);
        assert_eq!(high.bottom - high.top, 360);
        // A height the page could not measure counts as the smallest.
        let nan = card_bounds(&Anchor::Corner, WORK_AREA, 1.0, 1.0, f64::NAN);
        assert_eq!(nan.bottom - nan.top, 72);
        // The bottom edge stays where it was: the card grows upward.
        assert_eq!(low.bottom, high.bottom);
        // Rounded up: 100 · 1.25 · 1.25 = 156.25 needs 157 px, and float noise doesn't add
        // one (72 · 1.5 · 1.25 = 135).
        let up = card_bounds(&Anchor::Corner, WORK_AREA, 1.25, 1.25, 100.0);
        assert_eq!(up.bottom - up.top, 157);
        let exact = card_bounds(&Anchor::Corner, WORK_AREA, 1.5, 1.25, 72.0);
        assert_eq!(exact.bottom - exact.top, 135);
        // Never taller than the work area.
        let short_area = rect(0, 0, 1920, 200);
        let capped = card_bounds(&Anchor::Corner, short_area, 1.0, 1.0, 360.0);
        assert_eq!(capped, rect(1548, 0, 1908, 200));
    }

    #[test]
    fn short_window_with_a_bubble_near_the_top() {
        let short = rect(0, 0, 1600, 300);
        let anchor = bubble(rect(100, 40, 400, 100), short);
        // A small card fits beside the bubble.
        assert_eq!(
            card_bounds(&anchor, WORK_AREA, 1.0, 1.0, 72.0),
            rect(408, 28, 768, 100)
        );
        // A tall one, pulled down into the work area, would cover the typing area: corner.
        assert_eq!(
            card_bounds(&anchor, WORK_AREA, 1.0, 1.0, 300.0),
            rect(1548, 628, 1908, 928)
        );
    }

    #[test]
    fn window_spanning_two_monitors() {
        // WhatsApp's window runs from the primary monitor onto one at its right; the card
        // stays on the bubble's monitor.
        let spanning = rect(1000, 0, 3000, 1000);
        let anchor = bubble(rect(1100, 400, 1300, 460), spanning);
        assert_eq!(
            card_bounds(&anchor, WORK_AREA, 1.0, 1.0, 120.0),
            rect(1308, 340, 1668, 460)
        );
        // A bubble at the primary's right edge: the right side is inside the window but on
        // the other monitor; pulled back it would cover the bubble, so: corner.
        let anchor = bubble(rect(1500, 400, 1900, 460), spanning);
        assert_eq!(
            card_bounds(&anchor, WORK_AREA, 1.0, 1.0, 120.0),
            rect(1548, 808, 1908, 928)
        );
    }

    fn target() -> Target {
        Target {
            anchor: Anchor::Corner,
            work_area: WORK_AREA,
            scale: 1.0,
            text_scale: 1.0,
        }
    }

    #[test]
    fn an_unchanged_height_is_not_placed_again() {
        let mut state = CardState {
            target: Some(target()),
            visible: true,
            ..CardState::default()
        };
        assert!(matches!(state.on_height(120.0), Next::Place(_, h) if h == 120.0));
        assert!(matches!(state.on_height(120.0), Next::Nothing));
        assert!(matches!(state.on_height(140.0), Next::Place(_, h) if h == 140.0));
    }

    #[test]
    fn a_waiting_card_shows_on_any_height_report() {
        let mut state = CardState {
            target: Some(target()),
            height: Some(120.0),
            waiting: Some(1),
            ..CardState::default()
        };
        // The same height as before still reveals it.
        assert!(matches!(state.on_height(120.0), Next::Reveal(_, h) if h == 120.0));
        assert_eq!(state.waiting, None);
        // Hidden and not waiting (closed): a report only records the height.
        assert!(matches!(state.on_height(90.0), Next::Nothing));
        assert_eq!(state.height, Some(90.0));
    }

    #[test]
    fn scale_150_and_text_scale_125_are_applied() {
        // The size follows both scales; gaps and margins follow the display scale only.
        let anchor = bubble(rect(100, 400, 400, 460), WINDOW);
        let card = card_bounds(&anchor, WORK_AREA, 1.5, 1.25, 100.0);
        assert_eq!(card, rect(412, 272, 1087, 460));
        let corner = card_bounds(&Anchor::Corner, WORK_AREA, 1.5, 1.25, 100.0);
        assert_eq!(corner, rect(1227, 684, 1902, 872));
    }

    #[test]
    fn card_stays_inside_the_work_area() {
        // A tall card for a bubble near the top moves down rather than off screen.
        let anchor = bubble(rect(100, 40, 400, 100), WINDOW);
        let card = card_bounds(&anchor, WORK_AREA, 1.0, 1.0, 300.0);
        assert_eq!(card, rect(408, 0, 768, 300));
        // A window wider than the work area: pulled back in, the card would cover the
        // bubble, so it goes to the corner.
        let wide = rect(0, 0, 2400, 1000);
        let anchor = bubble(rect(1500, 400, 1700, 460), wide);
        let card = card_bounds(&anchor, WORK_AREA, 1.0, 1.0, 120.0);
        assert_eq!(card, rect(1548, 808, 1908, 928));
        // A monitor left of the primary one, at negative coordinates.
        let left_monitor = rect(-1920, 0, 0, 1040);
        let card = card_bounds(&Anchor::Corner, left_monitor, 1.0, 1.0, 120.0);
        assert_eq!(card, rect(-372, 808, -12, 928));
        // A window hanging off that monitor's left edge.
        let off = rect(-2200, 0, -600, 1000);
        let anchor = bubble(rect(-2190, 400, -2000, 460), off);
        let card = card_bounds(&anchor, left_monitor, 1.0, 1.0, 120.0);
        assert_eq!(card, rect(-1920, 340, -1560, 460));
    }

    #[test]
    fn copy_text_is_description_then_words() {
        let note = |text: Option<&str>, description: Option<&str>| VoiceNote {
            id: 1,
            app: App::WhatsApp,
            kind: Kind::Sticker,
            length_secs: None,
            state: NoteState::Done,
            text: text.map(str::to_string),
            description: description.map(str::to_string),
            describe: DescribeState::None,
            tip: false,
        };
        assert_eq!(
            copy_text(&note(Some("Happy birthday!"), Some("A cat sings."))).as_deref(),
            Some("A cat sings.\n\nHappy birthday!")
        );
        assert_eq!(
            copy_text(&note(Some(""), Some("A cat sings."))).as_deref(),
            Some("A cat sings.")
        );
        assert_eq!(
            copy_text(&note(Some("Happy birthday!"), None)).as_deref(),
            Some("Happy birthday!")
        );
        // Nothing to copy: no words and no description.
        assert_eq!(copy_text(&note(Some(" "), None)), None);
        assert_eq!(copy_text(&note(None, None)), None);
        // What Copy copies is what History holds.
        let both = note(Some("Happy birthday!"), Some("A cat sings."));
        assert_eq!(
            copy_text(&both),
            Some(crate::voice_notes::history_text(
                "A cat sings.",
                "Happy birthday!"
            ))
        );
    }
}
