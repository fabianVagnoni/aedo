//! OCR against a real window of the test's own, shown without activation: its pixels are read
//! with `PrintWindow`, so the window needn't be in front, and nothing else on screen is read.
//!
//! Run: `cargo test --lib vocabulary::ocr -- --ignored --nocapture --test-threads=1`.

use super::super::active::{VocabularyState, MAX_SCREEN_TERMS};
use super::super::extract::{extract, Captured, Source};
use super::super::terms::is_all_common_compound;
use super::start_ocr;
use super::windows_ocr::{fits, read, read_at};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, PostThreadMessageW, ShowWindow,
    TranslateMessage, MSG, SW_SHOWNOACTIVATE, WM_QUIT, WS_CAPTION, WS_CHILD, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
};

/// Lines of the test window, with the names OCR should find in them.
const LINES: [&str; 8] = [
    "Call Okonkwo about the Zyphrex rollout tomorrow",
    "Ask Brzezinski for the Kubeflow numbers",
    "Hallgrimsson owns the useQuery migration",
    "Marjanovic reviewed sessionStorage handling",
    "Iratxe sent the Typesense benchmark",
    "Notes from the planning call on Monday",
    "We should ship before the holidays",
    "Remember to update the changelog",
];
const NAMES: [&str; 10] = [
    "Okonkwo",
    "Zyphrex",
    "Brzezinski",
    "Kubeflow",
    "Hallgrimsson",
    "useQuery",
    "Marjanovic",
    "sessionStorage",
    "Iratxe",
    "Typesense",
];

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// A window of static text lines on its own thread, shown without activation.
struct Page {
    hwnd: isize,
    thread_id: u32,
    thread: Option<thread::JoinHandle<()>>,
}

impl Page {
    fn open() -> Self {
        Self::open_with(&LINES)
    }

    /// The test page as a full-HD window.
    fn open_full_hd() -> Self {
        Self::open_sized(&LINES, 1920, 1080)
    }

    /// A window of `lines` at the same place as every other.
    fn open_with(lines: &'static [&'static str]) -> Self {
        Self::open_sized(lines, 640, 40 + 28 * lines.len() as i32)
    }

    fn open_sized(lines: &'static [&'static str], width: i32, height: i32) -> Self {
        let (tx, rx) = mpsc::channel();
        let thread = thread::spawn(move || unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("Aedo OCR test"),
                WS_POPUP | WS_CAPTION,
                60,
                60,
                width,
                height,
                None,
                None,
                None,
                None,
            )
            .expect("test window");
            for (i, line) in lines.iter().enumerate() {
                let text = wide(line);
                let _ = CreateWindowExW(
                    Default::default(),
                    w!("STATIC"),
                    PCWSTR(text.as_ptr()),
                    WS_CHILD | WS_VISIBLE,
                    12,
                    8 + 28 * i as i32,
                    610,
                    24,
                    Some(hwnd),
                    None,
                    None,
                    None,
                );
            }
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            tx.send((hwnd.0 as isize, GetCurrentThreadId())).unwrap();
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = DestroyWindow(hwnd);
        });
        let (hwnd, thread_id) = rx.recv().expect("test window");
        // Let it paint once.
        thread::sleep(Duration::from_millis(300));
        Self {
            hwnd,
            thread_id,
            thread: Some(thread),
        }
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn found(text: &str) -> Vec<&'static str> {
    NAMES
        .iter()
        .copied()
        .filter(|name| text.contains(name))
        .collect()
}

#[test]
fn the_ocr_image_fits_its_limits() {
    let max = 10_000; // MaxImageDimension on Windows 11
    assert!(fits(1920 * 2, 1080 * 2, max), "full HD doubled");
    assert!(fits(3840, 2160, max), "4K as it is");
    assert!(!fits(5200 * 2, 400 * 2, max), "a side past the maximum");
    assert!(fits(5200, 400, max), "the same at 1x");
    assert!(!fits(7680, 2160, max), "two 4K screens: too many pixels");
    assert!(!fits(0, 400, max) && !fits(400, 0, max), "empty");
    assert!(!fits(800, 600, 0), "no maximum known");
}

