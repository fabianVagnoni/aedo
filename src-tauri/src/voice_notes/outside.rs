//! A press outside the card closes it (spec §5.6).
//!
//! While the card shows, a low-level mouse hook (`WH_MOUSE_LL`) runs on a thread of its own,
//! `voice-notes-outside`, with the message loop low-level hooks need (the pattern of
//! handy-keys' listener, whose own mouse hook is independent of this one). The callback looks
//! only at button presses (left, right, middle, X): it compares the point with the card's
//! window rectangle ([`CardRect`], physical px, which `card.rs` refreshes after every move
//! and resize), sends [`Msg::OutsidePress`] for a press off the card, and always calls the
//! next hook, so the press still reaches what the user clicked. It never blocks: the
//! rectangle is read with `try_lock`, and a press that finds it locked is let go. Whether the
//! card closes is the module thread's call ([`closes_on_outside_press`]): it owns the items. An
//! item being listened to, transcribed or described keeps the card open (spec 2026-12-08 §5.7).
//!
//! Nothing here logs the press point.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{DescribeState, NoteState, VoiceNote};

#[cfg(windows)]
pub(crate) use hook::OutsideHook;

/// The card's window rectangle: left, top, right, bottom in physical px; `None` while hidden.
pub(crate) type CardRect = Arc<Mutex<Option<(i32, i32, i32, i32)>>>;

/// Whether the point (x, y) is off the card. `rect` is left, top, right, bottom in physical
/// px; right and bottom are outside, as in a Win32 `RECT`.
pub(crate) fn is_outside(rect: (i32, i32, i32, i32), x: i32, y: i32) -> bool {
    let (left, top, right, bottom) = rect;
    !(left <= x && x < right && top <= y && y < bottom)
}

/// How long after the card's items last changed an outside press is ignored: the user may
/// have pressed before the card showed the change, and must see the new text before a press
/// can close it.
pub(crate) const SETTLE: Duration = Duration::from_millis(250);

/// Whether a note in `state` is finished: not Listening, Saving, Waiting or Transcribing.
pub(crate) fn is_finished(state: &NoteState) -> bool {
    !matches!(
        state,
        NoteState::Listening { .. }
            | NoteState::Saving
            | NoteState::Waiting
            | NoteState::Transcribing { .. }
    )
}

/// Whether an outside press closes the card holding `items`: only when it has items and none
/// is unfinished (Listening, Saving, Waiting or Transcribing) or being described. A click back
/// into the chat right after Win+Alt+V must not cancel the note being transcribed, nor drop the
/// description on its way.
pub(crate) fn closes_on_outside_press<'a>(items: impl IntoIterator<Item = &'a VoiceNote>) -> bool {
    let mut any = false;
    for note in items {
        if !is_finished(&note.state) || note.describe == DescribeState::Describing {
            return false;
        }
        any = true;
    }
    any
}

/// Whether an outside press handled at `now` counts, the card's items having last changed
/// (an item added, or one reaching a finished state) at `last_change`: only [`SETTLE`] or
/// more after it.
pub(crate) fn outside_press_counts(last_change: Instant, now: Instant) -> bool {
    now.saturating_duration_since(last_change) >= SETTLE
}

#[cfg(windows)]
mod hook {
    use std::cell::RefCell;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::mpsc::Sender;
    use std::sync::{Arc, TryLockError};
    use std::thread::{self, JoinHandle};

