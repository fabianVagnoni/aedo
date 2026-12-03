//! Reading the text the user has selected in another app, for read aloud.
//!
//! [`capture_selection`] asks UI Automation for the focused element's
//! selection (`uia`). The design and the per-app results are in
//! `docs/architecture.md` ("Selection").
//!
//! It blocks for up to about 100 ms, so call it off the main thread.

#[cfg(windows)]
mod uia;

use std::time::{Duration, Instant};

use log::{debug, info};
use tauri::AppHandle;

/// What the user has selected in the foreground app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    /// The selected text, never blank.
    Text(String),
    /// Nothing is selected.
    Empty,
    /// The selection can't be read here (a terminal UI Automation can't see
    /// into, or no foreground window).
    Unsupported,
}

/// How a [`Capture`] got its answer, for the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Uia,
    None,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Uia => "uia",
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

/// The foreground window: its class and the file name of its executable.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ForegroundWindow {
    pub class_name: String,
    /// Empty when the process can't be opened (it runs elevated, say).
    pub exe_name: String,
}

/// What UI Automation found on the focused element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UiaResult {
    /// Selected text, never blank.
    Text(String),
    /// No usable selection, and why (for the log): no text pattern, nothing
    /// selected, no answer in time.
    Nothing(String),
}

/// The system calls a capture needs, so its rules can be tested with fakes.
pub(crate) trait Desktop {
    fn foreground(&self) -> Option<ForegroundWindow>;
    fn uia_selection(&self) -> UiaResult;
}

const TERMINAL_CLASSES: [&str; 3] = [
    "ConsoleWindowClass",
    "CASCADIA_HOSTING_WINDOW_CLASS",
    "PseudoConsoleWindow",
];

const TERMINAL_EXES: [&str; 7] = [
    "WindowsTerminal.exe",
    "wezterm-gui.exe",
    "alacritty.exe",
    "mintty.exe",
    "cmd.exe",
    "powershell.exe",
    "pwsh.exe",
];

/// True for console and terminal windows, where Ctrl+C interrupts the running
/// program instead of copying, so the selection may only be read through UI
/// Automation. Matches the window class or the executable's file name,
/// ignoring case. Editors that host a terminal panel (VS Code) are not
/// terminals here; see `docs/architecture.md` ("Selection").
pub fn is_terminal_window(class_name: &str, exe_name: &str) -> bool {
    TERMINAL_CLASSES
        .iter()
        .any(|class| class.eq_ignore_ascii_case(class_name))
        || TERMINAL_EXES
            .iter()
            .any(|exe| exe.eq_ignore_ascii_case(exe_name))
}

