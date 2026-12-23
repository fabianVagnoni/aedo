//! The edit watch's reading side (Windows): a thread of its own per watch, with its own COM
//! apartment (multithreaded) and `CUIAutomation8`, UIA's timeouts at 1 s as for capture. One
//! watch runs at a time: starting one ends the one before at its next read.
//!
//! Each read takes the focused field's first selection range: 2,000 characters before the caret
//! and 2,000 after at the first read (where the paste must end), the same span as one text from
//! then on. Only fields with UI Automation's text pattern are watched; a field that gives its
//! value alone doesn't say where the caret is.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use log::{info, warn};
use windows::core::BSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::{
    IUIAutomation, IUIAutomationElement, IUIAutomationTextPattern, IUIAutomationTextRange,
    TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start, TextUnit_Character,
    UIA_TextPatternId,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::super::capture::window_key;
use super::{Correction, Watch, MAX_PASTE_CHARS};

/// When the first read happens after the paste: the app has drawn it by then.
const FIRST_READ: Duration = Duration::from_millis(300);
/// Time between reads.
const EVERY: Duration = Duration::from_millis(500);
/// How long a paste is watched.
const WATCH_FOR: Duration = Duration::from_secs(60);
/// Characters read on each side of the caret.
const CONTEXT_CHARS: i32 = 2_000;
/// Characters kept from one read.
const MAX_READ_CHARS: usize = 4_000;

/// The latest watch's number; an older watch ends at its next read.
static LATEST: AtomicU64 = AtomicU64::new(0);

/// A control the tests watch in place of the focused field, skipping the window and focus
/// checks (0: the focused field).
#[cfg(test)]
pub(super) static TEST_FIELD: std::sync::atomic::AtomicIsize =
    std::sync::atomic::AtomicIsize::new(0);
/// How the last watch ended: its reason and reads (tests only).
#[cfg(test)]
pub(super) static LAST_ENDED: std::sync::Mutex<Option<(&'static str, usize)>> =
    std::sync::Mutex::new(None);
/// Short timings for the tests: the first read at 50 ms, then every 100 ms for 3 s.
#[cfg(test)]
pub(super) static TEST_FAST: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

struct Timing {
    first: Duration,
    every: Duration,
    watch_for: Duration,
}

fn timing() -> Timing {
    #[cfg(test)]
    if TEST_FAST.load(Ordering::SeqCst) {
        return Timing {
            first: Duration::from_millis(50),
            every: Duration::from_millis(100),
            watch_for: Duration::from_secs(3),
        };
    }
    Timing {
        first: FIRST_READ,
        every: EVERY,
        watch_for: WATCH_FOR,
    }
}

/// Watches the field `pasted` was just typed into, in the window with capture's key `window`,
/// and hands what the person corrected to `on_done` on the watch's thread. `still_on` is checked
/// at every read and before `on_done`: when it fails, the watch ends and teaches nothing. Never
/// waits.
pub(crate) fn start(
    pasted: String,
    window: u64,
    still_on: Box<dyn Fn() -> bool + Send>,
    on_done: Box<dyn FnOnce(Vec<Correction>) + Send>,
) {
    if pasted.trim().is_empty() || pasted.chars().count() > MAX_PASTE_CHARS {
        return;
    }
    let id = LATEST.fetch_add(1, Ordering::SeqCst) + 1;
    let spawned = thread::Builder::new()
        .name("vocabulary-edits".into())
        .spawn(move || run(id, &pasted, window, &*still_on, on_done));
    if let Err(e) = spawned {
        warn!("[vocabulary] the edit watch thread did not start: {e}");
    }
}

/// How a watch ended, for the log: counts and a fixed reason.
struct Ended {
    corrections: Vec<Correction>,
    reads: usize,
    reason: &'static str,
}

impl Ended {
    fn early(reads: usize, reason: &'static str) -> Self {
        Self {
            corrections: Vec::new(),
            reads,
            reason,
        }
    }
}

fn run(
    id: u64,
    pasted: &str,
    window: u64,
    still_on: &dyn Fn() -> bool,
    on_done: Box<dyn FnOnce(Vec<Correction>) + Send>,
) {
    let started = Instant::now();
    // SAFETY: COM is initialized once on this thread, which owns no windows, and uninitialized
    // below after every COM object is dropped.
    if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .is_err()
    {
        warn!("[vocabulary] COM initialization failed; no edit watch");
        return;
    }
    let ended = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: COM is initialized on this thread; the client lives only in this closure.
        let automation = unsafe { crate::selection::uia::create_automation() }.ok()?;
        Some(unsafe { watch(&automation, id, pasted, window, still_on) })
    }));
    // SAFETY: balances CoInitializeEx above; nothing COM is alive here.
    unsafe { CoUninitialize() };
    let ended = match ended {
        Ok(Some(ended)) => ended,
        Ok(None) => {
            warn!("[vocabulary] could not create UI Automation; no edit watch");
            return;
        }
        Err(_) => {
            warn!("[vocabulary] the edit watch panicked; nothing learned");
            return;
        }
    };
    #[cfg(test)]
    {
        *LAST_ENDED.lock().unwrap_or_else(|p| p.into_inner()) = Some((ended.reason, ended.reads));
    }
    info!(
        "[vocabulary] edit watch ended ({}) after {} reads, {} ms: {} corrections",
        ended.reason,
        ended.reads,
        started.elapsed().as_millis(),
        ended.corrections.len()
    );
    if !ended.corrections.is_empty()
        && still_on()
        && catch_unwind(AssertUnwindSafe(|| on_done(ended.corrections))).is_err()
    {
        warn!("[vocabulary] learning from edits panicked");
    }
}

