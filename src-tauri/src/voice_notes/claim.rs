//! Claiming: a pick of the shortcut waits for the file WhatsApp saves, so the card item it
//! opened takes that file, with the note's length and the bubble's position.
//!
//! Design: docs/superpowers/specs/2026-12-07-voice-notes-design.md §5.4.

use std::time::{Duration, Instant, SystemTime};

use super::card::Anchor;

/// How long a claim waits for its file.
pub(crate) const WINDOW: Duration = Duration::from_secs(10);
/// A file's creation time may read a little before the invoke: the stamp is taken once the
/// invoke returned, and file times are coarse.
const CREATED_SLACK: Duration = Duration::from_millis(500);
/// How WhatsApp names the voice notes it saves.
const NAMES: [&str; 2] = ["WhatsApp Ptt", "WhatsApp Audio"];

/// A pick waiting for its file.
#[derive(Clone, Debug)]
pub(crate) struct Claim {
    /// When Download was invoked.
    pub invoked: SystemTime,
    /// When the claim was opened: its [`WINDOW`] runs from here.
    pub opened: Instant,
    /// The note's length from its slider.
    pub length_secs: Option<u32>,
    /// Where the card goes: beside the bubble.
    pub anchor: Anchor,
    /// The card item that shows "Saving".
    pub card_id: u64,
}

/// The earliest creation time a claim's file can have, for a Download invoked at `invoked`.
pub(crate) fn earliest_created(invoked: SystemTime) -> SystemTime {
    invoked.checked_sub(CREATED_SLACK).unwrap_or(invoked)
}

/// Whether `claim` waited its [`WINDOW`] without a file.
pub(crate) fn expired(claim: &Claim, now: Instant) -> bool {
    now.saturating_duration_since(claim.opened) >= WINDOW
}

/// Whether the taken file `file_name`, created at `created`, is the one `claim` waits for:
/// within its window, named like WhatsApp's voice notes, and created after the invoke.
pub(crate) fn belongs(claim: &Claim, file_name: &str, created: SystemTime, now: Instant) -> bool {
    !expired(claim, now)
        && NAMES.iter().any(|prefix| file_name.starts_with(prefix))
        && created >= earliest_created(claim.invoked)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PTT: &str = "WhatsApp Ptt 2026-12-05 at 15.48.07.ogg";

    fn claim() -> (Claim, Instant, SystemTime) {
        let opened = Instant::now();
        let invoked = SystemTime::now();
        let claim = Claim {
            invoked,
            opened,
            length_secs: Some(94),
            anchor: Anchor::Corner,
            card_id: 3,
        };
        (claim, opened, invoked)
    }

    #[test]
    fn file_in_time_belongs() {
        let (claim, opened, invoked) = claim();
        let created = invoked + Duration::from_millis(800);
        assert!(belongs(
            &claim,
            PTT,
            created,
            opened + Duration::from_secs(1)
        ));
        assert!(belongs(
            &claim,
            "WhatsApp Audio 2026-12-05 at 15.48.07.m4a",
            created,
            opened + Duration::from_millis(9_900)
        ));
        // Created a moment before the claim was stamped: still this note, up to 500 ms.
        assert!(belongs(
            &claim,
            PTT,
            invoked - Duration::from_millis(400),
            opened + Duration::from_secs(1)
        ));
        assert_eq!(
            earliest_created(invoked),
            invoked - Duration::from_millis(500)
        );
        assert!(belongs(
            &claim,
            PTT,
            earliest_created(invoked),
            opened + Duration::from_secs(1)
        ));
    }

    #[test]
    fn late_file_does_not_belong() {
        let (claim, opened, invoked) = claim();
        let created = invoked + Duration::from_secs(9);
        assert!(!belongs(&claim, PTT, created, opened + WINDOW));
        assert!(!belongs(
            &claim,
            PTT,
            created,
            opened + Duration::from_secs(12)
        ));
    }

    #[test]
    fn file_created_before_invoke_is_not_claimed() {
        let (claim, opened, invoked) = claim();
        let now = opened + Duration::from_secs(1);
        assert!(!belongs(&claim, PTT, invoked - Duration::from_secs(2), now));
        assert!(!belongs(
            &claim,
            PTT,
            invoked - Duration::from_millis(600),
            now
        ));
    }

    #[test]
    fn non_whatsapp_name_does_not_belong() {
        let (claim, opened, invoked) = claim();
        let now = opened + Duration::from_secs(1);
        let created = invoked + Duration::from_millis(200);
        for name in [
            "voice.ogg",
            "signal-2026-12-05-154807.m4a",
            "whatsapp ptt 2026-12-05.ogg",
            "My WhatsApp Ptt.ogg",
            "WhatsApp Image 2026-12-05 at 15.48.07.jpeg",
        ] {
            assert!(!belongs(&claim, name, created, now), "{name}");
        }
    }

    #[test]
    fn expired_after_ten_seconds() {
        let (claim, opened, _) = claim();
        assert!(!expired(&claim, opened));
        assert!(!expired(&claim, opened + Duration::from_millis(9_999)));
        assert!(expired(&claim, opened + Duration::from_secs(10)));
        assert!(expired(&claim, opened + Duration::from_secs(60)));
    }
}
