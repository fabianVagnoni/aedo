//! One listen, step by step (spec 2026-12-08-stickers-videos-design.md §5.5), generic over the
//! mixer, the capture, the clock, the page and the app's hooks, so its order is tested with
//! fakes on every OS. The Windows glue (`worker.rs`, and the page in `pick_uia.rs`) stays thin
//! around [`listen`].
//!
//! Rules this file enforces, in order:
//!
//! - **Nothing touched before the checks pass.** The browser's sessions (its main process and
//!   direct children, on every active output device) are read, and their meters every 20 ms
//!   for [`REFUSAL_WINDOW`]: a playing or muted browser is [`ListenEnd::Refused`]. Then the
//!   capture starts, activation included; [`CaptureError::Unsupported`] is
//!   [`ListenEnd::Unsupported`] and any other failure [`ListenEnd::CouldNotPlay`].
//! - **The pick hears back next** ([`Hooks::ready`]), before anything is turned down: nobody
//!   waiting, or a cancel already asked, is a cancel, with nothing touched.
//! - **Then the volume.** The guardian is ensured, the browser turned down (journal first), and
//!   its new sessions watched; a session created between the turn-down's read and the watch is
//!   found by reading once more. Only then the card shows the item and the button is pressed.
//! - **Both rule streams.** Every [`TICK`] the capture's windows feed [`Rules::window`] (a tick
//!   with no window counts as one silent window), Instagram's slider is read every
//!   [`SLIDER_EVERY`] into [`Rules::slider`], and with descriptions on a sticker's area is
//!   looked at every [`FRAME_EVERY`], keeping at most [`MAX_FRAMES`] frames.
//! - **Stops** on the rules, on Stop, ×, Win+Alt+V, a dictation, the default output device
//!   changing, the browser exiting, or the capture ending; an Instagram message also on the
//!   browser's own copy of it ([`Hooks::cached`], looked at every [`CACHE_EVERY`] once sound was
//!   heard), which then stands for the capture.
//! - **Telegram** ([`Plan::plays_on`]) starts the chat's next message when one ends: another
//!   message on the slider ends the listen too, the stop is [`Page::stop`] (Telegram's Close,
//!   never a second press of the message), planned for the message's last words at a stop on
//!   its slider's end, and [`Page::finish`] closes the player bar if it still shows.
//! - **Put back** ([`PutBack`]). Pressed again when the item is still playing at a stop it
//!   didn't reach by itself: the cap, Stop, ×, Win+Alt+V, a dictation, a device change or the
//!   capture ending all leave it playing. A sticker is playing when sound came within
//!   [`STILL_SOUNDING`]; an Instagram message, whose speech has gaps, when short of its end
//!   its slider or its sound moved within [`STILL_SOUNDING`] (a hidden window's slider stands
//!   still while the message plays); one stopped by nothing heard when its slider moved at
//!   all. An Instagram message that sounds on after the stop is pressed then. A stop before the first sound keeps the volume down until 5 s from the press (the
//!   player may still be loading), and sound in that time is pressed again; sound well after
//!   a press of ours means it started the item, which is pressed once more. The volume comes
//!   back once the capture is quiet and a second has passed since our last press, or 10 s
//!   after the stop. The session watch is dropped first (never under the journal's lock,
//!   never from its callback), then the guard restores on this thread; the watch's callback
//!   holds the guard only weakly, and one caught mid-call is given 1 s to let go.
//! - **What comes out.** A cancel is discarded; nothing heard, or a press that failed, is
//!   [`ListenEnd::CouldNotPlay`]; the browser's copy is [`ListenEnd::Cached`]; anything else is
//!   the capture and up to three frames as PNG.
//!
//! Logs: fixed reasons and durations in ms only.

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use log::{debug, info, warn};

use super::capture::{CaptureError, WINDOW as CAPTURE_WINDOW};
use super::heard::Heard;
use super::stop::{
    PutBack, Rules, Step, Stop, PUT_BACK_SILENCE, SILENCE_DBFS, SLIDER_END_SLACK, SLIDER_STILL,
    WINDOW,
};
use super::stretch::to_own_speed;
use super::ListenEnd;
use crate::vocabulary::capture::Rect;
use crate::voice_notes::files::Kind;
use crate::voice_notes::frames::{pick_three, to_png};
use crate::voice_notes::volume::{
    refusal, same_exe, turn_down, Journal, Mixer, Session, TurnedDown,
};

/// How often the listen looks at the capture: one level window.
pub(crate) const TICK: Duration = WINDOW;
/// How long the browser's meters are watched before anything is touched.
const REFUSAL_WINDOW: Duration = Duration::from_millis(200);
/// How often Instagram's slider is read.
const SLIDER_EVERY: Duration = Duration::from_millis(100);
/// How often the browser's cache is looked at for an Instagram message's copy.
const CACHE_EVERY: Duration = Duration::from_millis(500);
/// How often a sticker's area is looked at for a frame.
const FRAME_EVERY: Duration = Duration::from_millis(250);
/// The most frames kept: 30 s of a sticker (its cap) at one every 250 ms.
const MAX_FRAMES: usize = 120;
/// Sound (a sticker) or the slider moving (Instagram) within this of a stop means the browser
/// is still playing it.
const STILL_SOUNDING: Duration = Duration::from_secs(1);
/// The level a tick with no window counts as.
const NO_WINDOW_DBFS: f32 = -120.0;
/// How long the restore waits for a session-created callback still holding the guard.
const CALLBACK_WAIT: Duration = Duration::from_secs(1);
/// How often it looks.
const CALLBACK_POLL: Duration = Duration::from_millis(5);

/// A screen frame: BGRA bytes, rows packed top-down, its width and height.
pub(crate) type Frame = (Vec<u8>, u32, u32);

/// Time, and waiting on it.
pub(crate) trait Clock {
    fn now(&self) -> Instant;
    fn sleep(&self, duration: Duration);
}

/// The real clock.
pub(crate) struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

/// What the capture has next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Level {
    /// One 20 ms window's RMS level, in dBFS.
    Window(f32),
    /// Nothing yet.
    Pending,
    /// The stream ended (its device was removed, say): no more windows will come.
    Ended,
}

/// A running capture of the browser's sound.
pub(crate) trait Recording {
    fn next(&mut self) -> Level;
    /// Whether the default output device changed since the capture started.
    fn device_changed(&self) -> bool;
    /// Stops the capture: every sample, after the gain.
    fn finish(self) -> Vec<f32>;
}

/// The browser page, on the UI Automation worker that found its elements.
pub(crate) trait Page {
    /// Presses the sticker's sound button, Instagram's play button, or what plays a Telegram
    /// message.
    fn press(&self) -> bool;
    /// Stops the item while putting things back: pressing it again, or for Telegram closing
    /// its player bar, which stops whatever plays.
    fn stop(&self) -> bool {
        self.press()
    }
    /// The slider of the item's player: its value and maximum. `None` for a sticker, or when
    /// unreadable.
    fn slider(&self) -> Option<(f64, f64)>;
    /// Where the sticker's picture is now, read afresh; `None` for a player or when gone.
    fn area_now(&self) -> Option<Rect>;
    /// Leaves the page as it was, before the volume comes back: Telegram's player bar is
    /// closed if it still shows.
    fn finish(&self) {}
    /// Plays the item faster (Telegram: 2x, through its player's speed menu): the speed it
    /// played at before and the one it plays at now, or `None` when it can't. Asked once, at
    /// the first slider reading of a player that plays on ([`Plan::plays_on`]).
    fn speed_up(&self) -> Option<(f64, f64)> {
        None
    }
}

/// A stop asked for from outside the rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Interrupt {
    /// Stop on the card, or Win+Alt+V: what was heard is kept.
    Stop,
    /// × on the card, or the app exiting: discarded.
    Cancel,
    /// A dictation started: it wins, and what was heard is kept.
    Dictation,
    /// The browser's process exited.
    BrowserGone,
}

/// A new session of the browser: its device, id and volume right now.
pub(crate) type OnCreated = Box<dyn Fn(&str, &str, f32) + Send + Sync>;

/// What the listen asks of the app.
pub(crate) trait Hooks {
    /// Watches the browser's new sessions; dropping it unregisters.
    type Watch;
    /// The checks passed: the pick hears back now. `false` when nobody waits for it, or a
    /// cancel came first (the app exiting): then nothing is touched.
    fn ready(&self) -> bool;
    /// The volume guardian runs (layer 3), before anything is turned down.
    fn ensure_guardian(&self);
    /// Calls `on_created` for each new session of `exe` until dropped.
    fn watch_sessions(&self, exe: &str, on_created: OnCreated) -> Option<Self::Watch>;
    /// The card shows the item as Listening.
    fn listening(&self);
    /// A stop asked for since the last look, if any.
    fn interrupt(&self) -> Option<Interrupt>;
    /// A frame of `area_then` when the sticker is in plain view ([`crate::voice_notes::frames::keep`]).
    fn frame(&self, area_then: Rect, area_now: Option<Rect>) -> Option<Frame>;
    /// The browser's own copy of the Instagram message, `length` seconds long, once it is whole
    /// in its cache (`cached::CacheWatch`, started by [`Hooks::listening`]): an MP4's bytes. A
    /// copy cached long before the press must match what was `heard`.
    fn cached(&self, length: f64, heard: &Heard) -> Option<Vec<u8>>;
}

