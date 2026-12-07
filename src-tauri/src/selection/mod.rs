//! Reading the text the user has selected in another app, for read aloud.
//!
//! [`capture_selection`] asks UI Automation for the focused element's
//! selection (`uia`); outside terminals, when that gives nothing, it copies
//! the selection with Ctrl+C and puts the user's clipboard back (`probe`),
//! unless the cloud clipboard is on, then removes the copy from clipboard
//! history (`history`).
//! The design and the per-app results are in `docs/architecture.md`
//! ("Selection").
//!
//! It blocks for up to about 300 ms (600 ms if the shortcut's keys are still
//! held), so call it off the main thread.

#![cfg_attr(not(windows), allow(dead_code))]

pub(crate) mod history;
pub(crate) mod probe;
#[cfg(windows)]
pub(crate) mod uia;

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use log::{debug, info};
use tauri::AppHandle;

/// Held by whoever is using the clipboard for a moment: the selection probe,
/// the dictation's clipboard paste (`clipboard_privacy::paste`, for its
/// whole write, chord and restore) and the reliable paste
/// (`paste_tx::windows::run`), so they never interleave. Take it with
/// [`clipboard_lock`].
pub(crate) static CLIPBOARD_LOCK: Mutex<()> = Mutex::new(());

/// Takes [`CLIPBOARD_LOCK`], even if a holder panicked.
pub(crate) fn clipboard_lock() -> MutexGuard<'static, ()> {
    CLIPBOARD_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the user has selected in the foreground app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    /// The selected text, never blank.
    Text(String),
    /// Nothing is selected.
    Empty,
    /// The selection can't be read here (a terminal UI Automation can't see
    /// into, no foreground window, or the clipboard or keyboard failed).
    Unsupported,
}

/// How a [`Capture`] got its answer, for the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Uia,
    Probe,
    None,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Uia => "uia",
            Method::Probe => "probe",
            Method::None => "none",
        }
    }
}

/// One capture: the selection, how it was read and how long that took.
#[derive(Debug, Clone)]
pub struct Capture {
    pub selection: Selection,
    pub method: Method,
    pub elapsed: Duration,
    /// The foreground window's executable, for the log ("" if unknown).
    pub exe_name: String,
}

/// The foreground window: its handle, its class and the file name of its
/// executable.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ForegroundWindow {
    pub hwnd: isize,
    pub class_name: String,
    /// Empty when the process can't be opened (it runs elevated, say).
    pub exe_name: String,
}

/// What UI Automation found on the focused element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UiaResult {
    /// Selected text, never blank.
    Text(String),
    /// The element has a text pattern and nothing (or only blanks) selected.
    NoSelection,
    /// No usable answer, and why (for the log): no text pattern, no focused
    /// element, no answer in time.
    Nothing(String),
}

/// The system calls a capture needs, so its rules can be tested with fakes.
pub(crate) trait Desktop {
    fn foreground(&self) -> Option<ForegroundWindow>;
    fn uia_selection(&self) -> UiaResult;
    /// Whether `window` is still the foreground window. Checked right before
    /// Ctrl+C, so it can't reach a window that wasn't checked.
    fn still_foreground(&self, window: &ForegroundWindow) -> bool;
    /// Waits (briefly) for the user to let go of the shortcut's Shift, Alt
    /// and Win keys, so Ctrl+C rarely needs to release them itself.
    fn wait_for_modifier_release(&self);
}

const TERMINAL_CLASSES: [&str; 6] = [
    "ConsoleWindowClass",
    "CASCADIA_HOSTING_WINDOW_CLASS",
    "PseudoConsoleWindow",
    "VirtualConsoleClass", // ConEmu, Cmder
    "PuTTY",
    "KiTTY",
];

const TERMINAL_EXES: [&str; 17] = [
    "WindowsTerminal.exe",
    "wezterm-gui.exe",
    "alacritty.exe",
    "mintty.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
    "ConEmu.exe",
    "ConEmu64.exe",
    "putty.exe",
    "kitty.exe", // KiTTY, PuTTY's fork
    "MobaXterm.exe",
    "Tabby.exe",
    "Hyper.exe",
    "Warp.exe",
    "wsl.exe",
    "bash.exe",
];

/// Editors where Ctrl+C with nothing selected copies the current line.
const LINE_COPYING_EDITORS: [&str; 19] = [
    "Code.exe",
    "Code - Insiders.exe",
    "VSCodium.exe",
    "Cursor.exe",
    "Windsurf.exe",
    "devenv.exe",
    "idea64.exe",
    "pycharm64.exe",
    "rider64.exe",
    "webstorm64.exe",
    "clion64.exe",
    "goland64.exe",
    "phpstorm64.exe",
    "rubymine64.exe",
    "datagrip64.exe",
    "rustrover64.exe",
    "studio64.exe", // Android Studio
    "sublime_text.exe",
    "notepad++.exe",
];

