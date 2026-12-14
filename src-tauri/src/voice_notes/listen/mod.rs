//! The listen: what Win+Alt+V does on a WhatsApp sound sticker, an Instagram voice message or
//! a Telegram Web voice message or round video, which can't be saved as a file. The browser
//! plays it, quietly, while the app captures that one program's audio (spec
//! 2026-12-08-stickers-videos-design.md §5.5, and 2026-12-14-telegram-web-design.md).
//!
//! - [`capture`]: process loopback on the browser's main process and its direct children,
//!   16 kHz mono 32-bit float, multiplied by [`capture::GAIN`] to undo the turned-down session
//!   (§5.5 step 4).
//! - [`stop`]: the pure rules for when a listen is over and when the volume may go back up
//!   (§5.5 steps 6 and 7).
//! - [`run`]: one listen in the order of §5.5, generic over the mixer, the capture, the clock
//!   and the app, so its order is tested with fakes.
//! - `worker`: the Windows glue the pick's UI Automation worker calls, right after the pick
//!   found a sticker or a player, with the elements it found (they never leave that thread).
//!
//! One listen at a time: a listen takes the one [`Owner`] before its checks, so
//! [`listening`] is true from then until the volume is back, and a late listen (from a pick
//! abandoned meanwhile) can neither begin nor end over a live one. Once the app exits
//! ([`shut`]), no listen begins. [`stop`] and [`cancel`] only set flags the listen reads every
//! 20 ms.

mod cached;
mod capture;
mod heard;
mod run;
mod stop;
pub(crate) mod stretch;
#[cfg(windows)]
pub(crate) mod worker;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::TryRecvError;

#[cfg(windows)]
pub(crate) use run::Page;

use self::capture::{Capture, CaptureError, DeviceWatch};
use self::run::{Interrupt, Level, Recording};
use super::card::Anchor;
use super::files::{App, Kind};
use super::frames::Png;
use super::volume::Refusal;
use crate::vocabulary::capture::Rect;

static LISTENING: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
static CANCEL: AtomicBool = AtomicBool::new(false);
static SHUT: AtomicBool = AtomicBool::new(false);

/// Whether a listen runs (from before its checks until the volume is back).
pub(crate) fn listening() -> bool {
    LISTENING.load(Ordering::SeqCst)
}

/// The app is exiting: no listen begins from now on. Call before looking at [`listening`] to
/// cancel the one that runs: a listen that began before this is seen as listening.
pub(crate) fn shut() {
    SHUT.store(true, Ordering::SeqCst);
}

/// Stops the listen: what it heard is kept (Stop on the card, Win+Alt+V).
pub(crate) fn stop() {
    STOP.store(true, Ordering::SeqCst);
}

/// Cancels the listen: what it heard is discarded (× on the card, the app exiting).
pub(crate) fn cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

/// The one listen that runs. Dropping it ends the listen: only once its volume is back.
pub(crate) struct Owner(());

impl Owner {
    /// Begins a listen, earlier requests forgotten; `None` while another runs or once the app
    /// is exiting.
    pub(crate) fn take() -> Option<Owner> {
        LISTENING
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()?;
        STOP.store(false, Ordering::SeqCst);
        CANCEL.store(false, Ordering::SeqCst);
        // After the flag: an exit that shuts later sees this listen and cancels it.
        if SHUT.load(Ordering::SeqCst) {
            LISTENING.store(false, Ordering::SeqCst);
            return None;
        }
        Some(Owner(()))
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        LISTENING.store(false, Ordering::SeqCst);
    }
}

/// A stop or a cancel asked for since [`begin`]; a cancel wins.
fn requested() -> Option<Interrupt> {
    if CANCEL.load(Ordering::SeqCst) {
        Some(Interrupt::Cancel)
    } else if STOP.load(Ordering::SeqCst) {
        Some(Interrupt::Stop)
    } else {
        None
    }
}

