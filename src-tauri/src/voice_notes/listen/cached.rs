//! The browser's own copy of an Instagram voice message, so the listen can end long before the
//! message would finish playing. Chrome, Edge and Brave keep what a page plays in their disk
//! cache (`<User Data>\<profile>\Cache\Cache_Data`), where a body bigger than 16 KB is a file of
//! its own, `f_` and a number, holding the bytes as they came. A voice message is an MP4 with
//! one AAC track.
//!
//! - **Only files that appear after the press.** [`CacheWatch::start`] notes the names already
//!   in every profile's cache just before the play button is pressed; a look considers only
//!   names that weren't there. A message already played earlier, whose copy is older, is
//!   listened to as before.
//! - **Only structure.** A new file is read only if its first bytes are an MP4's `ftyp`, and
//!   then only its boxes are parsed ([`audio_length`]): one track, a sound track (`soun`) in
//!   AAC (`mp4a`), its length, and whether every sample is already in the file. Nothing is
//!   decoded here, and no name, URL or index of the cache is read.
//! - **The one that fits.** It must be as long as the slider's maximum (within
//!   [`LENGTH_SLACK`]), complete, and its size unchanged since the look before. With exactly
//!   one such file its bytes are the message; with none, or more than one, the listen goes on.
//! - **Limits.** Chrome keeps a body fetched in ranges as pieces of 1 MB in separate files, so
//!   a message longer than about a megabyte is never complete in one file and is listened to
//!   to the end, as before. So is a fragmented MP4 (no samples in its sample table), and a
//!   profile in a `--user-data-dir` of its own.
//!
//! Logs: fixed reasons and counts only.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use log::info;

/// How far the copy's length may be from the slider's maximum, in seconds.
pub(crate) const LENGTH_SLACK: f64 = 0.5;
/// The biggest file read in full: a voice message's copy is far smaller.
const MAX_FILE: u64 = 16 * 1024 * 1024;

/// An MP4's sound track as [`audio_length`] reads it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Audio {
    /// The track's length, in seconds.
    pub length: f64,
    /// Every sample of the track lies inside the bytes read.
    pub complete: bool,
}

/// Why bytes are not a voice message's copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotAudio {
    /// Not an MP4, a broken one, or one with a track that isn't AAC sound.
    Other,
    /// The `moov` box hasn't arrived yet: the file is still being written.
    NoMoovYet,
    /// The sample table is empty: a fragmented MP4, not read here.
    Fragmented,
}