/// What to listen to.
pub(crate) struct Plan {
    /// [`Kind::Sticker`], [`Kind::VoiceMessage`], or [`Kind::Video`] for a Telegram round.
    pub kind: Kind,
    /// The browser's main process: the one captured.
    pub pid: u32,
    /// It and its direct children: whose sessions are the browser's.
    pub tree: HashSet<u32>,
    /// The browser's image path, as the journal names it.
    pub exe: String,
    /// The sticker's or the Telegram round's picture when the pick found it; `None` for a
    /// voice message.
    pub area: Option<Rect>,
    /// Whether frames are taken (descriptions on).
    pub describe_on: bool,
    /// The player starts the chat's next message when one ends (Telegram): the end is also
    /// another message on the slider, and the page is stopped once the message's last words
    /// have played.
    pub plays_on: bool,
}

/// The mixer and journal the browser is turned down through. `'static`, so the session
/// watch's callback can hold the guard.
pub(crate) struct Volume<M: 'static> {
    pub mixer: &'static M,
    pub journal: &'static Mutex<Journal>,
    pub path: PathBuf,
}

/// Why the playing stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Why {
    Rule(Stop),
    Interrupt(Interrupt),
    DeviceChanged,
    /// The capture's stream ended.
    StreamEnded,
    /// The button could not be pressed.
    NotPressed,
    /// The browser's own copy of the message was found.
    Cached,
}

impl Why {
    /// A fixed reason for the log.
    fn reason(self) -> &'static str {
        match self {
            Why::Rule(Stop::Ended) => "it ended",
            Why::Rule(Stop::NothingHeard) => "nothing heard",
            Why::Rule(Stop::Cap) => "the cap",
            Why::Rule(Stop::Paused) => "paused",
            Why::Interrupt(Interrupt::Stop) => "stop",
            Why::Interrupt(Interrupt::Cancel) => "cancel",
            Why::Interrupt(Interrupt::Dictation) => "a dictation",
            Why::Interrupt(Interrupt::BrowserGone) => "the browser exited",
            Why::DeviceChanged => "the output device changed",
            Why::StreamEnded => "the capture ended",
            Why::NotPressed => "not pressed",
            Why::Cached => "a cached copy",
        }
    }

    /// Whether the item came to a stop by itself (or never played): nothing to press again.
    /// The cap is not one: sound is still arriving there by definition.
    fn by_itself(self) -> bool {
        matches!(
            self,
            Why::Rule(Stop::Ended | Stop::NothingHeard | Stop::Paused) | Why::NotPressed
        )
    }
}

/// Instagram's slider as the listen last read it: when its value last changed, and whether it
/// stood at its end.
#[derive(Debug, Default)]
struct Slider {
    value: Option<f64>,
    moved_at: Option<Instant>,
    at_end: bool,
}

impl Slider {
    fn read(&mut self, now: Instant, value: f64, max: Option<f64>) {
        if self.value.is_some_and(|last| last != value) {
            self.moved_at = Some(now);
        }
        self.value = Some(value);
        self.at_end = max.is_some_and(|max| max - value <= SLIDER_END_SLACK);
    }
}

/// Whether the item is still playing at `stopped`, so the button must be pressed again before
/// the volume comes back. An Instagram message whose slider moved at all plays even when
/// nothing reached the capture. One short of its end plays if its slider or its sound moved
/// within [`STILL_SOUNDING`]: a minimized or covered window's slider stands still while the
/// message plays on.
fn still_playing(
    kind: Kind,
    why: Why,
    stopped: Instant,
    last_heard: Option<Instant>,
    slider: &Slider,
) -> bool {
    let within = |at: Option<Instant>, span| {
        at.is_some_and(|at| stopped.saturating_duration_since(at) < span)
    };
    if why == Why::Rule(Stop::NothingHeard) {
        return kind != Kind::Sticker && slider.moved_at.is_some() && !slider.at_end;
    }
    if why.by_itself() {
        return false;
    }
    match (kind, slider.moved_at) {
        (Kind::Sticker, _) => within(last_heard, STILL_SOUNDING),
        // Speech has gaps, and a hidden window's slider stands still: either one moving says it
        // still plays.
        (_, Some(moved_at)) => {
            !slider.at_end
                && (within(Some(moved_at), STILL_SOUNDING) || within(last_heard, STILL_SOUNDING))
        }
        (_, None) => within(last_heard, SLIDER_STILL),
    }
}

/// Restores on this thread once the listen holds the guard alone: a session-created callback
/// that upgraded its weak reference just before the watch went is given [`CALLBACK_WAIT`] to
/// finish, so the restore (which waits for other volume work, maybe inside WASAPI) doesn't run
/// on the callback's thread. Past that, the callback's drop restores.
fn restore_when_alone<M: Mixer>(mut guard: Arc<TurnedDown<'_, M>>, clock: &impl Clock) {
    let since = clock.now();
    loop {
        match Arc::try_unwrap(guard) {
            Ok(alone) => return alone.restore(),
            Err(shared) if clock.now().saturating_duration_since(since) < CALLBACK_WAIT => {
                guard = shared;
                clock.sleep(CALLBACK_POLL);
            }
            Err(_) => {
                warn!("voice notes: listen: the volume comes back as a callback ends");
                return;
            }
        }
    }
}

/// The browser's sessions among `mixer`'s.
fn browser_sessions<M: Mixer>(mixer: &M, tree: &HashSet<u32>) -> Vec<Session> {
    mixer
        .sessions()
        .into_iter()
        .filter(|s| tree.contains(&s.pid))
        .collect()
}

/// The highest peak each of `browser`'s sessions showed, read every [`TICK`] for
/// [`REFUSAL_WINDOW`].
fn peaks_over_refusal_window<M: Mixer>(
    mixer: &M,
    browser: &[Session],
    clock: &impl Clock,
) -> Vec<f32> {
    let mut peaks: Vec<f32> = browser.iter().map(|s| s.peak).collect();
    let reads = (REFUSAL_WINDOW.as_millis() / TICK.as_millis()) as usize;
    for _ in 0..reads {
        clock.sleep(TICK);
        let now = mixer.sessions();
        for (session, peak) in browser.iter().zip(peaks.iter_mut()) {
            if let Some(read) = now.iter().find(|s| s.id == session.id) {
                *peak = peak.max(read.peak);
            }
        }
    }
    peaks
}

/// Every window waiting, in order; marks when sound was last heard and whether the stream
/// ended.
fn drain(
    recording: &mut impl Recording,
    now: Instant,
    last_heard: &mut Option<Instant>,
    ended: &mut bool,
) -> Vec<f32> {
    let mut levels = Vec::new();
    loop {
        match recording.next() {
            Level::Window(level) => {
                if level > SILENCE_DBFS {
                    *last_heard = Some(now);
                }
                levels.push(level);
            }
            Level::Pending => break,
            Level::Ended => {
                *ended = true;
                break;
            }
        }
    }
    levels
}

