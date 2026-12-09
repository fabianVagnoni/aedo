//! Which saved files are voice notes or videos: pure rules on a file name and its first
//! bytes, and on which window was in front when a name appeared (spec §5.2).
//!
//! No I/O here. The watcher decides when to look; these functions decide what it saw.
//! A video counts when a messenger names it (`WhatsApp Video…`, `signal-…`), when it sits in
//! `Telegram Desktop`, or when a messenger was in front as it was saved; so does audio that
//! no messenger names. Nothing else in Downloads is ever taken.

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
    Instagram,
    Unknown,
}

/// What a saved file is, which sets its size cap and its neutral name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    VoiceNote,
    Video,
    Sticker,
    VoiceMessage,
}

/// Whether a saved file is taken as a voice note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wants {
    No,
    /// Ogg-family files are everywhere (music, game audio), so the header decides.
    IfMonoOpus,
    Yes,
    /// A video a messenger names or saved into its own folder.
    Video,
    /// Any other audio or video: only when a messenger was in front as it was saved.
    IfMessengerInFront,
}

/// Larger voice notes are never picked up on their own.
pub(crate) const MAX_AUTO_BYTES: u64 = 32 * 1024 * 1024;
/// Larger videos are never picked up on their own.
pub(crate) const MAX_VIDEO_BYTES: u64 = 128 * 1024 * 1024;
/// How WhatsApp names the videos it saves (the claim of a pick looks for it too). To be
/// confirmed on the device.
pub(crate) const WHATSAPP_VIDEO: &str = "WhatsApp Video";
/// The extensions of a video file.
pub(crate) const VIDEO_EXTENSIONS: [&str; 4] = ["mp4", "mov", "m4v", "webm"];

const PARTIAL_EXTENSIONS: [&str; 5] = ["crdownload", "part", "tmp", "partial", "download"];
const OGG_FAMILY: [&str; 3] = ["ogg", "opus", "oga"];
const MESSENGER_AUDIO: [&str; 5] = ["m4a", "mp3", "aac", "wav", "weba"];
/// Browser executables whose window title can say which messenger's web page is open.
const BROWSERS: [&str; 4] = ["chrome.exe", "msedge.exe", "brave.exe", "firefox.exe"];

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

/// Whether the extension is a video's.
fn is_video_extension(ext: &str) -> bool {
    VIDEO_EXTENSIONS.contains(&ext)
}

/// Whether a file with this name is taken, given whether it sits in `Telegram Desktop`.
pub(crate) fn wants(file_name: &str, in_telegram_folder: bool) -> Wants {
    if is_partial(file_name) {
        return Wants::No;
    }
    let Some(ext) = extension_lower(file_name) else {
        return Wants::No;
    };
    let ext = ext.as_str();
    let video = is_video_extension(ext);
    if video
        && (in_telegram_folder
            || [WHATSAPP_VIDEO, "signal-"]
                .iter()
                .any(|p| starts_with_ignore_case(file_name, p)))
    {
        Wants::Video
    } else if OGG_FAMILY.contains(&ext) {
        Wants::IfMonoOpus
    } else if MESSENGER_AUDIO.contains(&ext)
        && ["WhatsApp Audio", "WhatsApp Ptt", "signal-"]
            .iter()
            .any(|p| starts_with_ignore_case(file_name, p))
    {
        Wants::Yes
    } else if video || MESSENGER_AUDIO.contains(&ext) {
        Wants::IfMessengerInFront
    } else {
        Wants::No
    }
}

/// What a file with this name is: a video by its extension, else a voice note.
pub(crate) fn kind_of(file_name: &str) -> Kind {
    if extension_lower(file_name).is_some_and(|ext| is_video_extension(&ext)) {
        Kind::Video
    } else {
        Kind::VoiceNote
    }
}

/// The size above which a file of this kind is not taken on its own.
pub(crate) fn max_bytes(kind: Kind) -> u64 {
    match kind {
        Kind::Video => MAX_VIDEO_BYTES,
        _ => MAX_AUTO_BYTES,
    }
}

