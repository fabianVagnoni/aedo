//! Which saved files are voice notes: pure rules on a file name and its first bytes.
//!
//! No I/O here. The watcher decides when to look; these functions decide what it saw.

use serde::{Deserialize, Serialize};
use specta::Type;

/// The messenger a voice note came from, as far as the file tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub(crate) enum App {
    #[serde(rename = "whatsapp")]
    WhatsApp,
    Telegram,
    Signal,
    Unknown,
}

/// Whether a saved file is taken as a voice note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wants {
    No,
    /// Ogg-family files are everywhere (music, game audio), so the header decides.
    IfMonoOpus,
    Yes,
}

/// Larger files are never picked up on their own.
pub(crate) const MAX_AUTO_BYTES: u64 = 32 * 1024 * 1024;

const PARTIAL_EXTENSIONS: [&str; 5] = ["crdownload", "part", "tmp", "partial", "download"];
const OGG_FAMILY: [&str; 3] = ["ogg", "opus", "oga"];
const MESSENGER_AUDIO: [&str; 5] = ["m4a", "mp3", "aac", "wav", "weba"];

/// The part after the last dot, lowercased. None when there is no dot.
fn extension_lower(file_name: &str) -> Option<String> {
    file_name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
}

fn starts_with_ignore_case(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len()
        && s.is_char_boundary(prefix.len())
        && s[..prefix.len()].eq_ignore_ascii_case(prefix)
}

/// True for a browser's or messenger's unfinished download.
pub(crate) fn is_partial(file_name: &str) -> bool {
    extension_lower(file_name).is_some_and(|ext| PARTIAL_EXTENSIONS.contains(&ext.as_str()))
}

/// Whether a file with this name is a voice note.
pub(crate) fn wants(file_name: &str) -> Wants {
    if is_partial(file_name) {
        return Wants::No;
    }
    let Some(ext) = extension_lower(file_name) else {
        return Wants::No;
    };
    if OGG_FAMILY.contains(&ext.as_str()) {
        Wants::IfMonoOpus
    } else if MESSENGER_AUDIO.contains(&ext.as_str())
        && ["WhatsApp Audio", "WhatsApp Ptt", "signal-"]
            .iter()
            .any(|p| starts_with_ignore_case(file_name, p))
    {
        Wants::Yes
    } else {
        Wants::No
    }
}

/// True when the first bytes of a file are an Ogg stream whose first packet is an
/// Opus header with one channel. `head` should hold at least the first 64 bytes.
pub(crate) fn is_mono_opus(head: &[u8]) -> bool {
    if !head.starts_with(b"OggS") {
        return false;
    }
    let window = &head[..head.len().min(64)];
    let Some(p) = window.windows(8).position(|w| w == b"OpusHead") else {
        return false;
    };
    // OpusHead: 8 bytes of magic, 1 of version, then the channel count.
    p + 9 < head.len() && head[p + 9] == 1
}

/// The messenger a file came from: its name first, then the folder it sits in.
pub(crate) fn app_of(file_name: &str, in_telegram_folder: bool) -> App {
    if starts_with_ignore_case(file_name, "WhatsApp") {
        App::WhatsApp
    } else if starts_with_ignore_case(file_name, "signal-") {
        App::Signal
    } else if in_telegram_folder {
        App::Telegram
    } else {
        App::Unknown
    }
}

/// A name that does not carry the original's (it can hold a contact or a date).
pub(crate) fn neutral_name(app: App, ext: &str) -> String {
    match app {
        App::WhatsApp => format!("Voice note from WhatsApp.{ext}"),
        App::Telegram => format!("Voice note from Telegram.{ext}"),
        App::Signal => format!("Voice note from Signal.{ext}"),
        App::Unknown => format!("Voice note.{ext}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_head() -> Vec<u8> {
        let bytes = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/tone_440hz_mono.opus"
        ))
        .unwrap();
        bytes[..64].to_vec()
    }
    fn opus_head_at(head: &[u8]) -> usize {
        head.windows(8).position(|w| w == b"OpusHead").unwrap()
    }

    #[test]
    fn ogg_family_needs_the_header_check() {
        for n in ["WhatsApp Ptt 2026-12-05 at 15.48.07.ogg", "x.OPUS", "y.oga"] {
            assert_eq!(wants(n), Wants::IfMonoOpus);
        }
    }
    #[test]
    fn other_audio_counts_only_with_a_messenger_name() {
        assert_eq!(wants("WhatsApp Audio 2026-12-05 at 1.2.3.m4a"), Wants::Yes);
        assert_eq!(wants("signal-2026-12-05-120000.aac"), Wants::Yes);
        assert_eq!(wants("WhatsApp Ptt 2026.amr"), Wants::No);
        assert_eq!(wants("song.mp3"), Wants::No);
        assert_eq!(wants("report.pdf"), Wants::No);
    }
    #[test]
    fn partial_names_are_never_wanted() {
        for n in [
            "Unconfirmed 1234.crdownload",
            "WhatsApp Ptt.ogg.part",
            "a.ogg.tmp",
            "b.partial",
            "c.download",
        ] {
            assert!(is_partial(n));
            assert_eq!(wants(n), Wants::No);
        }
    }
    #[test]
    fn mono_opus_header_is_recognised() {
        let head = fixture_head();
        let p = opus_head_at(&head);
        assert!(is_mono_opus(&head));
        let mut stereo = head.clone();
        stereo[p + 9] = 2;
        assert!(!is_mono_opus(&stereo));
        let mut vorbis = head.clone();
        vorbis[p..p + 8].copy_from_slice(b"\x01vorbisX");
        assert!(!is_mono_opus(&vorbis));
        assert!(!is_mono_opus(&head[..p + 9]));
        assert!(!is_mono_opus(b"OggS"));
    }
    #[test]
    fn app_comes_from_the_name_or_the_folder() {
        assert_eq!(app_of("WhatsApp Ptt 2026.ogg", false), App::WhatsApp);
        assert_eq!(app_of("audio_2026.ogg", true), App::Telegram);
        assert_eq!(app_of("signal-2026.aac", false), App::Signal);
        assert_eq!(app_of("x.ogg", false), App::Unknown);
    }
    #[test]
    fn app_codes_are_plain_names() {
        let code = |app| serde_json::to_string(&app).unwrap();
        assert_eq!(code(App::WhatsApp), "\"whatsapp\"");
        assert_eq!(code(App::Telegram), "\"telegram\"");
        assert_eq!(code(App::Signal), "\"signal\"");
        assert_eq!(code(App::Unknown), "\"unknown\"");
    }

    #[test]
    fn neutral_name_hides_the_original() {
        assert_eq!(
            neutral_name(App::WhatsApp, "ogg"),
            "Voice note from WhatsApp.ogg"
        );
        assert_eq!(neutral_name(App::Unknown, "m4a"), "Voice note.m4a");
    }
}
