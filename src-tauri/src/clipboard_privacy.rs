//! The dictation paste through the clipboard, kept private on Windows.
//!
//! Upstream's clipboard paste (`clipboard::paste_via_clipboard`) writes the
//! transcript and then the user's old text as plain text: both land in Win+V
//! history, roam to the cloud clipboard and reach clipboard monitors, and the
//! read-aloud probe could interleave with it. On Windows the paste comes here
//! instead: under the clipboard lock the probe also takes, it snapshots the
//! clipboard (every format the probe keeps), writes the transcript with the
//! history, cloud and monitor opt-out markers, sends the paste chord and puts
//! the snapshot back with the same markers. If the snapshot fails (another
//! app holds the clipboard open), the clipboard is left alone and the
//! transcript is typed instead. It reuses the probe's clipboard
//! (`selection::probe::Clipboard`) and reliable paste's snapshot. See
//! `docs/architecture.md` ("Selection", "One user of the clipboard at a time").

#![cfg_attr(not(windows), allow(dead_code))]

use std::thread;
use std::time::Duration;

use log::warn;

use crate::selection::probe::{Clipboard, RestoreOnDrop};

/// Pastes `text` with the system clipboard: see the module docs.
/// `send_paste` sends the paste chord; `type_text` types text instead, for
/// when the clipboard can't be saved.
#[cfg(windows)]
pub(crate) fn paste(
    text: &str,
    delay_before_ms: u64,
    delay_after_ms: u64,
    send_paste: impl FnOnce() -> Result<(), String>,
    type_text: impl FnOnce(&str) -> Result<(), String>,
) -> Result<(), String> {
    let mut clipboard = crate::selection::probe::WinClipboard {
        // A reliable paste still holding the clipboard is settled first, as a
        // new reliable paste does, so the snapshot is the user's content.
        settle_paste: crate::paste_tx::windows::flush_pending,
    };
    paste_with(
        &mut clipboard,
        text,
        Duration::from_millis(delay_before_ms),
        Duration::from_millis(delay_after_ms),
        send_paste,
        type_text,
    )
}