/// Listens to the browser as `plan` says (see the module docs for the order). Returns once the
/// volume is back.
pub(crate) fn listen<M, R, K, P, H>(
    plan: &Plan,
    volume: &Volume<M>,
    clock: &K,
    page: &P,
    hooks: &H,
    start_capture: impl FnOnce(u32) -> Result<R, CaptureError>,
) -> ListenEnd
where
    M: Mixer + Sync + 'static,
    R: Recording,
    K: Clock,
    P: Page,
    H: Hooks,
{
    let browser = browser_sessions(volume.mixer, &plan.tree);
    let peaks = peaks_over_refusal_window(volume.mixer, &browser, clock);
    if let Some(refused) = refusal(&browser, &peaks) {
        return ListenEnd::Refused(refused);
    }
    let mut recording = match start_capture(plan.pid) {
        Ok(recording) => recording,
        Err(CaptureError::Unsupported) => return ListenEnd::Unsupported,
        Err(_) => return ListenEnd::CouldNotPlay,
    };
    if !hooks.ready() {
        return ListenEnd::Cancelled;
    }
    hooks.ensure_guardian();
    let browser = browser_sessions(volume.mixer, &plan.tree);
    let Ok(guard) = turn_down(
        volume.mixer,
        volume.journal,
        &volume.path,
        &plan.exe,
        &browser,
    ) else {
        return ListenEnd::CouldNotPlay;
    };
    // The callback holds the guard weakly: once the watch is dropped, the listen's own
    // reference is the only one, whenever the system lets go of the callback.
    let guard = Arc::new(guard);
    let watched = Arc::downgrade(&guard);
    let watch = hooks.watch_sessions(
        &plan.exe,
        Box::new(move |device, id, volume_now| {
            if let Some(guard) = watched.upgrade() {
                guard.created(device, id, volume_now);
            }
        }),
    );
    if watch.is_none() {
        warn!("voice notes: listen: new sessions can't be watched; listening goes on");
    }
    // A session created between the turn-down's read and the watch sends no notification.
    for late in browser_sessions(volume.mixer, &plan.tree) {
        let known = browser
            .iter()
            .any(|s| s.device == late.device && s.id == late.id);
        if !known && same_exe(&late.exe, &plan.exe) {
            guard.created(&late.device, &late.id, late.volume);
        }
    }
    hooks.listening();

    let pressed = clock.now();
    let mut rules = Rules::new(plan.kind);
    if plan.plays_on {
        rules = rules.plays_on();
    }
    let mut last_heard = None;
    let mut ended = false;
    let mut frames: VecDeque<Frame> = VecDeque::new();
    let mut slider = Slider::default();
    let (mut next_slider, mut next_frame, mut next_cache) = (pressed, pressed, pressed);
    // The message's length, the slider's maximum, and its copy once the cache has it.
    let mut length = None;
    let mut copy = None;
    // The capture's windows so far, and where each speed starts in it (samples).
    let mut windows = 0usize;
    let mut speeds: Vec<(usize, f64)> = Vec::new();
    // Every window's level, and the latest moving slider reading with the window it came at:
    // what an older cached copy is checked against.
    let mut heard_levels: Vec<f32> = Vec::new();
    let mut anchor: Option<(usize, f64)> = None;
    let mut asked_speed = !plan.plays_on;
    let why = if !page.press() {
        Why::NotPressed
    } else {
        loop {
            clock.sleep(TICK);
            let now = clock.now();
            let at = now.saturating_duration_since(pressed);
            let mut levels = drain(&mut recording, now, &mut last_heard, &mut ended);
            windows += levels.len();
            heard_levels.extend_from_slice(&levels);
            if ended {
                break Why::StreamEnded;
            }
            if levels.is_empty() {
                levels.push(NO_WINDOW_DBFS);
            }
            if let Some(stop) = levels.into_iter().find_map(|level| rules.window(at, level)) {
                break Why::Rule(stop);
            }
            if plan.kind != Kind::Sticker && now >= next_slider {
                next_slider = now + SLIDER_EVERY;
                if let Some((value, max)) = page.slider() {
                    let max = Some(max).filter(|max| max.is_finite() && *max > 0.0);
                    length = max.or(length);
                    if slider.value.is_some_and(|last| last != value) {
                        anchor = Some((windows, value));
                    }
                    slider.read(now, value, max);
                    if let Some(stop) = rules.slider(at, value, max) {
                        break Why::Rule(stop);
                    }
                    if !asked_speed {
                        asked_speed = true;
                        if let Some((was, now)) = page.speed_up() {
                            speeds = vec![(0, was), (windows * CAPTURE_WINDOW, now)];
                            rules.set_speed(now);
                        }
                    }
                }
            }
            // Only once sound came: the copy that appears is then surely the message playing.
            if let (Some(length), true) = (length, rules.heard() && now >= next_cache) {
                next_cache = now + CACHE_EVERY;
                let heard = Heard {
                    levels: &heard_levels,
                    at: anchor,
                };
                if let Some(mp4) = hooks.cached(length, &heard) {
                    copy = Some(mp4);
                    break Why::Cached;
                }
            }
            if let (Some(area), true) = (plan.area, plan.describe_on) {
                if now >= next_frame {
                    next_frame = now + FRAME_EVERY;
                    if let Some(frame) = hooks.frame(area, page.area_now()) {
                        if frames.len() == MAX_FRAMES {
                            frames.pop_front();
                        }
                        frames.push_back(frame);
                    }
                }
            }
            if recording.device_changed() {
                break Why::DeviceChanged;
            }
            if let Some(interrupt) = hooks.interrupt() {
                break Why::Interrupt(interrupt);
            }
        }
    };

    let stopped = clock.now();
    let since_press = |at: Instant| at.saturating_duration_since(pressed);
    // Counts and times only: enough to tell a player that stood still from a capture that
    // heard nothing while the slider moved.
    let ms = |at: Option<Instant>| at.map_or(-1, |at| since_press(at).as_millis() as i64);
    info!(
        "voice notes: listen stopped ({}), {} ms; sound in {} of {} windows, last at {} ms; slider last moved at {} ms",
        why.reason(),
        since_press(stopped).as_millis(),
        heard_levels.iter().filter(|l| **l > SILENCE_DBFS).count(),
        heard_levels.len(),
        ms(last_heard),
        ms(slider.moved_at),
    );
    let playing = still_playing(plan.kind, why, stopped, last_heard, &slider);
    let mut back = PutBack::new(
        since_press(stopped),
        why != Why::NotPressed,
        last_heard.map(since_press),
        playing,
    );
    // A slider at its end is the one sure sign an Instagram message is over.
    if plan.kind != Kind::Sticker && why != Why::Rule(Stop::Ended) {
        back = back.pressed_if_it_plays_on();
    }
    // A player that plays on is stopped once the message's last words have played, before
    // the next message starts.
    if plan.plays_on && why == Why::Rule(Stop::Ended) {
        back = back.pressed_at(since_press(stopped) + rules.left());
        debug!(
            "voice notes: listen: the stop comes in {} ms, at the message's end",
            rules.left().as_millis()
        );
    }
    let mut told = false;
    loop {
        let now = clock.now();
        for level in drain(&mut recording, now, &mut last_heard, &mut ended) {
            if level > SILENCE_DBFS {
                back.heard(since_press(now));
            }
        }
        match back.next(since_press(now)) {
            Step::Restore => break,
            Step::Press => {
                if !page.stop() {
                    warn!("voice notes: listen: the button could not be pressed again");
                }
            }
            Step::Wait => {}
        }
        if !told && now.saturating_duration_since(stopped) >= PUT_BACK_SILENCE {
            told = true;
            info!("voice notes: listen: the volume stays down after the stop");
        }
        clock.sleep(TICK);
    }
    page.finish();
    // The watch first: unregistered here, outside the journal's lock, never from its callback.
    drop(watch);
    restore_when_alone(guard, clock);
    let samples = recording.finish();

    match why {
        Why::Interrupt(Interrupt::Cancel) => ListenEnd::Cancelled,
        Why::Cached => ListenEnd::Cached {
            mp4: copy.unwrap_or_default(),
        },
        Why::NotPressed => ListenEnd::CouldNotPlay,
        _ if !rules.heard() => ListenEnd::CouldNotPlay,
        _ => {
            let kept: Vec<Frame> = frames.into_iter().collect();
            let frames = pick_three(&kept)
                .into_iter()
                .filter_map(|(bgra, width, height)| to_png(&bgra, width, height))
                .collect();
            let samples = if speeds.iter().all(|&(_, speed)| speed == 1.0) {
                samples
            } else {
                let started = Instant::now();
                let back = to_own_speed(&samples, &speeds);
                info!(
                    "voice notes: listen: played faster, back to its own speed in {} ms",
                    started.elapsed().as_millis()
                );
                back
            };
            ListenEnd::Captured { samples, frames }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::stop::NOTHING_HEARD;
    use super::*;
    use crate::voice_notes::volume::{Refusal, QUIET};
    use std::cell::{Cell, RefCell};

    const DEVICE: &str = "speakers";
    const ID: &str = "browser-session";
    const PID: u32 = 10;
    const ORIGINAL: f32 = 0.8;
    const LOUD: f32 = -20.0;
    const QUIET_DBFS: f32 = -90.0;
    /// What the fake cache gives as the message's copy.
    const COPY: &[u8] = b"an mp4";

    type Log = Arc<Mutex<Vec<String>>>;
    type Presses = Arc<Mutex<Vec<Instant>>>;
    /// A capture's level at `t` from its start, given the presses so far.
    type Answers = fn(Duration, &[Duration]) -> f32;

    fn push(log: &Log, line: impl Into<String>) {
        log.lock().unwrap().push(line.into());
    }

    fn lines(log: &Log) -> Vec<String> {
        log.lock().unwrap().clone()
    }

    /// The index of the first line equal to `line`; panics when absent.
    fn first(log: &[String], line: &str) -> usize {
        log.iter()
            .position(|l| l == line)
            .unwrap_or_else(|| panic!("no {line:?} in {log:?}"))
    }

    fn last(log: &[String], line: &str) -> usize {
        log.iter()
            .rposition(|l| l == line)
            .unwrap_or_else(|| panic!("no {line:?} in {log:?}"))
    }

    fn sets(log: &[String]) -> Vec<&String> {
        log.iter().filter(|l| l.starts_with("set ")).collect()
    }

    struct FakeClock {
        start: Instant,
        now: Cell<Instant>,
    }

    impl FakeClock {
        fn new() -> Self {
            let start = Instant::now();
            FakeClock {
                start,
                now: Cell::new(start),
            }
        }

        fn elapsed(&self) -> Duration {
            self.now.get() - self.start
        }
    }

    impl Clock for FakeClock {
        fn now(&self) -> Instant {
            self.now.get()
        }

        fn sleep(&self, duration: Duration) {
            self.now.set(self.now.get() + duration);
        }
    }

    /// Sessions behind a mutex, and every set logged.
    struct FakeMixer {
        sessions: Mutex<Vec<Session>>,
        log: Log,
    }

    impl FakeMixer {
        fn volume(&self) -> f32 {
            self.sessions.lock().unwrap()[0].volume
        }
    }

    impl Mixer for FakeMixer {
        fn sessions(&self) -> Vec<Session> {
            self.sessions.lock().unwrap().clone()
        }

        fn set_volume(&self, device: &str, id: &str, volume: f32) -> bool {
            push(&self.log, format!("set {id} {volume}"));
            let mut sessions = self.sessions.lock().unwrap();
            match sessions
                .iter_mut()
                .find(|s| s.device == device && s.id == id)
            {
                Some(s) => {
                    s.volume = volume;
                    true
                }
                None => false,
            }
        }
    }

    /// Windows paced by the fake clock from the capture's start; `level(t)` is the level of the
    /// window ending `t` after the start.
    struct FakeRecording<'c> {
        clock: &'c FakeClock,
        started: Instant,
        emitted: u32,
        level: fn(Duration) -> f32,
        /// When set, the level instead, also given the presses so far (from the start): a
        /// player that answers the presses.
        answers: Option<Answers>,
        pressed_at: Presses,
        device_change_at: Option<Duration>,
        /// The stream ends once the clock reaches this, from the capture's start.
        ends_at: Option<Duration>,
        log: Log,
        /// The windows it gave, once finished.
        windows: Arc<Mutex<usize>>,
    }

    impl Recording for FakeRecording<'_> {
        fn next(&mut self) -> Level {
            if self
                .ends_at
                .is_some_and(|at| self.clock.now() - self.started >= at)
            {
                return Level::Ended;
            }
            let end = TICK * (self.emitted + 1);
            if self.clock.now() - self.started < end {
                return Level::Pending;
            }
            self.emitted += 1;
            let level = match self.answers {
                Some(answers) => {
                    let presses: Vec<Duration> = self
                        .pressed_at
                        .lock()
                        .unwrap()
                        .iter()
                        .map(|at| at.saturating_duration_since(self.started))
                        .collect();
                    answers(end, &presses)
                }
                None => (self.level)(end),
            };
            Level::Window(level)
        }

        fn device_changed(&self) -> bool {
            self.device_change_at
                .is_some_and(|at| self.clock.now() - self.started >= at)
        }

        fn finish(self) -> Vec<f32> {
            push(&self.log, "capture stopped");
            *self.windows.lock().unwrap() = self.emitted as usize;
            vec![0.25; self.emitted as usize * 320]
        }
    }

    struct FakePage<'c> {
        log: Log,
        clock: &'c FakeClock,
        pressed_at: Presses,
        /// Instagram's slider, value and maximum, by the clock's time from its start.
        slider: Option<fn(Duration) -> (f64, f64)>,
        /// Telegram's page: the stop closes the player bar (logged "closed", and counted with
        /// the presses for a player that answers them), and the end closes it too.
        telegram: bool,
        /// What a speed-up answers: the speed before and after.
        speed: Option<(f64, f64)>,
    }

    impl Page for FakePage<'_> {
        fn press(&self) -> bool {
            push(&self.log, "pressed");
            self.pressed_at.lock().unwrap().push(self.clock.now());
            true
        }

        fn stop(&self) -> bool {
            if !self.telegram {
                return self.press();
            }
            push(&self.log, "closed");
            self.pressed_at.lock().unwrap().push(self.clock.now());
            true
        }

        fn finish(&self) {
            if self.telegram {
                push(&self.log, "finished");
            }
        }

        fn speed_up(&self) -> Option<(f64, f64)> {
            push(&self.log, "sped up");
            self.speed
        }

        fn slider(&self) -> Option<(f64, f64)> {
            self.slider.map(|slider| slider(self.clock.elapsed()))
        }

        fn area_now(&self) -> Option<Rect> {
            None
        }
    }

    struct FakeWatch {
        log: Log,
    }

    impl Drop for FakeWatch {
        fn drop(&mut self) {
            push(&self.log, "watch dropped");
        }
    }

    struct FakeHooks<'c> {
        log: Log,
        clock: &'c FakeClock,
        /// Whether the pick still waits for its answer.
        waited_for: bool,
        /// An interrupt once the clock reaches this, from its start.
        interrupt_at: Option<(Duration, Interrupt)>,
        /// The callback the watch got, to play a new session.
        on_created: RefCell<Option<OnCreated>>,
        /// A session that appears just before the watch registers.
        appears_on_watch: RefCell<Option<(&'static FakeMixer, Session)>>,
        /// The browser's copy of the message, whole once the clock reaches this from its start.
        cached_at: Option<Duration>,
        /// When the copy was asked for, from the clock's start, and the length asked.
        asked: RefCell<Vec<(Duration, f64)>>,
    }

    impl Hooks for FakeHooks<'_> {
        type Watch = FakeWatch;

        fn ready(&self) -> bool {
            push(&self.log, "ready");
            self.waited_for
        }

        fn ensure_guardian(&self) {
            push(&self.log, "guardian");
        }

        fn watch_sessions(&self, _exe: &str, on_created: OnCreated) -> Option<FakeWatch> {
            if let Some((mixer, session)) = self.appears_on_watch.borrow_mut().take() {
                mixer.sessions.lock().unwrap().push(session);
            }
            push(&self.log, "watching");
            *self.on_created.borrow_mut() = Some(on_created);
            Some(FakeWatch {
                log: Arc::clone(&self.log),
            })
        }

        fn listening(&self) {
            push(&self.log, "listening");
        }

        fn interrupt(&self) -> Option<Interrupt> {
            let (at, interrupt) = self.interrupt_at?;
            (self.clock.elapsed() >= at).then_some(interrupt)
        }

        fn frame(&self, _area_then: Rect, _area_now: Option<Rect>) -> Option<Frame> {
            None
        }

        fn cached(&self, length: f64, _heard: &Heard) -> Option<Vec<u8>> {
            let now = self.clock.elapsed();
            self.asked.borrow_mut().push((now, length));
            (now >= self.cached_at?).then(|| COPY.to_vec())
        }
    }

    /// One test's world: a browser with one session, its journal in a temp folder.
    struct World {
        log: Log,
        clock: FakeClock,
        mixer: &'static FakeMixer,
        volume: Volume<FakeMixer>,
        plan: Plan,
        /// Instagram's slider; `None` for a sticker.
        slider: Option<fn(Duration) -> (f64, f64)>,
        /// When the capture's stream ends, from its start.
        stream_ends_at: Option<Duration>,
        /// A player that answers the presses, if any.
        answers: Option<Answers>,
        /// What the page's speed-up answers.
        speed: Option<(f64, f64)>,
        /// The windows the capture gave, once finished.
        windows: Arc<Mutex<usize>>,
        pressed_at: Presses,
        _dir: tempfile::TempDir,
    }

    fn world(name: &str, session: Session) -> World {
        let log: Log = Arc::default();
        let dir = tempfile::tempdir().unwrap();
        let mixer: &'static FakeMixer = Box::leak(Box::new(FakeMixer {
            sessions: Mutex::new(vec![session]),
            log: Arc::clone(&log),
        }));
        let volume = Volume {
            mixer,
            journal: Box::leak(Box::new(Mutex::new(Journal::default()))),
            path: dir.path().join("listen_volume.json"),
        };
        let plan = Plan {
            kind: Kind::Sticker,
            pid: PID,
            tree: HashSet::from([PID]),
            exe: exe(name),
            area: None,
            describe_on: false,
            plays_on: false,
        };
        World {
            log,
            clock: FakeClock::new(),
            mixer,
            volume,
            plan,
            slider: None,
            stream_ends_at: None,
            answers: None,
            speed: None,
            windows: Arc::default(),
            pressed_at: Presses::default(),
            _dir: dir,
        }
    }

    /// A browser image path of its own per test: the held programs are shared by the process.
    fn exe(name: &str) -> String {
        format!(r"C:\Browsers\{name}\chrome.exe")
    }

    fn session(name: &str) -> Session {
        Session {
            device: DEVICE.into(),
            id: ID.into(),
            pid: PID,
            exe: exe(name),
            volume: ORIGINAL,
            muted: false,
            active: false,
            peak: 0.0,
        }
    }

    impl World {
        fn hooks(&self, interrupt_at: Option<(Duration, Interrupt)>) -> FakeHooks<'_> {
            FakeHooks {
                log: Arc::clone(&self.log),
                clock: &self.clock,
                waited_for: true,
                interrupt_at,
                on_created: RefCell::default(),
                appears_on_watch: RefCell::default(),
                cached_at: None,
                asked: RefCell::default(),
            }
        }

        fn recording(
            &self,
            level: fn(Duration) -> f32,
            device_change_at: Option<Duration>,
        ) -> FakeRecording<'_> {
            push(&self.log, "capture started");
            FakeRecording {
                clock: &self.clock,
                started: self.clock.now(),
                emitted: 0,
                level,
                device_change_at,
                ends_at: self.stream_ends_at,
                log: Arc::clone(&self.log),
                answers: self.answers,
                pressed_at: Arc::clone(&self.pressed_at),
                windows: Arc::clone(&self.windows),
            }
        }

        fn page(&self) -> FakePage<'_> {
            FakePage {
                log: Arc::clone(&self.log),
                clock: &self.clock,
                pressed_at: Arc::clone(&self.pressed_at),
                slider: self.slider,
                telegram: self.plan.plays_on,
                speed: self.speed,
            }
        }

        /// A world for a Telegram message of `kind` with `slider`: a player that plays on.
        fn telegram(name: &str, kind: Kind, slider: fn(Duration) -> (f64, f64)) -> World {
            let mut w = world(name, session(name));
            w.plan.kind = kind;
            w.plan.plays_on = true;
            w.slider = Some(slider);
            w
        }

        /// When the page was stopped through Telegram's Close, from the clock's start.
        fn closes(&self) -> usize {
            lines(&self.log).iter().filter(|l| *l == "closed").count()
        }

        /// A world for an Instagram voice message with `slider`.
        fn instagram(name: &str, slider: fn(Duration) -> (f64, f64)) -> World {
            let mut w = world(name, session(name));
            w.plan.kind = Kind::VoiceMessage;
            w.slider = Some(slider);
            w
        }

        fn presses(&self) -> usize {
            lines(&self.log).iter().filter(|l| *l == "pressed").count()
        }

        fn run(
            &self,
            hooks: &FakeHooks<'_>,
            level: fn(Duration) -> f32,
            device_change_at: Option<Duration>,
        ) -> ListenEnd {
            listen(
                &self.plan,
                &self.volume,
                &self.clock,
                &self.page(),
                hooks,
                |pid| {
                    assert_eq!(pid, PID);
                    Ok(self.recording(level, device_change_at))
                },
            )
        }
    }

    fn quiet_down() -> String {
        format!("set {ID} {QUIET}")
    }

    fn back_up() -> String {
        format!("set {ID} {ORIGINAL}")
    }

    #[test]
    fn refusal_touches_no_volume() {
        let mut playing = session("refusal-playing");
        playing.active = true;
        playing.peak = 0.3;
        let w = world("refusal-playing", playing);
        let end = w.run(&w.hooks(None), |_| LOUD, None);
        assert!(
            matches!(end, ListenEnd::Refused(Refusal::Playing)),
            "{end:?}"
        );
        let log = lines(&w.log);
        assert!(sets(&log).is_empty(), "{log:?}");
        assert!(!log.contains(&"capture started".to_string()), "{log:?}");
        assert!(!log.contains(&"ready".to_string()), "{log:?}");
        // Its meters were watched for 200 ms first.
        assert_eq!(w.clock.elapsed(), REFUSAL_WINDOW);

        let mut muted = session("refusal-muted");
        muted.muted = true;
        let w = world("refusal-muted", muted);
        let end = w.run(&w.hooks(None), |_| LOUD, None);
        assert!(matches!(end, ListenEnd::Refused(Refusal::Muted)), "{end:?}");
        assert!(sets(&lines(&w.log)).is_empty());
        assert_eq!(w.mixer.volume(), ORIGINAL);
    }

    #[test]
    fn a_peak_during_the_refusal_window_refuses_too() {
        let mut active = session("refusal-late-peak");
        active.active = true;
        let w = world("refusal-late-peak", active);
        // The session starts sounding 60 ms into the window.
        struct Peaking<'a>(&'a World);
        impl Mixer for Peaking<'_> {
            fn sessions(&self) -> Vec<Session> {
                let mut all = self.0.mixer.sessions();
                if self.0.clock.elapsed() >= Duration::from_millis(60) {
                    all[0].peak = 0.1;
                }
                all
            }
            fn set_volume(&self, d: &str, i: &str, v: f32) -> bool {
                self.0.mixer.set_volume(d, i, v)
            }
        }
        let browser = browser_sessions(w.mixer, &w.plan.tree);
        let peaks = peaks_over_refusal_window(&Peaking(&w), &browser, &w.clock);
        assert_eq!(refusal(&browser, &peaks), Some(Refusal::Playing));
    }

    #[test]
    fn capture_failure_turns_nothing_down() {
        for (error, unsupported) in [
            (CaptureError::Unsupported, true),
            (CaptureError::Activation, false),
            (CaptureError::Initialize, false),
        ] {
            let w = world("capture-failure", session("capture-failure"));
            let hooks = w.hooks(None);
            let end = listen(&w.plan, &w.volume, &w.clock, &w.page(), &hooks, |_| {
                Err::<FakeRecording<'_>, _>(error)
            });
            if unsupported {
                assert!(matches!(end, ListenEnd::Unsupported), "{end:?}");
            } else {
                assert!(matches!(end, ListenEnd::CouldNotPlay), "{end:?}");
            }
            let log = lines(&w.log);
            assert!(sets(&log).is_empty(), "{log:?}");
            for step in ["ready", "guardian", "watching", "listening", "pressed"] {
                assert!(!log.contains(&step.to_string()), "{step} in {log:?}");
            }
            assert!(!w.volume.path.exists(), "a journal was written");
        }
    }

    #[test]
    fn nobody_waiting_for_the_pick_touches_nothing() {
        let w = world("nobody-waiting", session("nobody-waiting"));
        let mut hooks = w.hooks(None);
        hooks.waited_for = false;
        let end = w.run(&hooks, |_| LOUD, None);
        assert!(matches!(end, ListenEnd::Cancelled), "{end:?}");
        let log = lines(&w.log);
        assert!(sets(&log).is_empty(), "{log:?}");
        assert_eq!(log, vec!["capture started", "ready"]);
        assert!(!w.volume.path.exists(), "a journal was written");
    }

    #[test]
    fn device_change_stops_and_restores() {
        let w = world("device-change", session("device-change"));
        // Sound from the press until 1.2 s; the default device changes at 1 s.
        let end = w.run(
            &w.hooks(None),
            |t| {
                if t <= Duration::from_millis(1200) {
                    LOUD
                } else {
                    QUIET_DBFS
                }
            },
            Some(Duration::from_secs(1)),
        );
        let ListenEnd::Captured { samples, frames } = end else {
            panic!("not captured: {end:?}");
        };
        assert!(!samples.is_empty());
        assert!(frames.is_empty());
        let log = lines(&w.log);
        // The order of §5.5: checks, the pick's answer, the guardian, the volume, the watch,
        // the card, then the press.
        let order = [
            "capture started",
            "ready",
            "guardian",
            &quiet_down(),
            "watching",
            "listening",
            "pressed",
        ];
        for pair in order.windows(2) {
            assert!(
                first(&log, pair[0]) < first(&log, pair[1]),
                "{} before {} in {log:?}",
                pair[0],
                pair[1]
            );
        }
        // Still sounding at the stop: pressed again, and the volume came back after the
        // watch went and once the capture was quiet, then the capture stopped.
        assert_eq!(log.iter().filter(|l| *l == "pressed").count(), 2, "{log:?}");
        assert!(
            first(&log, "watch dropped") < last(&log, &back_up()),
            "{log:?}"
        );
        assert!(
            last(&log, &back_up()) < first(&log, "capture stopped"),
            "{log:?}"
        );
        assert_eq!(w.mixer.volume(), ORIGINAL);
        // Back a second after the press again (the settle), the capture quiet by then.
        let took = w.clock.elapsed() - REFUSAL_WINDOW;
        assert!(took == Duration::from_secs(2), "{took:?}");
        // The journal is empty again.
        assert!(!w.volume.path.exists());
    }

    #[test]
    fn cancel_restores_and_discards() {
        let w = world("cancel", session("cancel"));
        let hooks = w.hooks(Some((Duration::from_millis(700), Interrupt::Cancel)));
        let end = w.run(&hooks, |_| LOUD, None);
        assert!(matches!(end, ListenEnd::Cancelled), "{end:?}");
        let log = lines(&w.log);
        assert!(first(&log, &quiet_down()) < first(&log, "pressed"));
        assert!(
            first(&log, "watch dropped") < last(&log, &back_up()),
            "{log:?}"
        );
        assert_eq!(w.mixer.volume(), ORIGINAL);
        assert!(!w.volume.path.exists());
    }

    #[test]
    fn a_sticker_that_ends_by_itself_is_not_pressed_again() {
        let w = world("ends", session("ends"));
        // Silence, sound from 0.3 s to 0.9 s, then silence: over 1 s after the sound.
        let end = w.run(
            &w.hooks(None),
            |t| {
                if (Duration::from_millis(300)..=Duration::from_millis(900)).contains(&t) {
                    LOUD
                } else {
                    QUIET_DBFS
                }
            },
            None,
        );
        assert!(matches!(end, ListenEnd::Captured { .. }), "{end:?}");
        let log = lines(&w.log);
        assert_eq!(log.iter().filter(|l| *l == "pressed").count(), 1, "{log:?}");
        assert_eq!(w.mixer.volume(), ORIGINAL);
        let took = w.clock.elapsed() - REFUSAL_WINDOW;
        assert!(
            took >= Duration::from_millis(1900) && took <= Duration::from_millis(2000),
            "{took:?}"
        );
    }

    #[test]
    fn nothing_heard_could_not_play_and_restores() {
        let w = world("nothing-heard", session("nothing-heard"));
        let end = w.run(&w.hooks(None), |_| QUIET_DBFS, None);
        assert!(matches!(end, ListenEnd::CouldNotPlay), "{end:?}");
        assert_eq!(w.mixer.volume(), ORIGINAL);
        let log = lines(&w.log);
        assert_eq!(log.iter().filter(|l| *l == "pressed").count(), 1, "{log:?}");
    }

    #[test]
    fn a_session_created_while_listening_is_turned_down_and_back() {
        let w = world("created", session("created"));
        let hooks = w.hooks(Some((Duration::from_millis(700), Interrupt::Stop)));
        // A second session appears on another device; the watch's callback journals its
        // original and turns it down, and the restore puts it back.
        struct Creating<'a> {
            world: &'a World,
            hooks: &'a FakeHooks<'a>,
            created: bool,
            /// One loud window per look.
            waiting: bool,
        }
        impl Recording for Creating<'_> {
            fn next(&mut self) -> Level {
                if !self.created {
                    self.created = true;
                    self.world.mixer.sessions.lock().unwrap().push(Session {
                        device: "headphones".into(),
                        id: "new".into(),
                        volume: 0.5,
                        ..session("created")
                    });
                    let callback = self.hooks.on_created.borrow();
                    (callback.as_ref().unwrap())("headphones", "new", 0.5);
                }
                self.waiting = !self.waiting;
                if self.waiting {
                    Level::Window(LOUD)
                } else {
                    Level::Pending
                }
            }
            fn device_changed(&self) -> bool {
                false
            }
            fn finish(self) -> Vec<f32> {
                Vec::new()
            }
        }
        let end = listen(&w.plan, &w.volume, &w.clock, &w.page(), &hooks, |_| {
            Ok(Creating {
                world: &w,
                hooks: &hooks,
                created: false,
                waiting: false,
            })
        });
        assert!(matches!(end, ListenEnd::Captured { .. }), "{end:?}");
        let log = lines(&w.log);
        assert!(log.contains(&format!("set new {QUIET}")), "{log:?}");
        assert!(log.contains(&"set new 0.5".to_string()), "{log:?}");
        assert_eq!(w.mixer.volume(), ORIGINAL);
    }

    #[test]
    fn the_restore_waits_for_a_callback_still_holding_the_guard() {
        let w = world("callback-holds", session("callback-holds"));
        let guard = Arc::new(
            turn_down(
                w.volume.mixer,
                w.volume.journal,
                &w.volume.path,
                &w.plan.exe,
                &w.mixer.sessions(),
            )
            .unwrap(),
        );
        assert_eq!(w.mixer.volume(), QUIET);
        /// A session-created callback upgraded its weak reference; it lets go 30 ms later.
        struct LetGo<'a> {
            clock: &'a FakeClock,
            held: RefCell<Option<Arc<TurnedDown<'static, FakeMixer>>>>,
        }
        impl Clock for LetGo<'_> {
            fn now(&self) -> Instant {
                self.clock.now()
            }
            fn sleep(&self, duration: Duration) {
                self.clock.sleep(duration);
                if self.clock.elapsed() >= Duration::from_millis(30) {
                    self.held.borrow_mut().take();
                }
            }
        }
        let clock = LetGo {
            clock: &w.clock,
            held: RefCell::new(Some(Arc::clone(&guard))),
        };
        restore_when_alone(guard, &clock);
        // Restored here, on the listen's thread, not by the callback's drop.
        assert!(clock.held.borrow().is_none());
        assert_eq!(w.mixer.volume(), ORIGINAL);
        assert!(!w.volume.path.exists());
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_stop_before_the_first_sound_keeps_the_volume_down_through_the_grace() {
        let w = world("early-stop", session("early-stop"));
        // Stop 300 ms after the press: the sticker may still be loading.
        let hooks = w.hooks(Some((REFUSAL_WINDOW + ms(300), Interrupt::Stop)));
        let end = w.run(&hooks, |_| QUIET_DBFS, None);
        assert!(matches!(end, ListenEnd::CouldNotPlay), "{end:?}");
        assert_eq!(w.presses(), 1, "{:?}", lines(&w.log));
        assert_eq!(w.mixer.volume(), ORIGINAL);
        let took = w.clock.elapsed() - REFUSAL_WINDOW;
        assert!(took >= NOTHING_HEARD, "back up after {took:?}");
    }

    #[test]
    fn a_sticker_that_starts_after_an_early_stop_is_pressed_again_first() {
        let w = world("late-start", session("late-start"));
        let hooks = w.hooks(Some((REFUSAL_WINDOW + ms(300), Interrupt::Stop)));
        // It starts at 1.5 s; the press again stops it 200 ms later.
        let end = w.run(
            &hooks,
            |t| {
                if (ms(1_500)..=ms(1_700)).contains(&t) {
                    LOUD
                } else {
                    QUIET_DBFS
                }
            },
            None,
        );
        assert!(matches!(end, ListenEnd::CouldNotPlay), "{end:?}");
        let log = lines(&w.log);
        assert_eq!(w.presses(), 2, "{log:?}");
        assert!(last(&log, "pressed") < last(&log, &back_up()), "{log:?}");
        assert_eq!(w.mixer.volume(), ORIGINAL);
        let took = w.clock.elapsed() - REFUSAL_WINDOW;
        assert!(took > ms(1_700), "back up after {took:?}");
    }

    #[test]
    fn instagram_nothing_heard_with_a_moving_slider_is_pressed_again() {
        // Playing, as the slider shows, but nothing reaches the capture.
        let w = World::instagram("ig-silent", |t| (t.as_secs_f64(), 60.0));
        let end = w.run(&w.hooks(None), |_| QUIET_DBFS, None);
        assert!(matches!(end, ListenEnd::CouldNotPlay), "{end:?}");
        let log = lines(&w.log);
        assert_eq!(w.presses(), 2, "{log:?}");
        assert!(last(&log, "pressed") < last(&log, &back_up()), "{log:?}");
        assert_eq!(w.mixer.volume(), ORIGINAL);
    }

    #[test]
    fn a_put_back_press_that_resumes_a_paused_message_is_pressed_once_more() {
        // Speech until 1.1 s; the owner pauses at 1.3 s (the slider stands still); Stop at
        // 1.8 s, under a second later, so the slider still looks like it plays.
        let mut w = World::instagram("ig-resumed", |t| (t.as_secs_f64().min(1.5), 60.0));
        // The press at the stop resumes it 200 ms later; the next press pauses it again.
        w.answers = Some(|t, presses| {
            let resumed = presses.get(1).is_some_and(|&p| t >= p + ms(200))
                && presses.get(2).is_none_or(|&p| t <= p + ms(100));
            if t <= ms(1_100) || resumed {
                LOUD
            } else {
                QUIET_DBFS
            }
        });
        let hooks = w.hooks(Some((REFUSAL_WINDOW + ms(1_800), Interrupt::Stop)));
        let end = w.run(&hooks, |_| QUIET_DBFS, None);
        assert!(matches!(end, ListenEnd::Captured { .. }), "{end:?}");
        let log = lines(&w.log);
        assert_eq!(w.presses(), 3, "{log:?}");
        assert!(last(&log, "pressed") < last(&log, &back_up()), "{log:?}");
        assert_eq!(w.mixer.volume(), ORIGINAL);
    }

    #[test]
    fn a_session_created_before_the_watch_registers_is_turned_down_too() {
        let w = world("before-watch", session("before-watch"));
        let hooks = w.hooks(Some((REFUSAL_WINDOW + ms(700), Interrupt::Stop)));
        // Created after the turn-down read the sessions, before the watch could see it.
        *hooks.appears_on_watch.borrow_mut() = Some((
            w.mixer,
            Session {
                device: "headphones".into(),
                id: "late".into(),
                volume: 0.5,
                ..session("before-watch")
            },
        ));
        let end = w.run(&hooks, |t| loud_until(t, ms(400)), None);
        assert!(matches!(end, ListenEnd::Captured { .. }), "{end:?}");
        let log = lines(&w.log);
        let quiet = format!("set late {QUIET}");
        assert!(first(&log, &quiet) < first(&log, "pressed"), "{log:?}");
        assert!(log.contains(&"set late 0.5".to_string()), "{log:?}");
        assert_eq!(w.mixer.volume(), ORIGINAL);
        assert!(!w.volume.path.exists());
    }

    /// Loud until `t`, from the capture's start, then quiet.
    fn loud_until(t: Duration, until: Duration) -> f32 {
        if t <= until {
            LOUD
        } else {
            QUIET_DBFS
        }
    }

    #[test]
    fn a_sticker_stopped_at_the_cap_is_pressed_again() {
        let w = world("cap", session("cap"));
        // Still sounding at the 30 s cap; the press again silences it 300 ms later.
        let end = w.run(
            &w.hooks(None),
            |t| loud_until(t, Duration::from_millis(30_300)),
            None,
        );
        assert!(matches!(end, ListenEnd::Captured { .. }), "{end:?}");
        assert_eq!(w.presses(), 2, "{:?}", lines(&w.log));
        let log = lines(&w.log);
        assert!(last(&log, "pressed") < last(&log, &back_up()), "{log:?}");
        assert_eq!(w.mixer.volume(), ORIGINAL);
    }

    #[test]
    fn a_capture_that_ends_mid_sound_presses_again() {
        let mut w = world("stream-ends", session("stream-ends"));
        w.stream_ends_at = Some(Duration::from_secs(1));
        let end = w.run(&w.hooks(None), |_| LOUD, None);
        assert!(matches!(end, ListenEnd::Captured { .. }), "{end:?}");
        assert_eq!(w.presses(), 2, "{:?}", lines(&w.log));
        assert_eq!(w.mixer.volume(), ORIGINAL);
    }

    #[test]
    fn an_instagram_message_that_ends_on_its_slider_is_not_pressed_again() {
        // 10 s long, playing from the press; speech with a gap from 2 s to 4 s.
        let w = World::instagram("ig-ends", |t| (t.as_secs_f64().min(10.0), 10.0));
        let end = w.run(
            &w.hooks(None),
            |t| {
                let gap = Duration::from_secs(2)..Duration::from_secs(4);
                if gap.contains(&t) || t > Duration::from_secs(10) {
                    QUIET_DBFS
                } else {
                    LOUD
                }
            },
            None,
        );
        assert!(matches!(end, ListenEnd::Captured { .. }), "{end:?}");
        assert_eq!(w.presses(), 1, "{:?}", lines(&w.log));
        assert_eq!(w.mixer.volume(), ORIGINAL);
        // It ended on the slider, near 9.7 s, not at a gap or the cap.
        let took = w.clock.elapsed();
        assert!(
            took >= Duration::from_millis(9_700) && took <= Duration::from_millis(10_500),
            "{took:?}"
        );
    }

    /// Telegram's round in these tests: pressed at 200 ms (after the refusal window), sounding
    /// from 300 ms, 6.6 s long, so over at 6.8 s; then Telegram starts the next message, 12 s
    /// long, at 6.9 s, until the bar is closed.
    fn telegram_round_then_next(t: Duration) -> (f64, f64) {
        let t = t.as_secs_f64();
        if t < 6.9 {
            ((t - 0.2).clamp(0.0, 6.6), 6.6)
        } else {
            (t - 6.9, 12.0)
        }
    }

    /// The sound of [`telegram_round_then_next`]: the round, then the next message until the
    /// first close (or press after the first) has had 100 ms to silence it.
    fn telegram_sound(t: Duration, presses: &[Duration]) -> f32 {
        let s = t.as_secs_f64();
        let closed = presses
            .get(1)
            .is_some_and(|close| t > *close + Duration::from_millis(100));
        if (0.3..6.8).contains(&s) || (s >= 6.9 && !closed) {
            LOUD
        } else {
            QUIET_DBFS
        }
    }

    /// A 6.6 s message Telegram plays at 2x from the first slider reading: pressed at 200 ms,
    /// over at 3.5 s; the next message at 3.6 s, until the bar is closed.
    fn telegram_at_2x_then_next(t: Duration) -> (f64, f64) {
        let t = t.as_secs_f64();
        if t < 3.6 {
            ((2.0 * (t - 0.2)).clamp(0.0, 6.6), 6.6)
        } else {
            (2.0 * (t - 3.6), 12.0)
        }
    }

    fn telegram_at_2x_sound(t: Duration, presses: &[Duration]) -> f32 {
        let s = t.as_secs_f64();
        let closed = presses
            .get(1)
            .is_some_and(|close| t > *close + Duration::from_millis(100));
        if (0.3..3.5).contains(&s) || (s >= 3.6 && !closed) {
            LOUD
        } else {
            QUIET_DBFS
        }
    }

    /// The samples a Telegram world's listen captured.
    fn captured(end: ListenEnd) -> Vec<f32> {
        match end {
            ListenEnd::Captured { samples, .. } => samples,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn telegram_plays_at_2x_and_the_capture_comes_back_to_its_own_speed() {
        let mut w = World::telegram("tg-2x", Kind::VoiceMessage, telegram_at_2x_then_next);
        w.answers = Some(telegram_at_2x_sound);
        w.speed = Some((1.0, 2.0));
        let samples = captured(w.run(&w.hooks(None), |_| QUIET_DBFS, None));
        let log = lines(&w.log);
        // Sped up once, after the press, before anything was closed.
        assert_eq!(log.iter().filter(|l| *l == "sped up").count(), 1, "{log:?}");
        assert!(first(&log, "pressed") < first(&log, "sped up"));
        assert!(first(&log, "sped up") < first(&log, "closed"));
        // The stop rules knew the speed: the close comes after the message's last sound at
        // 3.5 s, by the time the next message starts at 3.6 s. (Taking the slider's seconds
        // for listening time, it would come 0.1 s into the next message.)
        let presses = w.pressed_at.lock().unwrap().clone();
        let close = presses[1].saturating_duration_since(w.clock.start);
        assert!(
            close >= Duration::from_millis(3_500) && close <= Duration::from_millis(3_620),
            "{close:?}"
        );
        // What came after the speed-up is twice as long; what came before it, the one window
        // of the first tick (the speed-up comes at that tick's slider reading), is as it was.
        let raw = *w.windows.lock().unwrap() * 320;
        let before = 320;
        assert_eq!(samples.len(), before + 2 * (raw - before), "{raw}");
        assert_eq!(w.mixer.volume(), ORIGINAL);
    }

    #[test]
    fn a_page_that_cannot_speed_up_is_asked_once_and_heard_as_it_played() {
        let mut w = World::telegram("tg-2x-no", Kind::VoiceMessage, |t| {
            ((t.as_secs_f64() - 0.2).clamp(0.0, 3.0), 3.0)
        });
        w.answers = Some(|t, presses: &[Duration]| {
            let closed = presses.get(1).is_some_and(|close| t > *close);
            if t > Duration::from_millis(300) && t < Duration::from_millis(3_200) && !closed {
                LOUD
            } else {
                QUIET_DBFS
            }
        });
        let samples = captured(w.run(&w.hooks(None), |_| QUIET_DBFS, None));
        assert_eq!(lines(&w.log).iter().filter(|l| *l == "sped up").count(), 1);
        assert_eq!(samples.len(), *w.windows.lock().unwrap() * 320);
    }

    #[test]
    fn only_telegram_is_sped_up() {
        let mut w = World::instagram("ig-no-speed", |t| (t.as_secs_f64().min(4.0), 4.0));
        w.speed = Some((1.0, 2.0));
        let end = w.run(
            &w.hooks(None),
            |t| {
                if t < Duration::from_secs(4) {
                    LOUD
                } else {
                    QUIET_DBFS
                }
            },
            None,
        );
        let samples = captured(end);
        assert!(!lines(&w.log).iter().any(|l| l == "sped up"));
        assert!(samples.len() < 6 * 16_000);
    }

    #[test]
    fn telegram_closes_the_bar_when_its_message_ends_before_the_next_one_plays() {
        let mut w = World::telegram("tg-round", Kind::Video, telegram_round_then_next);
        w.answers = Some(telegram_sound);
        let end = w.run(&w.hooks(None), |_| QUIET_DBFS, None);
        assert!(matches!(end, ListenEnd::Captured { .. }), "{end:?}");
        let log = lines(&w.log);
        // Pressed once to play; stopped once, through Close, never pressed again.
        assert_eq!(w.presses(), 1, "{log:?}");
        assert_eq!(w.closes(), 1, "{log:?}");
        let presses = w.pressed_at.lock().unwrap().clone();
        let close = presses[1].saturating_duration_since(w.clock.start);
        // The slider came within 0.3 s of the end at about 6.5 s; what it showed left (0.3 s)
        // and the margin (0.1 s) later, the bar closes: after the round's last sound at 6.8 s,
        // no later than 100 ms into the next message.
        assert!(
            close >= Duration::from_millis(6_800) && close <= Duration::from_millis(7_000),
            "{close:?}"
        );
        // The page is left as it was, then the volume comes back.
        assert!(
            first(&log, "finished") < first(&log, "watch dropped"),
            "{log:?}"
        );
        assert!(
            last(&log, &quiet_down()) < last(&log, &back_up()),
            "{log:?}"
        );
        assert_eq!(w.mixer.volume(), ORIGINAL);
    }

    #[test]
    fn telegram_ends_at_once_when_the_next_message_starts_early() {
        // The slider jumps to another message at 5 s, short of the round's end (a 6.6 s round
        // whose slider lagged, say): ended, and the bar closes at once.
        let mut w = World::telegram("tg-next", Kind::VoiceMessage, |t| {
            let t = t.as_secs_f64();
            if t < 5.0 {
                ((t - 0.2).max(0.0), 6.6)
            } else {
                (t - 5.0, 12.0)
            }
        });
        w.answers = Some(|t, presses: &[Duration]| {
            let closed = presses.get(1).is_some_and(|close| t > *close);
            if t > Duration::from_millis(300) && !closed {
                LOUD
            } else {
                QUIET_DBFS
            }
        });
        let end = w.run(&w.hooks(None), |_| QUIET_DBFS, None);
        assert!(matches!(end, ListenEnd::Captured { .. }), "{end:?}");
        assert_eq!(w.presses(), 1);
        assert_eq!(w.closes(), 1);
        let presses = w.pressed_at.lock().unwrap().clone();
        let close = presses[1].saturating_duration_since(w.clock.start);
        assert!(
            close >= Duration::from_secs(5) && close <= Duration::from_millis(5_150),
            "{close:?}"
        );
        assert_eq!(w.mixer.volume(), ORIGINAL);
    }

    #[test]
    fn telegram_stop_on_the_card_closes_the_bar_instead_of_pressing_again() {
        let mut w = World::telegram("tg-stop", Kind::VoiceMessage, |t| {
            ((t.as_secs_f64() - 0.2).max(0.0), 60.0)
        });
        w.answers = Some(|t, presses: &[Duration]| {
            let closed = presses.get(1).is_some_and(|close| t > *close);
            if t > Duration::from_millis(300) && !closed {
                LOUD
            } else {
                QUIET_DBFS
            }
        });
        let end = w.run(
            &w.hooks(Some((Duration::from_secs(3), Interrupt::Stop))),
            |_| QUIET_DBFS,
            None,
        );
        assert!(matches!(end, ListenEnd::Captured { .. }), "{end:?}");
        assert_eq!(w.presses(), 1, "{:?}", lines(&w.log));
        assert_eq!(w.closes(), 1, "{:?}", lines(&w.log));
        assert_eq!(w.mixer.volume(), ORIGINAL);
    }

    #[test]
    fn instagram_is_never_closed_or_finished() {
        let w = World::instagram("ig-no-close", |t| (t.as_secs_f64().min(4.0), 4.0));
        let end = w.run(
            &w.hooks(None),
            |t| {
                if t < Duration::from_secs(4) {
                    LOUD
                } else {
                    QUIET_DBFS
                }
            },
            None,
        );
        assert!(matches!(end, ListenEnd::Captured { .. }), "{end:?}");
        let log = lines(&w.log);
        assert!(
            !log.iter().any(|l| l == "closed" || l == "finished"),
            "{log:?}"
        );
    }

    #[test]
    fn a_hidden_window_does_not_end_the_message_early() {
        // Chrome minimized at 2 s: the slider stands still from then, the message plays on
        // until 20 s. The listen keeps it all and ends on the quiet after it, unpressed.
        let w = World::instagram("ig-hidden", |t| (t.as_secs_f64().min(2.0), 60.0));
        let end = w.run(
            &w.hooks(None),
            |t| loud_until(t, Duration::from_secs(20)),
            None,
        );
        assert!(matches!(end, ListenEnd::Captured { .. }), "{end:?}");
        assert_eq!(w.presses(), 1, "{:?}", lines(&w.log));
        assert_eq!(w.mixer.volume(), ORIGINAL);
        let took = w.clock.elapsed();
        assert!(
            took >= Duration::from_secs(22) && took <= Duration::from_secs(25),
            "{took:?}"
        );
    }

    #[test]
    fn a_stop_while_a_hidden_window_sounds_is_pressed_before_the_volume_comes_back() {
        // The slider stands still from 2 s (Chrome minimized) while the message sounds; Stop
        // at 8 s. The sound says it plays: pressed again, and quiet after that press.
        let mut w = World::instagram("ig-hidden-stop", |t| (t.as_secs_f64().min(2.0), 60.0));
        w.answers = Some(|t, presses| {
            if presses.get(1).is_some_and(|&p| t > p + ms(100)) {
                QUIET_DBFS
            } else {
                LOUD
            }
        });
        let hooks = w.hooks(Some((
            REFUSAL_WINDOW + Duration::from_secs(8),
            Interrupt::Stop,
        )));
        let end = w.run(&hooks, |_| QUIET_DBFS, None);
        assert!(matches!(end, ListenEnd::Captured { .. }), "{end:?}");
        let log = lines(&w.log);
        assert_eq!(w.presses(), 2, "{log:?}");
        assert!(last(&log, "pressed") < last(&log, &back_up()), "{log:?}");
        assert_eq!(w.mixer.volume(), ORIGINAL);
    }

    #[test]
    fn an_instagram_message_stopped_in_a_speech_gap_is_paused() {
        // A minute long, playing; speech until 2 s, then a gap; Stop at 3.5 s, 1.5 s into the
        // gap, while the slider still moves.
        let w = World::instagram("ig-gap", |t| (t.as_secs_f64(), 60.0));
        let hooks = w.hooks(Some((Duration::from_millis(3_500), Interrupt::Stop)));
        let end = w.run(&hooks, |t| loud_until(t, Duration::from_secs(2)), None);
        assert!(matches!(end, ListenEnd::Captured { .. }), "{end:?}");
        let log = lines(&w.log);
        assert_eq!(w.presses(), 2, "{log:?}");
        assert!(last(&log, "pressed") < last(&log, &back_up()), "{log:?}");
        assert_eq!(w.mixer.volume(), ORIGINAL);
    }

    #[test]
    fn an_instagram_message_already_paused_is_not_pressed_again() {
        // Paused by the owner at 1.5 s (the slider stands still), Stop at 2.8 s, before the
        // pause rule: pressing again would start it.
        let w = World::instagram("ig-paused", |t| (t.as_secs_f64().min(1.5), 60.0));
        let hooks = w.hooks(Some((Duration::from_millis(2_800), Interrupt::Stop)));
        let end = w.run(
            &hooks,
            |t| loud_until(t, Duration::from_millis(1_300)),
            None,
        );
        assert!(matches!(end, ListenEnd::Captured { .. }), "{end:?}");
        assert_eq!(w.presses(), 1, "{:?}", lines(&w.log));
        assert_eq!(w.mixer.volume(), ORIGINAL);
    }

    #[test]
    fn a_cached_copy_ends_the_listen_and_pauses_the_message() {
        // A minute long, playing and sounding from the press; the browser's copy is whole at
        // 2.5 s. The listen ends there with the copy, pauses the message first, then restores.
        let mut w = World::instagram("ig-cached", |t| (t.as_secs_f64(), 60.0));
        w.answers = Some(|t, presses| {
            if presses.get(1).is_some_and(|&p| t > p + ms(100)) {
                QUIET_DBFS
            } else {
                LOUD
            }
        });
        let mut hooks = w.hooks(None);
        hooks.cached_at = Some(Duration::from_millis(2_500));
        let end = w.run(&hooks, |_| QUIET_DBFS, None);
        let ListenEnd::Cached { mp4 } = end else {
            panic!("{end:?}");
        };
        assert_eq!(mp4, COPY);
        let log = lines(&w.log);
        assert_eq!(w.presses(), 2, "{log:?}");
        assert!(last(&log, "pressed") < last(&log, &back_up()), "{log:?}");
        assert_eq!(w.mixer.volume(), ORIGINAL);
        assert!(
            w.clock.elapsed() < Duration::from_secs(5),
            "{:?}",
            w.clock.elapsed()
        );
        // Asked with the slider's maximum, every half second at most.
        let asked = hooks.asked.borrow();
        assert!(asked.iter().all(|&(_, length)| length == 60.0), "{asked:?}");
        assert!(
            asked.windows(2).all(|p| p[1].0 - p[0].0 >= CACHE_EVERY),
            "{asked:?}"
        );
    }

    #[test]
    fn the_cache_is_asked_only_for_instagram_after_sound() {
        // Silent for the first second, then sounding: nothing asked before the sound.
        let w = World::instagram("ig-cache-late", |t| (t.as_secs_f64().min(6.0), 6.0));
        let hooks = w.hooks(None);
        let end = w.run(
            &hooks,
            |t| {
                if t > Duration::from_secs(1) && t < Duration::from_secs(6) {
                    LOUD
                } else {
                    QUIET_DBFS
                }
            },
            None,
        );
        assert!(matches!(end, ListenEnd::Captured { .. }), "{end:?}");
        let asked = hooks.asked.borrow();
        assert!(!asked.is_empty());
        assert!(
            asked.iter().all(|&(at, _)| at > Duration::from_secs(1)),
            "{asked:?}"
        );

        // A sticker has no slider and no copy to look for.
        let w = world("sticker-no-cache", session("sticker-no-cache"));
        let hooks = w.hooks(None);
        w.run(&hooks, |t| loud_until(t, Duration::from_secs(2)), None);
        assert!(hooks.asked.borrow().is_empty());
    }
}
