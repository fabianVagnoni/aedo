use super::*;

fn elements(items: &[(&str, i32)]) -> Vec<(String, i32)> {
    items
        .iter()
        .map(|(name, kind)| (name.to_string(), *kind))
        .collect()
}

#[test]
fn private_and_password_manager_windows_are_excluded() {
    for title in [
        "Nueva pestaña - Perfil 1 - Microsoft Edge (InPrivate)",
        "New Incognito tab - Google Chrome",
        "Mozilla Firefox Private Browsing",
        "Navegación privada - Mozilla Firefox",
        "Nueva pestaña - Navegación InPrivate - Microsoft Edge",
        "Pestaña nueva - Google Chrome (Incógnito)",
        "Ventana privada - Firefox",
    ] {
        assert!(excluded(title, "browser.exe"), "{title}");
    }
    for exe in [
        "KeePassXC.exe",
        "1password.exe",
        "BITWARDEN.EXE",
        "ProtonPass.exe",
    ] {
        assert!(excluded("Vault", exe), "{exe}");
    }
    // The app itself (a stand-in name under test).
    assert!(excluded("Aedo", "HANDY.exe"));

    assert!(!excluded("Inbox - Outlook", "notepad.exe"));
    assert!(!excluded("Inbox - Outlook", "OUTLOOK.EXE"));
    assert!(!excluded("", "notepad.exe"));
    // An executable that couldn't be found: excluded, whatever the title.
    assert!(excluded("Inbox - Outlook", ""));
    assert!(excluded("", "  "));
    // A password manager's name in a title is not an exclusion: only its executable is.
    assert!(!excluded(
        "KeePassXC release notes - Google Chrome",
        "chrome.exe"
    ));
}

#[test]
fn incognito_marker_in_browser_chrome_excludes() {
    const BUTTON: i32 = BUTTON_CONTROL_TYPE;
    const TEXT: i32 = TEXT_CONTROL_TYPE;
    const PANE: i32 = 50033;
    const TAB_ITEM: i32 = 50019;
    let toolbar = |marker: (&str, i32)| {
        let mut list = elements(&[
            ("Google Chrome", PANE),
            ("New Tab", TAB_ITEM),
            ("Back", BUTTON),
            ("Reload", BUTTON),
            ("Address and search bar", 50004),
        ]);
        list.push((marker.0.to_string(), marker.1));
        list
    };

    for marker in [
        ("Incognito", BUTTON),
        ("Incógnito", BUTTON),
        ("InPrivate", TEXT),
        ("Private browsing", BUTTON),
        ("incognito (2)", BUTTON),
        ("  InPrivate ", BUTTON),
    ] {
        for exe in ["chrome.exe", "MSEDGE.EXE", "brave.exe", "firefox.exe"] {
            assert!(
                private_browsing_marker(exe, &toolbar(marker)),
                "{exe} {marker:?}"
            );
        }
    }

    // Not a browser, not a button or text, a longer name, or past the first 40: no marker.
    assert!(!private_browsing_marker(
        "notepad.exe",
        &toolbar(("Incognito", BUTTON))
    ));
    assert!(!private_browsing_marker(
        "chrome.exe",
        &toolbar(("Incognito", TAB_ITEM))
    ));
    assert!(!private_browsing_marker(
        "chrome.exe",
        &toolbar(("Open Incognito window", BUTTON))
    ));
    assert!(!private_browsing_marker(
        "chrome.exe",
        &toolbar(("Profile 1", BUTTON))
    ));
    let mut late = vec![("Tab".to_string(), TAB_ITEM); 40];
    late.push(("Incognito".to_string(), BUTTON));
    assert!(!private_browsing_marker("chrome.exe", &late));
    late.swap(39, 40);
    assert!(private_browsing_marker("chrome.exe", &late));
    assert!(!private_browsing_marker("chrome.exe", &[]));
}

/// `count` plain toolbar elements, none of them the indicator.
fn plain_elements(count: usize) -> Vec<(String, i32)> {
    (0..count)
        .map(|i| (format!("Button {i}"), BUTTON_CONTROL_TYPE))
        .collect()
}

fn scan(elements: Vec<(String, i32)>, failed: bool, covers_monitor: bool) -> BrowserScan {
    BrowserScan {
        elements,
        failed,
        covers_monitor,
    }
}

#[test]
fn an_incomplete_browser_scan_excludes() {
    let mut marked = plain_elements(MARKER_SCAN);
    marked[3] = ("Incognito".to_string(), BUTTON_CONTROL_TYPE);
    for exe in ["chrome.exe", "msedge.exe", "brave.exe", "FIREFOX.EXE"] {
        // Nothing seen (no walker, no root, no budget): nothing.
        assert!(
            private_window_suspected(exe, &scan(Vec::new(), false, false)),
            "{exe}"
        );
        // A short tree that ended with every call answered: still nothing. Chrome builds its
        // tree on the first query, so a sparse tree can hide the toolbar.
        for short in [1, 2, 10, MARKER_SCAN - 1] {
            assert!(
                private_window_suspected(exe, &scan(plain_elements(short), false, false)),
                "{exe} {short}"
            );
        }
        // A failed call or an unreadable property: nothing, however far the scan got.
        assert!(
            private_window_suspected(exe, &scan(plain_elements(MARKER_SCAN), true, false)),
            "{exe}"
        );
        assert!(
            private_window_suspected(exe, &scan(plain_elements(MARKER_SCAN + 5), true, false)),
            "{exe}"
        );
        // The first 40 elements, every call answered, no indicator: captured.
        assert!(
            !private_window_suspected(exe, &scan(plain_elements(MARKER_SCAN), false, false)),
            "{exe}"
        );
        // The indicator among them: nothing.
        assert!(
            private_window_suspected(exe, &scan(marked.clone(), false, false)),
            "{exe}"
        );
        // Fullscreen hides the toolbar: nothing, even after a clean scan.
        assert!(
            private_window_suspected(exe, &scan(plain_elements(MARKER_SCAN), false, true)),
            "{exe}"
        );
    }
    // Other apps proceed whatever the scan saw.
    for exe in ["notepad.exe", "Code.exe", "OUTLOOK.EXE"] {
        assert!(
            !private_window_suspected(exe, &scan(Vec::new(), true, true)),
            "{exe}"
        );
        assert!(
            !private_window_suspected(exe, &scan(marked.clone(), false, false)),
            "{exe}"
        );
    }
}

