//! The focused element's selection through UI Automation.
//!
//! UI Automation calls cross into the target app's process and block until
//! it answers, so a hung app could stall a read for seconds (UIA's own
//! timeouts are in whole seconds). Every call therefore runs on one worker
//! thread and the caller waits at most [`TIMEOUT`]. A cache request would cut
//! round trips but not bound a hung provider, so it buys nothing here: a
//! warm call is already a few milliseconds.
//!
//! The worker initializes COM once, multithreaded (UIA clients should not run
//! in a UI thread's single-threaded apartment, and the app's main thread
//! belongs to WebView2), and keeps one `IUIAutomation` for its lifetime. A
//! worker whose call outlives the timeout is abandoned: the next call starts
//! a new one, and the old one exits when its call returns, which UIA's
//! connection and transaction timeouts bound.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use log::{debug, warn};
use windows::core::Interface;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationElement, IUIAutomationTextPattern,
    UIA_TextPatternId,
};

use super::UiaResult;

/// How long a capture waits for UI Automation. A warm call takes a few
/// milliseconds; read aloud has 400 ms to first audio, most of it synthesis.
pub(super) const TIMEOUT: Duration = Duration::from_millis(100);

/// UIA's own limit on a provider that doesn't answer, which bounds how long an
/// abandoned worker lives.
const UIA_PROVIDER_TIMEOUT_MS: u32 = 1000;

/// How long starting a worker (COM, then `CUIAutomation8`) may take. Not part
/// of [`TIMEOUT`]: a cold start must not send the capture to the probe.
const START_TIMEOUT: Duration = Duration::from_secs(2);

enum Target {
    Focused,
    #[cfg(test)]
    Window(isize),
}

struct Request {
    target: Target,
    reply: SyncSender<UiaResult>,
}

/// The running worker, with a generation so a caller only forgets the worker
/// it waited on.
static WORKER: Mutex<Option<(u64, Sender<Request>)>> = Mutex::new(None);

pub(super) fn focused_selection(timeout: Duration) -> UiaResult {
    ask(Target::Focused, timeout)
}

/// The selection of the element for `hwnd`, for tests that can't move focus.
#[cfg(test)]
fn window_selection(hwnd: isize, timeout: Duration) -> UiaResult {
    ask(Target::Window(hwnd), timeout)
}

fn ask(target: Target, timeout: Duration) -> UiaResult {
    let Some((generation, worker)) = worker() else {
        return UiaResult::Nothing("UI Automation is unavailable".into());
    };
    let (reply, answer) = mpsc::sync_channel(1);
    if worker.send(Request { target, reply }).is_err() {
        forget(generation);
        return UiaResult::Nothing("UI Automation worker stopped".into());
    }
    match answer.recv_timeout(timeout) {
        Ok(result) => result,
        Err(RecvTimeoutError::Timeout) => {
            forget(generation);
            UiaResult::Nothing(format!("no answer within {} ms", timeout.as_millis()))
        }
        Err(RecvTimeoutError::Disconnected) => {
            forget(generation);
            UiaResult::Nothing("UI Automation worker stopped".into())
        }
    }
}

/// The running worker, started (and waited for) if there is none.
fn worker() -> Option<(u64, Sender<Request>)> {
    static GENERATION: Mutex<u64> = Mutex::new(0);
    let mut slot = WORKER.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(worker) = slot.as_ref() {
        return Some(worker.clone());
    }
    let (requests, inbox) = mpsc::channel();
    let (ready, started) = mpsc::sync_channel(1);
    if let Err(e) = thread::Builder::new()
        .name("selection-uia".into())
        .spawn(move || run(inbox, ready))
    {
        warn!("[selection] could not start the UI Automation thread: {e}");
        return None;
    }
    let starting = std::time::Instant::now();
    match started.recv_timeout(START_TIMEOUT) {
        Ok(true) => debug!(
            "[selection] UI Automation ready in {} ms",
            starting.elapsed().as_millis()
        ),
        Ok(false) => return None,
        Err(_) => {
            warn!("[selection] UI Automation did not start in {START_TIMEOUT:?}");
            return None;
        }
    }
    let mut generation = GENERATION.lock().unwrap_or_else(|e| e.into_inner());
    *generation += 1;
    *slot = Some((*generation, requests));
    slot.clone()
}