/// Reads the field until the watch ends (see the module docs).
unsafe fn watch(
    automation: &IUIAutomation,
    id: u64,
    pasted: &str,
    window: u64,
    still_on: &dyn Fn() -> bool,
) -> Ended {
    let timing = timing();
    thread::sleep(timing.first);
    let Some((hwnd, field)) = target(automation, window) else {
        return Ended::early(0, "not the dictation's window");
    };
    // An unknown answer counts as a password: nothing is read then.
    if field.CurrentIsPassword().map_or(true, |p| p.as_bool()) {
        return Ended::early(0, "password field");
    }
    let Some((before, after)) = read_split(&field) else {
        return Ended::early(1, "no caret to read");
    };
    let watch = Watch::start(pasted, &before, &after);
    // The field's text goes now; the watch keeps the paste's surroundings only.
    drop((before, after));
    let Some(mut watch) = watch else {
        return Ended::early(1, "paste not found");
    };
    let started = Instant::now();
    let mut reads = 1;
    let reason = loop {
        thread::sleep(timing.every);
        if LATEST.load(Ordering::SeqCst) != id {
            break "next dictation";
        }
        if !still_on() {
            return Ended::early(reads, "switched off");
        }
        if started.elapsed() >= timing.watch_for {
            break "time";
        }
        if !still_focused(automation, hwnd, &field) {
            break "focus left";
        }
        reads += 1;
        let Some(text) = read_around(&field) else {
            break "field unreadable";
        };
        if !watch.read(&text) {
            break "paste gone";
        }
    };
    Ended {
        corrections: watch.corrections(),
        reads,
        reason,
    }
}

/// The foreground window and its focused field, when the window is the one the dictation was
/// captured in and the field is the window's own.
unsafe fn target(automation: &IUIAutomation, window: u64) -> Option<(HWND, IUIAutomationElement)> {
    #[cfg(test)]
    {
        let field = TEST_FIELD.load(Ordering::SeqCst);
        if field != 0 {
            let hwnd = HWND(field as *mut _);
            return Some((hwnd, automation.ElementFromHandle(hwnd).ok()?));
        }
    }
    let hwnd = GetForegroundWindow();
    if hwnd.is_invalid() {
        return None;
    }
    let exe = crate::selection::windows_desktop::exe_name(hwnd).filter(|exe| !exe.is_empty())?;
    if window_key(hwnd.0 as usize, &exe) != window {
        return None;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    let field = automation.GetFocusedElement().ok()?;
    let own = field
        .CurrentProcessId()
        .is_ok_and(|id| id as u32 == pid && pid != 0);
    own.then_some((hwnd, field))
}

/// Whether `field` still has the focus, in the window `hwnd` still in front.
unsafe fn still_focused(
    automation: &IUIAutomation,
    hwnd: HWND,
    field: &IUIAutomationElement,
) -> bool {
    #[cfg(test)]
    if TEST_FIELD.load(Ordering::SeqCst) != 0 {
        return true;
    }
    if GetForegroundWindow() != hwnd {
        return false;
    }
    let Ok(focused) = automation.GetFocusedElement() else {
        return false;
    };
    automation
        .CompareElements(field, &focused)
        .is_ok_and(|same| same.as_bool())
}

/// The field's caret: its first selection range, when it is empty. A selection isn't where a
/// paste ends.
unsafe fn caret(field: &IUIAutomationElement) -> Option<IUIAutomationTextRange> {
    let pattern = field
        .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
        .ok()?;
    let ranges = pattern.GetSelection().ok()?;
    if ranges.Length().ok()? < 1 {
        return None;
    }
    ranges.GetElement(0).ok()
}

/// The text before and after an empty selection, 2,000 characters each.
unsafe fn read_split(field: &IUIAutomationElement) -> Option<(String, String)> {
    let caret = caret(field)?;
    if !caret.GetText(1).ok()?.is_empty() {
        return None;
    }
    let before = caret.Clone().ok()?;
    let _ = before.MoveEndpointByUnit(
        TextPatternRangeEndpoint_Start,
        TextUnit_Character,
        -CONTEXT_CHARS,
    );
    let after = caret.Clone().ok()?;
    let _ = after.MoveEndpointByUnit(
        TextPatternRangeEndpoint_End,
        TextUnit_Character,
        CONTEXT_CHARS,
    );
    Some((text_of(&before)?, text_of(&after)?))
}

/// The text from 2,000 characters before the selection to 2,000 after it.
unsafe fn read_around(field: &IUIAutomationElement) -> Option<String> {
    let range = caret(field)?.Clone().ok()?;
    let _ = range.MoveEndpointByUnit(
        TextPatternRangeEndpoint_Start,
        TextUnit_Character,
        -CONTEXT_CHARS,
    );
    let _ = range.MoveEndpointByUnit(
        TextPatternRangeEndpoint_End,
        TextUnit_Character,
        CONTEXT_CHARS,
    );
    text_of(&range)
}

unsafe fn text_of(range: &IUIAutomationTextRange) -> Option<String> {
    let text: BSTR = range.GetText(MAX_READ_CHARS as i32 * 2).ok()?;
    let wide: &[u16] = &text;
    Some(
        String::from_utf16_lossy(&wide[..wide.len().min(MAX_READ_CHARS * 2)])
            .chars()
            .take(MAX_READ_CHARS)
            .collect(),
    )
}

#[cfg(test)]
mod tests;