#[test]
fn an_unreadable_element_in_the_scan_excludes() {
    let clean = || {
        let mut scan = BrowserScan::default();
        for i in 0..MARKER_SCAN {
            let go_in = scan.note(
                Some(format!("Button {i}")),
                Some(BUTTON_CONTROL_TYPE),
                Some(false),
                Some(false),
            );
            assert!(go_in);
        }
        scan
    };
    assert!(!private_window_suspected("chrome.exe", &clean()));

    // Any property that couldn't be read is a failure, and the walk doesn't go into the
    // element: its subtree (the toolbar, say) goes unseen.
    // What could be read of an element: name, control type, off-screen, password.
    type Read = (Option<String>, Option<i32>, Option<bool>, Option<bool>);
    let unreadable: [Read; 4] = [
        (None, Some(BUTTON_CONTROL_TYPE), Some(false), Some(false)),
        (Some("Pane".into()), None, Some(false), Some(false)),
        (Some("Pane".into()), Some(50033), None, Some(false)),
        (Some("Pane".into()), Some(50033), Some(false), None),
    ];
    for (name, kind, offscreen, password) in unreadable {
        let mut scan = clean();
        let go_in = scan.note(name, kind, offscreen, password);
        assert!(scan.failed);
        assert!(private_window_suspected("chrome.exe", &scan));
        if offscreen.is_none() || password.is_none() {
            assert!(!go_in);
        }
    }

    // Off-screen or password elements are skipped with their subtrees, without a failure.
    let mut scan = clean();
    assert!(!scan.note(Some("Menu".into()), Some(50009), Some(true), Some(false)));
    assert!(!scan.note(Some("Field".into()), Some(50004), Some(false), Some(true)));
    assert!(!scan.failed);
    assert!(!private_window_suspected("chrome.exe", &scan));

    // A walker call that failed, after 40 clean elements: still nothing.
    let mut scan = clean();
    scan.call_failed();
    assert!(private_window_suspected("chrome.exe", &scan));
}

#[test]
fn a_window_covering_its_monitor_is_fullscreen() {
    let rect = |left, top, right, bottom| Rect {
        left,
        top,
        right,
        bottom,
    };
    let monitor = rect(0, 0, 1920, 1080);
    // Fullscreen: the window is the monitor, or larger.
    assert!(covers_monitor(rect(0, 0, 1920, 1080), monitor));
    assert!(covers_monitor(rect(-8, -8, 1928, 1088), monitor));
    // A second monitor to the left, at negative coordinates.
    let left = rect(-2560, 0, 0, 1440);
    assert!(covers_monitor(rect(-2560, 0, 0, 1440), left));
    assert!(!covers_monitor(rect(0, 0, 1920, 1080), left));
    // Maximized above the taskbar (invisible borders past the edges), or not maximized.
    assert!(!covers_monitor(rect(-8, -8, 1928, 1040), monitor));
    assert!(!covers_monitor(rect(0, 0, 1920, 1079), monitor));
    assert!(!covers_monitor(rect(1, 0, 1920, 1080), monitor));
    assert!(!covers_monitor(rect(100, 100, 900, 700), monitor));
    // A monitor rectangle that makes no sense: can't tell, so it counts as fullscreen.
    assert!(covers_monitor(rect(100, 100, 900, 700), rect(0, 0, 0, 0)));
    assert!(covers_monitor(
        rect(100, 100, 900, 700),
        rect(1920, 1080, 0, 0)
    ));
}

#[cfg(windows)]
mod on_device {
    //! Ignored tests that open small windows of their own near the bottom-right corner of the
    //! screen. They are shown without activation (`SW_SHOWNOACTIVATE`, `WS_EX_NOACTIVATE`),
    //! never take focus, send no input and are destroyed at the end of each test.
    //!
    //! Run: `cargo test --lib vocabulary::capture -- --ignored --nocapture --test-threads=1`.

