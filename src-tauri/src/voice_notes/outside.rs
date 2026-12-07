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
//! card closes is the module thread's call ([`closes_on_outside_press`]): it owns the items.
//!
//! Nothing here logs the press point.

use std::sync::{Arc, Mutex};

use super::NoteState;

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

/// Whether an outside press closes the card holding items in `items`: only when it has
/// items and none is unfinished (Saving, Waiting or Transcribing). A click back into the chat
/// right after Win+Alt+V must not cancel the note being transcribed.
pub(crate) fn closes_on_outside_press(items: &[NoteState]) -> bool {
    !items.is_empty()
        && !items.iter().any(|state| {
            matches!(
                state,
                NoteState::Saving | NoteState::Waiting | NoteState::Transcribing { .. }
            )
        })
}

#[cfg(windows)]
mod hook {
    use std::cell::RefCell;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{self, Sender, SyncSender};
    use std::sync::{Arc, TryLockError};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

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

    /// How long [`OutsideHook::start`] waits for the thread to install its hook.
    const START_WAIT: Duration = Duration::from_secs(1);
    /// The loop also wakes this often to check its flag, should WM_QUIT be lost.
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
        thread_id: u32,
        running: Arc<AtomicBool>,
    }

    impl OutsideHook {
        /// Starts the hook on a thread of its own and waits until it is installed. A press
        /// off `rect` sends [`Msg::OutsidePress`] on `on_press`. If the hook can't be
        /// installed, logs it and returns one that does nothing.
        pub(crate) fn start(rect: CardRect, on_press: Sender<Msg>) -> OutsideHook {
            let running = Arc::new(AtomicBool::new(true));
            let flag = Arc::clone(&running);
            let (ready_tx, ready_rx) = mpsc::sync_channel(1);
            let spawned = thread::Builder::new()
                .name("voice-notes-outside".into())
                .spawn(move || run(Context { rect, on_press }, &flag, ready_tx));
            let thread = match spawned {
                Ok(thread) => thread,
                Err(_) => {
                    warn!("voice notes: the outside-click hook could not start");
                    return OutsideHook {
                        thread: None,
                        thread_id: 0,
                        running,
                    };
                }
            };
            match ready_rx.recv_timeout(START_WAIT) {
                Ok(Some(thread_id)) => OutsideHook {
                    thread: Some(thread),
                    thread_id,
                    running,
                },
                _ => {
                    warn!("voice notes: the outside-click hook could not start");
                    // The thread ends by itself on the flag; not joined, so a start that hangs
                    // can't hang the caller.
                    running.store(false, Ordering::SeqCst);
                    OutsideHook {
                        thread: None,
                        thread_id: 0,
                        running,
                    }
                }
            }
        }

        /// Whether the hook is installed and its thread runs.
        #[cfg(test)]
        pub(crate) fn installed(&self) -> bool {
            self.thread.is_some()
        }
    }

    impl Drop for OutsideHook {
        /// Tells the thread to quit and waits for it: it unhooks on its way out. The callback
        /// never blocks, so this can't wait on it for long, whichever thread drops.
        fn drop(&mut self) {
            self.running.store(false, Ordering::SeqCst);
            let Some(thread) = self.thread.take() else {
                return;
            };
            // SAFETY: posts a message to a thread id; a failure only means the thread is gone
            // or falls back to the flag, which the loop reads every `WAKE_MS`.
            unsafe {
                let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            if thread.join().is_err() {
                warn!("voice notes: the outside-click hook's thread panicked");
            }
        }
    }

    /// The hook thread: its message queue, the hook, then the loop until WM_QUIT or the flag.
    fn run(context: Context, running: &AtomicBool, ready: SyncSender<Option<u32>>) {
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
                let _ = ready.send(None);
                return;
            }
        };
        // SAFETY: no arguments.
        let _ = ready.send(Some(unsafe { GetCurrentThreadId() }));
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
        use std::sync::Mutex;

        /// Drops `hook` on another thread: true when that took under 2 s.
        fn drops_in_time(hook: OutsideHook) -> bool {
            let (done_tx, done_rx) = mpsc::channel();
            thread::spawn(move || {
                drop(hook);
                let _ = done_tx.send(());
            });
            done_rx.recv_timeout(Duration::from_secs(2)).is_ok()
        }

        /// On-device: installs a real hook. Injects no mouse input.
        #[test]
        #[ignore = "installs a system-wide mouse hook"]
        fn hook_starts_and_stops_cleanly() {
            let rect: CardRect = Arc::new(Mutex::new(Some((100, 200, 460, 320))));
            let (tx, rx) = mpsc::channel();
            for _ in 0..2 {
                let hook = OutsideHook::start(Arc::clone(&rect), tx.clone());
                assert!(hook.installed());
                let thread_id = hook.thread_id;
                assert!(drops_in_time(hook), "the hook's thread did not end");
                // The thread is gone: nothing can be posted to it any more.
                // SAFETY: posts to a thread id.
                let posted =
                    unsafe { PostThreadMessageW(thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
                assert!(posted.is_err());
            }
            drop(tx);
            // Nothing was pressed, so nothing was sent.
            assert!(rx.try_recv().is_err());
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
        ];
        assert!(closes_on_outside_press(&finished));
        for unfinished in [
            NoteState::Saving,
            NoteState::Waiting,
            NoteState::Transcribing { percent: 40 },
        ] {
            let mut items = finished.to_vec();
            items.push(unfinished.clone());
            assert!(!closes_on_outside_press(&items), "{unfinished:?}");
            assert!(!closes_on_outside_press(&[unfinished]));
        }
    }

    #[test]
    fn closes_on_outside_press_not_when_empty() {
        assert!(!closes_on_outside_press(&[]));
    }
}