/// Reads the current selection in the foreground app. Logs the method used
/// and the time it took, never the text.
pub fn capture_selection(_app: &AppHandle) -> Selection {
    let capture = capture();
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

#[cfg(windows)]
fn capture() -> Capture {
    capture_with(&windows_desktop::WindowsDesktop)
}

#[cfg(not(windows))]
fn capture() -> Capture {
    Capture {
        selection: Selection::Unsupported,
        method: Method::None,
        elapsed: Duration::ZERO,
        exe_name: String::new(),
    }
}

/// The capture rules: UI Automation's text if it has some; otherwise nothing
/// is selected, or the selection is unsupported in a terminal or without a
/// foreground window.
pub(crate) fn capture_with(desktop: &impl Desktop) -> Capture {
    let started = Instant::now();
    let foreground = desktop.foreground();
    let exe_name = foreground
        .as_ref()
        .map(|window| window.exe_name.clone())
        .unwrap_or_default();
    let (selection, method) = match desktop.uia_selection() {
        UiaResult::Text(text) => (Selection::Text(text), Method::Uia),
        UiaResult::Nothing(why) => {
            debug!("[selection] UI Automation: {why}");
            match &foreground {
                None => (Selection::Unsupported, Method::None),
                Some(window) if is_terminal_window(&window.class_name, &window.exe_name) => {
                    (Selection::Unsupported, Method::None)
                }
                Some(_) => (Selection::Empty, Method::None),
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
mod windows_desktop {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, HWND};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId,
    };

    use super::{uia, Desktop, ForegroundWindow, UiaResult};

    pub(super) struct WindowsDesktop;

    impl Desktop for WindowsDesktop {
        fn foreground(&self) -> Option<ForegroundWindow> {
            foreground_window()
        }

        fn uia_selection(&self) -> UiaResult {
            uia::focused_selection(uia::TIMEOUT)
        }
    }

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
                class_name,
                exe_name: exe_name(hwnd).unwrap_or_default(),
            })
        }
    }

    unsafe fn exe_name(hwnd: HWND) -> Option<String> {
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
    use std::cell::Cell;

    #[test]
    fn terminal_windows_are_recognized_by_class_or_exe() {
        for class in [
            "ConsoleWindowClass",
            "CASCADIA_HOSTING_WINDOW_CLASS",
            "PseudoConsoleWindow",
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
        ] {
            assert!(is_terminal_window("", exe), "{exe}");
            assert!(is_terminal_window("", &exe.to_uppercase()), "{exe}");
        }
    }

    #[test]
    fn ordinary_windows_are_not_terminals() {
        assert!(!is_terminal_window("Notepad", "notepad.exe"));
        assert!(!is_terminal_window("Chrome_WidgetWin_1", "chrome.exe"));
        // VS Code hosts a terminal panel but is an editor: UIA first, then
        // the probe (an accepted risk, see docs/architecture.md).
        assert!(!is_terminal_window("Chrome_WidgetWin_1", "Code.exe"));
        assert!(!is_terminal_window("", ""));
    }

    pub(crate) struct FakeDesktop {
        pub foreground: Option<ForegroundWindow>,
        pub uia: UiaResult,
        pub uia_calls: Cell<u32>,
    }

    impl FakeDesktop {
        pub fn new(class_name: &str, exe_name: &str, uia: UiaResult) -> Self {
            Self {
                foreground: Some(ForegroundWindow {
                    class_name: class_name.to_string(),
                    exe_name: exe_name.to_string(),
                }),
                uia,
                uia_calls: Cell::new(0),
            }
        }
    }

    impl Desktop for FakeDesktop {
        fn foreground(&self) -> Option<ForegroundWindow> {
            self.foreground.clone()
        }

        fn uia_selection(&self) -> UiaResult {
            self.uia_calls.set(self.uia_calls.get() + 1);
            self.uia.clone()
        }
    }

    fn nothing() -> UiaResult {
        UiaResult::Nothing("nothing selected".to_string())
    }

    #[test]
    fn ui_automation_text_is_the_selection() {
        for (class, exe) in [
            ("Notepad", "notepad.exe"),
            ("CASCADIA_HOSTING_WINDOW_CLASS", "WindowsTerminal.exe"),
        ] {
            let desktop = FakeDesktop::new(class, exe, UiaResult::Text("Hello there.".into()));
            let capture = capture_with(&desktop);
            assert_eq!(capture.selection, Selection::Text("Hello there.".into()));
            assert_eq!(capture.method, Method::Uia);
            assert_eq!(capture.exe_name, exe);
        }
    }

    #[test]
    fn a_terminal_without_ui_automation_text_is_unsupported() {
        let desktop = FakeDesktop::new("ConsoleWindowClass", "cmd.exe", nothing());
        let capture = capture_with(&desktop);
        assert_eq!(capture.selection, Selection::Unsupported);
        assert_eq!(capture.method, Method::None);
        assert_eq!(desktop.uia_calls.get(), 1);
    }

    #[test]
    fn no_foreground_window_is_unsupported() {
        let mut desktop = FakeDesktop::new("", "", nothing());
        desktop.foreground = None;
        assert_eq!(capture_with(&desktop).selection, Selection::Unsupported);
    }

    #[test]
    fn an_app_without_ui_automation_text_has_nothing_selected() {
        let desktop = FakeDesktop::new("Notepad", "notepad.exe", nothing());
        let capture = capture_with(&desktop);
        assert_eq!(capture.selection, Selection::Empty);
        assert_eq!(capture.method, Method::None);
    }
}