/// One box: its type, where its payload starts and where it ends (both in `b`'s offsets).
struct Box4 {
    kind: [u8; 4],
    start: usize,
    end: usize,
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn be64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

/// The boxes laid end to end in `b[start..end]`. A box that runs past `end` is still yielded,
/// with its declared end: the caller decides whether a cut box matters. Stops at a malformed
/// header.
fn boxes(b: &[u8], start: usize, end: usize) -> Vec<Box4> {
    let mut out = Vec::new();
    let mut at = start;
    while at + 8 <= end {
        let Some(size) = be32(b, at) else { break };
        let kind: [u8; 4] = b[at + 4..at + 8].try_into().unwrap_or_default();
        let (size, header) = match size {
            0 => ((end - at) as u64, 8),
            1 => match be64(b, at + 8) {
                Some(large) => (large, 16),
                None => break,
            },
            n => (u64::from(n), 8),
        };
        if size < header as u64 {
            break;
        }
        let Some(box_end) = usize::try_from(size).ok().and_then(|s| at.checked_add(s)) else {
            break;
        };
        out.push(Box4 {
            kind,
            start: at + header,
            end: box_end,
        });
        at = box_end;
    }
    out
}

/// The first child of `parent` of type `kind`, if it lies whole inside `b`.
fn child(b: &[u8], parent: &Box4, kind: &[u8; 4]) -> Option<Box4> {
    boxes(b, parent.start, parent.end.min(b.len()))
        .into_iter()
        .find(|x| &x.kind == kind && x.end <= b.len())
}

fn path(b: &[u8], from: &Box4, kinds: &[&[u8; 4]]) -> Option<Box4> {
    let mut at = child(b, from, kinds[0])?;
    for kind in &kinds[1..] {
        at = child(b, &at, kind)?;
    }
    Some(at)
}

/// Reads `b` as an MP4 of one AAC sound track: its length, and whether all its samples are in
/// `b`. Box structure only; no sample is read.
pub(crate) fn audio_length(b: &[u8]) -> Result<Audio, NotAudio> {
    let top = boxes(b, 0, b.len());
    if top.first().map(|x| &x.kind) != Some(b"ftyp") {
        return Err(NotAudio::Other);
    }
    let Some(moov) = top.iter().find(|x| &x.kind == b"moov") else {
        return Err(NotAudio::NoMoovYet);
    };
    if moov.end > b.len() {
        return Err(NotAudio::NoMoovYet);
    }
    let traks: Vec<Box4> = boxes(b, moov.start, moov.end)
        .into_iter()
        .filter(|x| &x.kind == b"trak")
        .collect();
    let [trak] = traks.as_slice() else {
        return Err(NotAudio::Other);
    };
    let other = || NotAudio::Other;
    let hdlr = path(b, trak, &[b"mdia", b"hdlr"]).ok_or_else(other)?;
    if b.get(hdlr.start + 8..hdlr.start + 12) != Some(b"soun") {
        return Err(NotAudio::Other);
    }
    let mdhd = path(b, trak, &[b"mdia", b"mdhd"]).ok_or_else(other)?;
    let (timescale, duration) = match b.get(mdhd.start) {
        Some(0) => (
            be32(b, mdhd.start + 12),
            be32(b, mdhd.start + 16).map(u64::from),
        ),
        Some(1) => (be32(b, mdhd.start + 20), be64(b, mdhd.start + 24)),
        _ => (None, None),
    };
    let (Some(timescale), Some(duration)) = (timescale, duration) else {
        return Err(NotAudio::Other);
    };
    if timescale == 0 {
        return Err(NotAudio::Other);
    }
    let stbl = path(b, trak, &[b"mdia", b"minf", b"stbl"]).ok_or_else(other)?;
    let stsd = child(b, &stbl, b"stsd").ok_or_else(other)?;
    if b.get(stsd.start + 12..stsd.start + 16) != Some(b"mp4a") {
        return Err(NotAudio::Other);
    }
    let end = samples_end(b, &stbl).ok_or_else(other)?;
    let Some(end) = end else {
        return Err(NotAudio::Fragmented);
    };
    Ok(Audio {
        length: duration as f64 / f64::from(timescale),
        complete: end <= b.len() as u64,
    })
}

/// Where the last sample of the table in `stbl` ends: `Some(None)` for an empty table, `None`
/// for a broken one.
fn samples_end(b: &[u8], stbl: &Box4) -> Option<Option<u64>> {
    let stsz = child(b, stbl, b"stsz")?;
    let fixed = be32(b, stsz.start + 4)?;
    let count = be32(b, stsz.start + 8)?;
    if count == 0 {
        return Some(None);
    }
    // Every count is bounded by the bytes its table really has, so a broken file can't loop.
    let fits = |table: &Box4, header: usize, n: u32, each: usize| {
        (n as usize)
            .checked_mul(each)
            .and_then(|len| len.checked_add(table.start + header))
            .is_some_and(|end| end <= table.end)
    };
    if fixed == 0 && !fits(&stsz, 12, count, 4) {
        return None;
    }
    let size_of = |i: u32| -> Option<u64> {
        if fixed != 0 {
            return Some(u64::from(fixed));
        }
        be32(b, stsz.start + 12 + 4 * i as usize).map(u64::from)
    };
    let stsc = child(b, stbl, b"stsc")?;
    let runs = be32(b, stsc.start + 4)?;
    let run = |i: u32| -> Option<(u32, u32)> {
        let at = stsc.start + 8 + 12 * i as usize;
        Some((be32(b, at)?, be32(b, at + 4)?))
    };
    let (offsets, wide) = match child(b, stbl, b"stco") {
        Some(stco) => (stco, false),
        None => (child(b, stbl, b"co64")?, true),
    };
    let chunks = be32(b, offsets.start + 4)?;
    if !fits(&stsc, 8, runs, 12) || !fits(&offsets, 8, chunks, if wide { 8 } else { 4 }) {
        return None;
    }
    let offset_of = |i: u32| -> Option<u64> {
        if wide {
            be64(b, offsets.start + 8 + 8 * i as usize)
        } else {
            be32(b, offsets.start + 8 + 4 * i as usize).map(u64::from)
        }
    };
    if runs == 0 || chunks == 0 {
        return None;
    }
    let (mut sample, mut last_end, mut r) = (0u32, 0u64, 0u32);
    for chunk in 0..chunks {
        // The run that covers this chunk (chunks are numbered from 1 in the table).
        while r + 1 < runs && run(r + 1)?.0 <= chunk + 1 {
            r += 1;
        }
        let per_chunk = run(r)?.1;
        let mut at = offset_of(chunk)?;
        for _ in 0..per_chunk {
            if sample == count {
                break;
            }
            at = at.checked_add(size_of(sample)?)?;
            sample += 1;
        }
        last_end = last_end.max(at);
    }
    (sample == count).then_some(Some(last_end))
}

/// The disk caches of the browser whose image is `exe`: `Cache\Cache_Data` in every profile of
/// `<local app data>\<vendor>\<product>\User Data`, where vendor and product are the two folders
/// above the browser's `Application` folder (`Google\Chrome`, `Microsoft\Edge`,
/// `BraveSoftware\Brave-Browser`, `Google\Chrome SxS`).
pub(crate) fn cache_dirs(exe: &Path, local_app_data: &Path) -> Vec<PathBuf> {
    let Some(application) = exe.parent() else {
        return Vec::new();
    };
    if !application
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("Application"))
    {
        return Vec::new();
    }
    let (Some(product), Some(vendor)) = (
        application.parent().and_then(Path::file_name),
        application
            .parent()
            .and_then(Path::parent)
            .and_then(Path::file_name),
    ) else {
        return Vec::new();
    };
    let user_data = local_app_data.join(vendor).join(product).join("User Data");
    let Ok(profiles) = std::fs::read_dir(&user_data) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = profiles
        .flatten()
        .map(|p| p.path().join("Cache").join("Cache_Data"))
        .filter(|d| d.is_dir())
        .collect();
    dirs.sort();
    dirs
}

