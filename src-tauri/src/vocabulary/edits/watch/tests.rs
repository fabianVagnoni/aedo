//! The edit watch against a real Win32 edit control on its own thread, read through UI
//! Automation as an app's field is. The window is shown without activation and the watch is
//! pointed at the control (`TEST_FIELD`), so nothing takes the focus or types anywhere else;
//! except `a_fix_in_another_apps_window_in_front_on_device`, whose window takes the focus.
//!
//! Run: `cargo test --lib vocabulary::edits -- --ignored --nocapture --test-threads=1`.

use super::super::Correction;
use super::{start, LAST_ENDED, TEST_FAST, TEST_FIELD};
use std::sync::atomic::Ordering;
use std::sync::{mpsc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, PostThreadMessageW,
    SendMessageW, ShowWindow, TranslateMessage, ES_MULTILINE, MSG, SW_SHOWNOACTIVATE, WINDOW_STYLE,
    WM_GETTEXTLENGTH, WM_QUIT, WM_SETTEXT, WS_CAPTION, WS_CHILD, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
};

/// `EM_SETSEL` (`Win32_UI_Controls`, not a feature we enable).
const EM_SETSEL: u32 = 0x00B1;

/// The tests share the watch's test switches.
static SERIAL: Mutex<()> = Mutex::new(());

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// A window with one editable multi-line edit control, on its own thread.
struct Field {
    edit: isize,
    thread_id: u32,
    thread: Option<thread::JoinHandle<()>>,
}

impl Field {
    fn open(text: &str) -> Self {
        let text = wide(text);
        let (tx, rx) = mpsc::channel();
        let thread = thread::spawn(move || unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("Aedo edit watch test"),
                WS_POPUP | WS_CAPTION,
                40,
                40,
                360,
                200,
                None,
                None,
                None,
                None,
            )
            .expect("test window");
            let edit = CreateWindowExW(
                Default::default(),
                w!("EDIT"),
                PCWSTR(text.as_ptr()),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_MULTILINE as u32),
                4,
                4,
                340,
                160,
                Some(hwnd),
                None,
                None,
                None,
            )
            .expect("edit control");
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            tx.send((edit.0 as isize, GetCurrentThreadId())).unwrap();
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = DestroyWindow(hwnd);
        });
        let (edit, thread_id) = rx.recv().expect("test window");
        let field = Self {
            edit,
            thread_id,
            thread: Some(thread),
        };
        field.caret_at_end();
        field
    }

    fn hwnd(&self) -> HWND {
        HWND(self.edit as *mut _)
    }

    /// Replaces the text, as the person's edit does, with the caret at the end.
    fn set_text(&self, text: &str) {
        let text = wide(text);
        unsafe {
            SendMessageW(
                self.hwnd(),
                WM_SETTEXT,
                None,
                Some(LPARAM(text.as_ptr() as isize)),
            );
        }
        self.caret_at_end();
    }

    fn caret_at_end(&self) {
        unsafe {
            let len = SendMessageW(self.hwnd(), WM_GETTEXTLENGTH, None, None).0;
            SendMessageW(
                self.hwnd(),
                EM_SETSEL,
                Some(WPARAM(len as usize)),
                Some(LPARAM(len)),
            );
        }
    }
}

impl Drop for Field {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Starts a watch of `field` for `pasted`; the receiver gets its corrections.
fn watch(field: &Field, pasted: &str) -> mpsc::Receiver<Vec<Correction>> {
    TEST_FAST.store(true, Ordering::SeqCst);
    TEST_FIELD.store(field.edit, Ordering::SeqCst);
    let (tx, rx) = mpsc::channel();
    start(
        pasted.to_string(),
        0,
        Box::new(|| true),
        Box::new(move |corrections| {
            let _ = tx.send(corrections);
        }),
    );
    rx
}

/// Ends the test's watches, and says how the last one ended.
fn reset() -> Option<(&'static str, usize)> {
    TEST_FIELD.store(0, Ordering::SeqCst);
    TEST_FAST.store(false, Ordering::SeqCst);
    let ended = *LAST_ENDED.lock().unwrap_or_else(|p| p.into_inner());
    println!("last watch ended: {ended:?}");
    ended
}

const PASTED: &str = "Deploy it with Cube Control tomorrow.";

#[test]
#[ignore = "on-device: opens a window and reads it through UI Automation"]
fn a_fix_in_a_real_field_is_learned() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let field = Field::open(&format!("Notes from the call.\r\n{PASTED}"));
    let started = Instant::now();
    let done = watch(&field, PASTED);
    thread::sleep(Duration::from_millis(400));
    field.set_text("Notes from the call.\r\nDeploy it with kubectl tomorrow.");
    let got = done.recv_timeout(Duration::from_secs(6));
    let ended = reset();
    let corrections = got.unwrap_or_else(|e| panic!("no corrections ({e:?}); ended {ended:?}"));
    assert_eq!(ended.map(|(reason, _)| reason), Some("time"));
    println!(
        "corrections after {} ms: {corrections:?}",
        started.elapsed().as_millis()
    );
    assert_eq!(
        corrections,
        vec![Correction {
            term: "kubectl".to_string(),
            alias: Some("Cube Control".to_string()),
        }]
    );
}