#[test]
#[ignore = "on-device: opens a window and reads its pixels"]
fn ocr_reads_a_windows_own_pixels() {
    let page = Page::open();
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .unwrap();
    // What the text looks like at each size (the test's own text: safe to print).
    for scale in [1, 2] {
        let started = Instant::now();
        let read = read_at(HWND(page.hwnd as *mut _), Some(scale)).unwrap();
        let ms = started.elapsed().as_millis();
        println!(
            "at {scale}x, {ms} ms, {} names:\n{}",
            found(&read.text).len(),
            read.text
        );
    }
    let mut times = Vec::new();
    let mut last = None;
    for _ in 0..3 {
        let started = Instant::now();
        let read = read(HWND(page.hwnd as *mut _)).expect("OCR reads the window");
        times.push(started.elapsed().as_millis());
        last = Some(read);
    }
    unsafe { CoUninitialize() };
    let read = last.unwrap();
    let names = found(&read.text);
    println!(
        "{}x{}: {} lines, {} of {} names, ms {times:?} (pixels {} ms)",
        read.width,
        read.height,
        read.lines,
        names.len(),
        NAMES.len(),
        read.pixels_ms
    );
    assert_eq!(read.scale, 2, "a window at 100% scaling is doubled");
    assert_eq!(names.len(), NAMES.len(), "only {names:?}");

    // Screen words picked from it with capture's rules: the names, but not the compounds of
    // common words (useQuery), which screen words never hold; few others.
    let captured = Captured {
        parts: vec![(Source::Window, read.text)],
        ..Default::default()
    };
    let terms = extract(&captured, &[], &|_| false);
    let picked: Vec<&&str> = NAMES
        .iter()
        .filter(|name| terms.iter().any(|t| t == **name))
        .collect();
    let others: Vec<&String> = terms
        .iter()
        .filter(|t| !NAMES.contains(&t.as_str()))
        .collect();
    println!(
        "extract: {} terms, {} names; others: {others:?}",
        terms.len(),
        picked.len()
    );
    let expected = NAMES
        .iter()
        .filter(|name| !is_all_common_compound(name))
        .count();
    assert_eq!(expected, 8);
    assert_eq!(picked.len(), expected, "{terms:?}");
    assert!(others.len() <= 3, "{others:?}");
}

#[test]
#[ignore = "on-device: opens a window and reads its pixels"]
fn ocr_runs_on_its_own_thread_one_at_a_time() {
    let page = Page::open();
    let (tx, rx) = mpsc::channel();
    let started = Instant::now();
    let first = tx.clone();
    start_ocr(
        page.hwnd,
        Box::new(move |text| {
            let _ = first.send((1, text));
        }),
    );
    // A second while the first runs: refused at once.
    start_ocr(
        page.hwnd,
        Box::new(move |text| {
            let _ = tx.send((2, text));
        }),
    );
    let (which, text) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!((which, text.is_none()), (2, true));
    let (which, text) = rx.recv_timeout(Duration::from_secs(5)).unwrap();
    println!("OCR on its thread: {} ms", started.elapsed().as_millis());
    assert_eq!(which, 1);
    assert_eq!(found(&text.expect("text")).len(), NAMES.len());
    // Done: the next one runs.
    let (tx, rx) = mpsc::channel();
    start_ocr(
        page.hwnd,
        Box::new(move |text| {
            let _ = tx.send(text);
        }),
    );
    assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap().is_some());
}

#[test]
#[ignore = "on-device: opens a window and reads its pixels"]
fn a_sparse_capture_gets_ocr_words_before_the_stop() {
    let page = Page::open();
    let state = VocabularyState::default();
    let started = Instant::now();
    // Capture cleared the window but UI Automation gave only its title.
    let ticket = state.begin_with(true, |on_done| {
        on_done(Some(Captured {
            parts: vec![(Source::Title, "Aedo OCR test".to_string())],
            hwnd: Some(page.hwnd),
            ..Default::default()
        }))
    });
    let screen = || ticket.screen.lock().unwrap().clone().unwrap_or_default();
    while screen().len() < 5 && started.elapsed() < Duration::from_secs(5) {
        thread::sleep(Duration::from_millis(20));
    }
    let screen = screen();
    let names = NAMES
        .iter()
        .filter(|name| screen.iter().any(|word| word == *name))
        .count();
    println!(
        "{} screen words, {names} names, {} ms after the press",
        screen.len(),
        started.elapsed().as_millis()
    );
    assert!(screen.len() <= MAX_SCREEN_TERMS);
    assert_eq!(names, 8, "{screen:?}");
}

