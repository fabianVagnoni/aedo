//! When a listen is over, and when the browser's volume may be put back (spec
//! 2026-12-08-stickers-videos-design.md §5.5 steps 6 and 7). Pure rules: no clock, no I/O, no
//! Windows code. The listen feeds in what it measured, with times since the press.
//!
//! Rules this file enforces:
//!
//! - **A sticker** ends [`STICKER_TAIL`] after its sound: the level was above [`SILENCE_DBFS`]
//!   at some window, then stayed at or below it for a full second. Its sound plays once, so
//!   silence before the sound does not end it.
//! - **An Instagram message** has no silence rule of its own (speech has gaps). Once sound has
//!   been heard it ends when its slider reaches its maximum within [`SLIDER_END_SLACK`], and is
//!   [`Stop::Paused`] when the slider has not moved for [`SLIDER_STILL`] *and* nothing was
//!   heard for [`PAUSE_QUIET`]. The slider alone is not enough: Chrome stops updating it while
//!   its window is minimized or covered, and the message plays on. Before the first sound
//!   neither counts: the slider may still show the maximum of a message played earlier.
//! - **A player that plays on** (Telegram, [`Rules::plays_on`]) starts the chat's next message
//!   when one ends. So once sound was heard and the slider was seen moving on one maximum (the
//!   message's length), a reading with another maximum, or a value more than [`JUMP_BACK`]
//!   back, means the next message plays: [`Stop::Ended`] too, with nothing left to wait for
//!   ([`Rules::left`]).
//! - **Nothing heard** within [`NOTHING_HEARD`] of the press ends either kind, as does the cap
//!   ([`STICKER_CAP`], [`INSTAGRAM_CAP`]).
//! - **Putting things back** ([`PutBack`]): an item still playing at the stop is pressed
//!   again. A stop before the first sound, after a press that worked, keeps the volume down
//!   until [`NOTHING_HEARD`] from the press, since the player may still be loading; sound in
//!   that grace is pressed again. Sound later than [`PRESS_TAIL`] after a press of ours means
//!   the press started the item rather than stopped it (an owner's pause just before Stop):
//!   pressed once more, at most [`MAX_PUT_BACK_PRESSES`] presses in all. The volume is
//!   restored once the capture has been silent for 100 ms, the grace is over and
//!   [`PRESS_SETTLE`] has passed since our last press, or [`QUIET_CAP`] after the stop. An
//!   Instagram message keeps the volume down [`PRESS_SETTLE`] after the stop at the least, and
//!   sound later than [`PRESS_TAIL`] after the stop means it plays on: it is pressed. A press
//!   may also be planned for a later time ([`PutBack::pressed_at`]): Telegram's player bar is
//!   closed when the message's last words have played.
//!
//! Times are measured from the press and given at the end of the window or reading they
//! describe.

use std::time::Duration;

use crate::voice_notes::files::Kind;

/// A window at or below this level, in dBFS, is silence.
pub(crate) const SILENCE_DBFS: f32 = -60.0;
/// The length of one level window the capture reports.
pub(crate) const WINDOW: Duration = Duration::from_millis(20);
/// How long a sticker must stay silent after its sound to be over.
pub(crate) const STICKER_TAIL: Duration = Duration::from_secs(1);
/// How long after the press with no sound at all before giving up.
pub(crate) const NOTHING_HEARD: Duration = Duration::from_secs(5);
/// The longest a sticker is listened to.
pub(crate) const STICKER_CAP: Duration = Duration::from_secs(30);
/// The longest an Instagram message is listened to.
pub(crate) const INSTAGRAM_CAP: Duration = Duration::from_secs(600);
/// How close to its maximum the slider's value must be for the message to be over, in seconds
/// of listening: the slider's own seconds at 1x, twice as many at 2x ([`Rules::set_speed`]).
pub(crate) const SLIDER_END_SLACK: f64 = 0.3;
/// How long the slider may stand still, after sound was heard, before the message is paused.
pub(crate) const SLIDER_STILL: Duration = Duration::from_secs(2);
/// How long the capture must also be quiet for a still slider to mean a pause: longer than
/// most gaps in speech, since a hidden window's slider stands still while the message plays.
pub(crate) const PAUSE_QUIET: Duration = Duration::from_secs(3);
/// How long after the stop the volume may stay down before the listen logs that it still
/// does ([`PutBack`] decides when it goes back).
pub(crate) const PUT_BACK_SILENCE: Duration = Duration::from_secs(2);
/// The longest the volume stays down after the stop.
pub(crate) const QUIET_CAP: Duration = Duration::from_secs(10);
/// Silence long enough for the volume to go back up.
const RESTORE_SILENCE: Duration = Duration::from_millis(100);
/// How long after a press of ours sound may still be the item's own tail (the capture's and
/// the browser's buffers); sound after that means the item plays.
pub(crate) const PRESS_TAIL: Duration = Duration::from_millis(500);
/// How long the volume stays down after a press of ours at the least, to hear whether the
/// press started the item.
pub(crate) const PRESS_SETTLE: Duration = Duration::from_secs(1);
/// The most presses after the stop: one to stop the item, one more if that press started it.
pub(crate) const MAX_PUT_BACK_PRESSES: u8 = 2;
/// Slack for comparing slider values that are sums of floats (0.3 is not exact).
const SLIDER_EPSILON: f64 = 1e-9;
/// Two maximums this close, in seconds, are the same message's length.
const SAME_LENGTH: f64 = 0.05;
/// A slider value this far back, in seconds, is another message starting, not a seek.
pub(crate) const JUMP_BACK: f64 = 1.0;
/// Sound still on its way when a message ends, in seconds: what the browser's output and the
/// capture hold. A slider's value only lags the sound (Chrome updates it about every 250 ms),
/// so what it shows left is never less than what is left.
pub(crate) const END_MARGIN: f64 = 0.1;
/// The longest the end of a message is waited for after its slider came within
/// [`SLIDER_END_SLACK`] of its end.
pub(crate) const MAX_LEFT: Duration = Duration::from_millis(400);