#[test]
#[ignore = "on-device: opens a window and reads it through UI Automation"]
fn a_field_not_ending_with_the_paste_is_not_watched() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let field = Field::open("Something else entirely.");
    let done = watch(&field, PASTED);
    thread::sleep(Duration::from_millis(300));
    field.set_text("Deploy it with kubectl tomorrow.");
    // The watch ended at its first read: nothing comes, even after its time is up.
    let got = done.recv_timeout(Duration::from_secs(4));
    reset();
    assert!(got.is_err(), "{got:?}");
}

#[test]
#[ignore = "on-device: opens a window and reads it through UI Automation"]
fn the_next_dictation_ends_the_watch_with_what_it_saw() {
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let field = Field::open(&format!("Notes.\r\n{PASTED}"));
    let first = watch(&field, PASTED);
    thread::sleep(Duration::from_millis(400));
    field.set_text("Notes.\r\nDeploy it with kubectl tomorrow.");
    thread::sleep(Duration::from_millis(300));
    // The next paste: the first watch stops at its next read, well before its 3 s.
    let started = Instant::now();
    let _second = watch(&field, "Another dictation.");
    let got = first.recv_timeout(Duration::from_secs(1));
    let waited = started.elapsed();
    thread::sleep(Duration::from_millis(300));
    let ended = reset();
    let corrections = got.unwrap_or_else(|e| panic!("no corrections ({e:?}); ended {ended:?}"));
    println!(
        "first watch ended {} ms after the next paste",
        waited.as_millis()
    );
    assert_eq!(corrections.len(), 1);
    assert_eq!(corrections[0].term, "kubectl");
    assert!(waited < Duration::from_millis(500), "{waited:?}");
}

/// The production path, in another process's window: the window in front, its focused field,
/// the window's key as capture computes it, and the focus check at each read. The window is
/// [`host_window_for_the_live_test`] in this test binary run again: a native Edit holding `Notes.`
/// and [`PASTED`], caret at the end, in a process without .NET (a WinForms text box shows UI
/// Automation a bare pane, and an Edit hosted by PowerShell fails every text read with .NET's
/// InvalidOperationException). The window takes the focus, so run this only while nobody is
/// at the keyboard. The text changes by message only; no keys are sent.
#[test]
#[ignore = "on-device: opens a window in front"]
fn a_fix_in_another_apps_window_in_front_on_device() {
    use super::super::super::capture::window_key;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, FindWindowW, GetForegroundWindow, PostMessageW, SW_MINIMIZE, WM_CLOSE,
    };
    let _serial = SERIAL.lock().unwrap_or_else(|p| p.into_inner());
    let mut host = Host::start();
    let form = (0..100)
        .find_map(|_| {
            let found = unsafe { FindWindowW(PCWSTR::null(), HOST_TITLE) }.ok();
            if found.is_none() {
                thread::sleep(Duration::from_millis(50));
            }
            found
        })
        .expect("the host's window");
    assert_eq!(
        unsafe { GetForegroundWindow() },
        form,
        "the test form must be in front"
    );
    let exe = unsafe { crate::selection::windows_desktop::exe_name(form) }.expect("its exe");
    let window = window_key(form.0 as usize, &exe);
    let edit = unsafe { FindWindowExW(Some(form), None, PCWSTR::null(), PCWSTR::null()) }
        .expect("the text box");
    TEST_FAST.store(true, Ordering::SeqCst);
    TEST_FIELD.store(0, Ordering::SeqCst);
    let started = |window: u64| {
        let (tx, rx) = mpsc::channel();
        start(
            PASTED.to_string(),
            window,
            Box::new(|| true),
            Box::new(move |corrections| {
                let _ = tx.send(corrections);
            }),
        );
        rx
    };

    // Another window's key: nothing read.
    let _ = started(window ^ 1).recv_timeout(Duration::from_secs(1));
    let other = *LAST_ENDED.lock().unwrap();
    assert_eq!(other, Some(("not the dictation's window", 0)));

    // This one: the fix is seen, and the watch ends when the window leaves the front.
    let done = started(window);
    thread::sleep(Duration::from_millis(400));
    let edited = wide("Notes.\r\nDeploy it with kubectl tomorrow.");
    unsafe {
        SendMessageW(
            edit,
            WM_SETTEXT,
            None,
            Some(LPARAM(edited.as_ptr() as isize)),
        );
        let len = SendMessageW(edit, WM_GETTEXTLENGTH, None, None).0;
        SendMessageW(
            edit,
            EM_SETSEL,
            Some(WPARAM(len as usize)),
            Some(LPARAM(len)),
        );
    }
    thread::sleep(Duration::from_millis(500));
    unsafe {
        let _ = ShowWindow(form, SW_MINIMIZE);
    }
    let got = done.recv_timeout(Duration::from_secs(2));
    let ended = reset();
    unsafe {
        let _ = PostMessageW(Some(form), WM_CLOSE, WPARAM(0), LPARAM(0));
    }
    host.wait();
    let corrections = got.unwrap_or_else(|e| panic!("no corrections ({e:?}); ended {ended:?}"));
    assert_eq!(ended.map(|(reason, _)| reason), Some("focus left"));
    assert_eq!(corrections[0].term, "kubectl");
    assert_eq!(corrections[0].alias.as_deref(), Some("Cube Control"));
}

