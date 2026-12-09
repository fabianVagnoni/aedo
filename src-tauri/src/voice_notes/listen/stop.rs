//! When a listen is over, and when the browser's volume may be put back (spec
//! 2026-12-08-stickers-videos-design.md §5.5 steps 6 and 7). Pure rules: no clock, no I/O, no
//! Windows code. The listen feeds in what it measured, with times since the press.
//!
//! Rules this file enforces:
//!
//! - **A sticker** ends [`STICKER_TAIL`] after its sound: the level was above [`SILENCE_DBFS`]
//!   at some window, then stayed at or below it for a full second. Its sound plays once, so
//!   silence before the sound does not end it.
//! - **An Instagram message** has no silence rule (speech has gaps). Once sound has been heard
//!   it ends when its slider reaches its maximum within [`SLIDER_END_SLACK`], and is
//!   [`Stop::Paused`] when the slider has not moved for [`SLIDER_STILL`]. Before the first
//!   sound neither counts: the slider may still show the maximum of a message played earlier.
//! - **Nothing heard** within [`NOTHING_HEARD`] of the press ends either kind, as does the cap
//!   ([`STICKER_CAP`], [`INSTAGRAM_CAP`]).
//! - **Putting things back**: a sticker still sounding at the stop is pressed again
//!   ([`put_back`]); the volume is restored once the capture has been silent for 100 ms, or
//!   [`QUIET_CAP`] after the stop ([`may_restore`]).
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
/// How close to its maximum the slider's value must be for the message to be over, in the
/// slider's own unit (seconds).
pub(crate) const SLIDER_END_SLACK: f64 = 0.3;
/// How long the slider may stand still, after sound was heard, before the message is paused.
pub(crate) const SLIDER_STILL: Duration = Duration::from_secs(2);
/// How long, at most, to wait for silence after pressing a sticker again (the caller's wait;
/// [`may_restore`] answers the question of the moment).
pub(crate) const PUT_BACK_SILENCE: Duration = Duration::from_secs(2);
/// The longest the volume stays down after the stop.
pub(crate) const QUIET_CAP: Duration = Duration::from_secs(10);
/// Silence long enough for [`may_restore`] to let the volume back up.
const RESTORE_SILENCE: Duration = Duration::from_millis(100);
/// Slack for comparing slider values that are sums of floats (0.3 is not exact).
const SLIDER_EPSILON: f64 = 1e-9;

/// Why a listen is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stop {
    /// The sticker's sound or the message came to its end.
    Ended,
    /// No sound within [`NOTHING_HEARD`] of the press.
    NothingHeard,
    /// The cap for this kind.
    Cap,
    /// An Instagram message whose slider stopped moving after sound was heard.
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
}

impl Rules {
    /// Rules for [`Kind::Sticker`] or [`Kind::VoiceMessage`] (Instagram); any other kind is
    /// treated as an Instagram message without a silence rule.
    pub(crate) fn new(kind: Kind) -> Self {
        Self {
            kind,
            first_heard: None,
            last_heard: None,
            slider: None,
        }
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
        (at >= self.cap()).then_some(Stop::Cap)
    }

    /// One reading of Instagram's slider, `at` since the press: its value and maximum, in
    /// seconds. Never stops a sticker. Its end and its pause both count only once sound has
    /// been heard.
    pub(crate) fn slider(&mut self, at: Duration, value: f64, max: Option<f64>) -> Option<Stop> {
        if self.kind == Kind::Sticker {
            return None;
        }
        // Before any sound the slider may still show the old maximum of a message that was
        // played before; only nothing-heard ends a listen that never hears anything.
        if let (Some(max), true) = (max, self.heard()) {
            if max - value <= SLIDER_END_SLACK + SLIDER_EPSILON {
                return Some(Stop::Ended);
            }
        }
        let moved_at = match self.slider {
            Some((last, since)) if last == value => since,
            _ => at,
        };
        self.slider = Some((value, moved_at));
        // The stillness counts from the sound, not from before it.
        let still_since = moved_at.max(self.first_heard?);
        (at.saturating_sub(still_since) >= SLIDER_STILL).then_some(Stop::Paused)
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

/// What to do about the browser's sound at the stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PutBack {
    /// Nothing is sounding: restore the volume.
    RestoreNow,
    /// Still sounding (a sticker that didn't stop by itself): press its button once more,
    /// then wait for silence.
    PressAgainThenWait,
}

/// What to do at the stop, given whether sound was still arriving.
pub(crate) fn put_back(still_sounding: bool) -> PutBack {
    if still_sounding {
        PutBack::PressAgainThenWait
    } else {
        PutBack::RestoreNow
    }
}

/// Whether the volume may go back up: the capture has been silent for 100 ms, or
/// [`QUIET_CAP`] has passed since the stop.
pub(crate) fn may_restore(since_stop: Duration, silent_for: Duration) -> bool {
    silent_for >= RESTORE_SILENCE || since_stop >= QUIET_CAP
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
    fn instagram_paused_slider_stops_after_two_seconds() {
        let mut rules = Rules::new(Kind::VoiceMessage);
        assert_eq!(rules.window(ms(20), LOUD), None);
        assert_eq!(rules.slider(ms(500), 0.5, Some(30.0)), None);
        assert_eq!(rules.slider(secs(1), 1.0, Some(30.0)), None);
        // Still at 1.0: 1.9 s later is not enough, 2 s is.
        assert_eq!(rules.slider(ms(2900), 1.0, Some(30.0)), None);
        assert_eq!(rules.slider(secs(3), 1.0, Some(30.0)), Some(Stop::Paused));
    }

    #[test]
    fn instagram_paused_slider_counts_only_after_sound() {
        let mut rules = Rules::new(Kind::VoiceMessage);
        // The slider stands still for 4 s while nothing is heard: no pause.
        assert_eq!(rules.slider(ms(500), 0.0, Some(30.0)), None);
        assert_eq!(rules.slider(secs(4), 0.0, Some(30.0)), None);
        // Sound arrives; the two seconds count from here.
        assert_eq!(rules.window(ms(4020), LOUD), None);
        assert_eq!(rules.slider(ms(5000), 0.0, Some(30.0)), None);
        assert_eq!(rules.slider(ms(6020), 0.0, Some(30.0)), Some(Stop::Paused));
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
    fn instagram_cap_at_ten_minutes() {
        let mut rules = Rules::new(Kind::VoiceMessage);
        assert_eq!(rules.window(ms(20), LOUD), None);
        assert_eq!(rules.window(ms(599_980), LOUD), None);
        assert_eq!(rules.window(secs(600), LOUD), Some(Stop::Cap));
    }

    #[test]
    fn put_back_presses_again_only_while_sounding() {
        assert_eq!(put_back(true), PutBack::PressAgainThenWait);
        assert_eq!(put_back(false), PutBack::RestoreNow);
    }

    #[test]
    fn restore_waits_for_silence_up_to_ten_seconds() {
        // Sound still arriving: not yet.
        assert!(!may_restore(ms(500), Duration::ZERO));
        assert!(!may_restore(ms(500), ms(99)));
        assert!(!may_restore(ms(9_999), ms(99)));
        // Silent for 100 ms: now.
        assert!(may_restore(ms(500), ms(100)));
        assert!(may_restore(secs(2), secs(2)));
        // Still sounding at the cap: the cap wins.
        assert!(may_restore(secs(10), Duration::ZERO));
        assert!(may_restore(secs(11), ms(20)));
    }
}