/// Why a listen is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    /// The sticker's sound or the message came to its end.
    Ended,
    /// No sound within [`NOTHING_HEARD`] of the press.
    NothingHeard,
    /// The cap for this kind.
    Cap,
    /// An Instagram message whose slider stopped moving and whose sound stopped, after sound
    /// was heard.
    Paused,
}

/// The stop rules of one listen. Feed it every window and every slider reading, in order.
#[derive(Debug)]
pub(crate) struct Rules {
    kind: Kind,
    /// When the first window above silence ended.
    first_heard: Option<Duration>,
    /// When the last window above silence ended.
    last_heard: Option<Duration>,
    /// The slider's last value, and when it last changed (or was first read).
    slider: Option<(f64, Duration)>,
    /// The player starts the next message when one ends ([`Rules::plays_on`]).
    plays_on: bool,
    /// The slider's last reading, value and maximum.
    last_reading: Option<(f64, Option<f64>)>,
    /// The maximum the slider was seen moving on after sound was heard: the message's length.
    length: Option<f64>,
    /// What is left of the message at the stop, in seconds of listening: 0 once another
    /// message plays.
    left: f64,
    /// How fast the player plays: slider seconds per second ([`Rules::set_speed`]).
    speed: f64,
}

impl Rules {
    /// Rules for [`Kind::Sticker`] or a message with a slider ([`Kind::VoiceMessage`], or a
    /// Telegram round's [`Kind::Video`]): any kind but a sticker has no silence rule.
    pub(crate) fn new(kind: Kind) -> Self {
        Self {
            kind,
            first_heard: None,
            last_heard: None,
            slider: None,
            plays_on: false,
            last_reading: None,
            length: None,
            left: 0.0,
            speed: 1.0,
        }
    }

    /// The player now plays at `speed` (2.0 is twice as fast): the end's slack and what is left
    /// at the stop count in time listened, not in the slider's seconds. A speed that isn't
    /// positive and finite is ignored.
    pub(crate) fn set_speed(&mut self, speed: f64) {
        if speed.is_finite() && speed > 0.0 {
            self.speed = speed;
        }
    }

    /// For a player that starts the next message when one ends (Telegram): a reading that
    /// shows another message ends the listen.
    pub(crate) fn plays_on(mut self) -> Self {
        self.plays_on = true;
        self
    }

    /// How long after the stop the message itself still sounds, by its slider: what was left
    /// of it at the last reading, plus [`END_MARGIN`], at most [`MAX_LEFT`].
    /// Zero when the stop came from another message playing, or with no reading.
    pub(crate) fn left(&self) -> Duration {
        Duration::from_secs_f64(self.left).min(MAX_LEFT)
    }

    /// One level window, `at` since the press, `rms_dbfs` its level.
    pub(crate) fn window(&mut self, at: Duration, rms_dbfs: f32) -> Option<Stop> {
        if rms_dbfs > SILENCE_DBFS {
            self.first_heard.get_or_insert(at);
            self.last_heard = Some(at);
        }
        if let Some(last) = self.last_heard {
            if self.kind == Kind::Sticker && at.saturating_sub(last) >= STICKER_TAIL {
                return Some(Stop::Ended);
            }
        } else if at >= NOTHING_HEARD {
            return Some(Stop::NothingHeard);
        }
        if self.paused(at) {
            return Some(Stop::Paused);
        }
        (at >= self.cap()).then_some(Stop::Cap)
    }

    /// One reading of Instagram's slider, `at` since the press: its value and maximum, in
    /// seconds. Never stops a sticker. Its end and its pause both count only once sound has
    /// been heard.
    pub(crate) fn slider(&mut self, at: Duration, value: f64, max: Option<f64>) -> Option<Stop> {
        if self.kind == Kind::Sticker {
            return None;
        }
        let last = self.last_reading.replace((value, max));
        if self.plays_on && self.heard() {
            if let Some(length) = self.length {
                let other = max.is_none_or(|max| (max - length).abs() > SAME_LENGTH);
                let back = last.is_some_and(|(last, _)| last - value > JUMP_BACK);
                if other || back {
                    self.left = 0.0;
                    return Some(Stop::Ended);
                }
            } else if let (Some((last, Some(last_max))), Some(max)) = (last, max) {
                if (max - last_max).abs() <= SAME_LENGTH && value > last {
                    self.length = Some(max);
                }
            }
        }
        // Before any sound the slider may still show the old maximum of a message that was
        // played before; only nothing-heard ends a listen that never hears anything. A player
        // that plays on keeps its bar between messages, so there the end counts only on the
        // length the slider was seen moving on.
        let ours = |max: f64| {
            !self.plays_on
                || self
                    .length
                    .is_some_and(|length| (length - max).abs() <= SAME_LENGTH)
        };
        if let (Some(max), true) = (max, self.heard()) {
            if ours(max) && max - value <= (SLIDER_END_SLACK + SLIDER_EPSILON) * self.speed {
                self.left = (max - value).max(0.0) / self.speed + END_MARGIN;
                return Some(Stop::Ended);
            }
        }
        let moved_at = match self.slider {
            Some((last, since)) if last == value => since,
            _ => at,
        };
        self.slider = Some((value, moved_at));
        self.paused(at).then_some(Stop::Paused)
    }