    use log::warn;
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, DispatchMessageW, MsgWaitForMultipleObjects, PeekMessageW,
        PostThreadMessageW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, HC_ACTION,
        MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, PM_REMOVE, QS_ALLINPUT, WH_MOUSE_LL, WM_LBUTTONDOWN,
        WM_MBUTTONDOWN, WM_QUIT, WM_RBUTTONDOWN, WM_XBUTTONDOWN,
    };

    use super::{is_outside, CardRect};
    use crate::voice_notes::Msg;

    /// The loop also wakes this often to check its flag, should WM_QUIT not reach it.
    const WAKE_MS: u32 = 100;

    /// What the callback reads: set by the hook thread before it installs the hook.
    struct Context {
        rect: CardRect,
        on_press: Sender<Msg>,
    }

    thread_local! {
        static CONTEXT: RefCell<Option<Context>> = const { RefCell::new(None) };
    }

    /// The running hook: [`Drop`] removes it and ends its thread.
    pub(crate) struct OutsideHook {
        thread: Option<JoinHandle<()>>,
        /// The hook thread's id once its queue exists and its hook is installed; 0 before.
        thread_id: Arc<AtomicU32>,
        running: Arc<AtomicBool>,
    }

    impl OutsideHook {
        /// Starts the hook on a thread of its own and returns at once: the caller (the main
        /// thread) never waits for the install. A press off `rect` sends
        /// [`Msg::OutsidePress`] on `on_press`. A hook that can't be installed is logged by
        /// its thread, which then ends.
        pub(crate) fn start(rect: CardRect, on_press: Sender<Msg>) -> OutsideHook {
            let running = Arc::new(AtomicBool::new(true));
            let thread_id = Arc::new(AtomicU32::new(0));
            let (flag, id) = (Arc::clone(&running), Arc::clone(&thread_id));
            let spawned = thread::Builder::new()
                .name("voice-notes-outside".into())
                .spawn(move || run(Context { rect, on_press }, &flag, &id));
            if spawned.is_err() {
                warn!("voice notes: the outside-click hook could not start");
            }
            OutsideHook {
                thread: spawned.ok(),
                thread_id,
                running,
            }
        }

        /// Waits up to `timeout` for the hook to be installed.
        #[cfg(test)]
        pub(crate) fn wait_installed(&self, timeout: std::time::Duration) -> bool {
            let until = std::time::Instant::now() + timeout;
            while std::time::Instant::now() < until {
                if self.thread_id.load(Ordering::SeqCst) != 0 {
                    return true;
                }
                thread::sleep(std::time::Duration::from_millis(5));
            }
            false
        }
    }

    impl Drop for OutsideHook {
        /// Clears the flag, posts WM_QUIT once the thread has published its id, and waits for
        /// the thread: it unhooks on its way out. The thread publishes its id, then reads the
        /// flag; this clears the flag, then reads the id (all `SeqCst`). So either this sees
        /// the id and the WM_QUIT wakes the loop, or the thread sees the cleared flag before
        /// it enters the loop, even when this runs before the thread has started; failing
        /// both, the loop reads the flag every `WAKE_MS`. The callback never blocks, so the
        /// wait is short whichever thread drops.
        fn drop(&mut self) {
            self.running.store(false, Ordering::SeqCst);
            let Some(thread) = self.thread.take() else {
                return;
            };
            let thread_id = self.thread_id.load(Ordering::SeqCst);
            if thread_id != 0 {
                // SAFETY: posts a message to a thread id; a failure only means the thread is
                // gone or the flag ends it.
                unsafe {
                    let _ = PostThreadMessageW(thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
                }
            }
            if thread.join().is_err() {
                warn!("voice notes: the outside-click hook's thread panicked");
            }
        }
    }

    /// The hook thread: its message queue, the hook, its id published, then the loop until
    /// WM_QUIT or the flag.
    fn run(context: Context, running: &AtomicBool, published_id: &AtomicU32) {
        let mut msg = MSG::default();
        // SAFETY: peeks this thread's own queue into a local; it makes the queue, so the
        // WM_QUIT from `Drop` has somewhere to go.
        unsafe {
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        }
        CONTEXT.with(|cell| *cell.borrow_mut() = Some(context));
        // SAFETY: a low-level hook with a callback that lives as long as the program; it is
        // removed on this thread before the thread ends.
        let hook = match unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0) } {
            Ok(hook) => hook,
            Err(_) => {
                CONTEXT.with(|cell| *cell.borrow_mut() = None);
                warn!("voice notes: the outside-click hook could not start");
                return;
            }
        };
        // SAFETY: no arguments.
        published_id.store(unsafe { GetCurrentThreadId() }, Ordering::SeqCst);
        'running: while running.load(Ordering::SeqCst) {
            // SAFETY: this thread's own queue, into a local. The hook's callback runs inside
            // these calls.
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        break 'running;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let _ = MsgWaitForMultipleObjects(None, false, WAKE_MS, QS_ALLINPUT);
            }
        }
        // SAFETY: the hook this thread installed.
        unsafe {
            let _ = UnhookWindowsHookEx(hook);
        }
        CONTEXT.with(|cell| *cell.borrow_mut() = None);
    }

    /// The hook's callback, for every mouse event system-wide: button presses only, and the
    /// event always goes on to the next hook.
    unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32
            && matches!(
                wparam.0 as u32,
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
            )
        {
            // SAFETY: for HC_ACTION, lparam points to the event's MSLLHOOKSTRUCT.
            let point = unsafe { (*(lparam.0 as *const MSLLHOOKSTRUCT)).pt };
            // A panic must not unwind into Windows.
            let _ = catch_unwind(AssertUnwindSafe(|| on_press(point.x, point.y)));
        }
        // SAFETY: passes the event on unchanged.
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    /// A press at (x, y), in per-monitor physical px (`MSLLHOOKSTRUCT::pt`): tells the
    /// module when it is off the card. No lock is waited for.
    fn on_press(x: i32, y: i32) {
        CONTEXT.with(|cell| {
            let Ok(context) = cell.try_borrow() else {
                return;
            };
            let Some(context) = context.as_ref() else {
                return;
            };
            let rect = match context.rect.try_lock() {
                Ok(rect) => *rect,
                Err(TryLockError::Poisoned(poisoned)) => *poisoned.into_inner(),
                Err(TryLockError::WouldBlock) => return,
            };
            if rect.is_some_and(|rect| is_outside(rect, x, y)) {
                let _ = context.on_press.send(Msg::OutsidePress);
            }
        });
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::sync::mpsc;
        use std::sync::Mutex;
        use std::time::Duration;

        /// Drops `hook` on another thread: true when that took under 2 s.
        fn drops_in_time(hook: OutsideHook) -> bool {
            let (done_tx, done_rx) = mpsc::channel();
            thread::spawn(move || {
                drop(hook);
                let _ = done_tx.send(());
            });
            done_rx.recv_timeout(Duration::from_secs(2)).is_ok()
        }

        /// On-device: installs a real hook. Injects no mouse input; with no rectangle, no
        /// press would be sent anyway.
        #[test]
        #[ignore = "installs a system-wide mouse hook"]
        fn hook_starts_and_stops_cleanly() {
            let rect: CardRect = Arc::new(Mutex::new(None));
            let (tx, _rx) = mpsc::channel();
            for _ in 0..2 {
                let hook = OutsideHook::start(Arc::clone(&rect), tx.clone());
                assert!(hook.wait_installed(Duration::from_secs(2)));
                let thread_id = hook.thread_id.load(Ordering::SeqCst);
                assert!(drops_in_time(hook), "the hook's thread did not end");
                // The thread is gone: nothing can be posted to it any more.
                // SAFETY: posts to a thread id.
                let posted =
                    unsafe { PostThreadMessageW(thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
                assert!(posted.is_err());
            }
            // Dropped at once, before the thread can have published its id: it still ends.
            let hook = OutsideHook::start(Arc::clone(&rect), tx.clone());
            assert!(drops_in_time(hook), "a hook dropped at start did not end");
        }
    }
}

/// Voice notes run on Windows only: elsewhere the hook is never started.
#[cfg(not(windows))]
pub(crate) struct OutsideHook;

#[cfg(not(windows))]
impl OutsideHook {
    pub(crate) fn start(_rect: CardRect, _on_press: std::sync::mpsc::Sender<super::Msg>) -> Self {
        OutsideHook
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice_notes::files::{App, Kind};

    /// A sticker in `state`, its description in `describe`.
    fn item(state: NoteState, describe: DescribeState) -> VoiceNote {
        VoiceNote {
            id: 1,
            app: App::WhatsApp,
            kind: Kind::Sticker,
            length_secs: None,
            state,
            text: None,
            description: None,
            describe,
            tip: false,
        }
    }

    /// Items in `states`, none being described.
    fn items(states: &[NoteState]) -> Vec<VoiceNote> {
        states
            .iter()
            .map(|state| item(state.clone(), DescribeState::None))
            .collect()
    }

    /// Left, top, right, bottom.
    const CARD: (i32, i32, i32, i32) = (100, 200, 460, 320);

    #[test]
    fn is_outside_inside_edges_and_each_side() {
        assert!(!is_outside(CARD, 280, 260));
        // Left and top edges belong to the card; right and bottom ones don't.
        assert!(!is_outside(CARD, 100, 260));
        assert!(!is_outside(CARD, 280, 200));
        assert!(!is_outside(CARD, 459, 319));
        assert!(is_outside(CARD, 460, 260));
        assert!(is_outside(CARD, 280, 320));
        // One pixel off each side, and far away.
        assert!(is_outside(CARD, 99, 260));
        assert!(is_outside(CARD, 280, 199));
        assert!(is_outside(CARD, 461, 260));
        assert!(is_outside(CARD, 280, 321));
        assert!(is_outside(CARD, 1900, 1000));
    }

    #[test]
    fn is_outside_on_a_monitor_at_negative_coordinates() {
        // A monitor left of and above the primary one.
        let card = (-372, -500, -12, -380);
        assert!(!is_outside(card, -200, -450));
        assert!(!is_outside(card, -372, -500));
        assert!(is_outside(card, -12, -450));
        assert!(is_outside(card, -373, -450));
        assert!(is_outside(card, -200, -380));
        assert!(is_outside(card, 10, 10));
    }

    #[test]
    fn closes_on_outside_press_only_when_all_finished() {
        let finished = [
            NoteState::Done,
            NoteState::Failed,
            NoteState::NotSaved,
            NoteState::ModelNotReady,
            NoteState::TooLong,
            NoteState::TooBig,
            NoteState::NoSound,
            NoteState::CouldNotPlay,
        ];
        assert!(closes_on_outside_press(&items(&finished)));
        for unfinished in [
            NoteState::Saving,
            NoteState::Waiting,
            NoteState::Transcribing { percent: 40 },
        ] {
            let mut states = finished.to_vec();
            states.push(unfinished.clone());
            assert!(!closes_on_outside_press(&items(&states)), "{unfinished:?}");
            assert!(!closes_on_outside_press(&items(&[unfinished])));
        }
    }

    #[test]
    fn outside_press_counts_only_once_the_items_settled() {
        let changed = Instant::now();
        assert!(!outside_press_counts(changed, changed));
        assert!(!outside_press_counts(
            changed,
            changed + Duration::from_millis(249)
        ));
        assert!(outside_press_counts(changed, changed + SETTLE));
        assert!(outside_press_counts(
            changed,
            changed + Duration::from_secs(5)
        ));
        // A change recorded after the press was taken from the clock never lets it count.
        assert!(!outside_press_counts(
            changed + Duration::from_millis(10),
            changed
        ));
    }

    #[test]
    fn listening_items_ignore_outside_clicks() {
        let listening = NoteState::Listening {
            since_ms: 1_765_000_000_000,
        };
        assert!(!is_finished(&listening));
        assert!(!closes_on_outside_press(&items(std::slice::from_ref(
            &listening
        ))));
        assert!(!closes_on_outside_press(&items(&[
            NoteState::Done,
            listening
        ])));
    }

    #[test]
    fn describing_items_ignore_outside_clicks() {
        let describing = item(NoteState::Done, DescribeState::Describing);
        assert!(!closes_on_outside_press([&describing]));
        // A video with no sound described from its frames: the same.
        let silent = item(NoteState::NoSound, DescribeState::Describing);
        assert!(!closes_on_outside_press([&silent]));
        let done = item(NoteState::Done, DescribeState::None);
        assert!(!closes_on_outside_press([&done, &describing]));
        // Once described, or failed to be, the item is finished.
        let failed = item(NoteState::Done, DescribeState::Failed);
        assert!(closes_on_outside_press([&done, &failed]));
    }

    #[test]
    fn closes_on_outside_press_not_when_empty() {
        assert!(!closes_on_outside_press(&Vec::new()));
    }
}