/// Set for the host process only.
const HOST_ENV: &str = "LOCAL_VOICE_EDIT_WATCH_HOST";
const HOST_TITLE: PCWSTR = w!("Aedo edit watch live test");

/// The host process, ended when dropped if its window didn't end it.
struct Host(std::process::Child);

impl Host {
    fn start() -> Self {
        let exe = std::env::current_exe().expect("the test binary");
        let child = std::process::Command::new(exe)
            .args([
                "--exact",
                "vocabulary::edits::watch::tests::host_window_for_the_live_test",
                "--ignored",
                "--test-threads=1",
            ])
            .env(HOST_ENV, "1")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("the host");
        Self(child)
    }

    /// Waits up to 3 s for the host to end once its window is closed.
    fn wait(&mut self) {
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            if matches!(self.0.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

/// The window [`a_fix_in_another_apps_window_in_front_on_device`] reads, in a process of its
/// own. Does nothing unless that test started it. Ends when the window is closed, or after 60 s.
#[test]
#[ignore = "helper: run by a_fix_in_another_apps_window_in_front_on_device"]
fn host_window_for_the_live_test() {
    use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows::Win32::UI::WindowsAndMessaging::{
        IsWindow, PeekMessageW, SetForegroundWindow, PM_REMOVE, WS_BORDER, WS_OVERLAPPEDWINDOW,
    };
    if std::env::var_os(HOST_ENV).is_none() {
        return;
    }
    let text = wide(&format!("Notes.\r\n{PASTED}"));
    unsafe {
        let top = CreateWindowExW(
            Default::default(),
            w!("STATIC"),
            HOST_TITLE,
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            400,
            300,
            440,
            220,
            None,
            None,
            None,
            None,
        )
        .expect("host window");
        let edit = CreateWindowExW(
            Default::default(),
            w!("EDIT"),
            PCWSTR(text.as_ptr()),
            WS_CHILD | WS_VISIBLE | WS_BORDER | WINDOW_STYLE(ES_MULTILINE as u32),
            8,
            8,
            400,
            150,
            Some(top),
            None,
            None,
            None,
        )
        .expect("edit control");
        let _ = SetForegroundWindow(top);
        let _ = SetFocus(Some(edit));
        let len = SendMessageW(edit, WM_GETTEXTLENGTH, None, None).0;
        SendMessageW(
            edit,
            EM_SETSEL,
            Some(WPARAM(len as usize)),
            Some(LPARAM(len)),
        );
        let end = Instant::now() + Duration::from_secs(60);
        let mut msg = MSG::default();
        while IsWindow(Some(top)).as_bool() && Instant::now() < end {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            thread::sleep(Duration::from_millis(10));
        }
    }
}