    /// Whether an Instagram message is paused at `at`: its slider has stood still for
    /// [`SLIDER_STILL`] and nothing was heard for [`PAUSE_QUIET`], both counted from the first
    /// sound at the earliest. Never before a slider reading or a sound.
    fn paused(&self, at: Duration) -> bool {
        let (Some((_, moved_at)), Some(first), Some(last)) =
            (self.slider, self.first_heard, self.last_heard)
        else {
            return false;
        };
        self.kind != Kind::Sticker
            && at.saturating_sub(moved_at.max(first)) >= SLIDER_STILL
            && at.saturating_sub(last) >= PAUSE_QUIET
    }

    /// Whether any window so far was above silence.
    pub(crate) fn heard(&self) -> bool {
        self.first_heard.is_some()
    }

    fn cap(&self) -> Duration {
        match self.kind {
            Kind::Sticker => STICKER_CAP,
            _ => INSTAGRAM_CAP,
        }
    }
}

/// What putting things back does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// Keep the volume down and look again.
    Wait,
    /// Press the item's button once more, then look again.
    Press,
    /// Put the volume back.
    Restore,
}

/// Putting things back after the stop (spec §5.5 step 7). Feed it every window above silence
/// with [`PutBack::heard`], and ask [`PutBack::next`] every tick. Times are since the press.
#[derive(Debug)]
pub(crate) struct PutBack {
    stopped: Duration,
    /// The volume stays down at least until this: the grace for a player still loading.
    hold_until: Duration,
    /// Nothing had been heard at the stop: sound now means the item started late.
    late_start: bool,
    last_heard: Option<Duration>,
    /// A press planned for this time ([`PutBack::pressed_at`]).
    press_at: Option<Duration>,
    /// Sound later than [`PRESS_TAIL`] after the stop, before any press of ours, means the
    /// item plays on (see [`PutBack::pressed_if_it_plays_on`]).
    plays_on: bool,
    press_now: bool,
    last_press: Option<Duration>,
    presses: u8,
}

impl PutBack {
    /// At the stop. `pressed`: the press at the start worked. `last_heard`: the last window
    /// above silence before the stop. `playing`: the item still plays, so it is pressed at
    /// once.
    pub(crate) fn new(
        stopped: Duration,
        pressed: bool,
        last_heard: Option<Duration>,
        playing: bool,
    ) -> Self {
        let late_start = pressed && last_heard.is_none();
        PutBack {
            stopped,
            hold_until: if late_start {
                NOTHING_HEARD.max(stopped)
            } else {
                stopped
            },
            late_start,
            last_heard,
            press_at: None,
            plays_on: false,
            press_now: pressed && playing,
            last_press: None,
            presses: 0,
        }
    }

    /// For an Instagram message: the volume stays down [`PRESS_SETTLE`] after the stop at the
    /// least, and sound later than [`PRESS_TAIL`] after it means the message plays on and is
    /// pressed, even if it looked stopped. Its slider stands still while Chrome's window is
    /// minimized or covered, and the message plays on behind it.
    pub(crate) fn pressed_if_it_plays_on(mut self) -> Self {
        self.plays_on = true;
        self.hold_until = self.hold_until.max(self.stopped + PRESS_SETTLE);
        self
    }

    /// A press planned for `at` (not before the stop), with the volume kept down until it was
    /// made: Telegram's player bar is closed once the message's last words have played.
    pub(crate) fn pressed_at(mut self, at: Duration) -> Self {
        let at = at.max(self.stopped);
        self.press_at = Some(at);
        self.hold_until = self.hold_until.max(at);
        self
    }

    /// A window above silence ended `at`. An item that ended by itself is never pressed for
    /// its tail; sound after a stop before the first sound, or later than [`PRESS_TAIL`]
    /// after a press of ours (or after the stop, see [`PutBack::pressed_if_it_plays_on`]),
    /// means it plays.
    pub(crate) fn heard(&mut self, at: Duration) {
        self.last_heard = Some(at);
        let plays = match self.last_press {
            Some(press) => at.saturating_sub(press) > PRESS_TAIL,
            None => {
                (self.late_start && at > self.stopped)
                    || (self.plays_on && at.saturating_sub(self.stopped) > PRESS_TAIL)
            }
        };
        if plays {
            // It started: no grace left to wait out once it is stopped again.
            self.hold_until = self.stopped;
            if self.presses < MAX_PUT_BACK_PRESSES {
                self.press_now = true;
            }
        }
    }