/// The `f_` files in `dir`, by name.
fn body_files(dir: &Path) -> HashSet<OsString> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return HashSet::new();
    };
    entries
        .flatten()
        .map(|e| e.file_name())
        .filter(|n| n.to_str().is_some_and(|n| n.starts_with("f_")))
        .collect()
}

/// The browser's caches as they were just before the press, and what later looks learned.
pub(crate) struct CacheWatch {
    /// Each cache folder and the `f_` names it held before the press.
    before: Vec<(PathBuf, HashSet<OsString>)>,
    /// New files that are no voice message's copy, never read again.
    rejected: HashSet<PathBuf>,
    /// The size each candidate had at the last look.
    sizes: HashMap<PathBuf, u64>,
    /// Whether a look already said why it found nothing (logged once).
    told: bool,
}

impl CacheWatch {
    /// Notes the `f_` files in `dirs` now. `None` when there is no cache to watch.
    pub(crate) fn start(dirs: Vec<PathBuf>) -> Option<CacheWatch> {
        if dirs.is_empty() {
            return None;
        }
        let before = dirs
            .into_iter()
            .map(|d| {
                let names = body_files(&d);
                (d, names)
            })
            .collect();
        Some(CacheWatch {
            before,
            rejected: HashSet::new(),
            sizes: HashMap::new(),
            told: false,
        })
    }

    /// The copy of the message `length` seconds long, if exactly one new file is it, complete
    /// and no longer growing.
    pub(crate) fn look(&mut self, length: f64) -> Option<Vec<u8>> {
        let mut found: Vec<Vec<u8>> = Vec::new();
        let new: Vec<PathBuf> = self
            .before
            .iter()
            .flat_map(|(dir, before)| {
                body_files(dir)
                    .into_iter()
                    .filter(|n| !before.contains(n))
                    .map(|n| dir.join(n))
                    .collect::<Vec<_>>()
            })
            .collect();
        for file in new {
            if self.rejected.contains(&file) {
                continue;
            }
            match self.read(&file, length) {
                Read::Rejected => {
                    self.rejected.insert(file);
                }
                Read::Growing => {}
                Read::Copy(bytes) => found.push(bytes),
            }
        }
        match found.len() {
            1 => found.pop(),
            0 => None,
            n => {
                if !self.told {
                    self.told = true;
                    info!("voice notes: listen: {n} cached copies fit; listening on");
                }
                None
            }
        }
    }

