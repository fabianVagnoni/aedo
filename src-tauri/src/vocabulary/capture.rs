//! Reads the window the user dictates into through UI Automation (spec 5.3).
//!
//! [`start_capture`] never blocks its caller. Captures run one at a time on a worker thread,
//! `vocabulary-uia`, separate from read aloud's: its own COM apartment (multithreaded) and its
//! own `CUIAutomation8`, with UIA's connection and transaction timeouts at 1 s. The worker starts
//! on the first capture, so that dictation may get no screen words. A capture asked for while
//! another runs gets nothing. A worker still inside a call 5 s after its capture started is
//! abandoned and the next capture starts a new one, so an app that ignores UIA's timeouts can't
//! stop capture for good.
//!
//! What a capture reads, each part bounded:
//! 1. The foreground window's title and executable. An excluded window ([`excluded`]) gives
//!    nothing.
//! 2. The focused element, if it belongs to the window's process. A password field aborts the
//!    whole capture. Otherwise up to 2,000 characters on each side of the caret, through the
//!    text pattern, or the value pattern's text truncated to 4,000.
//! 3. Visible text, breadth-first with a cached control-view walker: from the focused element's
//!    nearest Document or Pane ancestor, then the rest of the window. Off-screen and password
//!    elements are skipped with their subtrees. The walk stops at 300 elements, 20,000
//!    characters or 120 ms after the press. It checks the budget between calls and never starts
//!    unbounded work such as `FindAll`.
//!
//! In a browser, before the focused field or any text is read, a scan of the window's first 40
//! elements looks for a button or text named like the private-browsing indicator
//! ([`private_browsing_marker`]): Chrome doesn't mark an incognito window's title beyond the
//! new-tab page. The capture gives nothing ([`private_window_suspected`]) unless the scan
//! visited all 40 with every call answered and every property read, found no indicator, and the
//! window doesn't cover its monitor (fullscreen hides the toolbar). So a tree that is still being
//! built (fewer than 40 elements), a budget that ran out or a failed call all give nothing. The
//! scan keeps no text, and the title joins the result only after the window is cleared.
//!
//! The focused element is fetched only after the window passed the exclusions, so capture never
//! calls into a password manager.
//!
//! The caller drops a result that arrives more than 150 ms after the press (`active.rs`).
//! Nothing read is logged: counts and times only, never text, titles or executable names. UIA
//! errors are not formatted into logs either, since a provider could quote an element.

#[cfg(not(windows))]
use super::extract::Captured;

/// Window title fragments that mark private browsing in Edge, Chrome and Firefox, English and
/// Spanish (spec 5.3). Matched case-insensitively anywhere in the title.
const PRIVATE_TITLE_MARKERS: [&str; 7] = [
    "InPrivate",
    "Incognito",
    "Incógnito",
    "Private Browsing",
    "Navegación privada",
    "Navegación InPrivate",
    "Ventana privada",
];

/// Password managers, by executable (spec 5.3).
const PASSWORD_MANAGERS: [&str; 9] = [
    "1Password.exe",
    "Bitwarden.exe",
    "KeePass.exe",
    "KeePassXC.exe",
    "Dashlane.exe",
    "LastPass.exe",
    "Enpass.exe",
    "NordPass.exe",
    "ProtonPass.exe",
];

/// Browsers whose window chrome is checked for a private-browsing indicator.
const BROWSERS: [&str; 4] = ["chrome.exe", "msedge.exe", "brave.exe", "firefox.exe"];

/// Names of the private-browsing indicator in a browser's toolbar.
const PRIVATE_ELEMENT_MARKERS: [&str; 4] =
    ["Incognito", "Incógnito", "InPrivate", "Private browsing"];

/// How many of a browser window's first walked elements are checked for the indicator.
const MARKER_SCAN: usize = 40;

/// UIA control type ids (`UIA_ButtonControlTypeId`, `UIA_TextControlTypeId`), here so the pure
/// checks build on every platform. A Windows test pins them to the SDK's values.
const BUTTON_CONTROL_TYPE: i32 = 50000;
const TEXT_CONTROL_TYPE: i32 = 50020;

/// Whether a window gives no screen words: private browsing by its title, a password manager by
/// its executable, this app itself, or an executable that couldn't be found (empty `exe`).
/// Case-insensitive.
pub fn excluded(title: &str, exe: &str) -> bool {
    if exe.trim().is_empty() {
        return true;
    }
    let title = title.to_lowercase();
    PRIVATE_TITLE_MARKERS
        .iter()
        .any(|marker| title.contains(&marker.to_lowercase()))
        || PASSWORD_MANAGERS
            .iter()
            .any(|manager| exe.eq_ignore_ascii_case(manager))
        || own_exe().is_some_and(|own| exe.eq_ignore_ascii_case(own))
}

/// Which window a capture read, for learning's count of separate windows (spec 5.6): its handle
/// and executable (case-insensitive), hashed. It stays in memory and is never logged.
pub(crate) fn window_key(handle: usize, exe: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    handle.hash(&mut hasher);
    exe.to_lowercase().hash(&mut hasher);
    hasher.finish()
}

