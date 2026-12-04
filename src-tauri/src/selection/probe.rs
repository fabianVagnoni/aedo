//! The clipboard probe: the selection through Ctrl+C, for apps whose
//! selection UI Automation can't read. Never used in terminals.

use std::thread;
use std::time::{Duration, Instant};

use log::{error, warn};

use super::Selection;

/// How long the probe waits for the app to copy.
pub(super) const WAIT: Duration = Duration::from_millis(150);

/// The clipboard as the probe and the dictation paste
/// (`clipboard_privacy`) use it, so both can run on a fake. Every write
/// carries the clipboard history, cloud clipboard and clipboard-monitor
/// opt-out markers; there is no plain write.
pub(crate) trait Clipboard {
    type Snapshot;
    /// Saves everything on the clipboard.
    fn snapshot(&mut self) -> Result<Self::Snapshot, String>;
    /// Puts a snapshot back, replacing what is there, with the opt-out
    /// markers.
    fn restore(&mut self, snapshot: Self::Snapshot) -> Result<(), String>;
    /// Replaces the clipboard with `text`, with the opt-out markers: kept out
    /// of clipboard history and cloud sync, and skipped by clipboard monitors.
    fn write_private(&mut self, text: &str) -> Result<(), String>;
    /// The clipboard sequence number, which changes with every write.
    fn sequence(&mut self) -> u32;
    /// The clipboard's text, if any; `Err` while another app holds it open.
    fn read_text(&mut self) -> Result<Option<String>, String>;
    /// Whether the cloud clipboard (roaming to the user's other devices) is
    /// on. The probe never runs then: the app's copy would be uploaded.
    fn roaming_enabled(&mut self) -> bool;
    /// Removes `text`, copied by the probe at or after `since`, from the
    /// clipboard history, best effort and in the background.
    fn forget_from_history(&mut self, since: std::time::SystemTime, text: &str);
}

/// The text the probe writes before Ctrl+C: if it is still there afterwards,
/// the app copied nothing.
pub(super) fn sentinel() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    format!("__LV_SELECTION_PROBE_{ms}__")
}

/// Snapshot the clipboard, write the sentinel, send Ctrl+C (`send_copy`),
/// wait up to `wait` for the app to copy, read, then restore the snapshot.
/// The snapshot goes back by a drop guard, so the sentinel never stays on
/// the clipboard, whatever fails (or panics) after it is written.
pub(super) fn probe<C: Clipboard>(
    clipboard: &mut C,
    send_copy: impl FnOnce() -> Result<(), String>,
    wait: Duration,
) -> Selection {
    // Declared first, so it is released after the restore below.
    let _clipboard = super::clipboard_lock();
    let snapshot = match clipboard.snapshot() {
        Ok(snapshot) => snapshot,
        Err(e) => {
            warn!("[selection] probe skipped, clipboard unavailable: {e}");
            return Selection::Unsupported;
        }
    };
    let guard = RestoreOnDrop::new(clipboard, snapshot);
    let clipboard = &mut *guard.clipboard;

    let sentinel = sentinel();
    if let Err(e) = clipboard.write_private(&sentinel) {
        warn!("[selection] probe could not write the clipboard: {e}");
        return Selection::Unsupported;
    }
    let written = clipboard.sequence();
    if let Err(e) = send_copy() {
        warn!("[selection] probe could not send Ctrl+C: {e}");
        return Selection::Unsupported;
    }

    // Poll the sequence number, not the contents: holding the clipboard
    // open would make the app's copy fail.
    let deadline = Instant::now() + wait;
    loop {
        if clipboard.sequence() != written {
            match clipboard.read_text() {
                Ok(Some(text)) if text != sentinel && !text.trim().is_empty() => {
                    return Selection::Text(text);
                }
                Ok(_) => return Selection::Empty,
                // The app is still writing, or a clipboard viewer is reading.
                Err(_) => {}
            }
        }
        if Instant::now() >= deadline {
            return Selection::Empty;
        }
        thread::sleep(POLL);
    }
}