    fn read(&mut self, file: &Path, length: f64) -> Read {
        let Ok(mut f) = std::fs::File::open(file) else {
            return Read::Growing;
        };
        // An MP4 says so in its first 8 bytes: nothing else of another file is read.
        let mut head = [0u8; 8];
        if f.read_exact(&mut head).is_err() {
            return Read::Growing;
        }
        if &head[4..8] != b"ftyp" {
            return Read::Rejected;
        }
        let size = f.metadata().map_or(u64::MAX, |m| m.len());
        if size > MAX_FILE {
            return Read::Rejected;
        }
        let mut bytes = head.to_vec();
        if f.read_to_end(&mut bytes).is_err() {
            return Read::Growing;
        }
        match audio_length(&bytes) {
            Ok(audio) if (audio.length - length).abs() > LENGTH_SLACK => Read::Rejected,
            Ok(Audio { complete: true, .. }) => {
                let was = self.sizes.insert(file.to_path_buf(), bytes.len() as u64);
                if was == Some(bytes.len() as u64) {
                    Read::Copy(bytes)
                } else {
                    Read::Growing
                }
            }
            Ok(_) | Err(NotAudio::NoMoovYet) => Read::Growing,
            Err(NotAudio::Fragmented) => {
                if !self.told {
                    self.told = true;
                    info!("voice notes: listen: the cached copy is fragmented; listening on");
                }
                Read::Rejected
            }
            Err(NotAudio::Other) => Read::Rejected,
        }
    }
}