    use super::super::super::active::VocabularyState;
    use super::super::super::extract::{extract, Captured};
    use super::super::start_capture;
    use super::super::windows_capture::{
        capture, capture_counted, worker_state, Stats, ABANDON_AFTER, IN_FLIGHT, MAX_ELEMENTS,
        MAX_IN_FLIGHT, TEST_ABANDON_MS, TEST_BLOCK_MS, TEST_EXE, TEST_WINDOW, WALK_BUDGET,
    };
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Accessibility::IUIAutomation;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, GetSystemMetrics,
        PostThreadMessageW, SendMessageW, ShowWindow, TranslateMessage, ES_MULTILINE, ES_READONLY,
        HMENU, MSG, SM_CXSCREEN, SM_CYSCREEN, SW_SHOWNOACTIVATE, WINDOW_STYLE, WM_QUIT, WS_CAPTION,
        WS_CHILD, WS_CLIPCHILDREN, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
        WS_VSCROLL,
    };

    /// Edit and list box messages (`Win32_UI_Controls`, not a feature we enable).
    const EM_SETPASSWORDCHAR: u32 = 0x00CC;
    const LB_ADDSTRING: u32 = 0x0180;
    const LB_INITSTORAGE: u32 = 0x01A8;
    const LBS_NOINTEGRALHEIGHT: u32 = 0x0100;

    /// The tests share the capture worker, and one of them hangs it on purpose.
    static SERIAL: Mutex<()> = Mutex::new(());

    const WIDTH: i32 = 360;
    const HEIGHT: i32 = 260;

    enum Control {
        Edit(String),
        ListBox(usize),
        /// A static text: UI Automation's Text control type.
        Label(String),
    }

    /// A small top-level window on its own thread, shown without activation. With `stall`
    /// the thread sleeps before serving messages, as a hung app does.
    struct TestWindow {
        hwnd: isize,
        controls: Vec<isize>,
        thread_id: u32,
        thread: Option<thread::JoinHandle<()>>,
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    impl TestWindow {
        fn open(title: &str, controls: Vec<Control>, stall: Duration) -> Self {
            Self::open_with(title, controls, stall, true)
        }

        /// A window that is never shown: nothing on it is on screen, and it can't be seen.
        fn open_hidden(title: &str) -> Self {
            Self::open_with(title, Vec::new(), Duration::ZERO, false)
        }

        fn open_with(title: &str, controls: Vec<Control>, stall: Duration, shown: bool) -> Self {
            let title = wide(title);
            let (tx, rx) = mpsc::channel();
            let thread = thread::spawn(move || unsafe {
                let x = GetSystemMetrics(SM_CXSCREEN) - WIDTH - 24;
                let y = GetSystemMetrics(SM_CYSCREEN) - HEIGHT - 72;
                let hwnd = CreateWindowExW(
                    WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                    w!("STATIC"),
                    PCWSTR(title.as_ptr()),
                    WS_POPUP | WS_CAPTION | WS_CLIPCHILDREN,
                    x,
                    y,
                    WIDTH,
                    HEIGHT,
                    None,
                    None,
                    None,
                    None,
                )
                .expect("create test window");
                let count = controls.len().max(1) as i32;
                let height = (HEIGHT - 40) / count;
                let mut handles = Vec::new();
                for (i, control) in controls.iter().enumerate() {
                    let top = 4 + i as i32 * height;
                    let id = Some(HMENU((100 + i) as *mut _));
                    let child = match control {
                        Control::Edit(text) => {
                            let text = wide(text);
                            CreateWindowExW(
                                Default::default(),
                                w!("EDIT"),
                                PCWSTR(text.as_ptr()),
                                WS_CHILD
                                    | WS_VISIBLE
                                    | WS_VSCROLL
                                    | WINDOW_STYLE((ES_MULTILINE | ES_READONLY) as u32),
                                4,
                                top,
                                WIDTH - 16,
                                height - 4,
                                Some(hwnd),
                                id,
                                None,
                                None,
                            )
                        }
                        Control::Label(text) => {
                            let text = wide(text);
                            CreateWindowExW(
                                Default::default(),
                                w!("STATIC"),
                                PCWSTR(text.as_ptr()),
                                WS_CHILD | WS_VISIBLE,
                                4,
                                top,
                                WIDTH - 16,
                                height - 4,
                                Some(hwnd),
                                id,
                                None,
                                None,
                            )
                        }
                        Control::ListBox(items) => {
                            let list = CreateWindowExW(
                                Default::default(),
                                w!("LISTBOX"),
                                w!(""),
                                WS_CHILD
                                    | WS_VISIBLE
                                    | WS_VSCROLL
                                    | WINDOW_STYLE(LBS_NOINTEGRALHEIGHT),
                                4,
                                top,
                                WIDTH - 16,
                                height - 4,
                                Some(hwnd),
                                id,
                                None,
                                None,
                            );
                            if let Ok(list) = list {
                                SendMessageW(
                                    list,
                                    LB_INITSTORAGE,
                                    Some(WPARAM(*items)),
                                    Some(LPARAM((*items * 16) as isize)),
                                );
                                for item in 0..*items {
                                    let text = wide(&format!("Entry {item}"));
                                    SendMessageW(
                                        list,
                                        LB_ADDSTRING,
                                        None,
                                        Some(LPARAM(text.as_ptr() as isize)),
                                    );
                                }
                            }
                            list
                        }
                    }
                    .expect("create control");
                    handles.push(child.0 as isize);
                }
                if shown {
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                }
                tx.send((hwnd.0 as isize, handles, GetCurrentThreadId()))
                    .unwrap();
                thread::sleep(stall);
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = DestroyWindow(hwnd);
            });
            let (hwnd, controls, thread_id) = rx.recv().expect("test window");
            Self {
                hwnd,
                controls,
                thread_id,
                thread: Some(thread),
            }
        }

        fn hwnd(&self) -> HWND {
            HWND(self.hwnd as *mut _)
        }
    }

    impl Drop for TestWindow {
        fn drop(&mut self) {
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    /// Runs `f` with a UI Automation client on this thread, as the worker has.
    fn with_automation<T>(f: impl FnOnce(&IUIAutomation) -> T) -> T {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .expect("COM");
        let automation =
            unsafe { crate::selection::uia::create_automation() }.expect("UI Automation");
        let result = f(&automation);
        drop(automation);
        unsafe { CoUninitialize() };
        result
    }

    /// Captures `window` through the worker, as a dictation does: the result and how long it
    /// took to arrive.
    fn capture_through_worker(window: isize) -> (Option<Captured>, Duration) {
        TEST_WINDOW.store(window, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        let started = Instant::now();
        start_capture(move |captured| {
            let _ = tx.send((captured, started.elapsed()));
        });
        rx.recv_timeout(ABANDON_AFTER * 2)
            .expect("the capture finishes")
    }

    /// Starts the worker, as the first dictation after the switch goes on does (that one may
    /// get nothing: a cold start can outlast the budget). Returns how long each try took.
    fn warm_worker(window: isize) -> Vec<f64> {
        let mut tries = Vec::new();
        for _ in 0..5 {
            let (captured, took) = capture_through_worker(window);
            tries.push(ms(took));
            if captured.is_some() {
                return tries;
            }
        }
        panic!("the worker never captured: {tries:?} ms");
    }

    fn terms_of(captured: &Captured) -> Vec<String> {
        extract(captured, &[], &|_| false)
    }

    /// Whether some term holds `name` as a word ("Okonkwo" in "Adaeze Okonkwo").
    fn has_name(terms: &[String], name: &str) -> bool {
        terms
            .iter()
            .any(|term| term.split([' ', '-']).any(|word| word == name))
    }

    fn ms(duration: Duration) -> f64 {
        duration.as_secs_f64() * 1000.0
    }

    const NAMES: &str = "Call Okonkwo about Zyphrex";

    fn names_window(stall: Duration) -> TestWindow {
        TestWindow::open(
            "Capture test",
            vec![Control::Edit(NAMES.to_string())],
            stall,
        )
    }

    #[test]
    #[ignore = "on-device: shows a small window of its own, without focus"]
    fn capture_on_device() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let window = names_window(Duration::ZERO);
        with_automation(|automation| unsafe {
            let started = Instant::now();
            let (captured, stats) = capture_counted(
                window.hwnd(),
                None,
                automation,
                Instant::now() + Duration::from_secs(2),
            );
            let first = started.elapsed();
            let started = Instant::now();
            let warm = capture(
                window.hwnd(),
                None,
                automation,
                Instant::now() + WALK_BUDGET,
            );
            println!(
                "capture: first {:.1} ms, warm {:.1} ms, {} elements, {} characters",
                ms(first),
                ms(started.elapsed()),
                stats.elements,
                stats.walk_chars
            );
            let captured = captured.expect("the window was read");
            // The walk went through the whole window and met no password: OCR may read it.
            assert_eq!(captured.hwnd, Some(window.hwnd));
            let terms = terms_of(&captured);
            assert!(has_name(&terms, "Okonkwo"), "{} terms", terms.len());
            assert!(has_name(&terms, "Zyphrex"), "{} terms", terms.len());
            assert!(warm.is_some());

            // The same edit as a password field, focused: nothing at all is read.
            let edit = HWND(window.controls[0] as *mut _);
            SendMessageW(edit, EM_SETPASSWORDCHAR, Some(WPARAM('*' as usize)), None);
            let element = automation.ElementFromHandle(edit).expect("edit element");
            assert!(element.CurrentIsPassword().expect("password").as_bool());
            // Not focused: the walk skips its text, and OCR may not read the window's pixels.
            let unfocused = capture(
                window.hwnd(),
                None,
                automation,
                Instant::now() + Duration::from_secs(2),
            );
            assert_eq!(
                unfocused.as_ref().and_then(|c| c.hwnd),
                None,
                "{unfocused:?}"
            );
            let captured = capture(
                window.hwnd(),
                Some(element),
                automation,
                Instant::now() + Duration::from_secs(2),
            );
            assert!(captured.is_none(), "{captured:?}");
        });
    }

    #[test]
    #[ignore = "on-device: shows small windows of its own, one of them hung for 3 s"]
    fn a_hung_window_costs_one_dropped_capture() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let normal = names_window(Duration::ZERO);
        // Warm the worker, as after the first dictation.
        let warm_took = warm_worker(normal.hwnd);

        let hung = names_window(Duration::from_secs(3));
        let (tx, rx) = mpsc::channel();
        let started = Instant::now();
        TEST_WINDOW.store(hung.hwnd, Ordering::SeqCst);
        start_capture(move |captured| {
            let _ = tx.send((captured.is_some(), started.elapsed()));
        });

        // A dictation while it hangs gets nothing at once; the caller never waits.
        thread::sleep(Duration::from_millis(50));
        let asked = Instant::now();
        let (skip_tx, skip_rx) = mpsc::channel();
        start_capture(move |captured| {
            let _ = skip_tx.send(captured.is_some());
        });
        let skipped_in = asked.elapsed();
        assert_eq!(skip_rx.try_recv(), Ok(false));
        assert!(skipped_in < Duration::from_millis(10), "{skipped_in:?}");

        let (hung_some, hung_took) = rx.recv_timeout(Duration::from_secs(10)).expect("hung");
        let dropped = !hung_some || hung_took > Duration::from_millis(150);
        println!(
            "hung: warm-up {:?} ms; hung capture {} after {:.0} ms; skip answered in {:.2} ms",
            warm_took,
            if hung_some { "had text" } else { "empty" },
            ms(hung_took),
            ms(skipped_in)
        );
        assert!(dropped, "the hung capture would have been used");

        let (later, later_took) = capture_through_worker(normal.hwnd);
        println!("hung: next capture {:.1} ms", ms(later_took));
        let terms = terms_of(&later.expect("the next capture works"));
        assert!(has_name(&terms, "Zyphrex"));
        assert!(later_took <= Duration::from_millis(150), "{later_took:?}");
        drop(hung);
    }

    #[test]
    #[ignore = "on-device: shows a small window of its own, without focus"]
    fn rapid_captures_never_overlap() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let window = names_window(Duration::ZERO);
        println!("warm-up: {:?} ms", warm_worker(window.hwnd));
        TEST_WINDOW.store(window.hwnd, Ordering::SeqCst);
        MAX_IN_FLIGHT.store(0, Ordering::SeqCst);
        let (tx, rx) = mpsc::channel();
        let started = Instant::now();
        for _ in 0..100 {
            let tx = tx.clone();
            start_capture(move |captured| {
                let _ = tx.send(captured.is_some());
            });
        }
        let calls_took = started.elapsed();
        let results: Vec<bool> = (0..100)
            .map(|_| rx.recv_timeout(Duration::from_secs(10)).expect("result"))
            .collect();
        let read = results.iter().filter(|some| **some).count();
        println!(
            "rapid: 100 calls in {:.1} ms; {read} read, {} skipped; at most {} at once",
            ms(calls_took),
            100 - read,
            MAX_IN_FLIGHT.load(Ordering::SeqCst)
        );
        assert!(MAX_IN_FLIGHT.load(Ordering::SeqCst) <= 1);
        assert_eq!(IN_FLIGHT.load(Ordering::SeqCst), 0);
        assert!(read >= 1);
    }

    #[test]
    #[ignore = "on-device: shows a small window of its own, without focus"]
    fn a_huge_window_stays_in_budget() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // 50,000 list box items: each is a UI Automation element. (50,000 child windows would
        // pass the 10,000 window handles a process may own.)
        let opened = Instant::now();
        let window = TestWindow::open(
            "Capture test",
            vec![Control::Edit(NAMES.to_string()), Control::ListBox(50_000)],
            Duration::ZERO,
        );
        println!("huge: window built in {:.0} ms", ms(opened.elapsed()));
        with_automation(|automation| unsafe {
            let mut runs: Vec<(Duration, Stats)> = Vec::new();
            for _ in 0..3 {
                let started = Instant::now();
                let (captured, stats) =
                    capture_counted(window.hwnd(), None, automation, started + WALK_BUDGET);
                runs.push((started.elapsed(), stats));
                // The walk stopped at a limit: it can't rule out a password, so no OCR.
                assert_eq!(captured.expect("read").hwnd, None);
            }
            for (i, (took, stats)) in runs.iter().enumerate() {
                println!(
                    "huge: capture {} took {:.1} ms, {} elements, {} characters",
                    i + 1,
                    ms(*took),
                    stats.elements,
                    stats.walk_chars
                );
                assert!(stats.elements <= MAX_ELEMENTS);
                assert!(*took <= Duration::from_millis(150), "{took:?}");
            }
        });
    }

    #[test]
    #[ignore = "on-device: shows a small window of its own, without focus"]
    fn toggling_during_capture_is_safe() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let window = names_window(Duration::ZERO);
        println!("warm-up: {:?} ms", warm_worker(window.hwnd));
        TEST_WINDOW.store(window.hwnd, Ordering::SeqCst);
        // The switch enters a dictation only at its press: the start path passes
        // `settings.screen_words_enabled` to `begin`, which hands it to `begin_capturing`.
        // Toggling it is therefore presses with it on and off, racing the take, the cancel and
        // the captures of earlier presses still running.
        static SWITCH: AtomicBool = AtomicBool::new(true);
        let state = VocabularyState::default();
        let mut taken = Vec::new();
        let mut cancelled = Vec::new();
        let mut switched_off = Vec::new();
        for i in 0..50u64 {
            SWITCH.store(i % 3 != 2, Ordering::SeqCst);
            let on = SWITCH.load(Ordering::SeqCst);
            let ticket = state.begin_capturing(on);
            if !on {
                switched_off.push(Arc::clone(&ticket));
            }
            // The person flips the switch while this press's capture (if any) runs.
            SWITCH.store(!on, Ordering::SeqCst);
            thread::sleep(Duration::from_millis(i % 7));
            if i % 2 == 0 {
                let ticket = state.take_ticket().expect("pending ticket");
                // Typed: the memory takes the screen words the ticket holds by now.
                state.on_typed_at(Some(&ticket), NAMES, Instant::now());
                taken.push(ticket);
            } else {
                state.cancel();
                cancelled.push(Arc::clone(&ticket));
            }
            thread::sleep(Duration::from_millis(i % 5));
            // Turning the switch off clears the memory, whatever the captures of earlier presses
            // are doing.
            if !on {
                state.clear_memory();
                assert!(state.recent_at(Instant::now()).is_empty());
                assert!(state.recent_pastes().is_empty());
            }
        }
        thread::sleep(Duration::from_millis(500));
        let filled = |tickets: &[Arc<super::super::super::active::Ticket>]| {
            tickets
                .iter()
                .filter(|t| t.screen.lock().map(|s| s.is_some()).unwrap_or(false))
                .count()
        };
        println!(
            "toggle: {} of {} taken tickets, {} of {} cancelled ones and {} of {} pressed with \
             the switch off hold screen words",
            filled(&taken),
            taken.len(),
            filled(&cancelled),
            cancelled.len(),
            filled(&switched_off),
            switched_off.len()
        );
        // A press with the switch off gets no screen words, even while an earlier press's
        // capture finishes.
        assert_eq!(filled(&switched_off), 0);
        assert_eq!(IN_FLIGHT.load(Ordering::SeqCst), 0);
    }

    /// Screen words end to end (Task 10): a window showing a made-up company name is captured
    /// into a ticket, and the spike-style clip "...the founders of Zyphrex..." is decoded on the
    /// NVIDIA GPU with the ticket's boost list, then corrected with its stop list.
    ///
    /// Needs `LOCAL_VOICE_MODEL` (the Parakeet GGUF) and the clips of
    /// `scripts/make_vocab_fixtures.py` in `.bench/vocab/clips`. Fixture text only; the test
    /// window is shown without activation and receives no input.
    #[test]
    #[ignore = "on-device: shows a small window of its own, without focus; decodes on the GPU"]
    fn screen_words_end_to_end_on_device() {
        use super::super::super::active::{
            correction_terms_from, decoder_terms_from, ModelKind, MAX_SCREEN_TERMS,
        };
        use super::super::super::bench::{load_model, read_wav, run, vocab_dir};
        use super::super::super::correct::{Corrector, DEFAULT_PARAMS};
        use crate::settings::AppSettings;

        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // The clip: a `term`-class clip of the manifest that says Zyphrex.
        let manifest_path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/vocab_fixtures.json");
        let manifest: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(manifest_path).expect("manifest"))
                .expect("the manifest parses");
        let clip = manifest["clips"]
            .as_array()
            .expect("clips")
            .iter()
            .find(|clip| {
                clip["class"] == "term"
                    && clip["lang"] == "en"
                    && clip["terms"] == serde_json::json!(["Zyphrex"])
            })
            .expect("a term clip that says Zyphrex");
        let id = clip["id"].as_str().expect("clip id");
        let text = clip["text"].as_str().expect("clip text");
        let screen_text = clip["screen"].as_str().expect("the clip's screen text");
        println!("clip {id}: \"{text}\"; the window shows \"{screen_text}\"");
        let pcm = read_wav(&vocab_dir().join("clips").join(format!("{id}.wav")));

        // The window, captured into a ticket as a press does. The worker may need a try to warm.
        let window = TestWindow::open(
            "Capture test",
            vec![Control::Edit(screen_text.to_string())],
            Duration::ZERO,
        );
        println!("warm-up: {:?} ms", warm_worker(window.hwnd));
        TEST_WINDOW.store(window.hwnd, Ordering::SeqCst);
        /// Forgets the test window when the test ends, however it ends.
        struct ForgetWindow;
        impl Drop for ForgetWindow {
            fn drop(&mut self) {
                TEST_WINDOW.store(0, Ordering::SeqCst);
            }
        }
        let _forget = ForgetWindow;
        let state = VocabularyState::default();
        /// A press with the switch on, until its screen words reach the ticket in time.
        fn capture_ticket(state: &VocabularyState) -> Arc<super::super::super::active::Ticket> {
            let mut ticket = None;
            for attempt in 1..=5 {
                let candidate = state.begin_capturing(true);
                let deadline = Instant::now() + Duration::from_secs(2);
                while candidate
                    .screen
                    .lock()
                    .map(|s| s.is_none())
                    .unwrap_or(false)
                    && Instant::now() < deadline
                    && candidate.pressed_at.elapsed() <= Duration::from_millis(200)
                {
                    thread::sleep(Duration::from_millis(2));
                }
                if candidate
                    .screen
                    .lock()
                    .map(|s| s.is_some())
                    .unwrap_or(false)
                {
                    println!("captured on attempt {attempt}");
                    ticket = Some(candidate);
                    break;
                }
                state.cancel();
            }
            ticket.expect("screen words reached the ticket in time")
        }
        let ticket = capture_ticket(&state);

        // Without My words, so everything here comes from the screen.
        let settings = AppSettings::default();
        let decoder = decoder_terms_from(
            Some(&state),
            Some(&ticket),
            &settings,
            ModelKind::PhraseBoost,
        );
        let prompt = decoder_terms_from(Some(&state), Some(&ticket), &settings, ModelKind::Prompt);
        let at_stop = correction_terms_from(Some(&state), Some(&ticket), &settings);
        println!(
            "terms: {} for the boost, {} for a prompt model, {} for the corrector (cap {})",
            decoder.len(),
            prompt.len(),
            at_stop.len(),
            MAX_SCREEN_TERMS
        );
        assert!(decoder.iter().any(|t| t == "Zyphrex"));
        assert!(at_stop.iter().any(|t| t == "Zyphrex"));
        assert!(prompt.is_empty(), "a prompt model never gets screen words");

        // Decode on the NVIDIA GPU (`load_model` fails rather than fall back).
        let model = load_model();
        let mut session = model.session().expect("a session");
        run(&mut session, &pcm, &[]); // warm-up
        let plain = run(&mut session, &pcm, &[]);
        let boosted = run(&mut session, &pcm, &decoder);
        let corrected = Corrector::new(&at_stop, DEFAULT_PARAMS).apply(&boosted);
        println!("without a list: \"{plain}\"");
        println!("boosted:        \"{boosted}\"");
        println!("corrected:      \"{corrected}\"");
        assert!(corrected.contains("Zyphrex"), "{corrected}");

        // Phase 2 (Task 11): the dictation above is typed, then the person dictates on a page
        // that does not show the name, and says it. It is still spelled right.
        let taken = state.take_ticket().expect("the first dictation's ticket");
        state.on_typed_at(Some(&taken), &corrected, Instant::now());
        let other_text = "Quarterly budget review, Halvorsen Associates, Thursday";
        let other = TestWindow::open(
            "Capture test",
            vec![Control::Edit(other_text.to_string())],
            Duration::ZERO,
        );
        TEST_WINDOW.store(other.hwnd, Ordering::SeqCst);
        println!("second window shows \"{other_text}\"");
        let second = capture_ticket(&state);
        let on_screen = second.screen.lock().expect("screen").clone().unwrap();
        assert!(
            !on_screen.iter().any(|t| t.contains("Zyphrex")),
            "the second page does not show the name"
        );
        let decoder = decoder_terms_from(
            Some(&state),
            Some(&second),
            &settings,
            ModelKind::PhraseBoost,
        );
        let at_stop = correction_terms_from(Some(&state), Some(&second), &settings);
        println!(
            "second ticket: {} screen words, {} for the boost, {} for the corrector",
            on_screen.len(),
            decoder.len(),
            at_stop.len()
        );
        assert!(
            decoder.iter().any(|t| t == "Zyphrex"),
            "the memory fed the boost"
        );
        assert!(at_stop.iter().any(|t| t == "Zyphrex"));
        // For contrast: a press with no memory of the first page.
        let fresh = VocabularyState::default();
        let fresh_list = decoder_terms_from(
            Some(&fresh),
            Some(&second),
            &settings,
            ModelKind::PhraseBoost,
        );
        let without_memory = run(&mut session, &pcm, &fresh_list);
        let boosted = run(&mut session, &pcm, &decoder);
        let corrected = Corrector::new(&at_stop, DEFAULT_PARAMS).apply(&boosted);
        println!("second page, without the memory: \"{without_memory}\"");
        println!("second page, boosted:            \"{boosted}\"");
        println!("second page, corrected:          \"{corrected}\"");
        assert!(corrected.contains("Zyphrex"), "{corrected}");
        // Cleared (the switch off): the name is gone from the list.
        state.clear_memory();
        let cleared = decoder_terms_from(
            Some(&state),
            Some(&second),
            &settings,
            ModelKind::PhraseBoost,
        );
        assert!(!cleared.iter().any(|t| t == "Zyphrex"));
    }

    /// Sets the executable test windows pass for, until dropped.
    struct PassFor;

    impl PassFor {
        fn exe(exe: &str) -> Self {
            *TEST_EXE.lock().unwrap_or_else(|e| e.into_inner()) = Some(exe.to_string());
            PassFor
        }
    }

    impl Drop for PassFor {
        fn drop(&mut self) {
            *TEST_EXE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }

    #[test]
    #[ignore = "on-device: shows small windows of their own, without focus"]
    fn browser_scan_fails_closed_on_device() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        // Fewer than 40 elements, as a browser tree still being built.
        let short = names_window(Duration::ZERO);
        // A list gives the scan its 40 elements.
        let plain = TestWindow::open(
            "Capture test",
            vec![Control::Edit(NAMES.to_string()), Control::ListBox(80)],
            Duration::ZERO,
        );
        let marked = TestWindow::open(
            "Capture test",
            vec![
                Control::Label("Incognito".to_string()),
                Control::Edit(NAMES.to_string()),
                Control::ListBox(80),
            ],
            Duration::ZERO,
        );
        with_automation(|automation| unsafe {
            let read = |window: &TestWindow, deadline: Instant| {
                capture(window.hwnd(), None, automation, deadline)
            };
            let generous = || Instant::now() + Duration::from_secs(2);
            {
                let _chrome = PassFor::exe("chrome.exe");
                // 40 elements scanned, every call answered, no indicator: captured.
                assert!(read(&plain, generous()).is_some());
                // A short tree that ended cleanly: nothing, fail closed.
                assert!(read(&short, generous()).is_none());
                // The indicator among the first elements: nothing.
                assert!(read(&marked, generous()).is_none());
                // No budget left for the scan: nothing, fail closed.
                assert!(read(&plain, Instant::now()).is_none());
            }
            {
                let _notepad = PassFor::exe("notepad.exe");
                // Other apps don't scan: the title still comes back with no budget left.
                let captured = read(&short, Instant::now()).expect("title");
                assert_eq!(captured.parts.len(), 1);
                assert!(read(&short, generous()).is_some());
                assert!(read(&marked, generous()).is_some());
            }
        });
    }

    /// A worker stuck past the abandonment threshold is replaced, and the old worker's late
    /// finish leaves the new worker's state alone. Uses a window that is never shown.
    #[test]
    #[ignore = "on-device: timing-sensitive (sleeps against a 300 ms threshold); opens a hidden window of its own"]
    fn an_abandoned_worker_is_replaced() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let window = TestWindow::open_hidden("Capture test");
        TEST_WINDOW.store(window.hwnd, Ordering::SeqCst);
        let on_worker = || thread::current().name() == Some("vocabulary-uia");
        let start = || {
            let (tx, rx) = mpsc::channel();
            start_capture(move |captured| {
                let _ = tx.send((captured.is_some(), on_worker()));
            });
            rx
        };
        warm_worker(window.hwnd);
        let (old, _) = worker_state().expect("a worker");

        // The next job blocks for 1 s; past 300 ms the worker counts as stuck.
        TEST_ABANDON_MS.store(300, Ordering::SeqCst);
        TEST_BLOCK_MS.store(1_000, Ordering::SeqCst);
        let stuck = start();
        thread::sleep(Duration::from_millis(400));
        let (fresh_tx, fresh) = mpsc::channel();
        let asked = Instant::now();
        start_capture(move |captured| {
            let _ = fresh_tx.send((captured.is_some(), on_worker(), asked.elapsed()));
        });
        TEST_ABANDON_MS.store(0, Ordering::SeqCst);
        let (_, ran_on_worker, took) = fresh.recv_timeout(Duration::from_secs(5)).expect("fresh");
        let (new, _) = worker_state().expect("a new worker");
        println!("abandon: replacement answered in {:.1} ms", ms(took));
        assert!(ran_on_worker, "the capture was turned away instead of run");
        assert!(new > old, "no new worker: {old} -> {new}");

        // Keep the new worker busy while the stuck one finishes late.
        TEST_BLOCK_MS.store(1_000, Ordering::SeqCst);
        let busy = start();
        thread::sleep(Duration::from_millis(50));
        let (_, stuck_on_worker) = stuck.recv_timeout(Duration::from_secs(5)).expect("stuck");
        assert!(stuck_on_worker);
        // Its `finish` runs right after its `on_done`.
        thread::sleep(Duration::from_millis(50));
        assert_eq!(
            worker_state(),
            Some((new, true)),
            "the late finish cleared the new slot"
        );
        // So a capture now is turned away, on the caller's thread.
        let (read, ran_on_worker) = start().recv_timeout(Duration::from_secs(1)).expect("skip");
        assert!(!read && !ran_on_worker);

        // Once the new worker is free, captures succeed on it.
        busy.recv_timeout(Duration::from_secs(5)).expect("busy");
        let (read, _) = start().recv_timeout(Duration::from_secs(5)).expect("after");
        assert!(read, "the new worker captures");
        assert_eq!(worker_state(), Some((new, false)));
        TEST_WINDOW.store(0, Ordering::SeqCst);
    }

    /// The synthetic junk gate (spec 7.6 S2) until the owner agrees to real pages: an email
    /// thread and a code file in one window, with planted names.
    const EMAIL: &str = "From: Adaeze Okonkwo <adaeze.okonkwo@brintell.example>\r\n\
To: Torvald Halvorsen; Mireille Vasquez-Doyle\r\n\
Subject: Re: Zyphrex pilot schedule\r\n\
\r\n\
Hi Torvald,\r\n\
\r\n\
Thanks for the update. I spoke with Mireille this morning and we agreed to move the Zyphrex \
pilot to the second week of March. The Kestrava team still needs two more days to finish the \
data import, and I would rather not start before their numbers are ready.\r\n\
\r\n\
Could you ask Ingrid Solbakken whether the Brintell contract covers the extra licences? If it \
does, we can invite the Lisbon office as well.\r\n\
\r\n\
Best,\r\n\
Adaeze\r\n\
\r\n\
On Tuesday, Torvald Halvorsen wrote:\r\n\
> Adaeze, the Zyphrex build is ready for testing. I have shared the install notes with the \
Kestrava team and with Ingrid. Let me know if the pilot should start on Monday or wait until \
after the review.\r\n\
> Torvald\r\n";

    const CODE: &str = "// kestrava_sync.rs\r\n\
use crate::brintell::{BrintellClient, InvoiceBatch};\r\n\
\r\n\
pub struct KestravaSync {\r\n\
    client: BrintellClient,\r\n\
    retries: u32,\r\n\
}\r\n\
\r\n\
impl KestravaSync {\r\n\
    pub fn new(client: BrintellClient) -> Self {\r\n\
        Self { client, retries: 3 }\r\n\
    }\r\n\
\r\n\
    /// Pulls the open invoices and pushes them to Zyphrex.\r\n\
    pub async fn run(&self) -> Result<usize, SyncError> {\r\n\
        let batch: InvoiceBatch = self.client.fetch_open_invoices().await?;\r\n\
        let pushed = zyphrex_push(&batch, self.retries).await?;\r\n\
        Ok(pushed)\r\n\
    }\r\n\
}\r\n";

    const TITLE: &str = "Re: Zyphrex pilot schedule - Mail";

    /// Planted names: each must be among the 20 terms.
    const PLANTED: [&str; 6] = [
        "Okonkwo",
        "Halvorsen",
        "Zyphrex",
        "Kestrava",
        "Brintell",
        "Solbakken",
    ];

    /// Every other name and project identifier written into the page. Strict: ordinary English
    /// words (`retries`, `client`, `Result`) and language keywords and types (`struct`, `impl`,
    /// `usize`) are not here, so among the 20 they count as junk.
    const OTHER_TERMS: [&str; 14] = [
        "Adaeze",
        "Torvald",
        "Mireille",
        "Vasquez-Doyle",
        "Ingrid",
        "Lisbon",
        "kestrava_sync",
        "brintell",
        "BrintellClient",
        "InvoiceBatch",
        "KestravaSync",
        "SyncError",
        "fetch_open_invoices",
        "zyphrex_push",
    ];

    /// Junk among `terms`: a term none of whose words is a planted name or another term.
    fn junk(terms: &[String]) -> Vec<&String> {
        let known = |word: &str| {
            PLANTED
                .iter()
                .chain(OTHER_TERMS.iter())
                .any(|k| k.eq_ignore_ascii_case(word))
        };
        terms
            .iter()
            .filter(|term| !known(term.as_str()) && !term.split(' ').all(&known))
            .collect()
    }

    #[test]
    #[ignore = "on-device: shows a small window of its own, without focus"]
    fn synthetic_page_meets_the_junk_gate() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let window = TestWindow::open(
            TITLE,
            vec![
                Control::Edit(EMAIL.to_string()),
                Control::Edit(CODE.to_string()),
            ],
            Duration::ZERO,
        );
        with_automation(|automation| unsafe {
            let (captured, stats) = capture_counted(
                window.hwnd(),
                None,
                automation,
                Instant::now() + WALK_BUDGET,
            );
            let terms = terms_of(&captured.expect("the window was read"));
            let junk = junk(&terms);
            let missing: Vec<_> = PLANTED
                .iter()
                .filter(|name| !has_name(&terms, name))
                .collect();
            println!(
                "junk: {} elements, {} characters; {} terms, {} junk, planted missing {:?}",
                stats.elements,
                stats.walk_chars,
                terms.len(),
                junk.len(),
                missing
            );
            // Synthetic text, so printing it breaks no privacy rule; it shows what was judged.
            println!("junk: terms {terms:?}");
            println!("junk: judged junk {junk:?}");
            assert!(missing.is_empty(), "{missing:?}");
            assert!(junk.len() <= 5, "{junk:?}");
        });
    }

    // --- Step 6 and 7: the owner's open apps -------------------------------------------------

    use windows::Win32::Foundation::{CloseHandle, FILETIME, RECT};
    use windows::Win32::System::ProcessStatus::{
        K32EnumProcesses, K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
    };
    use windows::Win32::UI::Accessibility::{
        IUIAutomationElement, TreeScope_Descendants, UIA_ControlTypePropertyId,
        UIA_DocumentControlTypeId,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindow, GetWindowRect, IsIconic, IsWindowVisible, GW_OWNER,
    };

    /// explorer.exe also owns the taskbar, the desktop and other shell windows: only a File
    /// Explorer window counts.
    const FILE_EXPLORER_CLASS: &str = "CabinetWClass";

    /// The configured executables, from `LOCAL_VOICE_CAPTURE_EXES`.
    fn configured_exes() -> Vec<String> {
        std::env::var("LOCAL_VOICE_CAPTURE_EXES")
            .unwrap_or_else(|_| "chrome.exe,msedge.exe,Code.exe,explorer.exe,notepad.exe".into())
            .split(',')
            .map(str::trim)
            .filter(|exe| !exe.is_empty())
            .map(str::to_string)
            .collect()
    }

    unsafe extern "system" fn collect_window(hwnd: HWND, list: LPARAM) -> windows::core::BOOL {
        let list = &mut *(list.0 as *mut Vec<isize>);
        list.push(hwnd.0 as isize);
        true.into()
    }

    /// The app's largest visible top-level window, found without activating anything, and
    /// whether it is minimized.
    fn find_window(exe: &str) -> Option<(HWND, bool)> {
        let mut all: Vec<isize> = Vec::new();
        unsafe {
            let _ = EnumWindows(Some(collect_window), LPARAM(&mut all as *mut _ as isize));
        }
        let mut best: Option<(HWND, bool, i64)> = None;
        for raw in all {
            let hwnd = HWND(raw as *mut _);
            unsafe {
                if !IsWindowVisible(hwnd).as_bool()
                    || GetWindow(hwnd, GW_OWNER).is_ok_and(|owner| !owner.is_invalid())
                {
                    continue;
                }
                let name = crate::selection::windows_desktop::exe_name(hwnd).unwrap_or_default();
                if !name.eq_ignore_ascii_case(exe)
                    || (exe.eq_ignore_ascii_case("explorer.exe")
                        && window_class(hwnd) != FILE_EXPLORER_CLASS)
                {
                    continue;
                }
                let minimized = IsIconic(hwnd).as_bool();
                let mut rect = RECT::default();
                let _ = GetWindowRect(hwnd, &mut rect);
                let area = if minimized {
                    0
                } else {
                    (rect.right - rect.left) as i64 * (rect.bottom - rect.top) as i64
                };
                if best.as_ref().is_none_or(|(_, _, a)| area > *a) {
                    best = Some((hwnd, minimized, area));
                }
            }
        }
        best.map(|(hwnd, minimized, _)| (hwnd, minimized))
    }

    /// The window's class: the app's own constant, never what it shows.
    fn window_class(hwnd: HWND) -> String {
        let mut class = [0u16; 256];
        let len = unsafe { GetClassNameW(hwnd, &mut class) }.max(0) as usize;
        String::from_utf16_lossy(&class[..len])
    }

    /// Working set (bytes) and CPU time (100 ns units) summed over every process of `exe`,
    /// and how many processes could be read.
    fn process_totals(exe: &str) -> (u64, u64, usize) {
        let mut pids = vec![0u32; 4096];
        let mut needed = 0u32;
        unsafe {
            let _ = K32EnumProcesses(pids.as_mut_ptr(), (pids.len() * 4) as u32, &mut needed);
        }
        pids.truncate(needed as usize / 4);
        let (mut memory, mut cpu, mut count) = (0u64, 0u64, 0usize);
        for pid in pids {
            unsafe {
                let Ok(process) = OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ,
                    false,
                    pid,
                ) else {
                    continue;
                };
                let mut path = [0u16; 1024];
                let mut len = path.len() as u32;
                let named = QueryFullProcessImageNameW(
                    process,
                    PROCESS_NAME_WIN32,
                    windows::core::PWSTR(path.as_mut_ptr()),
                    &mut len,
                )
                .is_ok()
                    && String::from_utf16_lossy(&path[..len as usize])
                        .rsplit('\\')
                        .next()
                        .is_some_and(|name| name.eq_ignore_ascii_case(exe));
                if named {
                    let mut counters = PROCESS_MEMORY_COUNTERS::default();
                    if K32GetProcessMemoryInfo(
                        process,
                        &mut counters,
                        std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                    )
                    .as_bool()
                    {
                        memory += counters.WorkingSetSize as u64;
                    }
                    let (mut a, mut b, mut kernel, mut user) = (
                        FILETIME::default(),
                        FILETIME::default(),
                        FILETIME::default(),
                        FILETIME::default(),
                    );
                    if GetProcessTimes(process, &mut a, &mut b, &mut kernel, &mut user).is_ok() {
                        let time = |t: FILETIME| {
                            ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64
                        };
                        cpu += time(kernel) + time(user);
                    }
                    count += 1;
                }
                let _ = CloseHandle(process);
            }
        }
        (memory, cpu, count)
    }

    /// The app's CPU use over `window`, as a percentage of the whole machine.
    fn cpu_percent(exe: &str, window: Duration) -> f64 {
        let (_, before, _) = process_totals(exe);
        thread::sleep(window);
        let (_, after, _) = process_totals(exe);
        let cores = thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        (after.saturating_sub(before) as f64 / 1e7) / window.as_secs_f64() / cores * 100.0
    }

    fn mb(bytes: u64) -> f64 {
        bytes as f64 / (1024.0 * 1024.0)
    }

    /// The window's first Document, standing in for the focused element: in an app the person
    /// dictates into, focus is in the page. (Test only: `FindFirst` is unbounded.)
    unsafe fn first_document(
        automation: &IUIAutomation,
        hwnd: HWND,
    ) -> Option<IUIAutomationElement> {
        let root = automation.ElementFromHandle(hwnd).ok()?;
        let condition = automation
            .CreatePropertyCondition(
                UIA_ControlTypePropertyId,
                &windows::Win32::System::Variant::VARIANT::from(UIA_DocumentControlTypeId.0),
            )
            .ok()?;
        root.FindFirst(TreeScope_Descendants, &condition).ok()
    }

    fn percentile(sorted: &[f64], p: f64) -> f64 {
        let rank = ((p * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len());
        sorted[rank - 1]
    }

    fn median(values: &mut [usize]) -> usize {
        values.sort_unstable();
        values.get(values.len() / 2).copied().unwrap_or(0)
    }

    /// Spec 5.3 and 7.6 S2: the cost of capture in apps the owner already has open
    /// (`LOCAL_VOICE_CAPTURE_EXES=chrome.exe,msedge.exe,Code.exe,...`). It finds each app's
    /// largest window without activating it, measures the app's memory and CPU for 10 s,
    /// captures once, measures again, then times 20 captures. Prints counts only: no text,
    /// titles or terms; nothing is kept.
    #[test]
    #[ignore = "on-device: reads windows the owner has open (counts only)"]
    fn capture_cost_on_device() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        const WINDOW: Duration = Duration::from_secs(10);
        for exe in configured_exes() {
            let Some((hwnd, minimized)) = find_window(&exe) else {
                println!("cost {exe}: no window open");
                continue;
            };
            let class = window_class(hwnd);
            let (memory_start, _, processes) = process_totals(&exe);
            let cpu_before = cpu_percent(&exe, WINDOW);
            let (memory_before, _, _) = process_totals(&exe);
            let (first_took, first_stats) = with_automation(|automation| unsafe {
                let started = Instant::now();
                let (_, stats) = capture_counted(hwnd, None, automation, started + WALK_BUDGET);
                (started.elapsed(), stats)
            });
            thread::sleep(Duration::from_secs(3));
            let (memory_after, _, _) = process_totals(&exe);
            let cpu_after = cpu_percent(&exe, WINDOW);
            let (memory_end, _, _) = process_totals(&exe);

            let (times, mut elements, mut chars, mut terms, focused, mut totals) =
                with_automation(|automation| unsafe {
                    let document = first_document(automation, hwnd);
                    let focused = document.is_some();
                    let (mut times, mut elements, mut chars, mut terms, mut totals) =
                        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
                    for _ in 0..20 {
                        let started = Instant::now();
                        let (captured, stats) = capture_counted(
                            hwnd,
                            document.clone(),
                            automation,
                            started + WALK_BUDGET,
                        );
                        times.push(ms(started.elapsed()));
                        elements.push(stats.elements);
                        chars.push(stats.walk_chars + stats.field_chars);
                        terms.push(captured.as_ref().map_or(0, |c| terms_of(c).len()));
                        totals.push(ms(started.elapsed()));
                    }
                    (times, elements, chars, terms, focused, totals)
                });
            let mut sorted = times.clone();
            sorted.sort_by(f64::total_cmp);
            totals.sort_by(f64::total_cmp);
            println!(
                "cost {exe}: class {class}, {processes} processes, minimized {minimized}, document {focused}; \
                 first capture {:.1} ms ({} elements); 20 captures p50 {:.1} ms, p95 {:.1} ms, \
                 max {:.1} ms; with picking the words p95 {:.1} ms; median {} elements, {} characters, {} terms; \
                 working set {:.0} -> {:.0} before, {:.0} 3 s after, {:.0} 13 s after (MB; {:+.0} MB over the capture); CPU {:.2}% -> {:.2}% over {} s",
                ms(first_took),
                first_stats.elements,
                percentile(&sorted, 0.5),
                percentile(&sorted, 0.95),
                sorted.last().copied().unwrap_or(0.0),
                percentile(&totals, 0.95),
                median(&mut elements),
                median(&mut chars),
                median(&mut terms),
                mb(memory_start),
                mb(memory_before),
                mb(memory_after),
                mb(memory_end),
                mb(memory_after) - mb(memory_before),
                cpu_before,
                cpu_after,
                WINDOW.as_secs()
            );
        }
    }

    /// Step 7 (spec 7.6 S2): term lists from real windows, for the junk count and the
    /// over-correction corpus. **Requires the owner's consent**: it reads term lists from the
    /// owner's real windows. Writes the extracted terms only, one list per line, to
    /// `.bench/vocab/real_lists.txt` (git-ignored); delete it after use.
    #[test]
    #[ignore = "on-device: needs the owner's consent; writes real term lists to .bench"]
    fn capture_terms_to_file_on_device() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.bench/vocab");
        std::fs::create_dir_all(&dir).expect("bench dir");
        let mut lines = Vec::new();
        for exe in configured_exes() {
            let Some((hwnd, _)) = find_window(&exe) else {
                continue;
            };
            let terms = with_automation(|automation| unsafe {
                let document = first_document(automation, hwnd);
                capture(hwnd, document, automation, Instant::now() + WALK_BUDGET)
                    .map(|captured| terms_of(&captured))
                    .unwrap_or_default()
            });
            println!("lists {exe}: {} terms", terms.len());
            lines.push(terms.join("\t"));
        }
        std::fs::write(dir.join("real_lists.txt"), lines.join("\n") + "\n").expect("write");
    }
}