/// WSL distribution launchers: `ubuntu.exe` with an optional version
/// (`ubuntu2204.exe`, `ubuntu22.04.exe`), `debian.exe`, `kali.exe` and
/// `opensuse*.exe`. `exe` is lowercase.
fn is_wsl_launcher(exe: &str) -> bool {
    let Some(stem) = exe.strip_suffix(".exe") else {
        return false;
    };
    matches!(stem, "debian" | "kali")
        || stem.starts_with("opensuse")
        || stem
            .strip_prefix("ubuntu")
            .is_some_and(|version| version.chars().all(|c| c.is_ascii_digit() || c == '.'))
}

/// True for console and terminal windows, where Ctrl+C interrupts the running
/// program instead of copying, so the selection may only be read through UI
/// Automation. Matches the window class or the executable's file name,
/// ignoring case. Editors that host a terminal panel (VS Code) are not
/// terminals here; see `docs/architecture.md` ("Selection").
pub fn is_terminal_window(class_name: &str, exe_name: &str) -> bool {
    let exe = exe_name.to_ascii_lowercase();
    TERMINAL_CLASSES
        .iter()
        .any(|class| class.eq_ignore_ascii_case(class_name))
        || TERMINAL_EXES
            .iter()
            .any(|known| known.eq_ignore_ascii_case(&exe))
        || is_wsl_launcher(&exe)
}

/// True for editors that copy the current line on Ctrl+C with nothing
/// selected; they are never probed.
fn copies_line_without_selection(exe_name: &str) -> bool {
    LINE_COPYING_EDITORS
        .iter()
        .any(|editor| editor.eq_ignore_ascii_case(exe_name))
}

/// The text selected in our own window, as the frontend reports it
/// ([`set_own_selection`]): onboarding's Try read.
static OWN_SELECTION: Mutex<Option<String>> = Mutex::new(None);

/// Onboarding's Try read: the frontend reports the selection in its text
/// box, or `None` once it's gone (blurred, or the screen left).
#[tauri::command]
#[specta::specta]
pub fn set_own_selection(text: Option<String>) {
    *OWN_SELECTION.lock().unwrap_or_else(|e| e.into_inner()) = text;
}

/// The main window was hidden: its text is no longer selected. It reports
/// it again once it's shown and focused.
pub fn clear_own_selection() {
    set_own_selection(None);
}

