//! Claiming: a pick of the shortcut waits for the file WhatsApp saves, so the card item it
//! opened takes that file, with the note's length and the bubble's position. A voice note's
//! claim waits 10 s and takes only WhatsApp's voice note names; a video's waits 60 s (a video
//! downloads slower) and takes only `WhatsApp Video` names.
//!
//! Design: docs/superpowers/specs/2026-12-07-voice-notes-design.md §5.4 and
//! docs/superpowers/specs/2026-12-08-stickers-videos-design.md §5.2.

use std::time::{Duration, Instant, SystemTime};

use super::card::Anchor;
use super::files::{Kind, WHATSAPP_VIDEO};

/// How long a voice note's claim waits for its file.
const VOICE_NOTE_WINDOW: Duration = Duration::from_secs(10);
/// How long a video's claim waits for its file.
const VIDEO_WINDOW: Duration = Duration::from_secs(60);
/// A file's creation time may read a little before the invoke: the stamp is taken once the
/// invoke returned, and file times are coarse.
const CREATED_SLACK: Duration = Duration::from_millis(500);
/// How WhatsApp names the voice notes it saves.
const VOICE_NOTE_NAMES: [&str; 2] = ["WhatsApp Ptt", "WhatsApp Audio"];

/// How long a claim of `kind` waits for its file.
pub(crate) fn window(kind: Kind) -> Duration {
    match kind {
        Kind::Video => VIDEO_WINDOW,
        _ => VOICE_NOTE_WINDOW,
    }
}

/// The name prefixes WhatsApp gives the files a claim of `kind` waits for.
fn names(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Video => &[WHATSAPP_VIDEO],
        _ => &VOICE_NOTE_NAMES,
    }
}

/// A pick waiting for its file.
#[derive(Clone, Debug)]
pub(crate) struct Claim {
    /// What the pick saved: a voice note or a video.
    pub kind: Kind,
    /// When Download was invoked.
    pub invoked: SystemTime,
    /// When the claim was opened: its [`window`] runs from here.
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

/// Whether `claim` waited its [`window`] without a file.
pub(crate) fn expired(claim: &Claim, now: Instant) -> bool {
    now.saturating_duration_since(claim.opened) >= window(claim.kind)
}

/// Whether the taken file `file_name`, created at `created`, is the one `claim` waits for:
/// within its window, named like WhatsApp's files of its kind, and created after the invoke.
pub(crate) fn belongs(claim: &Claim, file_name: &str, created: SystemTime, now: Instant) -> bool {
    !expired(claim, now)
        && names(claim.kind)
            .iter()
            .any(|prefix| file_name.starts_with(prefix))
        && created >= earliest_created(claim.invoked)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PTT: &str = "WhatsApp Ptt 2026-12-05 at 15.48.07.ogg";
    const VIDEO: &str = "WhatsApp Video 2026-12-08 at 10.00.00.mp4";

    fn claim_of(kind: Kind) -> (Claim, Instant, SystemTime) {
        let opened = Instant::now();
        let invoked = SystemTime::now();
        let claim = Claim {
            kind,
            invoked,
            opened,
            length_secs: Some(94),
            anchor: Anchor::Corner,
            card_id: 3,
        };
        (claim, opened, invoked)
    }

    fn claim() -> (Claim, Instant, SystemTime) {
        claim_of(Kind::VoiceNote)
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
        assert!(!belongs(
            &claim,
            PTT,
            created,
            opened + window(Kind::VoiceNote)
        ));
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

    #[test]
    fn voice_note_claim_unchanged() {
        let (claim, opened, invoked) = claim();
        assert_eq!(window(Kind::VoiceNote), Duration::from_secs(10));
        let created = invoked + Duration::from_millis(800);
        let now = opened + Duration::from_secs(1);
        assert!(belongs(&claim, PTT, created, now));
        // A video's name is not a voice note's.
        assert!(!belongs(&claim, VIDEO, created, now));
        assert!(!belongs(
            &claim,
            PTT,
            created,
            opened + Duration::from_secs(11)
        ));
    }

    #[test]
    fn video_claim_waits_sixty_seconds() {
        let (claim, opened, invoked) = claim_of(Kind::Video);
        assert_eq!(window(Kind::Video), Duration::from_secs(60));
        let created = invoked + Duration::from_secs(40);
        assert!(!expired(&claim, opened + Duration::from_secs(59)));
        assert!(belongs(
            &claim,
            VIDEO,
            created,
            opened + Duration::from_secs(59)
        ));
        assert!(expired(&claim, opened + Duration::from_secs(60)));
        assert!(!belongs(
            &claim,
            VIDEO,
            created,
            opened + Duration::from_secs(60)
        ));
    }

    #[test]
    fn video_claim_takes_whatsapp_video_names_only() {
        let (claim, opened, invoked) = claim_of(Kind::Video);
        let now = opened + Duration::from_secs(5);
        let created = invoked + Duration::from_secs(1);
        assert!(belongs(&claim, VIDEO, created, now));
        for name in [
            PTT,
            "WhatsApp Audio 2026-12-05 at 15.48.07.m4a",
            "signal-2026-12-05-154807.mp4",
            "whatsapp video 2026-12-08.mp4",
            "My WhatsApp Video.mp4",
            "clip.mp4",
        ] {
            assert!(!belongs(&claim, name, created, now), "{name}");
        }
        // Created before the invoke: an older download, not this one.
        assert!(!belongs(
            &claim,
            VIDEO,
            invoked - Duration::from_secs(2),
            now
        ));
    }
}