/// How a listen ended, for the module.
#[derive(Debug)]
pub(crate) enum ListenEnd {
    /// The sound, after the gain, and up to three frames of a sticker.
    Captured { samples: Vec<f32>, frames: Vec<Png> },
    /// The browser's own copy of an Instagram message: an MP4's bytes (see `cached`).
    Cached { mp4: Vec<u8> },
    /// Nothing was heard, or it couldn't be started.
    CouldNotPlay,
    /// The browser was playing or muted: nothing was touched.
    Refused(Refusal),
    /// No process loopback on this Windows: nothing was touched.
    Unsupported,
    /// × on the card (or nobody waited for the pick): discarded.
    Cancelled,
}

impl ListenEnd {
    /// A fixed reason for the log.
    pub(crate) fn reason(&self) -> &'static str {
        match self {
            ListenEnd::Captured { .. } => "captured",
            ListenEnd::Cached { .. } => "the browser's copy",
            ListenEnd::CouldNotPlay => "could not play",
            ListenEnd::Refused(Refusal::Playing) => "the browser is playing",
            ListenEnd::Refused(Refusal::Muted) => "the browser is muted",
            ListenEnd::Unsupported => "no process loopback",
            ListenEnd::Cancelled => "cancelled",
        }
    }
}

/// A listen the pick's worker runs, with the elements it found (they stay on that worker).
pub(crate) struct ListenJob {
    /// [`Kind::Sticker`] or [`Kind::VoiceMessage`], or [`Kind::Video`] for a Telegram round.
    pub kind: Kind,
    pub app: App,
    /// The browser's main process, which owns the window under the pointer.
    pub pid: u32,
    /// That window.
    pub root: isize,
    /// The pointer at the press (physical px).
    pub point: (i32, i32),
    /// The card item it shows as.
    pub card_id: u64,
    /// Where the card goes.
    pub anchor: Anchor,
    /// The sticker's or the Telegram round's picture; `None` for a voice message.
    pub area: Option<Rect>,
    /// Unix ms at the press: the card counts from it.
    pub since_ms: u64,
    /// Whether frames are taken (descriptions on).
    pub describe_on: bool,
}

/// The real capture, and the default output device watched beside it. Both created and
/// dropped on the listen's thread.
struct Live {
    capture: Capture,
    devices: Option<DeviceWatch>,
}

impl Live {
    fn start(pid: u32) -> Result<Live, CaptureError> {
        let capture = Capture::start(pid)?;
        Ok(Live {
            capture,
            devices: DeviceWatch::start(),
        })
    }
}

impl Recording for Live {
    fn next(&mut self) -> Level {
        match self.capture.levels().try_recv() {
            Ok(level) => Level::Window(level),
            Err(TryRecvError::Empty) => Level::Pending,
            Err(TryRecvError::Disconnected) => Level::Ended,
        }
    }

    fn device_changed(&self) -> bool {
        self.devices.as_ref().is_some_and(DeviceWatch::changed)
    }

    fn finish(self) -> Vec<f32> {
        self.capture.stop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_listen_at_a_time_a_cancel_wins_and_none_after_exit() {
        // The one test that touches the flags, so no other test races it.
        let owner = Owner::take().expect("no listen runs");
        assert!(listening());
        // A late listen from an abandoned pick neither begins nor ends over this one.
        assert!(Owner::take().is_none(), "a second listen began");
        assert!(listening());
        assert_eq!(requested(), None);
        stop();
        assert_eq!(requested(), Some(Interrupt::Stop));
        cancel();
        assert_eq!(requested(), Some(Interrupt::Cancel));
        drop(owner);
        assert!(!listening());
        let owner = Owner::take().expect("the first listen ended");
        assert_eq!(requested(), None);
        drop(owner);
        // The app exits: nothing begins any more.
        shut();
        assert!(Owner::take().is_none());
        assert!(!listening());
    }
}