fn forget(generation: u64) {
    let mut slot = WORKER.lock().unwrap_or_else(|e| e.into_inner());
    if slot.as_ref().map(|(g, _)| *g) == Some(generation) {
        *slot = None;
    }
}

fn run(inbox: Receiver<Request>, ready: SyncSender<bool>) {
    // SAFETY: COM is initialized once on this thread, which owns no windows,
    // and uninitialized below after every COM object is dropped.
    if let Err(e) = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok() {
        warn!("[selection] COM initialization failed: {e}");
        let _ = ready.send(false);
        return;
    }
    // SAFETY: COM is initialized on this thread.
    match unsafe { create_automation() } {
        Ok(automation) => {
            let _ = ready.send(true);
            for request in inbox.iter() {
                // SAFETY: `automation` was created on this thread.
                let result = unsafe { selection(&automation, &request.target) };
                let _ = request.reply.send(result);
            }
        }
        Err(e) => {
            warn!("[selection] could not create UI Automation: {e}");
            let _ = ready.send(false);
        }
    }
    // SAFETY: balances CoInitializeEx above; nothing COM is alive here.
    unsafe { CoUninitialize() };
}

pub(crate) unsafe fn create_automation() -> windows::core::Result<IUIAutomation> {
    let automation: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
    if let Ok(automation) = automation.cast::<IUIAutomation2>() {
        let _ = automation.SetConnectionTimeout(UIA_PROVIDER_TIMEOUT_MS);
        let _ = automation.SetTransactionTimeout(UIA_PROVIDER_TIMEOUT_MS);
    }
    Ok(automation)
}

unsafe fn selection(automation: &IUIAutomation, target: &Target) -> UiaResult {
    let element = match target {
        Target::Focused => automation.GetFocusedElement(),
        #[cfg(test)]
        Target::Window(hwnd) => {
            automation.ElementFromHandle(windows::Win32::Foundation::HWND(*hwnd as *mut _))
        }
    };
    match element {
        Ok(element) => selected_text(&element)
            .unwrap_or_else(|e| UiaResult::Nothing(format!("UI Automation failed: {e}"))),
        Err(e) => UiaResult::Nothing(format!("no focused element: {e}")),
    }
}