/// How often the probe checks whether the app has copied.
const POLL: Duration = Duration::from_millis(5);

/// Puts the snapshot back when the probe (or the dictation paste) ends, on
/// every path.
pub(crate) struct RestoreOnDrop<'a, C: Clipboard> {
    pub(crate) clipboard: &'a mut C,
    snapshot: Option<C::Snapshot>,
}

impl<'a, C: Clipboard> RestoreOnDrop<'a, C> {
    pub(crate) fn new(clipboard: &'a mut C, snapshot: C::Snapshot) -> Self {
        Self {
            clipboard,
            snapshot: Some(snapshot),
        }
    }
}

impl<C: Clipboard> Drop for RestoreOnDrop<'_, C> {
    fn drop(&mut self) {
        if let Some(snapshot) = self.snapshot.take() {
            if let Err(e) = self.clipboard.restore(snapshot) {
                error!("[clipboard] could not restore the user's clipboard: {e}");
            }
        }
    }
}

/// The system clipboard. Opening it is retried while another app holds it.
#[cfg(windows)]
pub(crate) struct WinClipboard {
    /// Called before the snapshot: `paste_tx`'s `flush_pending`, which
    /// settles a reliable paste still holding the clipboard, so the snapshot
    /// is the user's content, not a transcript promise. Passed in rather than
    /// called here because it reaches Tauri, whose dialogs need a manifest
    /// that test executables lack; the on-device test passes a no-op (a paste
    /// is only ever pending in the app's process).
    pub settle_paste: fn(),
}

#[cfg(windows)]
mod win {
    use std::thread;
    use std::time::Duration;

    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
        OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows::Win32::System::Ole::CF_UNICODETEXT;

    use super::{Clipboard, WinClipboard};
    use crate::paste_tx::windows::{
        publish_history_exclusion, snapshot_clipboard, write_snapshot, ClipboardSnapshot,
    };

    const RETRY: Duration = Duration::from_millis(5);
    /// Opening the clipboard for the snapshot and the sentinel: 50 ms.
    const OPEN_ATTEMPTS: u32 = 10;
    /// Putting the user's clipboard back matters more: 500 ms.
    const RESTORE_ATTEMPTS: u32 = 100;

    fn retry<T>(attempts: u32, mut f: impl FnMut() -> Result<T, String>) -> Result<T, String> {
        let mut last = Err("no attempt".to_string());
        for attempt in 0..attempts {
            if attempt > 0 {
                thread::sleep(RETRY);
            }
            last = f();
            if last.is_ok() {
                break;
            }
        }
        last
    }

    impl Clipboard for WinClipboard {
        type Snapshot = ClipboardSnapshot;

        fn snapshot(&mut self) -> Result<ClipboardSnapshot, String> {
            (self.settle_paste)();
            let snapshot = ClipboardSnapshot::default();
            // SAFETY: opens and closes the clipboard; `snapshot` outlives it.
            retry(OPEN_ATTEMPTS, || unsafe {
                snapshot_clipboard(HWND::default(), &snapshot)
            })?;
            Ok(snapshot)
        }

        /// Puts the user's content back with the opt-out markers, so the
        /// restore isn't recorded in history or uploaded as a new copy. The
        /// retries are quiet; the probe logs a final failure once.
        fn restore(&mut self, snapshot: ClipboardSnapshot) -> Result<(), String> {
            retry(RESTORE_ATTEMPTS, || unsafe {
                OpenClipboard(None).map_err(|e| format!("OpenClipboard failed: {e}"))
            })?;
            // SAFETY: the clipboard is open; the markers go last so they
            // replace any the snapshot carried.
            unsafe {
                write_snapshot(&snapshot);
                publish_history_exclusion();
                let _ = CloseClipboard();
            }
            Ok(())
        }