/// The messenger a foreground window belongs to, from its executable's name and its
/// title: a messenger's own app, or a browser showing its web page. Neither is kept.
pub(crate) fn messenger_in_front(exe: &str, title: &str) -> Option<App> {
    if exe.eq_ignore_ascii_case("Telegram.exe") {
        return Some(App::Telegram);
    }
    if exe.eq_ignore_ascii_case("Signal.exe") {
        return Some(App::Signal);
    }
    if !BROWSERS.iter().any(|b| exe.eq_ignore_ascii_case(b)) {
        return None;
    }
    let title = title.to_ascii_lowercase();
    if title.contains("whatsapp") {
        Some(App::WhatsApp)
    } else if title.contains("telegram") {
        Some(App::Telegram)
    } else {
        None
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
pub(crate) fn neutral_name(app: App, kind: Kind, ext: &str) -> String {
    let from = match app {
        App::WhatsApp => " from WhatsApp",
        App::Telegram => " from Telegram",
        App::Signal => " from Signal",
        App::Instagram => " from Instagram",
        App::Unknown => "",
    };
    let what = match kind {
        Kind::VoiceNote => "Voice note",
        Kind::Video => "Video",
        Kind::Sticker => "Sticker",
        Kind::VoiceMessage => "Voice message",
    };
    format!("{what}{from}.{ext}")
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
            assert_eq!(wants(n, false), Wants::IfMonoOpus);
        }
    }
    #[test]
    fn other_audio_counts_only_with_a_messenger_name() {
        assert_eq!(
            wants("WhatsApp Audio 2026-12-05 at 1.2.3.m4a", false),
            Wants::Yes
        );
        assert_eq!(wants("signal-2026-12-05-120000.aac", false), Wants::Yes);
        assert_eq!(wants("WhatsApp Ptt 2026.amr", false), Wants::No);
    }
    #[test]
    fn other_audio_needs_a_messenger_in_front() {
        assert_eq!(wants("song.mp3", false), Wants::IfMessengerInFront);
        assert_eq!(wants("clip.WAV", false), Wants::IfMessengerInFront);
        assert_eq!(wants("report.pdf", false), Wants::No);
        assert_eq!(wants("WhatsApp Ptt 2026.amr", false), Wants::No);
    }
    #[test]
    fn messenger_videos_are_wanted() {
        for n in [
            "WhatsApp Video 2026-12-08 at 10.00.00.mp4",
            "signal-2026-12-08-100000.mp4",
        ] {
            assert_eq!(wants(n, false), Wants::Video, "{n}");
        }
        assert_eq!(wants("holiday.mp4", false), Wants::IfMessengerInFront);
        assert_eq!(wants("holiday.WEBM", false), Wants::IfMessengerInFront);
        assert_eq!(wants("WhatsApp Video x.mp4.crdownload", false), Wants::No);
        // Any video in Telegram's own folder, whatever its name.
        assert_eq!(wants("holiday.mp4", true), Wants::Video);
        assert_eq!(wants("holiday.mp4", false), Wants::IfMessengerInFront);
        assert_eq!(wants("song.mp3", true), Wants::IfMessengerInFront);
        assert_eq!(wants("x.mp4.part", true), Wants::No);
    }
    #[test]
    fn video_cap_is_128_mb() {
        assert_eq!(MAX_VIDEO_BYTES, 128 * 1024 * 1024);
        assert_eq!(max_bytes(Kind::Video), MAX_VIDEO_BYTES);
        assert_eq!(max_bytes(Kind::VoiceNote), MAX_AUTO_BYTES);
        assert_eq!(kind_of("a.MOV"), Kind::Video);
        assert_eq!(kind_of("a.m4v"), Kind::Video);
        assert_eq!(kind_of("a.ogg"), Kind::VoiceNote);
        assert_eq!(kind_of("a"), Kind::VoiceNote);
    }
    #[test]
    fn messenger_windows_are_recognised() {
        assert_eq!(messenger_in_front("Telegram.exe", ""), Some(App::Telegram));
        assert_eq!(messenger_in_front("signal.exe", ""), Some(App::Signal));
        assert_eq!(
            messenger_in_front("chrome.exe", "Telegram Web - Google Chrome"),
            Some(App::Telegram)
        );
        assert_eq!(
            messenger_in_front("msedge.exe", "(2) WhatsApp - Edge"),
            Some(App::WhatsApp)
        );
        assert_eq!(
            messenger_in_front("Firefox.exe", "whatsapp"),
            Some(App::WhatsApp)
        );
        assert_eq!(messenger_in_front("chrome.exe", "YouTube"), None);
        assert_eq!(messenger_in_front("Code.exe", "WhatsApp notes"), None);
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
            assert_eq!(wants(n, false), Wants::No);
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
        assert_eq!(code(App::Instagram), "\"instagram\"");
        assert_eq!(code(App::Unknown), "\"unknown\"");
    }

    #[test]
    fn neutral_names_by_kind() {
        let n = |app, kind, ext| neutral_name(app, kind, ext);
        assert_eq!(
            n(App::WhatsApp, Kind::VoiceNote, "ogg"),
            "Voice note from WhatsApp.ogg"
        );
        assert_eq!(n(App::Unknown, Kind::VoiceNote, "m4a"), "Voice note.m4a");
        assert_eq!(
            n(App::WhatsApp, Kind::Video, "mp4"),
            "Video from WhatsApp.mp4"
        );
        assert_eq!(n(App::Unknown, Kind::Video, "mp4"), "Video.mp4");
        assert_eq!(
            n(App::WhatsApp, Kind::Sticker, "wav"),
            "Sticker from WhatsApp.wav"
        );
        assert_eq!(
            n(App::Instagram, Kind::VoiceMessage, "wav"),
            "Voice message from Instagram.wav"
        );
    }
}