/// The element's selected text through its text pattern; several ranges
/// (a multiple selection) are joined with newlines.
unsafe fn selected_text(element: &IUIAutomationElement) -> windows::core::Result<UiaResult> {
    let Ok(pattern) = element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
    else {
        // Which element has focus, for the log (no page text).
        let kind = element.CurrentControlType().map(|t| t.0).unwrap_or(-1);
        let class = element
            .CurrentClassName()
            .map(|c| c.to_string())
            .unwrap_or_default();
        return Ok(UiaResult::Nothing(format!(
            "no text pattern (type {kind}, class {class:?})"
        )));
    };
    let ranges = pattern.GetSelection()?;
    let mut parts = Vec::new();
    for i in 0..ranges.Length()? {
        parts.push(ranges.GetElement(i)?.GetText(-1)?.to_string());
    }
    let text = parts.join("\n");
    Ok(if text.trim().is_empty() {
        UiaResult::NoSelection
    } else {
        UiaResult::Text(text)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{mpsc, Mutex};
    use std::thread;
    use std::time::Instant;
    use windows::core::w;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, PostThreadMessageW,
        SendMessageW, TranslateMessage, ES_MULTILINE, MSG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_QUIT,
        WS_POPUP,
    };

    /// Edit control message (`Win32_UI_Controls`, not a feature we enable).
    const EM_SETSEL: u32 = 0x00B1;

    /// The tests share the UIA worker; one of them hangs it on purpose.
    static SERIAL: Mutex<()> = Mutex::new(());

    const TEXT: &str = "First sentence here. Second sentence is selected. Third one.";
    const SELECTED: &str = "Second sentence is selected.";

    /// A hidden (never shown, never focused) Edit control on its own thread,
    /// with `SELECTED` selected. With `pump` the thread serves window
    /// messages, as a live app does; without it the thread sleeps for
    /// `stall`, as a hung app does, then pumps.
    struct HiddenEdit {
        hwnd: isize,
        thread_id: u32,
        thread: Option<thread::JoinHandle<()>>,
    }

    impl HiddenEdit {
        fn open(stall: Duration) -> Self {
            Self::open_selecting(stall, true)
        }

        fn open_selecting(stall: Duration, select: bool) -> Self {
            let (tx, rx) = mpsc::channel();
            let thread = thread::spawn(move || unsafe {
                let hwnd = CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("EDIT"),
                    windows::core::PCWSTR(
                        TEXT.encode_utf16()
                            .chain(Some(0))
                            .collect::<Vec<u16>>()
                            .as_ptr(),
                    ),
                    WS_POPUP | WINDOW_STYLE(ES_MULTILINE as u32),
                    -32000,
                    -32000,
                    400,
                    100,
                    None,
                    None,
                    None,
                    None,
                )
                .expect("create hidden edit");
                let (start, end) = match select {
                    true => {
                        let start = TEXT.find(SELECTED).unwrap();
                        (start, start + SELECTED.len())
                    }
                    false => (5, 5),
                };
                SendMessageW(
                    hwnd,
                    EM_SETSEL,
                    Some(WPARAM(start)),
                    Some(LPARAM(end as isize)),
                );
                tx.send((hwnd.0 as isize, GetCurrentThreadId())).unwrap();
                thread::sleep(stall);
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = DestroyWindow(hwnd);
            });
            let (hwnd, thread_id) = rx.recv().unwrap();
            Self {
                hwnd,
                thread_id,
                thread: Some(thread),
            }
        }
    }

    impl Drop for HiddenEdit {
        fn drop(&mut self) {
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    #[test]
    fn reads_the_selection_of_a_hidden_edit_control() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let edit = HiddenEdit::open(Duration::ZERO);
        // Generous for a loaded machine; the timings are printed.
        let started = Instant::now();
        let first = window_selection(edit.hwnd, Duration::from_secs(2));
        let first_ms = started.elapsed().as_secs_f64() * 1000.0;
        let started = Instant::now();
        let warm = window_selection(edit.hwnd, Duration::from_secs(2));
        let warm_ms = started.elapsed().as_secs_f64() * 1000.0;
        println!("uia: first call {first_ms:.1} ms, warm call {warm_ms:.1} ms");
        assert_eq!(first, UiaResult::Text(SELECTED.to_string()));
        assert_eq!(warm, UiaResult::Text(SELECTED.to_string()));
    }

    /// A text pattern with nothing selected is reported apart from no text
    /// pattern at all: line-copying editors aren't probed then.
    #[test]
    fn an_empty_selection_is_reported_as_no_selection() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let edit = HiddenEdit::open_selecting(Duration::ZERO, false);
        let result = window_selection(edit.hwnd, Duration::from_secs(2));
        assert_eq!(result, UiaResult::NoSelection);
    }

    #[test]
    fn a_provider_that_does_not_answer_times_out_and_the_next_call_works() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let hung = HiddenEdit::open(Duration::from_millis(1500));
        let started = Instant::now();
        let result = window_selection(hung.hwnd, TIMEOUT);
        let elapsed = started.elapsed();
        println!("uia: hung provider gave up after {elapsed:?}: {result:?}");
        assert!(matches!(result, UiaResult::Nothing(_)), "{result:?}");
        assert!(elapsed < Duration::from_millis(400), "{elapsed:?}");

        let live = HiddenEdit::open(Duration::ZERO);
        let result = window_selection(live.hwnd, Duration::from_secs(2));
        assert_eq!(result, UiaResult::Text(SELECTED.to_string()));
    }
}