/// What our own window last reported as selected.
fn reported_selection() -> Option<String> {
    OWN_SELECTION
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// With the main window (onboarding's) in front, the selection the frontend
/// reported, so the capture never sends Ctrl+C to ourselves; `None` means
/// capture as in any app. Windows are compared by handle: another window of
/// ours in front (the tray panel) is not the one that reported. `main` is
/// `None` while the main window is hidden.
fn own_selection(
    foreground: Option<isize>,
    main: Option<isize>,
    reported: Option<&str>,
) -> Option<Selection> {
    let ours = foreground.is_some() && foreground == main;
    match reported {
        Some(text) if ours && !text.trim().is_empty() => Some(Selection::Text(text.to_string())),
        _ => None,
    }
}

/// Reads the current selection in the foreground app. Logs the method used
/// and the time it took, never the text. `may_copy` is asked right before
/// Ctrl+C: false (a dictation started recording, or the tap was cancelled)
/// sends no keys and gives `Unsupported`.
pub fn capture_selection(app: &AppHandle, may_copy: impl Fn() -> bool) -> Selection {
    let main = main_window(app);
    let reported = reported_selection();
    if let Some(own) = own_selection(foreground_window(), main, reported.as_deref()) {
        info!("[selection] reported by our own window");
        return own;
    }
    let capture = capture(app, may_copy);
    log_capture(&capture);
    capture.selection
}

fn log_capture(capture: &Capture) {
    let result = match &capture.selection {
        Selection::Text(text) => format!("text ({} chars)", text.chars().count()),
        Selection::Empty => "empty".to_string(),
        Selection::Unsupported => "unsupported".to_string(),
    };
    info!(
        "[selection] {} in {} ms from {:?}: {result}",
        capture.method.as_str(),
        capture.elapsed.as_millis(),
        capture.exe_name,
    );
}

/// How long Ctrl stays down for the probe's Ctrl+C. Apps read it from the
/// key's message, so a short hold is enough, and it delays the read.
#[cfg(windows)]
const COPY_HOLD_MS: u64 = 20;

/// How long Ctrl+C waits for the input lock before the probe gives up.
#[cfg(windows)]
const INPUT_LOCK_WAIT: Duration = Duration::from_millis(10);

#[cfg(windows)]
fn capture(app: &AppHandle, may_copy: impl Fn() -> bool) -> Capture {
    use tauri::Manager;

    let send_copy = || {
        let input = app
            .try_state::<crate::input::EnigoState>()
            .ok_or("input is not initialized")?;
        // A paste holds the input lock while it waits for the clipboard lock,
        // which the probe holds now: never block on it, and don't let the
        // foreground check just made go stale.
        let deadline = Instant::now() + INPUT_LOCK_WAIT;
        let mut enigo = loop {
            match input.0.try_lock() {
                Ok(enigo) => break enigo,
                Err(std::sync::TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(_) => return Err("input is busy".to_string()),
            }
        };
        crate::input::send_copy_ctrl_c(&mut enigo, COPY_HOLD_MS)
    };
    capture_with(
        &windows_desktop::WindowsDesktop,
        &mut probe::WinClipboard {
            settle_paste: crate::paste_tx::windows::flush_pending,
        },
        may_copy,
        send_copy,
    )
}

/// The foreground window's handle.
#[cfg(windows)]
fn foreground_window() -> Option<isize> {
    windows_desktop::foreground_hwnd()
}

/// The main window's handle, while it's shown.
#[cfg(windows)]
fn main_window(app: &AppHandle) -> Option<isize> {
    use tauri::Manager;

    let window = app.get_webview_window("main")?;
    if !window.is_visible().unwrap_or(false) {
        return None;
    }
    window.hwnd().ok().map(|hwnd| hwnd.0 as isize)
}

#[cfg(not(windows))]
fn foreground_window() -> Option<isize> {
    None
}

#[cfg(not(windows))]
fn main_window(_app: &AppHandle) -> Option<isize> {
    None
}

#[cfg(not(windows))]
fn capture(_app: &AppHandle, _may_copy: impl Fn() -> bool) -> Capture {
    Capture {
        selection: Selection::Unsupported,
        method: Method::None,
        elapsed: Duration::ZERO,
        exe_name: String::new(),
    }
}

/// The capture rules: UI Automation's text if it has some; otherwise the
/// probe, except in a terminal or without a foreground window, where the
/// selection is unsupported, and with the cloud clipboard on (the app's copy
/// would roam). Text the probe read is then removed from clipboard history.
/// `send_copy` sends Ctrl+C. It is never called in
/// a terminal, and only if the window read after UI Automation is still the
/// foreground window and `may_copy` still holds right before it.
pub(crate) fn capture_with<C: probe::Clipboard>(
    desktop: &impl Desktop,
    clipboard: &mut C,
    may_copy: impl Fn() -> bool,
    send_copy: impl FnOnce() -> Result<(), String>,
) -> Capture {
    let started = Instant::now();
    let uia = desktop.uia_selection();
    // Read after UIA, which can take up to its timeout: focus may have moved.
    let foreground = desktop.foreground();
    let exe_name = foreground
        .as_ref()
        .map(|window| window.exe_name.clone())
        .unwrap_or_default();
    let (selection, method) = match uia {
        UiaResult::Text(text) => (Selection::Text(text), Method::Uia),
        UiaResult::NoSelection | UiaResult::Nothing(_) => {
            debug!("[selection] UI Automation: {uia:?}");
            match foreground {
                None => (Selection::Unsupported, Method::None),
                Some(window) if is_terminal_window(&window.class_name, &window.exe_name) => {
                    (Selection::Unsupported, Method::None)
                }
                // These editors are never probed: with nothing selected,
                // Ctrl+C copies the current line, which would be read aloud.
                Some(window) if copies_line_without_selection(&window.exe_name) => match uia {
                    UiaResult::NoSelection => (Selection::Empty, Method::Uia),
                    _ => (Selection::Unsupported, Method::None),
                },
                Some(_) if clipboard.roaming_enabled() => {
                    debug!("[selection] cloud clipboard is on; no probe");
                    (Selection::Unsupported, Method::None)
                }
                Some(window) => {
                    desktop.wait_for_modifier_release();
                    let checked_copy = || {
                        if !may_copy() {
                            return Err("a dictation or a cancel came first".to_string());
                        }
                        if !desktop.still_foreground(&window) {
                            return Err("the foreground window changed".to_string());
                        }
                        send_copy()
                    };
                    let probe_started = SystemTime::now();
                    let selection = probe::probe(clipboard, checked_copy, probe::WAIT);
                    if let Selection::Text(text) = &selection {
                        clipboard.forget_from_history(probe_started, text);
                    }
                    (selection, Method::Probe)
                }
            }
        }
    };
    Capture {
        selection,
        method,
        elapsed: started.elapsed(),
        exe_name,
    }
}

#[cfg(windows)]
pub(crate) mod windows_desktop {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, HWND};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId,
    };

    use std::time::Duration;

    use log::debug;

    use super::{uia, Desktop, ForegroundWindow, UiaResult};

    pub(super) struct WindowsDesktop;

    impl Desktop for WindowsDesktop {
        fn foreground(&self) -> Option<ForegroundWindow> {
            foreground_window()
        }

        fn uia_selection(&self) -> UiaResult {
            uia::focused_selection(uia::TIMEOUT)
        }

        fn still_foreground(&self, window: &ForegroundWindow) -> bool {
            // SAFETY: no arguments.
            unsafe { GetForegroundWindow() }.0 as isize == window.hwnd
        }

        fn wait_for_modifier_release(&self) {
            let waited = std::time::Instant::now();
            let released = crate::input::wait_for_modifier_release(
                MODIFIER_RELEASE_WAIT,
                crate::shortcut::handy_keys::non_ctrl_modifiers_watched,
            );
            if released {
                debug!("[selection] keys let go after {:?}", waited.elapsed());
            } else {
                debug!("[selection] modifiers still held; Ctrl+C will release them");
            }
        }
    }

    /// How long the probe waits for the shortcut's keys to be let go: the
    /// tap fires when the first of them goes up.
    const MODIFIER_RELEASE_WAIT: Duration = Duration::from_millis(600);

    pub(super) fn foreground_window() -> Option<ForegroundWindow> {
        // SAFETY: plain Win32 queries on a window handle; the buffers outlive
        // the calls and their lengths are passed in.
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_invalid() {
                return None;
            }
            let mut class = [0u16; 256];
            let len = GetClassNameW(hwnd, &mut class);
            let class_name = String::from_utf16_lossy(&class[..len.max(0) as usize]);
            Some(ForegroundWindow {
                hwnd: hwnd.0 as isize,
                class_name,
                exe_name: exe_name(hwnd).unwrap_or_default(),
            })
        }
    }

    /// The foreground window's handle.
    pub(super) fn foreground_hwnd() -> Option<isize> {
        // SAFETY: a plain Win32 query.
        let hwnd = unsafe { GetForegroundWindow() };
        (!hwnd.is_invalid()).then_some(hwnd.0 as isize)
    }

    pub(crate) unsafe fn exe_name(hwnd: HWND) -> Option<String> {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let queried = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        queried.ok()?;
        let path = String::from_utf16_lossy(&path[..len as usize]);
        path.rsplit(['\\', '/']).next().map(str::to_string)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use probe::tests::{user_content, FakeClipboard};
    use std::cell::Cell;

    /// Onboarding's Try read: the text selected in our own window is read
    /// as the frontend reported it, with no Ctrl+C sent to ourselves.
    #[test]
    fn our_own_window_reads_the_selection_the_frontend_reported() {
        let main = Some(7);
        assert_eq!(
            own_selection(main, main, Some("Hello there.")),
            Some(Selection::Text("Hello there.".into()))
        );
        // Nothing (or only blanks) reported: captured as in any app.
        assert_eq!(own_selection(main, main, Some("  \n")), None);
        assert_eq!(own_selection(main, main, None), None);
        // Another app in front, or another window of ours (the tray
        // panel): never the onboarding window's text.
        assert_eq!(own_selection(Some(9), main, Some("Hello there.")), None);
        // The main window hidden.
        assert_eq!(own_selection(main, None, Some("Hello there.")), None);
        assert_eq!(own_selection(None, None, Some("Hello there.")), None);
    }

    /// Hiding the window drops what it reported at once, so nothing it
    /// selected before can be read after it is shown again.
    #[test]
    fn hiding_the_window_forgets_its_selection() {
        set_own_selection(Some("Hello there.".into()));
        clear_own_selection();
        assert_eq!(reported_selection(), None);
    }

    #[test]
    fn terminal_windows_are_recognized_by_class_or_exe() {
        for class in [
            "ConsoleWindowClass",
            "CASCADIA_HOSTING_WINDOW_CLASS",
            "PseudoConsoleWindow",
            "VirtualConsoleClass",
            "PuTTY",
            "KiTTY",
        ] {
            assert!(is_terminal_window(class, ""), "{class}");
            assert!(is_terminal_window(&class.to_lowercase(), ""), "{class}");
        }
        for exe in [
            "WindowsTerminal.exe",
            "wezterm-gui.exe",
            "alacritty.exe",
            "mintty.exe",
            "cmd.exe",
            "powershell.exe",
            "pwsh.exe",
            "ConEmu.exe",
            "ConEmu64.exe",
            "putty.exe",
            "kitty.exe",
            "MobaXterm.exe",
            "Tabby.exe",
            "Hyper.exe",
            "Warp.exe",
            "wsl.exe",
            "bash.exe",
            "ubuntu.exe",
            "ubuntu2204.exe",
            "Ubuntu2404.exe",
            "ubuntu22.04.exe",
            "debian.exe",
            "kali.exe",
            "opensuse-leap-15.6.exe",
            "openSUSE-Tumbleweed.exe",
        ] {
            assert!(is_terminal_window("", exe), "{exe}");
            assert!(is_terminal_window("", &exe.to_uppercase()), "{exe}");
        }
    }

    #[test]
    fn ordinary_windows_are_not_terminals() {
        assert!(!is_terminal_window("Notepad", "notepad.exe"));
        assert!(!is_terminal_window("Chrome_WidgetWin_1", "chrome.exe"));
        // VS Code hosts a terminal panel but is an editor (never probed, see
        // `copies_line_without_selection`).
        assert!(!is_terminal_window("Chrome_WidgetWin_1", "Code.exe"));
        assert!(!is_terminal_window("", ""));
        // The Ubuntu prefix needs the .exe and nothing before it.
        assert!(!is_terminal_window("", "ubuntu-notes.txt"));
        assert!(!is_terminal_window("", "myubuntu.exe"));
        // Review fix: only `ubuntu`, digits and dots, then `.exe`.
        assert!(!is_terminal_window("", "ubuntu-notes.exe"));
        assert!(!is_terminal_window("", "ubuntuone.exe"));
        assert!(!is_terminal_window("", "debian-installer.exe"));
        assert!(!is_terminal_window("", "opensuse.txt"));
    }

    pub(crate) struct FakeDesktop {
        pub foreground: Option<ForegroundWindow>,
        pub uia: UiaResult,
        pub uia_calls: Cell<u32>,
        /// Whether `foreground` was read after UI Automation answered.
        pub foreground_read_after_uia: Cell<bool>,
        /// What `still_foreground` answers: false when focus moved away.
        pub stays_foreground: bool,
        /// The windows `still_foreground` was asked about.
        pub still_checks: std::cell::RefCell<Vec<isize>>,
        pub modifier_waits: Cell<u32>,
    }

    impl FakeDesktop {
        pub fn new(class_name: &str, exe_name: &str, uia: UiaResult) -> Self {
            Self {
                foreground: Some(ForegroundWindow {
                    hwnd: 42,
                    class_name: class_name.to_string(),
                    exe_name: exe_name.to_string(),
                }),
                uia,
                uia_calls: Cell::new(0),
                foreground_read_after_uia: Cell::new(false),
                stays_foreground: true,
                still_checks: Default::default(),
                modifier_waits: Cell::new(0),
            }
        }
    }

    impl Desktop for FakeDesktop {
        fn foreground(&self) -> Option<ForegroundWindow> {
            self.foreground_read_after_uia.set(self.uia_calls.get() > 0);
            self.foreground.clone()
        }

        fn uia_selection(&self) -> UiaResult {
            self.uia_calls.set(self.uia_calls.get() + 1);
            self.uia.clone()
        }

        fn still_foreground(&self, window: &ForegroundWindow) -> bool {
            self.still_checks.borrow_mut().push(window.hwnd);
            self.stays_foreground
        }

        fn wait_for_modifier_release(&self) {
            self.modifier_waits.set(self.modifier_waits.get() + 1);
        }
    }

    fn nothing() -> UiaResult {
        UiaResult::Nothing("no text pattern".to_string())
    }

    /// Runs `capture_with` on a fake clipboard holding the user's content;
    /// `copies` is what the app would copy on Ctrl+C. Returns the capture
    /// and how many times Ctrl+C was sent.
    fn capture_fake(desktop: &FakeDesktop, copies: Option<&str>) -> (Capture, FakeClipboard, u32) {
        let mut clipboard = FakeClipboard::with_user_content();
        let app = clipboard.0.clone();
        let mut copy_calls = 0;
        let capture = capture_with(
            desktop,
            &mut clipboard,
            || true,
            || {
                copy_calls += 1;
                if let Some(text) = copies {
                    app.borrow_mut().copy(text);
                }
                Ok(())
            },
        );
        (capture, clipboard, copy_calls)
    }

    #[test]
    fn ui_automation_text_is_the_selection_without_a_probe() {
        for (class, exe) in [
            ("Notepad", "notepad.exe"),
            ("CASCADIA_HOSTING_WINDOW_CLASS", "WindowsTerminal.exe"),
        ] {
            let desktop = FakeDesktop::new(class, exe, UiaResult::Text("Hello there.".into()));
            let (capture, clipboard, copies) = capture_fake(&desktop, Some("other"));
            assert_eq!(capture.selection, Selection::Text("Hello there.".into()));
            assert_eq!(capture.method, Method::Uia);
            assert_eq!(capture.exe_name, exe);
            assert_eq!(copies, 0);
            assert_eq!(clipboard.0.borrow().snapshots, 0);
        }
    }

    /// Review focus: Ctrl+C would interrupt the program running in a
    /// terminal, so a terminal never gets one, and its clipboard is untouched.
    #[test]
    fn a_terminal_never_gets_ctrl_c_and_is_unsupported_without_ui_automation_text() {
        for (class, exe) in [
            ("ConsoleWindowClass", "cmd.exe"),
            ("CASCADIA_HOSTING_WINDOW_CLASS", "WindowsTerminal.exe"),
            ("PseudoConsoleWindow", ""),
            ("mintty", "mintty.exe"),
            ("org.wezfurlong.wezterm", "wezterm-gui.exe"),
            ("Window Class", "alacritty.exe"),
            ("ConsoleWindowClass", "pwsh.exe"),
        ] {
            let desktop = FakeDesktop::new(class, exe, nothing());
            let (capture, clipboard, copies) = capture_fake(&desktop, Some("interrupted"));
            assert_eq!(capture.selection, Selection::Unsupported, "{exe}");
            assert_eq!(capture.method, Method::None, "{exe}");
            assert_eq!(copies, 0, "{exe}");
            let state = clipboard.0.borrow();
            assert_eq!(state.snapshots, 0, "{exe}");
            assert!(state.private_writes.is_empty(), "{exe}");
            assert_eq!(state.contents, user_content(), "{exe}");
            assert_eq!(desktop.uia_calls.get(), 1, "{exe}");
        }
    }

    #[test]
    fn no_foreground_window_is_unsupported_without_a_probe() {
        let mut desktop = FakeDesktop::new("", "", nothing());
        desktop.foreground = None;
        let (capture, _, copies) = capture_fake(&desktop, Some("words"));
        assert_eq!(capture.selection, Selection::Unsupported);
        assert_eq!(copies, 0);
    }

    #[test]
    fn an_app_without_ui_automation_text_is_probed() {
        // Line-copying editors such as VS Code are never probed; see
        // `line_copying_editors_without_a_ui_automation_answer_are_unsupported`.
        for (class, exe) in [
            ("Notepad", "notepad.exe"),
            ("Chrome_WidgetWin_1", "chrome.exe"),
            ("Chrome_WidgetWin_1", ""),
        ] {
            let desktop = FakeDesktop::new(class, exe, nothing());
            let (capture, clipboard, copies) = capture_fake(&desktop, Some("Probed words."));
            assert_eq!(
                capture.selection,
                Selection::Text("Probed words.".into()),
                "{exe}"
            );
            assert_eq!(capture.method, Method::Probe, "{exe}");
            assert_eq!(copies, 1, "{exe}");
            assert_eq!(clipboard.0.borrow().contents, user_content(), "{exe}");
        }
    }

    /// Review fix: focus can move during UIA and the snapshot (100 ms or
    /// more), so the window is read after UIA and checked again right before
    /// Ctrl+C; a window nobody checked never gets one.
    #[test]
    fn focus_moving_before_ctrl_c_cancels_the_probe() {
        let mut desktop = FakeDesktop::new("Notepad", "notepad.exe", nothing());
        desktop.stays_foreground = false;
        let (capture, clipboard, copies) = capture_fake(&desktop, Some("interrupted"));
        assert_eq!(capture.selection, Selection::Unsupported);
        assert_eq!(copies, 0);
        assert_eq!(*desktop.still_checks.borrow(), vec![42]);
        let state = clipboard.0.borrow();
        assert_eq!(state.contents, user_content());
        assert_eq!(state.restores, 1);
    }

    /// Review fix (privacy): with the cloud clipboard on, the app's copy on
    /// Ctrl+C would roam to the user's other devices, so there is no probe.
    #[test]
    fn with_the_cloud_clipboard_on_there_is_no_probe() {
        let desktop = FakeDesktop::new("Notepad", "notepad.exe", nothing());
        let mut clipboard = FakeClipboard::with_user_content();
        clipboard.0.borrow_mut().roaming = true;
        let mut copies = 0;
        let capture = capture_with(
            &desktop,
            &mut clipboard,
            || true,
            || {
                copies += 1;
                Ok(())
            },
        );
        assert_eq!(capture.selection, Selection::Unsupported);
        assert_eq!(capture.method, Method::None);
        assert_eq!(copies, 0);
        let state = clipboard.0.borrow();
        assert_eq!(state.snapshots, 0);
        assert!(state.private_writes.is_empty());
        assert_eq!(desktop.modifier_waits.get(), 0);
    }

    #[test]
    fn the_cloud_clipboard_does_not_stop_ui_automation() {
        let desktop = FakeDesktop::new("Notepad", "notepad.exe", UiaResult::Text("Hi.".into()));
        let mut clipboard = FakeClipboard::with_user_content();
        clipboard.0.borrow_mut().roaming = true;
        let capture = capture_with(&desktop, &mut clipboard, || true, || Ok(()));
        assert_eq!(capture.selection, Selection::Text("Hi.".into()));
    }

    /// Review fix (M1): a dictation that starts recording (or a cancel)
    /// while the selection is captured gets no Ctrl+C under its feet: the
    /// capture asks right before the keys and gives up.
    #[test]
    fn a_dictation_starting_during_the_capture_stops_the_ctrl_c() {
        let desktop = FakeDesktop::new("Notepad", "notepad.exe", nothing());
        let mut clipboard = FakeClipboard::with_user_content();
        let asked = Cell::new(0);
        let mut copies = 0;
        let capture = capture_with(
            &desktop,
            &mut clipboard,
            || {
                asked.set(asked.get() + 1);
                false
            },
            || {
                copies += 1;
                Ok(())
            },
        );
        assert_eq!(capture.selection, Selection::Unsupported);
        assert_eq!(capture.method, Method::Probe);
        assert_eq!(asked.get(), 1);
        assert_eq!(copies, 0);
        let state = clipboard.0.borrow();
        assert_eq!(state.contents, user_content(), "the clipboard is restored");
    }

    #[test]
    fn probed_text_is_removed_from_clipboard_history() {
        let desktop = FakeDesktop::new("Notepad", "notepad.exe", nothing());
        let (capture, clipboard, _) = capture_fake(&desktop, Some("Probed words."));
        assert_eq!(capture.method, Method::Probe);
        assert_eq!(
            clipboard.0.borrow().forgotten,
            vec!["Probed words.".to_string()]
        );

        for desktop in [
            FakeDesktop::new("Notepad", "notepad.exe", nothing()),
            FakeDesktop::new("Notepad", "notepad.exe", UiaResult::Text("UIA.".into())),
        ] {
            let copied = match desktop.uia {
                UiaResult::Text(_) => Some("ignored"),
                _ => None,
            };
            let (_, clipboard, _) = capture_fake(&desktop, copied);
            assert!(clipboard.0.borrow().forgotten.is_empty());
        }
    }

    #[test]
    fn the_foreground_is_read_after_ui_automation() {
        let desktop = FakeDesktop::new("Notepad", "notepad.exe", nothing());
        let (_, _, copies) = capture_fake(&desktop, Some("words"));
        assert!(desktop.foreground_read_after_uia.get());
        assert_eq!(copies, 1);
        assert_eq!(*desktop.still_checks.borrow(), vec![42]);
    }

    #[test]
    fn only_the_probe_waits_for_the_shortcut_keys_to_be_let_go() {
        let probed = FakeDesktop::new("Notepad", "notepad.exe", nothing());
        capture_fake(&probed, None);
        assert_eq!(probed.modifier_waits.get(), 1);
        for desktop in [
            FakeDesktop::new("Notepad", "notepad.exe", UiaResult::Text("x".into())),
            FakeDesktop::new("ConsoleWindowClass", "cmd.exe", nothing()),
        ] {
            capture_fake(&desktop, None);
            assert_eq!(desktop.modifier_waits.get(), 0);
        }
    }

    /// Review fix: Ctrl+C with nothing selected copies the current line in
    /// these editors, so when UIA shows an empty selection, it is `Empty`.
    #[test]
    fn line_copying_editors_with_no_ui_automation_selection_are_not_probed() {
        for exe in [
            "Code.exe",
            "devenv.exe",
            "idea64.exe",
            "pycharm64.exe",
            "rider64.exe",
            "webstorm64.exe",
            "clion64.exe",
            "sublime_text.exe",
            "notepad++.exe",
            "CODE.EXE",
            "goland64.exe",
            "phpstorm64.exe",
            "rubymine64.exe",
            "datagrip64.exe",
            "studio64.exe",
            "rustrover64.exe",
            "Cursor.exe",
            "Windsurf.exe",
            "VSCodium.exe",
            "Code - Insiders.exe",
        ] {
            let desktop = FakeDesktop::new("SomeEditor", exe, UiaResult::NoSelection);
            let (capture, clipboard, copies) = capture_fake(&desktop, Some("the current line"));
            assert_eq!(capture.selection, Selection::Empty, "{exe}");
            assert_eq!(capture.method, Method::Uia, "{exe}");
            assert_eq!(copies, 0, "{exe}");
            assert_eq!(clipboard.0.borrow().snapshots, 0, "{exe}");
        }
    }

    /// Ruling: speaking a line the user never selected is worse than a hint,
    /// so these editors are never probed; without UIA's answer they are
    /// unsupported (VS Code without screen-reader mode, for one).
    #[test]
    fn line_copying_editors_without_a_ui_automation_answer_are_unsupported() {
        for exe in ["Code.exe", "devenv.exe", "idea64.exe", "notepad++.exe"] {
            for uia in [
                nothing(),
                UiaResult::Nothing("no answer within 100 ms".into()),
            ] {
                let desktop = FakeDesktop::new("Window", exe, uia);
                let (capture, clipboard, copies) = capture_fake(&desktop, Some("the current line"));
                assert_eq!(capture.selection, Selection::Unsupported, "{exe}");
                assert_eq!(capture.method, Method::None, "{exe}");
                assert_eq!(copies, 0, "{exe}");
                assert_eq!(clipboard.0.borrow().snapshots, 0, "{exe}");
            }
        }
    }

    #[test]
    fn other_apps_with_an_empty_ui_automation_selection_are_still_probed() {
        let desktop = FakeDesktop::new("Notepad", "notepad.exe", UiaResult::NoSelection);
        let (capture, _, copies) = capture_fake(&desktop, Some("words"));
        assert_eq!(capture.method, Method::Probe);
        assert_eq!(copies, 1);
    }

    #[test]
    fn an_app_with_nothing_selected_is_empty_after_the_probe() {
        let desktop = FakeDesktop::new("Notepad", "notepad.exe", nothing());
        let (capture, clipboard, copies) = capture_fake(&desktop, None);
        assert_eq!(capture.selection, Selection::Empty);
        assert_eq!(capture.method, Method::Probe);
        assert_eq!(copies, 1);
        assert_eq!(clipboard.0.borrow().contents, user_content());
    }

    /// The controller's on-device entry point: focus an app with text
    /// selected (or not), then run
    /// `cargo test --lib selection::tests::capture_on_device -- --ignored --nocapture`.
    /// It waits `LOCAL_VOICE_SELECTION_DELAY_MS` (default 3000) so focus can
    /// move, captures as read aloud does and prints the method, the time,
    /// the selection, and whether the clipboard's formats and text are the
    /// same before and after. With `LOCAL_VOICE_SELECTION_UIA_ONLY=1` it only
    /// asks UI Automation: no Ctrl+C, no clipboard.
    #[cfg(windows)]
    #[test]
    #[ignore = "on-device: reads the foreground app's selection and may send it Ctrl+C"]
    fn capture_on_device() {
        let delay = std::env::var("LOCAL_VOICE_SELECTION_DELAY_MS")
            .ok()
            .and_then(|ms| ms.parse().ok())
            .unwrap_or(3000);
        println!("capturing the foreground selection in {delay} ms");
        std::thread::sleep(Duration::from_millis(delay));
        println!("foreground: {:?}", windows_desktop::foreground_window());

        if std::env::var_os("LOCAL_VOICE_SELECTION_UIA_ONLY").is_some() {
            let started = Instant::now();
            let result = uia::focused_selection(uia::TIMEOUT);
            println!(
                "method: uia only, elapsed: {:.1} ms, result: {result:?}",
                started.elapsed().as_secs_f64() * 1000.0
            );
            return;
        }

        let before = clipboard_state();
        let mut enigo = enigo::Enigo::new(&enigo::Settings::default()).expect("enigo");
        let capture = capture_with(
            &windows_desktop::WindowsDesktop,
            &mut probe::WinClipboard {
                settle_paste: || {},
            },
            || true,
            || crate::input::send_copy_ctrl_c(&mut enigo, COPY_HOLD_MS),
        );
        let after = clipboard_state();
        println!(
            "method: {}, elapsed: {:.1} ms, selection: {:?}",
            capture.method.as_str(),
            capture.elapsed.as_secs_f64() * 1000.0,
            capture.selection
        );
        println!(
            "clipboard formats {:?} -> {:?}; text unchanged: {}",
            before.0,
            after.0,
            before.1 == after.1
        );
        println!("clipboard unchanged: {}", before == after);
    }

    /// The clipboard's formats (sorted) and its text.
    #[cfg(windows)]
    fn clipboard_state() -> (Vec<u32>, Option<String>) {
        use probe::Clipboard;
        use windows::Win32::System::DataExchange::{
            CloseClipboard, EnumClipboardFormats, OpenClipboard,
        };
        let mut formats = Vec::new();
        for _ in 0..100 {
            // SAFETY: opens, enumerates and closes the clipboard.
            if unsafe { OpenClipboard(None) }.is_ok() {
                let mut format = 0;
                loop {
                    format = unsafe { EnumClipboardFormats(format) };
                    if format == 0 {
                        break;
                    }
                    formats.push(format);
                }
                let _ = unsafe { CloseClipboard() };
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        formats.sort_unstable();
        let mut text = Err(String::new());
        for _ in 0..100 {
            text = probe::WinClipboard {
                settle_paste: || {},
            }
            .read_text();
            if text.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        (formats, text.ok().flatten())
    }
}