    /// What to do `now`.
    pub(crate) fn next(&mut self, now: Duration) -> Step {
        if now.saturating_sub(self.stopped) >= QUIET_CAP {
            return Step::Restore;
        }
        let planned = self.press_at.is_some_and(|at| now >= at);
        if planned {
            self.press_at = None;
        }
        if std::mem::take(&mut self.press_now) || planned {
            self.presses += 1;
            self.last_press = Some(now);
            return Step::Press;
        }
        let settled = self
            .last_press
            .is_none_or(|press| now.saturating_sub(press) >= PRESS_SETTLE);
        let silent = self
            .last_heard
            .is_none_or(|heard| now.saturating_sub(heard) >= RESTORE_SILENCE);
        if now >= self.hold_until && settled && silent {
            Step::Restore
        } else {
            Step::Wait
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOUD: f32 = -20.0;
    const QUIET: f32 = -80.0;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    /// Feeds windows of `level` for `len` from `*now`, advancing it; the first stop, if any.
    fn feed(rules: &mut Rules, now: &mut Duration, len: Duration, level: f32) -> Option<Stop> {
        let end = *now + len;
        while *now < end {
            *now += WINDOW;
            if let Some(stop) = rules.window(*now, level) {
                return Some(stop);
            }
        }
        None
    }

    #[test]
    fn sticker_stops_one_second_after_its_sound() {
        let mut rules = Rules::new(Kind::Sticker);
        let mut now = Duration::ZERO;
        assert_eq!(feed(&mut rules, &mut now, ms(300), QUIET), None);
        assert_eq!(feed(&mut rules, &mut now, secs(2), LOUD), None);
        assert!(rules.heard());
        assert_eq!(
            feed(&mut rules, &mut now, secs(5), QUIET),
            Some(Stop::Ended)
        );
        let off = now.abs_diff(ms(3300));
        assert!(off <= ms(20), "stopped at {now:?}");
    }

    #[test]
    fn silence_before_the_sound_does_not_stop_it() {
        let mut rules = Rules::new(Kind::Sticker);
        let mut now = Duration::ZERO;
        // 4.5 s of silence is under the nothing-heard limit and must not count as an end.
        assert_eq!(feed(&mut rules, &mut now, ms(4500), QUIET), None);
        assert!(!rules.heard());
        assert_eq!(feed(&mut rules, &mut now, ms(500), LOUD), None);
        assert!(rules.heard());
        assert_eq!(feed(&mut rules, &mut now, ms(900), QUIET), None);
        assert_eq!(
            feed(&mut rules, &mut now, ms(100), QUIET),
            Some(Stop::Ended)
        );
    }

    #[test]
    fn a_gap_shorter_than_a_second_does_not_end_a_sticker() {
        let mut rules = Rules::new(Kind::Sticker);
        let mut now = Duration::ZERO;
        assert_eq!(feed(&mut rules, &mut now, ms(500), LOUD), None);
        assert_eq!(feed(&mut rules, &mut now, ms(900), QUIET), None);
        assert_eq!(feed(&mut rules, &mut now, ms(500), LOUD), None);
        assert_eq!(feed(&mut rules, &mut now, ms(900), QUIET), None);
    }

    #[test]
    fn the_silence_level_itself_is_silence() {
        let mut rules = Rules::new(Kind::Sticker);
        assert_eq!(rules.window(ms(20), SILENCE_DBFS), None);
        assert!(!rules.heard());
        assert_eq!(rules.window(ms(40), SILENCE_DBFS + 0.1), None);
        assert!(rules.heard());
    }

    #[test]
    fn nothing_heard_in_five_seconds() {
        for kind in [Kind::Sticker, Kind::VoiceMessage] {
            let mut rules = Rules::new(kind);
            let mut now = Duration::ZERO;
            assert_eq!(feed(&mut rules, &mut now, ms(4980), QUIET), None);
            assert_eq!(rules.window(secs(5), QUIET), Some(Stop::NothingHeard));
            assert!(!rules.heard());
        }
    }

    #[test]
    fn sound_before_five_seconds_cancels_the_nothing_heard_rule() {
        let mut rules = Rules::new(Kind::VoiceMessage);
        assert_eq!(rules.window(ms(4980), LOUD), None);
        assert_eq!(rules.window(secs(5), QUIET), None);
        assert_eq!(rules.window(secs(20), QUIET), None);
    }

    #[test]
    fn sticker_cap_at_thirty_seconds() {
        let mut rules = Rules::new(Kind::Sticker);
        let mut now = Duration::ZERO;
        assert_eq!(feed(&mut rules, &mut now, ms(29_980), LOUD), None);
        assert_eq!(rules.window(secs(30), LOUD), Some(Stop::Cap));
    }

    #[test]
    fn instagram_stops_at_the_slider_end() {
        let mut rules = Rules::new(Kind::VoiceMessage);
        assert_eq!(rules.window(ms(20), LOUD), None);
        assert_eq!(rules.slider(secs(1), 1.0, Some(12.0)), None);
        assert_eq!(rules.slider(secs(11), 11.6, Some(12.0)), None);
        assert_eq!(rules.slider(secs(12), 11.8, Some(12.0)), Some(Stop::Ended));
        // Exactly the slack away counts.
        let mut rules = Rules::new(Kind::VoiceMessage);
        assert_eq!(rules.window(ms(20), LOUD), None);
        assert_eq!(rules.slider(secs(1), 11.7, Some(12.0)), Some(Stop::Ended));
    }

    #[test]
    fn instagram_slider_at_max_before_sound_does_not_end_it() {
        let mut rules = Rules::new(Kind::VoiceMessage);
        // The old maximum of a message played before is still on the slider.
        assert_eq!(rules.slider(ms(100), 12.0, Some(12.0)), None);
        assert_eq!(rules.slider(secs(1), 12.0, Some(12.0)), None);
        assert!(!rules.heard());
        // Once sound is heard, the slider at its end ends the listen.
        assert_eq!(rules.window(ms(1020), LOUD), None);
        assert_eq!(rules.slider(ms(1100), 12.0, Some(12.0)), Some(Stop::Ended));
        // With no sound at all, nothing-heard still ends it.
        let mut rules = Rules::new(Kind::VoiceMessage);
        assert_eq!(rules.slider(secs(1), 12.0, Some(12.0)), None);
        assert_eq!(rules.window(secs(5), QUIET), Some(Stop::NothingHeard));
    }

    #[test]
    fn instagram_without_a_maximum_has_no_end_rule() {
        let mut rules = Rules::new(Kind::VoiceMessage);
        assert_eq!(rules.window(ms(20), LOUD), None);
        assert_eq!(rules.slider(secs(1), 1.0, None), None);
        assert_eq!(rules.slider(secs(2), 2.0, None), None);
    }

    #[test]
    fn instagram_paused_when_slider_and_sound_both_stop() {
        let mut rules = Rules::new(Kind::VoiceMessage);
        assert_eq!(rules.window(ms(20), LOUD), None);
        assert_eq!(rules.slider(ms(500), 0.5, Some(30.0)), None);
        assert_eq!(rules.slider(secs(1), 1.0, Some(30.0)), None);
        // Still at 1.0 for 2 s by 3 s, but the last sound was 2.98 s before: not yet.
        assert_eq!(rules.slider(secs(3), 1.0, Some(30.0)), None);
        // 3 s of quiet after the sound at 20 ms.
        assert_eq!(rules.slider(ms(3020), 1.0, Some(30.0)), Some(Stop::Paused));
    }

    #[test]
    fn a_frozen_slider_with_sound_is_not_paused() {
        // Chrome minimized: the slider stays at 1.0 while the message plays on.
        let mut rules = Rules::new(Kind::VoiceMessage);
        let mut now = Duration::ZERO;
        assert_eq!(rules.slider(ms(100), 0.0, Some(60.0)), None);
        assert_eq!(feed(&mut rules, &mut now, secs(1), LOUD), None);
        assert_eq!(rules.slider(now, 1.0, Some(60.0)), None);
        for _ in 0..20 {
            assert_eq!(feed(&mut rules, &mut now, secs(1), LOUD), None);
            assert_eq!(rules.slider(now, 1.0, Some(60.0)), None);
        }
    }

    #[test]
    fn a_frozen_slider_then_silence_is_paused_on_the_windows() {
        // The slider stops updating at 1 s; sound goes on to 10 s, then nothing. No slider
        // reading after 1 s (the window is hidden): the windows alone end it, 3 s after the
        // sound.
        let mut rules = Rules::new(Kind::VoiceMessage);
        let mut now = Duration::ZERO;
        assert_eq!(feed(&mut rules, &mut now, secs(1), LOUD), None);
        assert_eq!(rules.slider(now, 1.0, Some(60.0)), None);
        assert_eq!(feed(&mut rules, &mut now, secs(9), LOUD), None);
        assert_eq!(
            feed(&mut rules, &mut now, secs(5), QUIET),
            Some(Stop::Paused)
        );
        assert_eq!(now, secs(13));
    }

    #[test]
    fn instagram_paused_slider_counts_only_after_sound() {
        let mut rules = Rules::new(Kind::VoiceMessage);
        // The slider stands still for 4 s while nothing is heard: no pause.
        assert_eq!(rules.slider(ms(500), 0.0, Some(30.0)), None);
        assert_eq!(rules.slider(secs(4), 0.0, Some(30.0)), None);
        // Sound arrives; the stillness counts from here, the quiet from its end.
        assert_eq!(rules.window(ms(4020), LOUD), None);
        assert_eq!(rules.slider(ms(6020), 0.0, Some(30.0)), None);
        assert_eq!(rules.slider(ms(7000), 0.0, Some(30.0)), None);
        assert_eq!(rules.slider(ms(7020), 0.0, Some(30.0)), Some(Stop::Paused));
    }

    #[test]
    fn a_moving_slider_is_never_paused() {
        let mut rules = Rules::new(Kind::VoiceMessage);
        assert_eq!(rules.window(ms(20), LOUD), None);
        for second in 1..20u64 {
            assert_eq!(
                rules.slider(secs(second), second as f64, Some(60.0)),
                None,
                "second {second}"
            );
        }
    }

    #[test]
    fn a_sticker_ignores_the_slider() {
        let mut rules = Rules::new(Kind::Sticker);
        assert_eq!(rules.window(ms(20), LOUD), None);
        assert_eq!(rules.slider(secs(1), 12.0, Some(12.0)), None);
        assert_eq!(rules.slider(secs(9), 12.0, Some(12.0)), None);
    }

    #[test]
    fn instagram_ignores_sticker_silence_rule() {
        let mut rules = Rules::new(Kind::VoiceMessage);
        let mut now = Duration::ZERO;
        for _ in 0..3 {
            assert_eq!(feed(&mut rules, &mut now, secs(1), LOUD), None);
            assert_eq!(feed(&mut rules, &mut now, secs(3), QUIET), None);
        }
    }

    #[test]
    fn the_longest_wait_for_the_end_is_the_slack_and_the_margin() {
        let most = Duration::from_secs_f64(SLIDER_END_SLACK + END_MARGIN);
        assert!(MAX_LEFT.abs_diff(most) < ms(1), "{MAX_LEFT:?}");
    }

    #[test]
    fn telegram_ends_when_the_next_message_plays() {
        // A 6.6 s round: heard from 0.2 s, its slider moving, then Telegram starts the next
        // message (a 12 s one) before the slider came near its end.
        let mut rules = Rules::new(Kind::Video).plays_on();
        assert_eq!(rules.window(ms(200), LOUD), None);
        assert_eq!(rules.slider(ms(300), 0.1, Some(6.6)), None);
        assert_eq!(rules.slider(ms(400), 0.2, Some(6.6)), None);
        assert_eq!(rules.slider(ms(6_000), 5.8, Some(6.6)), None);
        assert_eq!(rules.slider(ms(6_100), 0.0, Some(12.0)), Some(Stop::Ended));
        // Nothing of ours is left: the bar is closed at once.
        assert_eq!(rules.left(), Duration::ZERO);
    }

    #[test]
    fn telegram_ends_on_a_jump_back_or_a_slider_with_no_length() {
        // Two messages of the same length: only the value going back tells them apart.
        let mut rules = Rules::new(Kind::VoiceMessage).plays_on();
        assert_eq!(rules.window(ms(200), LOUD), None);
        assert_eq!(rules.slider(ms(300), 0.1, Some(8.0)), None);
        assert_eq!(rules.slider(ms(400), 0.2, Some(8.0)), None);
        assert_eq!(rules.slider(ms(7_000), 6.9, Some(8.0)), None);
        assert_eq!(rules.slider(ms(7_100), 0.0, Some(8.0)), Some(Stop::Ended));
        // The next message still loading shows no length yet.
        let mut rules = Rules::new(Kind::VoiceMessage).plays_on();
        assert_eq!(rules.window(ms(200), LOUD), None);
        assert_eq!(rules.slider(ms(300), 0.1, Some(8.0)), None);
        assert_eq!(rules.slider(ms(400), 0.2, Some(8.0)), None);
        assert_eq!(rules.slider(ms(500), 0.0, None), Some(Stop::Ended));
    }

    #[test]
    fn telegram_does_not_take_the_bar_it_found_for_another_message() {
        // Before the press the bar showed another message, paused at 3 s of 20 s. The slider
        // switches to ours as its sound starts: that is not a next message.
        let mut rules = Rules::new(Kind::Video).plays_on();
        assert_eq!(rules.slider(ms(100), 3.0, Some(20.0)), None);
        assert_eq!(rules.window(ms(200), LOUD), None);
        assert_eq!(rules.slider(ms(200), 3.0, Some(20.0)), None);
        assert_eq!(rules.slider(ms(300), 0.0, Some(6.6)), None);
        assert_eq!(rules.slider(ms(400), 0.1, Some(6.6)), None);
        assert_eq!(rules.slider(ms(500), 0.2, Some(6.6)), None);
        // Then the next message: the length seen moving was ours.
        assert_eq!(rules.slider(ms(7_000), 0.0, Some(30.0)), Some(Stop::Ended));
    }

    #[test]
    fn telegram_bar_left_at_another_message_end_does_not_end_ours() {
        // The bar still shows a message played to its end before; ours starts sounding before
        // the bar switches to it.
        let mut rules = Rules::new(Kind::VoiceMessage).plays_on();
        assert_eq!(rules.window(ms(200), LOUD), None);
        assert_eq!(rules.slider(ms(200), 20.0, Some(20.0)), None);
        assert_eq!(rules.slider(ms(300), 0.0, Some(4.0)), None);
        assert_eq!(rules.slider(ms(400), 0.1, Some(4.0)), None);
        assert_eq!(rules.slider(ms(4_200), 3.9, Some(4.0)), Some(Stop::Ended));
    }

    #[test]
    fn telegram_small_steps_back_and_seeks_forward_are_the_same_message() {
        let mut rules = Rules::new(Kind::VoiceMessage).plays_on();
        assert_eq!(rules.window(ms(200), LOUD), None);
        assert_eq!(rules.slider(ms(300), 0.1, Some(60.0)), None);
        assert_eq!(rules.slider(ms(400), 0.2, Some(60.0)), None);
        // A value a little back (a reading of a reading), a seek forward, a length within
        // 0.05 s (the length refined as it loads).
        assert_eq!(rules.slider(ms(500), 0.0, Some(60.0)), None);
        assert_eq!(rules.slider(ms(600), 30.0, Some(60.0)), None);
        assert_eq!(rules.slider(ms(700), 30.1, Some(60.04)), None);
    }

    #[test]
    fn telegram_end_leaves_what_the_slider_shows_plus_the_margin() {
        let mut rules = Rules::new(Kind::Video).plays_on();
        assert_eq!(rules.window(ms(200), LOUD), None);
        assert_eq!(rules.slider(ms(300), 0.1, Some(6.6)), None);
        assert_eq!(rules.slider(ms(400), 0.2, Some(6.6)), None);
        assert_eq!(rules.slider(ms(6_400), 6.4, Some(6.6)), Some(Stop::Ended));
        let left = rules.left();
        assert!(left.abs_diff(ms(300)) < ms(1), "{left:?}");
        // At the very end, the margin alone.
        let mut rules = Rules::new(Kind::Video).plays_on();
        assert_eq!(rules.window(ms(200), LOUD), None);
        assert_eq!(rules.slider(ms(300), 6.0, Some(6.6)), None);
        assert_eq!(rules.slider(ms(400), 6.1, Some(6.6)), None);
        assert_eq!(rules.slider(ms(900), 6.6, Some(6.6)), Some(Stop::Ended));
        assert!(rules.left().abs_diff(ms(100)) < ms(1));
    }

    #[test]
    fn at_2x_the_slack_and_what_is_left_are_in_listening_time() {
        let mut rules = Rules::new(Kind::VoiceMessage).plays_on();
        rules.set_speed(2.0);
        assert_eq!(rules.window(ms(200), LOUD), None);
        assert_eq!(rules.slider(ms(300), 0.2, Some(10.0)), None);
        assert_eq!(rules.slider(ms(400), 0.4, Some(10.0)), None);
        // 0.7 s of slider left is 0.35 s of listening: not yet.
        assert_eq!(rules.slider(ms(4_850), 9.3, Some(10.0)), None);
        // 0.5 s of slider is 0.25 s of listening: the end, the stop 0.25 + 0.1 s later.
        assert_eq!(rules.slider(ms(4_950), 9.5, Some(10.0)), Some(Stop::Ended));
        let left = rules.left();
        assert!(left.abs_diff(ms(350)) < ms(1), "{left:?}");
        // Never more than the slack and the margin, whatever the speed.
        let mut rules = Rules::new(Kind::VoiceMessage).plays_on();
        rules.set_speed(2.0);
        assert_eq!(rules.window(ms(200), LOUD), None);
        assert_eq!(rules.slider(ms(300), 0.2, Some(10.0)), None);
        assert_eq!(rules.slider(ms(400), 0.4, Some(10.0)), None);
        assert_eq!(rules.slider(ms(4_900), 9.4, Some(10.0)), Some(Stop::Ended));
        assert!(rules.left() <= MAX_LEFT);
        // A speed that makes no sense is 1.
        let mut rules = Rules::new(Kind::VoiceMessage).plays_on();
        rules.set_speed(0.0);
        rules.set_speed(f64::NAN);
        assert_eq!(rules.window(ms(200), LOUD), None);
        assert_eq!(rules.slider(ms(300), 0.2, Some(10.0)), None);
        assert_eq!(rules.slider(ms(400), 0.3, Some(10.0)), None);
        assert_eq!(rules.slider(ms(9_800), 9.6, Some(10.0)), None);
        assert_eq!(rules.slider(ms(9_900), 9.7, Some(10.0)), Some(Stop::Ended));
        assert!(rules.left().abs_diff(ms(400)) < ms(1));
    }

    #[test]
    fn telegram_next_message_rule_needs_sound_and_instagram_has_none() {
        // Before any sound, slider changes are the bar catching up: nothing ends.
        let mut rules = Rules::new(Kind::Video).plays_on();
        assert_eq!(rules.slider(ms(100), 0.1, Some(6.6)), None);
        assert_eq!(rules.slider(ms(200), 0.2, Some(6.6)), None);
        assert_eq!(rules.slider(ms(300), 0.0, Some(12.0)), None);
        // Instagram's player doesn't play on: another length is just a reading.
        let mut rules = Rules::new(Kind::VoiceMessage);
        assert_eq!(rules.window(ms(200), LOUD), None);
        assert_eq!(rules.slider(ms(300), 0.1, Some(6.6)), None);
        assert_eq!(rules.slider(ms(400), 0.2, Some(6.6)), None);
        assert_eq!(rules.slider(ms(500), 0.0, Some(12.0)), None);
    }

    #[test]
    fn a_planned_press_waits_for_its_time_and_holds_the_volume() {
        // Telegram ended on its slider at 6.4 s with 0.3 s left: the bar is closed at 6.7 s,
        // and the volume comes back a second after that, once quiet.
        let mut back = PutBack::new(ms(6_400), true, Some(ms(6_400)), false).pressed_at(ms(6_700));
        let (presses, restored) = put_back_run(&mut back, ms(6_400), secs(20), |t| t <= ms(6_700));
        assert_eq!(presses, vec![ms(6_700)]);
        assert_eq!(restored, Some(ms(7_700)));
        // A press planned before the stop is made at the stop.
        let mut back = PutBack::new(secs(3), true, Some(secs(3)), false).pressed_at(secs(1));
        assert_eq!(back.next(secs(3)), Step::Press);
        // Without one, an item that ended by itself is never pressed.
        let mut back = PutBack::new(secs(3), true, Some(secs(3)), false);
        let (presses, _) = put_back_run(&mut back, secs(3), secs(20), |_| false);
        assert!(presses.is_empty());
    }

    #[test]
    fn instagram_cap_at_ten_minutes() {
        let mut rules = Rules::new(Kind::VoiceMessage);
        assert_eq!(rules.window(ms(20), LOUD), None);
        assert_eq!(rules.window(ms(599_980), LOUD), None);
        assert_eq!(rules.window(secs(600), LOUD), Some(Stop::Cap));
    }

    /// Runs `back` from `from` to `to` in windows, with sound where `loud(t)`; the presses
    /// and the time of the restore, if any.
    fn put_back_run(
        back: &mut PutBack,
        from: Duration,
        to: Duration,
        loud: impl Fn(Duration) -> bool,
    ) -> (Vec<Duration>, Option<Duration>) {
        let mut presses = Vec::new();
        let mut now = from;
        while now <= to {
            if now > from && loud(now) {
                back.heard(now);
            }
            match back.next(now) {
                Step::Restore => return (presses, Some(now)),
                Step::Press => presses.push(now),
                Step::Wait => {}
            }
            now += WINDOW;
        }
        (presses, None)
    }

    #[test]
    fn an_item_still_playing_is_pressed_then_restored_once_quiet() {
        // A sticker sounding at the cap; the press silences it 300 ms later.
        let mut back = PutBack::new(secs(30), true, Some(secs(30)), true);
        let (presses, restored) = put_back_run(&mut back, secs(30), secs(45), |t| t <= ms(30_300));
        assert_eq!(presses, vec![secs(30)]);
        // Quiet for 100 ms, and a second after the press.
        assert_eq!(restored, Some(secs(31)));
    }

    #[test]
    fn an_item_that_ended_by_itself_is_never_pressed_for_its_tail() {
        // An Instagram message ended on its slider with 0.3 s of sound still to come.
        let mut back = PutBack::new(ms(9_700), true, Some(ms(9_700)), false);
        let (presses, restored) = put_back_run(&mut back, ms(9_700), secs(20), |t| t <= secs(10));
        assert!(presses.is_empty());
        assert_eq!(restored, Some(ms(10_100)));
    }

    #[test]
    fn a_stop_before_the_first_sound_waits_out_the_grace() {
        // Stop 300 ms after the press, nothing heard: the player may still be loading.
        let mut back = PutBack::new(ms(300), true, None, false);
        let (presses, restored) = put_back_run(&mut back, ms(300), secs(20), |_| false);
        assert!(presses.is_empty());
        assert_eq!(restored, Some(NOTHING_HEARD));
        // A press that failed has nothing to wait for.
        let mut back = PutBack::new(ms(300), false, None, false);
        assert_eq!(back.next(ms(300)), Step::Restore);
        // Nothing heard at 5 s: the grace is over already.
        let mut back = PutBack::new(NOTHING_HEARD, true, None, false);
        assert_eq!(back.next(NOTHING_HEARD), Step::Restore);
    }

    #[test]
    fn sound_after_a_stop_that_looked_final_is_pressed_for_a_message() {
        // Paused by the rules at 8 s (the slider stood still), but it sounds on: a hidden
        // window. Pressed once its sound outlasts the press tail, quiet 100 ms after.
        let plays = |t: Duration| t <= ms(8_700);
        let mut back = PutBack::new(secs(8), true, Some(ms(7_900)), false).pressed_if_it_plays_on();
        let (presses, restored) = put_back_run(&mut back, secs(8), secs(20), plays);
        assert_eq!(presses.len(), 1, "{presses:?}");
        assert!(
            presses[0] > ms(8_500) && presses[0] <= ms(8_560),
            "{presses:?}"
        );
        assert!(
            restored.is_some_and(|r| r >= presses[0] + PRESS_SETTLE),
            "{restored:?}"
        );
        // A sticker (not marked) that ended by itself is never pressed for sound after it.
        let mut back = PutBack::new(secs(8), true, Some(ms(7_900)), false);
        let (presses, _) = put_back_run(&mut back, secs(8), secs(20), plays);
        assert!(presses.is_empty(), "{presses:?}");
    }

    #[test]
    fn sound_in_the_grace_is_pressed_again_before_the_volume_comes_back() {
        // Stop at 300 ms; the sticker starts at 1.5 s and the press stops it 200 ms later.
        let mut back = PutBack::new(ms(300), true, None, false);
        let (presses, restored) = put_back_run(&mut back, ms(300), secs(20), |t| {
            (ms(1_500)..=ms(1_700)).contains(&t)
        });
        assert_eq!(presses, vec![ms(1_500)]);
        // Settled a second after the press, well before the 5 s grace would have ended.
        assert_eq!(restored, Some(ms(2_500)));
    }

    #[test]
    fn a_press_that_starts_the_item_is_pressed_once_more() {
        // Paused by the owner just before Stop at 2.2 s: the press resumes it, sound from
        // 2.4 s; the second press stops it, with a 100 ms tail.
        let mut back = PutBack::new(ms(2_200), true, Some(ms(1_300)), true);
        let (presses, restored) = put_back_run(&mut back, ms(2_200), secs(20), |t| {
            (ms(2_400)..=ms(2_820)).contains(&t)
        });
        // Sound up to 0.5 s after the first press is still its tail; past it, the item plays.
        assert_eq!(presses, vec![ms(2_200), ms(2_720)]);
        assert_eq!(restored, Some(ms(3_720)));
    }

    #[test]
    fn no_more_than_two_presses_and_the_cap_wins() {
        let mut back = PutBack::new(secs(1), true, Some(secs(1)), true);
        let (presses, restored) = put_back_run(&mut back, secs(1), secs(20), |_| true);
        assert_eq!(presses.len(), MAX_PUT_BACK_PRESSES as usize);
        assert_eq!(restored, Some(secs(1) + QUIET_CAP));
    }
}