/// This app's executable file name.
#[cfg(not(test))]
fn own_exe() -> Option<&'static str> {
    use std::sync::OnceLock;
    static OWN: OnceLock<Option<String>> = OnceLock::new();
    OWN.get_or_init(|| {
        std::env::current_exe()
            .ok()?
            .file_name()?
            .to_str()
            .map(str::to_string)
    })
    .as_deref()
}

/// Tests open their own windows in the test process, so "this app" is a stand-in name there.
#[cfg(test)]
fn own_exe() -> Option<&'static str> {
    Some("handy.exe")
}

/// Whether a browser window shows its private-browsing indicator among `elements`, the first
/// walked elements as (name, UIA control type). Only the first 40 count, and only buttons and
/// text. A name matches when it is the marker, or the marker with a count ("Incognito (2)"),
/// ignoring case.
pub(crate) fn private_browsing_marker(exe: &str, elements: &[(String, i32)]) -> bool {
    if !is_browser(exe) {
        return false;
    }
    elements
        .iter()
        .take(MARKER_SCAN)
        .filter(|(_, control_type)| {
            *control_type == BUTTON_CONTROL_TYPE || *control_type == TEXT_CONTROL_TYPE
        })
        .any(|(name, _)| is_private_marker(name))
}

/// What a browser window's private-window scan saw. Names and control types only, for the
/// check; never kept as text.
#[derive(Debug, Default, Clone)]
pub(crate) struct BrowserScan {
    /// The elements the scan visited, in order, as (name, UIA control type).
    pub elements: Vec<(String, i32)>,
    /// A walker call failed or a property couldn't be read, so something may have gone unseen.
    pub failed: bool,
    /// The window covers its whole monitor (fullscreen hides the toolbar and its indicator), or
    /// that couldn't be told.
    pub covers_monitor: bool,
}

// Only the Windows capture walks a browser; the other platforms keep the type for its tests.
#[cfg_attr(not(windows), allow(dead_code))]
impl BrowserScan {
    /// Notes one visited element from what could be read of it (`None`: the read failed).
    /// Returns whether the walk goes into it: only when it is known to be on screen and not a
    /// password. An unknown answer is a failure, since the subtree it skips could hold the
    /// indicator.
    pub(crate) fn note(
        &mut self,
        name: Option<String>,
        control_type: Option<i32>,
        offscreen: Option<bool>,
        password: Option<bool>,
    ) -> bool {
        self.failed |=
            name.is_none() || control_type.is_none() || offscreen.is_none() || password.is_none();
        self.elements
            .push((name.unwrap_or_default(), control_type.unwrap_or(0)));
        offscreen == Some(false) && password == Some(false)
    }

    /// A walker call failed: the elements it would have given went unseen.
    pub(crate) fn call_failed(&mut self) {
        self.failed = true;
    }

    /// Whether the scan saw enough to clear the window: the first 40 elements, every call
    /// answered. A shorter tree doesn't clear it even when it ended cleanly: Chrome builds its
    /// tree on the first query, so a sparse tree can lack the toolbar.
    fn complete(&self) -> bool {
        self.elements.len() >= MARKER_SCAN && !self.failed
    }
}

/// Whether a capture of a browser window must give nothing after its scan: the window covers its
/// monitor, the scan is incomplete ([`BrowserScan::complete`]), or the indicator was found.
/// Fails closed. Other apps proceed.
pub(crate) fn private_window_suspected(exe: &str, scan: &BrowserScan) -> bool {
    is_browser(exe)
        && (scan.covers_monitor || !scan.complete() || private_browsing_marker(exe, &scan.elements))
}

/// A screen rectangle in pixels, right and bottom exclusive (as Win32's `RECT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Whether `window` covers all of `monitor`, as a fullscreen window does. A maximized window
/// leaves the taskbar uncovered. A monitor rectangle with no area can't be judged and counts as
/// covered: fail closed.
pub(crate) fn covers_monitor(window: Rect, monitor: Rect) -> bool {
    if monitor.right <= monitor.left || monitor.bottom <= monitor.top {
        return true;
    }
    window.left <= monitor.left
        && window.top <= monitor.top
        && window.right >= monitor.right
        && window.bottom >= monitor.bottom
}

fn is_browser(exe: &str) -> bool {
    BROWSERS
        .iter()
        .any(|browser| exe.eq_ignore_ascii_case(browser))
}

fn is_private_marker(name: &str) -> bool {
    let name = name.trim().to_lowercase();
    PRIVATE_ELEMENT_MARKERS.iter().any(|marker| {
        let marker = marker.to_lowercase();
        name == marker
            || name
                .strip_prefix(&marker)
                .is_some_and(|rest| rest.starts_with(" ("))
    })
}

#[cfg(windows)]
pub(crate) use windows_capture::start_capture;

/// Off Windows there is no capture: every dictation runs without screen words.
#[cfg(not(windows))]
pub(crate) fn start_capture(on_done: impl FnOnce(Option<Captured>) + Send + 'static) {
    on_done(None);
}