/// The paste's rules on any [`Clipboard`]: under the clipboard lock,
/// snapshot, private write, `delay_before`, chord, `delay_after`, restore.
/// The restore runs on every path after the snapshot (a failed write or
/// chord, a panic), and the chord's error is returned after it. Without a
/// snapshot nothing is written: `type_text` types the text instead.
pub(crate) fn paste_with<C: Clipboard>(
    clipboard: &mut C,
    text: &str,
    delay_before: Duration,
    delay_after: Duration,
    send_paste: impl FnOnce() -> Result<(), String>,
    type_text: impl FnOnce(&str) -> Result<(), String>,
) -> Result<(), String> {
    // Declared first, so it is released after the restore below.
    let _clipboard = crate::selection::clipboard_lock();
    let snapshot = match clipboard.snapshot() {
        Ok(snapshot) => snapshot,
        Err(e) => {
            // Writing now would replace content that was never saved.
            warn!("[paste] could not save the clipboard ({e}); typing the text instead");
            return type_text(text);
        }
    };
    let guard = RestoreOnDrop::new(clipboard, snapshot);
    guard.clipboard.write_private(text)?;
    thread::sleep(delay_before);
    let pasted = send_paste();
    // The target reads the clipboard after the chord, on its own time.
    thread::sleep(delay_after);
    drop(guard);
    pasted
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selection::probe::tests::{lock_held, user_content, Contents, FakeClipboard};
    use std::cell::RefCell;
    use std::rc::Rc;

    const NO_WAIT: Duration = Duration::ZERO;

    /// What the clipboard held, and whether the lock was held, while the
    /// paste chord went out.
    #[derive(Debug, Default)]
    struct AtChord {
        contents: Option<Contents>,
        marked: bool,
        locked: bool,
    }

    fn paste_into(
        clipboard: &mut FakeClipboard,
        chord: Result<(), String>,
    ) -> (Result<(), String>, AtChord) {
        let seen = Rc::new(RefCell::new(AtChord::default()));
        let (state, seen_in_chord) = (clipboard.0.clone(), seen.clone());
        let result = paste_with(
            clipboard,
            "dictated words",
            NO_WAIT,
            NO_WAIT,
            move || {
                let state = state.borrow();
                *seen_in_chord.borrow_mut() = AtChord {
                    contents: Some(state.contents.clone()),
                    marked: state.marked,
                    locked: lock_held(),
                };
                chord
            },
            |_| panic!("typed instead of pasting"),
        );
        let seen = std::mem::take(&mut *seen.borrow_mut());
        (result, seen)
    }

    #[test]
    fn the_transcript_and_the_restore_carry_the_opt_out_markers() {
        let mut clipboard = FakeClipboard::with_user_content();
        let (result, at_chord) = paste_into(&mut clipboard, Ok(()));
        assert_eq!(result, Ok(()));
        let pasted = at_chord.contents.expect("the chord was sent");
        assert_eq!(pasted.text.as_deref(), Some("dictated words"));
        assert!(
            at_chord.marked,
            "the transcript was written without markers"
        );
        let state = clipboard.0.borrow();
        assert_eq!(state.contents, user_content());
        assert!(state.marked, "the restore was written without markers");
        assert_eq!(state.private_writes, ["dictated words"]);
        assert_eq!(state.restores, 1);
    }

    #[test]
    fn the_whole_paste_holds_the_clipboard_lock() {
        let mut clipboard = FakeClipboard::with_user_content();
        let (_, at_chord) = paste_into(&mut clipboard, Ok(()));
        assert!(at_chord.locked);
        assert_eq!(clipboard.0.borrow().locked_writes, [true, true]);
    }

    #[test]
    fn a_failed_chord_restores_the_clipboard_and_reports_the_error() {
        let mut clipboard = FakeClipboard::with_user_content();
        let (result, _) = paste_into(&mut clipboard, Err("SendInput failed".into()));
        assert_eq!(result, Err("SendInput failed".to_string()));
        let state = clipboard.0.borrow();
        assert_eq!(state.contents, user_content());
        assert!(state.marked);
    }

    #[test]
    fn a_failed_write_sends_no_chord_and_restores_the_clipboard() {
        let mut clipboard = FakeClipboard::with_user_content();
        clipboard.0.borrow_mut().fail_sentinel = true;
        let (result, at_chord) = paste_into(&mut clipboard, Ok(()));
        assert!(result.is_err());
        assert!(at_chord.contents.is_none(), "the chord was sent");
        assert_eq!(clipboard.0.borrow().contents, user_content());
    }

    /// Another app holding the clipboard open past the snapshot's retries:
    /// writing the transcript would replace content that was never saved.
    /// The clipboard is left alone and the transcript is typed instead.
    #[test]
    fn without_a_snapshot_the_transcript_is_typed_and_the_clipboard_left_alone() {
        let mut clipboard = FakeClipboard::with_user_content();
        clipboard.0.borrow_mut().fail_snapshot = true;
        let typed = RefCell::new(Vec::<String>::new());
        let result = paste_with(
            &mut clipboard,
            "dictated words",
            NO_WAIT,
            NO_WAIT,
            || panic!("the chord was sent"),
            |text| {
                typed.borrow_mut().push(text.to_string());
                Ok(())
            },
        );
        assert_eq!(result, Ok(()));
        assert_eq!(typed.into_inner(), ["dictated words"]);
        let state = clipboard.0.borrow();
        assert_eq!(state.contents, user_content());
        assert!(state.private_writes.is_empty());
        assert_eq!(state.restores, 0);
    }

    #[test]
    fn a_failed_fallback_typing_reports_its_error() {
        let mut clipboard = FakeClipboard::with_user_content();
        clipboard.0.borrow_mut().fail_snapshot = true;
        let result = paste_with(
            &mut clipboard,
            "dictated words",
            NO_WAIT,
            NO_WAIT,
            || Ok(()),
            |_| Err("SendInput failed".into()),
        );
        assert_eq!(result, Err("SendInput failed".to_string()));
        assert_eq!(clipboard.0.borrow().contents, user_content());
    }

    #[test]
    fn a_panic_during_the_chord_still_restores_the_clipboard() {
        let mut clipboard = FakeClipboard::with_user_content();
        let state = clipboard.0.clone();
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            paste_with(
                &mut clipboard,
                "words",
                NO_WAIT,
                NO_WAIT,
                || panic!("input thread died"),
                |_| Ok(()),
            )
        }));
        assert!(panicked.is_err());
        assert_eq!(state.borrow().contents, user_content());
    }
}