/// What one new file is, at this look.
enum Read {
    Rejected,
    Growing,
    Copy(Vec<u8>),
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn mp4_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut out = ((payload.len() + 8) as u32).to_be_bytes().to_vec();
        out.extend_from_slice(kind);
        out.extend_from_slice(payload);
        out
    }

    fn full(version: u8, rest: &[u8]) -> Vec<u8> {
        let mut out = vec![version, 0, 0, 0];
        out.extend_from_slice(rest);
        out
    }

    fn u32s(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_be_bytes()).collect()
    }

    /// An MP4 as Instagram's voice messages are laid out: `ftyp`, `moov` (one track), `mdat`.
    /// `samples` sizes, grouped `per_chunk` per chunk; `cut` bytes are left off the end.
    pub(crate) struct Mp4 {
        pub handler: [u8; 4],
        pub codec: [u8; 4],
        pub timescale: u32,
        pub duration: u32,
        pub samples: Vec<u32>,
        pub per_chunk: u32,
        pub moov_last: bool,
        pub tracks: usize,
    }

    impl Default for Mp4 {
        fn default() -> Self {
            Mp4 {
                handler: *b"soun",
                codec: *b"mp4a",
                timescale: 44_100,
                // 12.5 s
                duration: 551_250,
                samples: vec![300; 540],
                per_chunk: 20,
                moov_last: false,
                tracks: 1,
            }
        }
    }

    impl Mp4 {
        pub(crate) fn bytes(&self) -> Vec<u8> {
            let ftyp = mp4_box(b"ftyp", b"isom\0\0\x02\0isomiso2mp41");
            let mdat_payload_len: u32 = self.samples.iter().sum();
            let chunk_count = (self.samples.len() as u32).div_ceil(self.per_chunk.max(1));
            // Two passes: the moov's size doesn't depend on the offsets' values.
            let build = |first_offset: u32| -> Vec<u8> {
                let mut offsets = Vec::new();
                let mut at = first_offset;
                for chunk in 0..chunk_count {
                    offsets.push(at);
                    let from = (chunk * self.per_chunk) as usize;
                    let to = (from + self.per_chunk as usize).min(self.samples.len());
                    at += self.samples[from..to].iter().sum::<u32>();
                }
                let mut stsz = vec![0, 0, 0, 0];
                stsz.extend(u32s(&[0, self.samples.len() as u32]));
                stsz.extend(u32s(&self.samples));
                let mut stco = full(0, &u32s(&[chunk_count]));
                stco.extend(u32s(&offsets));
                let stsd = full(0, &[u32s(&[1]), mp4_box(&self.codec, &[0; 28])].concat());
                let stbl = mp4_box(
                    b"stbl",
                    &[
                        mp4_box(b"stsd", &stsd),
                        mp4_box(b"stts", &full(0, &u32s(&[0]))),
                        mp4_box(b"stsc", &full(0, &u32s(&[1, 1, self.per_chunk, 1]))),
                        mp4_box(b"stsz", &stsz),
                        mp4_box(b"stco", &stco),
                    ]
                    .concat(),
                );
                let mdhd = full(0, &u32s(&[0, 0, self.timescale, self.duration, 0]));
                let mut hdlr = vec![0; 8];
                hdlr.extend_from_slice(&self.handler);
                hdlr.extend_from_slice(&[0; 13]);
                let mdia = mp4_box(
                    b"mdia",
                    &[
                        mp4_box(b"mdhd", &mdhd),
                        mp4_box(b"hdlr", &hdlr),
                        mp4_box(b"minf", &stbl),
                    ]
                    .concat(),
                );
                let trak = mp4_box(b"trak", &mdia);
                let mut moov_payload = mp4_box(b"mvhd", &full(0, &[0; 96]));
                for _ in 0..self.tracks {
                    moov_payload.extend_from_slice(&trak);
                }
                mp4_box(b"moov", &moov_payload)
            };
            let moov_len = build(0).len() as u32;
            let mdat_header = 8;
            let ftyp_len = ftyp.len() as u32;
            let mut mdat = (mdat_payload_len + 8).to_be_bytes().to_vec();
            mdat.extend_from_slice(b"mdat");
            mdat.extend(std::iter::repeat_n(0x21, mdat_payload_len as usize));
            if self.moov_last {
                let moov = build(ftyp_len + mdat_header);
                [ftyp, mdat, moov].concat()
            } else {
                let moov = build(ftyp_len + moov_len + mdat_header);
                [ftyp, moov, mdat].concat()
            }
        }
    }

    #[test]
    fn a_whole_voice_message_is_complete_with_its_length() {
        let bytes = Mp4::default().bytes();
        let audio = audio_length(&bytes).unwrap();
        assert!((audio.length - 12.5).abs() < 1e-9);
        assert!(audio.complete);
    }

    #[test]
    fn a_file_still_arriving_is_not_complete() {
        let bytes = Mp4::default().bytes();
        let cut = &bytes[..bytes.len() - 1];
        assert_eq!(
            audio_length(cut),
            Ok(Audio {
                length: 12.5,
                complete: false
            })
        );
        // moov at the end, not there yet.
        let late = Mp4 {
            moov_last: true,
            ..Mp4::default()
        }
        .bytes();
        assert!(audio_length(&late).unwrap().complete);
        let mdat_only = &late[..late.len() - 200];
        assert_eq!(audio_length(mdat_only), Err(NotAudio::NoMoovYet));
        // The moov itself cut short.
        let head = Mp4::default().bytes();
        assert_eq!(audio_length(&head[..60]), Err(NotAudio::NoMoovYet));
    }

    #[test]
    fn only_one_aac_sound_track_is_a_voice_message() {
        for mp4 in [
            Mp4 {
                handler: *b"vide",
                ..Mp4::default()
            },
            Mp4 {
                codec: *b"Opus",
                ..Mp4::default()
            },
            Mp4 {
                tracks: 2,
                ..Mp4::default()
            },
        ] {
            assert_eq!(audio_length(&mp4.bytes()), Err(NotAudio::Other));
        }
        assert_eq!(
            audio_length(b"\xff\xd8\xff\xe0 a jpeg"),
            Err(NotAudio::Other)
        );
        assert_eq!(audio_length(b""), Err(NotAudio::Other));
    }

    #[test]
    fn an_empty_sample_table_is_fragmented() {
        let mp4 = Mp4 {
            samples: Vec::new(),
            ..Mp4::default()
        };
        assert_eq!(audio_length(&mp4.bytes()), Err(NotAudio::Fragmented));
    }

    #[test]
    fn broken_tables_are_not_read_past_their_end() {
        let bytes = Mp4::default().bytes();
        // Every truncation and every single corrupted byte in the moov parses without a panic.
        for n in 0..bytes.len().min(2000) {
            let _ = audio_length(&bytes[..n]);
            let mut broken = bytes.clone();
            broken[n] ^= 0xff;
            let _ = audio_length(&broken);
        }
    }

    /// A browser laid out as Chrome is: the image under `<vendor>\<product>\Application`, two
    /// profiles with a cache and one without.
    fn browser(root: &Path) -> (PathBuf, PathBuf, Vec<PathBuf>) {
        let exe = root
            .join("Program Files")
            .join("Google")
            .join("Chrome")
            .join("Application")
            .join("chrome.exe");
        let local = root.join("Local");
        let user_data = local.join("Google").join("Chrome").join("User Data");
        let mut caches = Vec::new();
        for profile in ["Default", "Profile 1"] {
            let cache = user_data.join(profile).join("Cache").join("Cache_Data");
            std::fs::create_dir_all(&cache).unwrap();
            caches.push(cache);
        }
        std::fs::create_dir_all(user_data.join("Crashpad")).unwrap();
        (exe, local, caches)
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lv-cached-{name}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_caches_are_every_profile_of_the_browser() {
        let root = temp("dirs");
        let (exe, local, caches) = browser(&root);
        assert_eq!(cache_dirs(&exe, &local), caches);
        // Not under an Application folder: no guess.
        assert!(cache_dirs(&root.join("chrome.exe"), &local).is_empty());
        // No such browser data.
        let edge = root
            .join("Microsoft")
            .join("Edge")
            .join("Application")
            .join("msedge.exe");
        assert!(cache_dirs(&edge, &local).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn only_a_new_complete_copy_of_that_length_is_taken() {
        let root = temp("watch");
        let (exe, local, caches) = browser(&root);
        let message = Mp4::default().bytes();
        // Played before the press: never taken.
        std::fs::write(caches[0].join("f_000001"), &message).unwrap();
        std::fs::write(caches[0].join("data_1"), b"index").unwrap();
        let mut watch = CacheWatch::start(cache_dirs(&exe, &local)).unwrap();
        assert_eq!(watch.look(12.5), None);

        // New files: a picture, a video, a message of another length, then ours arriving.
        std::fs::write(caches[1].join("f_000002"), b"\xff\xd8\xff\xe0 jpeg").unwrap();
        let video = Mp4 {
            handler: *b"vide",
            ..Mp4::default()
        };
        std::fs::write(caches[1].join("f_000003"), video.bytes()).unwrap();
        let other = Mp4 {
            duration: 44_100 * 40,
            ..Mp4::default()
        };
        std::fs::write(caches[1].join("f_000004"), other.bytes()).unwrap();
        std::fs::write(caches[1].join("f_000005"), &message[..message.len() / 2]).unwrap();
        assert_eq!(watch.look(12.5), None);
        // Whole now, but just grown: one more look.
        std::fs::write(caches[1].join("f_000005"), &message).unwrap();
        assert_eq!(watch.look(12.5), None);
        assert_eq!(watch.look(12.5), Some(message.clone()));
        // The slider's maximum may differ a little from the track's length.
        assert_eq!(
            watch.look(12.5 + LENGTH_SLACK - 0.01),
            Some(message.clone())
        );
        assert_eq!(watch.look(12.5 + LENGTH_SLACK + 0.01), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn two_copies_that_fit_are_none() {
        let root = temp("two");
        let (exe, local, caches) = browser(&root);
        let mut watch = CacheWatch::start(cache_dirs(&exe, &local)).unwrap();
        let message = Mp4::default().bytes();
        std::fs::write(caches[0].join("f_00000a"), &message).unwrap();
        std::fs::write(caches[1].join("f_00000b"), &message).unwrap();
        assert_eq!(watch.look(12.5), None);
        assert_eq!(watch.look(12.5), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn no_cache_is_no_watch() {
        assert!(CacheWatch::start(Vec::new()).is_none());
    }
}