#[cfg(windows)]
mod windows_capture {
    use std::collections::VecDeque;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Mutex, MutexGuard};
    use std::thread;
    use std::time::{Duration, Instant};

    use log::{info, warn};
    use windows::core::BSTR;
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONULL,
    };
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows::Win32::UI::Accessibility::{
        IUIAutomation, IUIAutomationCacheRequest, IUIAutomationElement, IUIAutomationTextPattern,
        IUIAutomationTreeWalker, IUIAutomationValuePattern, TextPatternRangeEndpoint_End,
        TextPatternRangeEndpoint_Start, TextUnit_Character, UIA_ControlTypePropertyId,
        UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_IsOffscreenPropertyId,
        UIA_IsPasswordPropertyId, UIA_NamePropertyId, UIA_PaneControlTypeId, UIA_TextPatternId,
        UIA_ValuePatternId, UIA_ValueValuePropertyId, UIA_CONTROLTYPE_ID,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, InternalGetWindowText,
    };

    use super::super::extract::{Captured, Source};
    use super::{
        covers_monitor, excluded, is_browser, private_window_suspected, window_key, BrowserScan,
        Rect, MARKER_SCAN,
    };

    /// How long after the press the walk may read. The caller's limit is 150 ms; the rest is
    /// for picking the words.
    pub(super) const WALK_BUDGET: Duration = Duration::from_millis(120);
    /// Elements the walk may visit, skipped ones included.
    pub(super) const MAX_ELEMENTS: usize = 300;
    /// Characters the walk may keep.
    pub(super) const MAX_WALK_CHARS: usize = 20_000;
    /// Characters read on each side of the caret in the focused field.
    const CARET_CONTEXT_CHARS: i32 = 2_000;
    /// Characters kept from the focused field.
    const MAX_FIELD_CHARS: usize = 4_000;
    /// A capture still running this long after it started has its worker abandoned.
    pub(super) const ABANDON_AFTER: Duration = Duration::from_secs(5);
    /// How far up the tree the walk looks for the focused element's Document or Pane.
    const MAX_ANCESTORS: usize = 32;
    /// Longest window title read, in UTF-16 units.
    const MAX_TITLE: usize = 512;

    type OnDone = Box<dyn FnOnce(Option<Captured>) + Send>;

    struct Job {
        deadline: Instant,
        on_done: OnDone,
    }

    /// The running worker. `generation` lets a worker that was abandoned recognize that the slot
    /// is no longer its own.
    struct Worker {
        generation: u64,
        jobs: Sender<Job>,
        /// When the capture it is running started; `None` while idle.
        busy_since: Option<Instant>,
    }

    static WORKER: Mutex<Option<Worker>> = Mutex::new(None);
    static GENERATION: Mutex<u64> = Mutex::new(0);

    /// A window the tests capture in place of the foreground one (0: the foreground).
    #[cfg(test)]
    pub(super) static TEST_WINDOW: std::sync::atomic::AtomicIsize =
        std::sync::atomic::AtomicIsize::new(0);
    /// Captures running right now, and the most ever seen at once (tests only).
    #[cfg(test)]
    pub(super) static IN_FLIGHT: std::sync::atomic::AtomicUsize =
        std::sync::atomic::AtomicUsize::new(0);
    #[cfg(test)]
    pub(super) static MAX_IN_FLIGHT: std::sync::atomic::AtomicUsize =
        std::sync::atomic::AtomicUsize::new(0);
    /// The executable the tests' windows pass for (they belong to the test binary).
    #[cfg(test)]
    pub(super) static TEST_EXE: Mutex<Option<String>> = Mutex::new(None);
    /// How long the next job blocks before it captures, in ms (tests only; 0: no block).
    #[cfg(test)]
    pub(super) static TEST_BLOCK_MS: std::sync::atomic::AtomicU64 =
        std::sync::atomic::AtomicU64::new(0);
    /// A shorter abandonment threshold for tests, in ms (0: [`ABANDON_AFTER`]).
    #[cfg(test)]
    pub(super) static TEST_ABANDON_MS: std::sync::atomic::AtomicU64 =
        std::sync::atomic::AtomicU64::new(0);

    fn abandon_after() -> Duration {
        #[cfg(test)]
        {
            let ms = TEST_ABANDON_MS.load(std::sync::atomic::Ordering::SeqCst);
            if ms != 0 {
                return Duration::from_millis(ms);
            }
        }
        ABANDON_AFTER
    }

    /// The running worker's generation and whether it is busy (tests only).
    #[cfg(test)]
    pub(super) fn worker_state() -> Option<(u64, bool)> {
        lock(&WORKER)
            .as_ref()
            .map(|worker| (worker.generation, worker.busy_since.is_some()))
    }

    fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
        mutex
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Reads the foreground window on the worker and hands the result to `on_done` there. Never
    /// waits: if a capture is already running, or the worker can't be reached, `on_done(None)`
    /// runs right away on this thread.
    pub(crate) fn start_capture(on_done: impl FnOnce(Option<Captured>) + Send + 'static) {
        let started = Instant::now();
        let job = Job {
            deadline: started + WALK_BUDGET,
            on_done: Box::new(on_done),
        };
        if let Some(job) = submit(job, started) {
            (job.on_done)(None);
        }
    }

    /// Queues `job` on an idle worker, starting one if needed. Gives the job back when it
    /// can't run.
    fn submit(job: Job, now: Instant) -> Option<Job> {
        let mut slot = lock(&WORKER);
        if let Some(since) = slot.as_ref().and_then(|worker| worker.busy_since) {
            if now.saturating_duration_since(since) < abandon_after() {
                info!("[vocabulary] screen capture skipped: the previous one is still running");
                return Some(job);
            }
            warn!(
                "[vocabulary] screen capture worker stuck for {} ms; starting a new one",
                now.saturating_duration_since(since).as_millis()
            );
            *slot = None;
        }
        if slot.is_none() {
            *slot = spawn_worker();
        }
        let Some(worker) = slot.as_mut() else {
            return Some(job);
        };
        worker.busy_since = Some(now);
        match worker.jobs.send(job) {
            Ok(()) => None,
            Err(mpsc::SendError(job)) => {
                *slot = None;
                Some(job)
            }
        }
    }

    /// Starts a worker without waiting for it: COM and UI Automation start on its thread, and
    /// the first job waits there for them.
    fn spawn_worker() -> Option<Worker> {
        let generation = {
            let mut counter = lock(&GENERATION);
            *counter += 1;
            *counter
        };
        let (jobs, inbox) = mpsc::channel();
        match thread::Builder::new()
            .name("vocabulary-uia".into())
            .spawn(move || run(generation, inbox))
        {
            Ok(_) => Some(Worker {
                generation,
                jobs,
                busy_since: None,
            }),
            Err(e) => {
                warn!("[vocabulary] could not start the screen capture thread: {e}");
                None
            }
        }
    }

    /// The worker `generation` finished a job.
    fn finish(generation: u64) {
        if let Some(worker) = lock(&WORKER).as_mut() {
            if worker.generation == generation {
                worker.busy_since = None;
            }
        }
    }

    /// The worker `generation` can't run captures: the next one starts a new worker.
    fn forget(generation: u64) {
        let mut slot = lock(&WORKER);
        if slot.as_ref().map(|worker| worker.generation) == Some(generation) {
            *slot = None;
        }
    }

    fn run(generation: u64, inbox: Receiver<Job>) {
        let started = Instant::now();
        // SAFETY: COM is initialized once on this thread, which owns no windows, and
        // uninitialized below after every COM object is dropped.
        if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .is_err()
        {
            warn!("[vocabulary] COM initialization failed; no screen capture");
            refuse_all(generation, inbox);
            return;
        }
        // SAFETY: COM is initialized on this thread.
        match unsafe { crate::selection::uia::create_automation() } {
            Ok(automation) => {
                info!(
                    "[vocabulary] screen capture ready in {} ms",
                    started.elapsed().as_millis()
                );
                for job in inbox.iter() {
                    run_job(&automation, job);
                    finish(generation);
                }
            }
            Err(_) => {
                warn!("[vocabulary] could not create UI Automation; no screen capture");
                refuse_all(generation, inbox);
            }
        }
        // SAFETY: balances CoInitializeEx above; nothing COM is alive here.
        unsafe { CoUninitialize() };
    }

    /// Gives every queued job nothing, after taking this worker out of the slot.
    fn refuse_all(generation: u64, inbox: Receiver<Job>) {
        forget(generation);
        for job in inbox.try_iter() {
            let _ = catch_unwind(AssertUnwindSafe(|| (job.on_done)(None)));
        }
    }

    /// Captures and hands the result over. A panic in either becomes no result.
    fn run_job(automation: &IUIAutomation, job: Job) {
        #[cfg(test)]
        {
            use std::sync::atomic::Ordering;
            let now = IN_FLIGHT.fetch_add(1, Ordering::SeqCst) + 1;
            MAX_IN_FLIGHT.fetch_max(now, Ordering::SeqCst);
            let block = TEST_BLOCK_MS.swap(0, Ordering::SeqCst);
            if block != 0 {
                thread::sleep(Duration::from_millis(block));
            }
        }
        let started = Instant::now();
        // A job that waited past its deadline (a cold worker) touches no app.
        let captured = catch_unwind(AssertUnwindSafe(|| {
            if started >= job.deadline {
                return None;
            }
            // SAFETY: `automation` was created on this thread, in its apartment.
            unsafe { capture_foreground(automation, job.deadline) }
        }))
        .unwrap_or_else(|_| {
            warn!("[vocabulary] screen capture panicked; dropped");
            None
        });
        let read_ms = started.elapsed().as_millis();
        if catch_unwind(AssertUnwindSafe(|| (job.on_done)(captured))).is_err() {
            warn!("[vocabulary] handling a screen capture panicked after {read_ms} ms");
        }
        #[cfg(test)]
        IN_FLIGHT.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }

    /// The foreground window and its focused element.
    unsafe fn capture_foreground(
        automation: &IUIAutomation,
        deadline: Instant,
    ) -> Option<Captured> {
        #[cfg(test)]
        {
            let window = TEST_WINDOW.load(std::sync::atomic::Ordering::SeqCst);
            if window != 0 {
                return capture(HWND(window as *mut _), None, automation, deadline);
            }
        }
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return None;
        }
        // Fetched only once the window passed the exclusions.
        let focus = || automation.GetFocusedElement().ok();
        capture_with(hwnd, focus, automation, deadline)
    }

    /// How the focused field was read, for the log.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub(super) enum FieldRead {
        #[default]
        None,
        TextPattern,
        ValuePattern,
    }

    /// What a capture cost, for the log and the benchmarks. Counts only.
    #[derive(Debug, Clone, Copy, Default)]
    pub(super) struct Stats {
        /// Why the capture gave nothing, when it did.
        pub nothing: &'static str,
        pub field: FieldRead,
        pub field_chars: usize,
        pub elements: usize,
        pub walk_chars: usize,
    }

    /// Reads `hwnd`, with `focused` as its focused element if known. `None` when the window is
    /// excluded, the focused element is a password field, a browser shows private browsing, or
    /// nothing could be read.
    /// For tests, which pass a window they own; the worker goes through [`capture_with`], which
    /// fetches the focused element only after the exclusions.
    #[cfg(test)]
    pub(super) unsafe fn capture(
        hwnd: HWND,
        focused: Option<IUIAutomationElement>,
        automation: &IUIAutomation,
        deadline: Instant,
    ) -> Option<Captured> {
        capture_with(hwnd, move || focused, automation, deadline)
    }

    /// Reads `hwnd` as [`capture`] does, with the focused element fetched by `focus` only after
    /// the exclusions. Logs counts and times.
    unsafe fn capture_with(
        hwnd: HWND,
        focus: impl FnOnce() -> Option<IUIAutomationElement>,
        automation: &IUIAutomation,
        deadline: Instant,
    ) -> Option<Captured> {
        let started = Instant::now();
        let mut stats = Stats::default();
        let captured = read_window(hwnd, focus, automation, deadline, &mut stats);
        match &captured {
            Some(captured) => info!(
                "[vocabulary] screen capture: field {:?} {} characters, {} elements, {} characters, {} parts, {} ms",
                stats.field,
                stats.field_chars,
                stats.elements,
                stats.walk_chars,
                captured.parts.len(),
                started.elapsed().as_millis()
            ),
            None => info!(
                "[vocabulary] screen capture gave nothing ({}) after {} elements, {} ms",
                stats.nothing,
                stats.elements,
                started.elapsed().as_millis()
            ),
        }
        captured
    }

    /// [`capture`], with what it read counted.
    #[cfg(test)]
    pub(super) unsafe fn capture_counted(
        hwnd: HWND,
        focused: Option<IUIAutomationElement>,
        automation: &IUIAutomation,
        deadline: Instant,
    ) -> (Option<Captured>, Stats) {
        let mut stats = Stats::default();
        let captured = read_window(hwnd, move || focused, automation, deadline, &mut stats);
        (captured, stats)
    }

    /// The window's executable file name; `None` when it can't be found.
    unsafe fn window_exe(hwnd: HWND) -> Option<String> {
        #[cfg(test)]
        if let Some(exe) = lock(&TEST_EXE).clone() {
            return Some(exe);
        }
        crate::selection::windows_desktop::exe_name(hwnd).filter(|exe| !exe.is_empty())
    }

    unsafe fn read_window(
        hwnd: HWND,
        focus: impl FnOnce() -> Option<IUIAutomationElement>,
        automation: &IUIAutomation,
        deadline: Instant,
        stats: &mut Stats,
    ) -> Option<Captured> {
        // 1. Title and executable. `InternalGetWindowText` sends no message, so a hung window
        //    can't block it. An executable that can't be found counts as excluded.
        let mut buffer = [0u16; MAX_TITLE];
        let len = InternalGetWindowText(hwnd, &mut buffer).max(0) as usize;
        let title = String::from_utf16_lossy(&buffer[..len.min(MAX_TITLE)]);
        let exe = window_exe(hwnd).unwrap_or_default();
        stats.nothing = "nothing read";
        if excluded(&title, &exe) {
            stats.nothing = "excluded app or title";
            return None;
        }
        // A fullscreen browser shows no toolbar to scan: nothing, before any UIA call.
        let browser = is_browser(&exe);
        let fullscreen = browser && window_covers_monitor(hwnd);
        if fullscreen {
            stats.nothing = "fullscreen browser";
            return None;
        }
        let mut window_pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut window_pid));

        // 2. The focused element, fetched only now, if it is this window's process.
        let focused = focus().filter(|element| {
            element
                .CurrentProcessId()
                .is_ok_and(|pid| pid as u32 == window_pid && window_pid != 0)
        });
        // An unknown answer counts as a password: nothing is read then.
        if let Some(element) = &focused {
            if element.CurrentIsPassword().map_or(true, |p| p.as_bool()) {
                stats.nothing = "password field";
                return None;
            }
        }

        let mut walk = Walk::new(automation, deadline, focused.clone());
        let root = walk.as_ref().and_then(|walk| {
            if Instant::now() >= deadline {
                return None;
            }
            automation
                .ElementFromHandleBuildCache(hwnd, &walk.cache)
                .ok()
        });

        // 3. A browser's private-window scan, before anything else is read. Fails closed: no
        //    walker or root scans nothing, which can't clear the window.
        if browser {
            let mut scan = BrowserScan {
                covers_monitor: fullscreen,
                ..Default::default()
            };
            if let (Some(walk), Some(root)) = (walk.as_mut(), root.as_ref()) {
                walk.scan(root, &mut scan);
            }
            if private_window_suspected(&exe, &scan) {
                stats.nothing = if scan.complete() {
                    "private browsing"
                } else {
                    "browser scan incomplete"
                };
                stats.elements = walk.as_ref().map_or(0, |walk| walk.elements);
                return None;
            }
        }

        // The window is cleared: its title is the first thing the result holds.
        let mut captured = Captured {
            window: Some(window_key(hwnd.0 as usize, &exe)),
            ..Default::default()
        };
        if !title.trim().is_empty() {
            captured.parts.push((Source::Title, title));
        }

        // 4. The focused field, around the caret.
        if let Some(element) = &focused {
            if Instant::now() < deadline {
                if let Some(text) = read_field(element, stats) {
                    stats.field_chars = text.chars().count();
                    captured.parts.push((Source::Field, text));
                }
            }
        }

        // 5. Visible text: the focused Document or Pane first, then the rest of the window.
        let (Some(mut walk), Some(root)) = (walk, root) else {
            return non_empty(captured);
        };
        if Instant::now() >= deadline {
            stats.elements = walk.elements;
            return non_empty(captured);
        }
        let start = focused
            .as_ref()
            .and_then(|element| walk.document_ancestor(element, &root));
        if let Some(start) = &start {
            walk.read(start);
            walk.run(&mut Bfs::new(start.clone(), None), MAX_ELEMENTS, Mode::Read);
        }
        if !walk_document_only(&exe) {
            walk.run(&mut Bfs::new(root, start), MAX_ELEMENTS, Mode::Read);
        }
        stats.elements = walk.elements;
        stats.walk_chars = walk.chars;
        // OCR may read the window's pixels only when the walk covered all of it, with no failed
        // call, and met no password element or unknown answer: pixels show what UI Automation's
        // rules leave out (issue #5).
        if walk.complete && !walk.password && !walk_document_only(&exe) {
            captured.hwnd = Some(hwnd.0 as isize);
        }
        if !walk.text.trim().is_empty() {
            captured.parts.push((Source::Window, walk.text));
        }
        non_empty(captured)
    }

    /// Apps whose walk stays in the focused element's Document or Pane, because reading their
    /// whole window costs too much (spec 5.3: over 10% CPU or 300 MB). None measured over the
    /// limit so far; see docs/benchmarks/vocabulary.md.
    const DOCUMENT_ONLY_APPS: [&str; 0] = [];

    fn walk_document_only(exe: &str) -> bool {
        DOCUMENT_ONLY_APPS
            .iter()
            .any(|app| exe.eq_ignore_ascii_case(app))
    }

    /// Whether `hwnd` covers its whole monitor, as a fullscreen window does. Anything that can't
    /// be read (the window's rectangle, its monitor, the monitor's rectangle) counts as covered:
    /// fail closed.
    unsafe fn window_covers_monitor(hwnd: HWND) -> bool {
        let mut window = RECT::default();
        if GetWindowRect(hwnd, &mut window).is_err() {
            return true;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL);
        if monitor.is_invalid() {
            return true;
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return true;
        }
        let rect = |r: RECT| Rect {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        };
        covers_monitor(rect(window), rect(info.rcMonitor))
    }

    /// `None` for nothing read, unless OCR may still read the window.
    fn non_empty(captured: Captured) -> Option<Captured> {
        (!captured.parts.is_empty() || captured.hwnd.is_some()).then_some(captured)
    }

    /// Text around the caret, or the field's value.
    unsafe fn read_field(element: &IUIAutomationElement, stats: &mut Stats) -> Option<String> {
        if let Ok(pattern) =
            element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
        {
            if let Some(text) = around_caret(&pattern) {
                stats.field = FieldRead::TextPattern;
                return Some(text);
            }
        }
        let pattern = element
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .ok()?;
        let value = pattern.CurrentValue().ok()?;
        stats.field = FieldRead::ValuePattern;
        Some(truncate(&value, MAX_FIELD_CHARS))
    }

    /// The first selection range, widened by 2,000 characters on each side.
    unsafe fn around_caret(pattern: &IUIAutomationTextPattern) -> Option<String> {
        let ranges = pattern.GetSelection().ok()?;
        if ranges.Length().ok()? < 1 {
            return None;
        }
        let range = ranges.GetElement(0).ok()?.Clone().ok()?;
        let _ = range.MoveEndpointByUnit(
            TextPatternRangeEndpoint_Start,
            TextUnit_Character,
            -CARET_CONTEXT_CHARS,
        );
        let _ = range.MoveEndpointByUnit(
            TextPatternRangeEndpoint_End,
            TextUnit_Character,
            CARET_CONTEXT_CHARS,
        );
        let text = range.GetText(MAX_FIELD_CHARS as i32).ok()?;
        Some(truncate(&text, MAX_FIELD_CHARS))
    }

    /// At most `max` characters of `text`.
    fn truncate(text: &BSTR, max: usize) -> String {
        let wide: &[u16] = text;
        // A character is at most two UTF-16 units, so this bounds the copy.
        let wide = &wide[..wide.len().min(max * 2)];
        String::from_utf16_lossy(wide).chars().take(max).collect()
    }

    /// A breadth-first walk that can stop and resume: `current` is the last child read of the
    /// element being expanded.
    struct Bfs {
        queue: VecDeque<IUIAutomationElement>,
        current: Option<IUIAutomationElement>,
        /// An element read by another walk, skipped with its subtree.
        skip: Option<IUIAutomationElement>,
    }

    impl Bfs {
        fn new(root: IUIAutomationElement, skip: Option<IUIAutomationElement>) -> Self {
            Self {
                queue: VecDeque::from([root]),
                current: None,
                skip,
            }
        }
    }

    /// What a walk does with each element it visits.
    enum Mode<'s> {
        /// Notes names and control types for the browser check; keeps no text.
        Scan(&'s mut BrowserScan),
        /// Keeps the text of visible elements.
        Read,
    }

    /// Notes an element in the browser scan from its cached properties. Returns whether the walk
    /// goes into it ([`BrowserScan::note`]).
    unsafe fn note(scan: &mut BrowserScan, element: &IUIAutomationElement) -> bool {
        scan.note(
            element
                .CachedName()
                .ok()
                .map(|name| String::from_utf16_lossy(&name)),
            element.CachedControlType().ok().map(|kind| kind.0),
            element.CachedIsOffscreen().ok().map(|o| o.as_bool()),
            element.CachedIsPassword().ok().map(|p| p.as_bool()),
        )
    }

    /// The budget and what the walks read so far.
    struct Walk<'a> {
        automation: &'a IUIAutomation,
        walker: IUIAutomationTreeWalker,
        cache: IUIAutomationCacheRequest,
        deadline: Instant,
        focused: Option<IUIAutomationElement>,
        elements: usize,
        chars: usize,
        text: String,
        /// A password element was met, or one whose password or off-screen answer was unknown.
        password: bool,
        /// The last run went through every element, without stopping at a limit or skipping
        /// any after a failed call.
        complete: bool,
    }

    impl<'a> Walk<'a> {
        unsafe fn new(
            automation: &'a IUIAutomation,
            deadline: Instant,
            focused: Option<IUIAutomationElement>,
        ) -> Option<Self> {
            let cache = automation.CreateCacheRequest().ok()?;
            for property in [
                UIA_NamePropertyId,
                UIA_ControlTypePropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_IsPasswordPropertyId,
                UIA_ValueValuePropertyId,
            ] {
                cache.AddProperty(property).ok()?;
            }
            cache
                .SetTreeFilter(&automation.ControlViewCondition().ok()?)
                .ok()?;
            let walker = automation.ControlViewWalker().ok()?;
            Some(Self {
                automation,
                walker,
                cache,
                deadline,
                focused,
                elements: 0,
                chars: 0,
                text: String::new(),
                password: false,
                complete: false,
            })
        }

        fn has_budget(&self) -> bool {
            self.elements < MAX_ELEMENTS
                && self.chars < MAX_WALK_CHARS
                && Instant::now() < self.deadline
        }

        /// The focused element's nearest Document or Pane ancestor (or itself), inside the
        /// window. `None` when the climb reaches the window, leaves it, or runs out of time.
        unsafe fn document_ancestor(
            &self,
            focused: &IUIAutomationElement,
            root: &IUIAutomationElement,
        ) -> Option<IUIAutomationElement> {
            let desktop = self.automation.GetRootElement().ok()?;
            let mut element = focused.BuildUpdatedCache(&self.cache).ok()?;
            for _ in 0..MAX_ANCESTORS {
                if Instant::now() >= self.deadline
                    || self.same(&element, root)
                    || self.same(&element, &desktop)
                {
                    return None;
                }
                let kind = element.CachedControlType().ok()?;
                if kind == UIA_DocumentControlTypeId || kind == UIA_PaneControlTypeId {
                    return Some(element);
                }
                element = self
                    .walker
                    .GetParentElementBuildCache(&element, &self.cache)
                    .ok()?;
            }
            None
        }

        unsafe fn same(&self, a: &IUIAutomationElement, b: &IUIAutomationElement) -> bool {
            self.automation
                .CompareElements(a, b)
                .is_ok_and(|same| same.as_bool())
        }

        /// The browser scan: the window's first 40 elements, names and control types only, noted
        /// in `scan` for the check and never kept as text. [`BrowserScan`] judges whether it saw
        /// enough: here a failed walker call or an unreadable property is noted as a failure.
        unsafe fn scan(&mut self, root: &IUIAutomationElement, scan: &mut BrowserScan) {
            let limit = self.elements + MARKER_SCAN;
            self.run(&mut Bfs::new(root.clone(), None), limit, Mode::Scan(scan));
        }

        /// Walks `bfs` until `limit` elements have been visited in all, or the budget ends.
        unsafe fn run(&mut self, bfs: &mut Bfs, limit: usize, mut mode: Mode) {
            self.complete = false;
            // A failed call skips a parent's children or its remaining siblings: the run
            // didn't cover everything, even if its queue empties.
            let mut failed = false;
            while self.elements < limit && self.has_budget() {
                let next = match bfs.current.take() {
                    Some(current) => self
                        .walker
                        .GetNextSiblingElementBuildCache(&current, &self.cache),
                    None => match bfs.queue.pop_front() {
                        Some(parent) => self
                            .walker
                            .GetFirstChildElementBuildCache(&parent, &self.cache),
                        None => {
                            self.complete = !failed;
                            return;
                        }
                    },
                };
                // No more children, or the call failed: go on with the next parent. A null
                // answer is an error with code 0; any other code is a failure.
                let element = match next {
                    Ok(element) => element,
                    Err(e) => {
                        if e.code().is_err() {
                            failed = true;
                            if let Mode::Scan(scan) = &mut mode {
                                scan.call_failed();
                            }
                        }
                        continue;
                    }
                };
                self.elements += 1;
                bfs.current = Some(element.clone());
                if let Some(skip) = &bfs.skip {
                    if self.is_document_or_pane(&element) && self.same(&element, skip) {
                        continue;
                    }
                }
                let go_in = match &mut mode {
                    Mode::Scan(scan) => note(scan, &element),
                    Mode::Read => {
                        let visible = self.visible(&element);
                        if visible {
                            self.read(&element);
                        }
                        visible
                    }
                };
                if go_in {
                    bfs.queue.push_back(element);
                }
            }
        }

        unsafe fn is_document_or_pane(&self, element: &IUIAutomationElement) -> bool {
            element.CachedControlType().is_ok_and(|kind| {
                kind == UIA_DocumentControlTypeId || kind == UIA_PaneControlTypeId
            })
        }

        /// Not off-screen and not a password. An unknown answer counts as hidden. A password, or
        /// an unknown answer to either question, is noted, so OCR leaves the window alone: the
        /// pixels of what wasn't read may be on screen.
        unsafe fn visible(&mut self, element: &IUIAutomationElement) -> bool {
            let offscreen = element.CachedIsOffscreen();
            let password = element.CachedIsPassword().map_or(true, |p| p.as_bool());
            self.password |= password || offscreen.is_err();
            let offscreen = offscreen.map_or(true, |o| o.as_bool());
            !offscreen && !password
        }

        /// Keeps the element's name and, for an edit or document, its value.
        unsafe fn read(&mut self, element: &IUIAutomationElement) {
            let kind = element.CachedControlType().unwrap_or(UIA_CONTROLTYPE_ID(0));
            let name = element
                .CachedName()
                .map(|name| String::from_utf16_lossy(&name))
                .unwrap_or_default();
            self.keep(&name);
            if kind == UIA_EditControlTypeId || kind == UIA_DocumentControlTypeId {
                // The focused field was read around its caret already.
                let is_focused = self
                    .focused
                    .as_ref()
                    .is_some_and(|focused| self.same(element, focused));
                if !is_focused {
                    if let Some(value) = cached_value(element) {
                        self.keep(&value);
                    }
                }
            }
        }

        fn keep(&mut self, text: &str) {
            let text = text.trim();
            if text.is_empty() || self.chars >= MAX_WALK_CHARS {
                return;
            }
            let room = MAX_WALK_CHARS - self.chars;
            let kept: String = text.chars().take(room).collect();
            self.chars += kept.chars().count();
            self.text.push_str(&kept);
            self.text.push('\n');
        }
    }

    unsafe fn cached_value(element: &IUIAutomationElement) -> Option<String> {
        let value = element
            .GetCachedPropertyValue(UIA_ValueValuePropertyId)
            .ok()?;
        let value = BSTR::try_from(&value).ok()?;
        Some(truncate(&value, MAX_WALK_CHARS))
    }

    #[cfg(test)]
    mod control_types {
        use windows::Win32::UI::Accessibility::{UIA_ButtonControlTypeId, UIA_TextControlTypeId};

        #[test]
        fn control_type_ids_match_the_sdk() {
            assert_eq!(super::super::BUTTON_CONTROL_TYPE, UIA_ButtonControlTypeId.0);
            assert_eq!(super::super::TEXT_CONTROL_TYPE, UIA_TextControlTypeId.0);
        }
    }
}

#[cfg(test)]
mod tests;