#[test]
#[ignore = "on-device: opens two windows and reads one's pixels"]
fn ocr_reads_only_its_window_not_what_covers_it() {
    let page = Page::open();
    // A window of other text laid exactly over it, as an overlay or a pop-up would be.
    let cover = Page::open_with(&["Quarterly Vandermeer invoice", "Plinthwick shipment held"]);
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .unwrap();
    let under = read(HWND(page.hwnd as *mut _)).expect("OCR reads the window");
    let over = read(HWND(cover.hwnd as *mut _)).expect("OCR reads the cover");
    unsafe { CoUninitialize() };
    println!(
        "covered window: {} names; cover: {} characters",
        found(&under.text).len(),
        over.text.len()
    );
    assert!(
        over.text.contains("Vandermeer"),
        "the cover is really there"
    );
    assert_eq!(found(&under.text).len(), NAMES.len());
    assert!(!under.text.contains("Vandermeer") && !under.text.contains("Plinthwick"));
}

#[test]
#[ignore = "on-device: opens a window and reads its pixels"]
fn ocr_of_a_full_hd_window_takes_well_under_the_dictation() {
    let page = Page::open_full_hd();
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .unwrap();
    let mut times = Vec::new();
    let mut last = None;
    for _ in 0..3 {
        let started = Instant::now();
        let read = read(HWND(page.hwnd as *mut _)).expect("OCR reads the window");
        times.push(started.elapsed().as_millis());
        last = Some(read);
    }
    unsafe { CoUninitialize() };
    let read = last.unwrap();
    println!(
        "{}x{} window at {}x: ms {times:?} (pixels {} ms), {} names",
        read.width / read.scale,
        read.height / read.scale,
        read.scale,
        read.pixels_ms,
        found(&read.text).len()
    );
    assert_eq!(found(&read.text).len(), NAMES.len());
    assert!(times.iter().all(|ms| *ms < 3_000), "{times:?}");
}

/// A Chromium-drawn window, as Cursor's is: the test page in an Edge app window with a profile
/// of its own, opened by hand first. `LOCAL_VOICE_OCR_HWND` is its window handle.
#[test]
#[ignore = "on-device: needs a Chromium window of the tester's own"]
fn ocr_reads_a_chromium_window() {
    let Some(hwnd) = std::env::var("LOCAL_VOICE_OCR_HWND")
        .ok()
        .and_then(|v| v.trim().parse::<isize>().ok())
        .filter(|hwnd| *hwnd != 0)
    else {
        println!("LOCAL_VOICE_OCR_HWND not set: nothing to read");
        return;
    };
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .unwrap();
    let started = Instant::now();
    let read = read(HWND(hwnd as *mut _)).expect("OCR reads the window");
    let ms = started.elapsed().as_millis();
    unsafe { CoUninitialize() };
    let planted = [
        "Zyphrex",
        "Okonkwo",
        "Brzezinski",
        "Kubeflow",
        "Hallgrimsson",
        "Typesense",
        "Marjanovic",
        "Iratxe",
        "Quillfeather",
    ];
    let found = planted.iter().filter(|n| read.text.contains(*n)).count();
    let terms = extract(
        &Captured {
            parts: vec![(Source::Window, read.text.clone())],
            ..Default::default()
        },
        &[],
        &|_| false,
    );
    let picked = planted
        .iter()
        .filter(|n| terms.iter().any(|t| t == **n))
        .count();
    println!(
        "{}x{} at {}x: {} lines in {ms} ms; {found} of {} names in the text, {picked} picked \
         among {} terms",
        read.width / read.scale,
        read.height / read.scale,
        read.scale,
        read.lines,
        planted.len(),
        terms.len()
    );
    assert!(found >= 8, "{found}");
}