        fn write_private(&mut self, text: &str) -> Result<(), String> {
            retry(OPEN_ATTEMPTS, || unsafe {
                OpenClipboard(None).map_err(|e| format!("OpenClipboard failed: {e}"))
            })?;
            // SAFETY: the clipboard is open; it is closed on every path below.
            let written = unsafe { write_text(text) };
            // SAFETY: we opened the clipboard above.
            let _ = unsafe { CloseClipboard() };
            written
        }

        fn sequence(&mut self) -> u32 {
            // SAFETY: no arguments.
            unsafe { GetClipboardSequenceNumber() }
        }

        fn roaming_enabled(&mut self) -> bool {
            crate::selection::history::cloud_clipboard_enabled()
        }

        fn forget_from_history(&mut self, since: std::time::SystemTime, text: &str) {
            crate::selection::history::forget_in_background(since, text.to_string());
        }

        fn read_text(&mut self) -> Result<Option<String>, String> {
            // SAFETY: opens the clipboard and closes it on every path.
            unsafe {
                OpenClipboard(None).map_err(|e| format!("OpenClipboard failed: {e}"))?;
                let text = read_open_text();
                let _ = CloseClipboard();
                Ok(text)
            }
        }
    }

    /// Empties the open clipboard and puts `text` on it, out of clipboard
    /// history and cloud sync.
    unsafe fn write_text(text: &str) -> Result<(), String> {
        EmptyClipboard().map_err(|e| format!("EmptyClipboard failed: {e}"))?;
        publish_history_exclusion();
        let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
        let hg = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2)
            .map_err(|e| format!("GlobalAlloc failed: {e}"))?;
        let ptr = GlobalLock(hg) as *mut u16;
        if ptr.is_null() {
            let _ = GlobalFree(Some(hg));
            return Err("GlobalLock failed".to_string());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        let _ = GlobalUnlock(hg);
        // SetClipboardData takes ownership of the memory on success.
        if let Err(e) = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(hg.0))) {
            let _ = GlobalFree(Some(hg));
            return Err(format!("SetClipboardData failed: {e}"));
        }
        Ok(())
    }

    /// The open clipboard's Unicode text, up to its terminating NUL.
    unsafe fn read_open_text() -> Option<String> {
        let handle = GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?;
        let hg = HGLOBAL(handle.0);
        let units = GlobalSize(hg) / 2;
        let ptr = GlobalLock(hg) as *const u16;
        if ptr.is_null() {
            return None;
        }
        let wide = std::slice::from_raw_parts(ptr, units);
        let len = wide.iter().position(|&c| c == 0).unwrap_or(units);
        let text = String::from_utf16_lossy(&wide[..len]);
        let _ = GlobalUnlock(hg);
        Some(text)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A clipboard: its text plus other formats, by name.
    #[derive(Debug, Clone, Default, PartialEq, Eq)]
    pub struct Contents {
        pub text: Option<String>,
        pub other: Vec<String>,
    }

    #[derive(Debug, Default)]
    pub struct FakeState {
        pub contents: Contents,
        pub sequence: u32,
        pub snapshots: u32,
        pub restores: u32,
        pub private_writes: Vec<String>,
        pub fail_snapshot: bool,
        pub fail_sentinel: bool,
        /// Reads that fail as if another app held the clipboard open.
        pub busy_reads: u32,
        pub roaming: bool,
        /// The texts `forget_from_history` was asked to remove.
        pub forgotten: Vec<String>,
        /// Whether what is on the clipboard carries the history, cloud and
        /// monitor opt-out markers: set by every write through the trait,
        /// cleared by an app's own copy.
        pub marked: bool,
        /// Whether the clipboard lock was held at each write through the
        /// trait (`write_private`, `restore`).
        pub locked_writes: Vec<bool>,
    }

    impl FakeState {
        /// The app copying `text`, as Ctrl+C makes it do.
        pub fn copy(&mut self, text: &str) {
            self.contents = Contents {
                text: Some(text.to_string()),
                other: vec!["Rich Text Format".into()],
            };
            self.sequence += 1;
            self.marked = false;
        }
    }

    /// Whether someone holds the clipboard lock right now.
    pub fn lock_held() -> bool {
        crate::selection::CLIPBOARD_LOCK.try_lock().is_err()
    }

    #[derive(Clone, Default)]
    pub struct FakeClipboard(pub Rc<RefCell<FakeState>>);

    impl FakeClipboard {
        /// A clipboard holding the user's text and an image.
        pub fn with_user_content() -> Self {
            let fake = Self::default();
            fake.0.borrow_mut().contents = user_content();
            fake
        }
    }

    pub fn user_content() -> Contents {
        Contents {
            text: Some("the user's clipboard".into()),
            other: vec!["PNG".into(), "CF_BITMAP".into()],
        }
    }

    impl Clipboard for FakeClipboard {
        type Snapshot = Contents;

        fn snapshot(&mut self) -> Result<Contents, String> {
            let mut state = self.0.borrow_mut();
            if state.fail_snapshot {
                return Err("clipboard busy".into());
            }
            state.snapshots += 1;
            Ok(state.contents.clone())
        }

        fn restore(&mut self, snapshot: Contents) -> Result<(), String> {
            let mut state = self.0.borrow_mut();
            state.marked = true;
            state.locked_writes.push(lock_held());
            state.contents = snapshot;
            state.sequence += 1;
            state.restores += 1;
            Ok(())
        }

        fn write_private(&mut self, text: &str) -> Result<(), String> {
            let mut state = self.0.borrow_mut();
            // A failed write may already have emptied the clipboard.
            state.contents = Contents::default();
            state.sequence += 1;
            if state.fail_sentinel {
                return Err("SetClipboardData failed".into());
            }
            state.marked = true;
            state.locked_writes.push(lock_held());
            state.contents.text = Some(text.to_string());
            state.private_writes.push(text.to_string());
            Ok(())
        }

        fn sequence(&mut self) -> u32 {
            self.0.borrow().sequence
        }

        fn read_text(&mut self) -> Result<Option<String>, String> {
            let mut state = self.0.borrow_mut();
            if state.busy_reads > 0 {
                state.busy_reads -= 1;
                return Err("clipboard busy".into());
            }
            Ok(state.contents.text.clone())
        }

        fn roaming_enabled(&mut self) -> bool {
            self.0.borrow().roaming
        }

        fn forget_from_history(&mut self, _since: std::time::SystemTime, text: &str) {
            self.0.borrow_mut().forgotten.push(text.to_string());
        }
    }

    const SHORT: Duration = Duration::from_millis(30);

    #[test]
    fn the_sentinel_has_the_documented_shape() {
        let sentinel = sentinel();
        assert!(sentinel.starts_with("__LV_SELECTION_PROBE_"), "{sentinel}");
        assert!(sentinel.ends_with("__"), "{sentinel}");
        let ms = &sentinel["__LV_SELECTION_PROBE_".len()..sentinel.len() - 2];
        assert!(ms.parse::<u128>().unwrap() > 0, "{sentinel}");
    }

    #[test]
    fn copied_text_is_the_selection_and_the_clipboard_is_restored() {
        let mut clipboard = FakeClipboard::with_user_content();
        let app = clipboard.0.clone();
        let selection = probe(
            &mut clipboard,
            || {
                app.borrow_mut().copy("Selected words.");
                Ok(())
            },
            WAIT,
        );
        assert_eq!(selection, Selection::Text("Selected words.".into()));
        let state = clipboard.0.borrow();
        assert_eq!(state.contents, user_content());
        assert_eq!(state.private_writes.len(), 1);
        assert_eq!(state.restores, 1);
    }

    #[test]
    fn an_unchanged_sentinel_means_nothing_is_selected() {
        let mut clipboard = FakeClipboard::with_user_content();
        let selection = probe(&mut clipboard, || Ok(()), SHORT);
        assert_eq!(selection, Selection::Empty);
        assert_eq!(clipboard.0.borrow().contents, user_content());
    }

    #[test]
    fn blank_copied_text_means_nothing_is_selected() {
        let mut clipboard = FakeClipboard::with_user_content();
        let app = clipboard.0.clone();
        let selection = probe(
            &mut clipboard,
            || {
                app.borrow_mut().copy(" \r\n\t");
                Ok(())
            },
            SHORT,
        );
        assert_eq!(selection, Selection::Empty);
        assert_eq!(clipboard.0.borrow().contents, user_content());
    }

    #[test]
    fn an_empty_clipboard_is_restored_empty() {
        let mut clipboard = FakeClipboard::default();
        let app = clipboard.0.clone();
        let selection = probe(
            &mut clipboard,
            || {
                app.borrow_mut().copy("Words.");
                Ok(())
            },
            WAIT,
        );
        assert_eq!(selection, Selection::Text("Words.".into()));
        assert_eq!(clipboard.0.borrow().contents, Contents::default());
    }

    #[test]
    fn a_busy_clipboard_is_read_again() {
        let mut clipboard = FakeClipboard::with_user_content();
        let app = clipboard.0.clone();
        let selection = probe(
            &mut clipboard,
            || {
                let mut app = app.borrow_mut();
                app.copy("Late words.");
                app.busy_reads = 3;
                Ok(())
            },
            WAIT,
        );
        assert_eq!(selection, Selection::Text("Late words.".into()));
        assert_eq!(clipboard.0.borrow().contents, user_content());
    }

    #[test]
    fn a_failed_copy_restores_the_clipboard() {
        let mut clipboard = FakeClipboard::with_user_content();
        let selection = probe(&mut clipboard, || Err("SendInput failed".into()), WAIT);
        assert_eq!(selection, Selection::Unsupported);
        assert_eq!(clipboard.0.borrow().contents, user_content());
    }

    #[test]
    fn a_failed_sentinel_write_restores_the_clipboard_and_sends_no_copy() {
        let mut clipboard = FakeClipboard::with_user_content();
        clipboard.0.borrow_mut().fail_sentinel = true;
        let mut copied = false;
        let selection = probe(
            &mut clipboard,
            || {
                copied = true;
                Ok(())
            },
            WAIT,
        );
        assert_eq!(selection, Selection::Unsupported);
        assert!(!copied);
        assert_eq!(clipboard.0.borrow().contents, user_content());
    }

    #[test]
    fn without_a_snapshot_the_clipboard_is_left_alone() {
        let mut clipboard = FakeClipboard::with_user_content();
        clipboard.0.borrow_mut().fail_snapshot = true;
        let mut copied = false;
        let selection = probe(
            &mut clipboard,
            || {
                copied = true;
                Ok(())
            },
            WAIT,
        );
        assert_eq!(selection, Selection::Unsupported);
        assert!(!copied);
        let state = clipboard.0.borrow();
        assert_eq!(state.contents, user_content());
        assert!(state.private_writes.is_empty());
        assert_eq!(state.restores, 0);
    }

    /// Review fix: a dictation paste (`paste_tx::windows::run`) and the
    /// probe take the same lock, so they can't interleave on the clipboard.
    #[test]
    fn the_probe_holds_the_clipboard_lock_throughout() {
        let mut clipboard = FakeClipboard::with_user_content();
        let app = clipboard.0.clone();
        let mut held_during_copy = false;
        probe(
            &mut clipboard,
            || {
                held_during_copy = crate::selection::CLIPBOARD_LOCK.try_lock().is_err();
                app.borrow_mut().copy("words");
                Ok(())
            },
            WAIT,
        );
        assert!(held_during_copy);
    }

    #[test]
    fn a_panic_during_the_copy_still_restores_the_clipboard() {
        let mut clipboard = FakeClipboard::with_user_content();
        let state = clipboard.0.clone();
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            probe(&mut clipboard, || panic!("input thread died"), WAIT)
        }));
        assert!(panicked.is_err());
        assert_eq!(state.borrow().contents, user_content());
    }
}
