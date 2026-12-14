//! The browser's own copy of an Instagram voice message, so the listen can end long before the
//! message would finish playing. Chrome, Edge and Brave keep what a page plays in their disk
//! cache (`<User Data>\<profile>\Cache\Cache_Data`), where a body bigger than 16 KB is a file of
//! its own, `f_` and a number, holding the bytes as they came. A voice message is an MP4 with
//! one AAC track.
//!
//! - **Recent files first.** [`CacheWatch::start`] notes, just before the play button is
//!   pressed, the names (and sizes) in every profile's cache last written more than [`RECENT`]
//!   earlier. A look considers the others first: Instagram fetches a voice message as soon as
//!   it is on screen, so its copy is often written shortly before the press, else while it
//!   plays.
//! - **Then older files, checked against what was heard.** A message played again in a chat
//!   left open has its copy written long before: the browser plays it from the cache and
//!   writes nothing new. When no recent file is a copy, none is still being written and none
//!   is in doubt, the older files are looked at, but only those whose size could be the
//!   message ([`MIN_RATE`] to [`MAX_RATE`] for a whole copy, or a 1 MiB first piece), and
//!   exactly one copy must fit, as for recent ones. Being older, it could be another message
//!   of the same length, so it is taken only when its sound matches what was heard at the
//!   place the slider showed ([`super::heard`]).
//! - **Only structure.** A new file is read only if its first bytes are an MP4's `ftyp`, and
//!   then only its boxes are parsed ([`audio_length`]): one track, a sound track (`soun`) in
//!   AAC (`mp4a`), its length, and whether every sample is already in the file. Nothing is
//!   decoded here, and no name, URL or index of the cache is read.
//! - **The one that fits.** It must be as long as the slider's maximum (within
//!   [`LENGTH_SLACK`]), complete, and its size unchanged since the look before. With exactly
//!   one such copy its bytes are the message; with none, or two that differ, the listen goes
//!   on. Copies with the same bytes are one (the same message, cached under two addresses).
//! - **Pieces.** Chrome keeps a body fetched in ranges as pieces of [`PIECE`] (1 MiB) in
//!   separate files, so a message over a megabyte (about two minutes) starts in a 1 MiB file
//!   whose samples run past its end. Its sample table says how long the whole copy is, so the
//!   rest is one new file of exactly the remainder, after up to one more new 1 MiB file: those
//!   are joined in that order ([`MAX_PIECES`] at most, so the order can't be in doubt). Of
//!   the other files only the size is read, and their bytes only when they complete the copy
//!   exactly; if pieces that differ fit the same place, the listen goes on.
//! - **Limits.** A message in more than [`MAX_PIECES`] pieces (about six minutes) is listened
//!   to to the end, as before. So is a fragmented MP4 (no samples in its sample table), and a
//!   profile in a `--user-data-dir` of its own.
//!
//! Logs: fixed reasons and counts only.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use log::info;

use super::heard::{levels_of, score, Heard, MATCH};

/// How far the copy's length may be from the slider's maximum, in seconds.
pub(crate) const LENGTH_SLACK: f64 = 0.5;
/// The biggest file read in full: a voice message's copy is far smaller.
const MAX_FILE: u64 = 16 * 1024 * 1024;
/// How long before the press a cache file may have been written and still be looked at.
pub(crate) const RECENT: Duration = Duration::from_secs(30 * 60);
/// The size of each piece of a body the browser keeps in pieces (Chrome's sparse entries).
pub(crate) const PIECE: u64 = 1024 * 1024;
/// The most pieces a copy is joined from: a first piece, one whole piece and the remainder.
const MAX_PIECES: u64 = 3;
/// How many looks a recent first piece waits for its other pieces before the older files are
/// looked at instead (2 s at a look every 500 ms).
const HEAD_WAIT_LOOKS: u32 = 4;
/// The smallest size per second of a whole older copy looked at: 16 kbit/s (Instagram's
/// voice messages measured 64 kbit/s).
const MIN_RATE: f64 = 2.0 * 1024.0;
/// The largest: 320 kbit/s.
const MAX_RATE: f64 = 40.0 * 1024.0;

/// An MP4's sound track as [`audio_length`] reads it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Audio {
    /// The track's length, in seconds.
    pub length: f64,
    /// Every sample of the track lies inside the bytes read.
    pub complete: bool,
    /// Where the last sample ends: the size of the whole copy when the samples come last.
    pub end: u64,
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
        end,
    })
}

/// A fragmented MP4's length, in seconds, from its `mehd` (in the movie's timescale, from
/// `mvhd`). `None` without one.
fn fragmented_length(b: &[u8]) -> Option<f64> {
    let moov = boxes(b, 0, b.len())
        .into_iter()
        .find(|x| &x.kind == b"moov" && x.end <= b.len())?;
    let mvhd = child(b, &moov, b"mvhd")?;
    let mehd = path(b, &moov, &[b"mvex", b"mehd"])?;
    let timescale = match b.get(mvhd.start)? {
        0 => be32(b, mvhd.start + 12)?,
        _ => be32(b, mvhd.start + 20)?,
    };
    let duration = match b.get(mehd.start)? {
        0 => u64::from(be32(b, mehd.start + 4)?),
        _ => be64(b, mehd.start + 4)?,
    };
    (timescale > 0).then(|| duration as f64 / f64::from(timescale))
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

/// The `f_` files in `dir`, by name; with `older_than`, only those last written before it.
fn body_files(dir: &Path, older_than: Option<SystemTime>) -> HashSet<OsString> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return HashSet::new();
    };
    entries
        .flatten()
        .filter(|e| {
            older_than.is_none_or(|cut| {
                e.metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t < cut)
            })
        })
        .map(|e| e.file_name())
        .filter(|n| n.to_str().is_some_and(|n| n.starts_with("f_")))
        .collect()
}

/// The `f_` files in `dir` last written before `cut`, with their sizes.
fn older_files(dir: &Path, cut: SystemTime) -> Vec<(PathBuf, u64)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with("f_")))
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            (meta.modified().ok()? < cut).then(|| (e.path(), meta.len()))
        })
        .collect()
}

/// One of `files` when all hold the same bytes (the first by name), else `None`.
fn the_same(mut files: Vec<PathBuf>) -> Option<PathBuf> {
    files.sort();
    let first = files.first()?.clone();
    if files.len() > 1 {
        let bytes = std::fs::read(&first).ok()?;
        for other in &files[1..] {
            if std::fs::read(other).ok()? != bytes {
                return None;
            }
        }
    }
    Some(first)
}

/// The browser's caches as they were just before the press, and what later looks learned.
pub(crate) struct CacheWatch {
    /// Each cache folder and the `f_` names in it written long before the press.
    before: Vec<(PathBuf, HashSet<OsString>)>,
    /// Those older files, with their sizes then.
    older: Vec<(PathBuf, u64)>,
    /// What each older copy scored against what was heard, once enough was heard.
    scores: HashMap<Vec<u8>, f32>,
    /// New files that are no voice message's copy, never read again.
    rejected: HashSet<PathBuf>,
    /// The rejected files that aren't the start of an MP4: maybe a copy's later pieces.
    tails: HashSet<PathBuf>,
    /// The size each candidate had at the last look.
    sizes: HashMap<PathBuf, u64>,
    /// Whether a look already said why it found nothing (logged once).
    told: bool,
    /// The size each recent file still being written had at the last look.
    growing: HashMap<PathBuf, u64>,
    /// How many looks at the recent files there were.
    looks: u32,
    /// How a copy's window levels are read ([`levels_of`]; tests give their own).
    levels: fn(&[u8], usize) -> Option<Vec<f32>>,
}

impl CacheWatch {
    /// Notes the `f_` files in `dirs` now. `None` when there is no cache to watch.
    pub(crate) fn start(dirs: Vec<PathBuf>) -> Option<CacheWatch> {
        if dirs.is_empty() {
            return None;
        }
        let cut = SystemTime::now().checked_sub(RECENT);
        let older: Vec<(PathBuf, u64)> = cut
            .map(|cut| dirs.iter().flat_map(|d| older_files(d, cut)).collect())
            .unwrap_or_default();
        let before = dirs
            .into_iter()
            .map(|d| {
                let names = older
                    .iter()
                    .filter(|(f, _)| f.parent() == Some(d.as_path()))
                    .filter_map(|(f, _)| f.file_name().map(OsString::from))
                    .collect();
                (d, names)
            })
            .collect();
        Some(CacheWatch {
            before,
            older,
            scores: HashMap::new(),
            rejected: HashSet::new(),
            tails: HashSet::new(),
            sizes: HashMap::new(),
            told: false,
            growing: HashMap::new(),
            looks: 0,
            levels: levels_of,
        })
    }

    /// The copy of the message `length` seconds long: exactly one recent copy (or set of
    /// pieces) complete and no longer growing; else, when no recent file is still in doubt,
    /// exactly one older copy, and only if it matches what was `heard`.
    pub(crate) fn look(&mut self, length: f64, heard: &Heard) -> Option<Vec<u8>> {
        match self.look_recent(length) {
            Looked::Copy(copy) => Some(copy),
            Looked::Undecided => None,
            Looked::Nothing => self.look_older(length, heard),
        }
    }

    fn look_recent(&mut self, length: f64) -> Looked {
        let mut found: Vec<Vec<u8>> = Vec::new();
        let mut undecided = false;
        let new: Vec<PathBuf> = self
            .before
            .iter()
            .flat_map(|(dir, before)| {
                body_files(dir, None)
                    .into_iter()
                    .filter(|n| !before.contains(n))
                    .map(|n| dir.join(n))
                    .collect::<Vec<_>>()
            })
            .collect();
        let mut heads = Vec::new();
        for file in new {
            if self.rejected.contains(&file) {
                continue;
            }
            match self.read(&file, length) {
                Read::Rejected => {
                    self.rejected.insert(file);
                }
                Read::Fragmented { fits } => {
                    // Said only of a new one as long as the message: a video's sound is often
                    // fragmented too.
                    if fits && !self.told {
                        self.told = true;
                        info!("voice notes: listen: the cached copy is fragmented; listening on");
                    }
                    self.rejected.insert(file);
                }
                Read::Tail => {
                    self.rejected.insert(file.clone());
                    self.tails.insert(file);
                }
                Read::Growing => {
                    // Only while it really grows: a download left half done stays as it is.
                    let size = std::fs::metadata(&file).map_or(0, |m| m.len());
                    undecided |= self.growing.insert(file, size) != Some(size);
                }
                Read::Copy(bytes) => found.push(bytes),
                Read::Head { bytes, end } => heads.push((file, bytes, end)),
            }
        }
        // After every new file is sorted, so each head sees all the tails.
        let tails: Vec<(PathBuf, u64)> = self
            .tails
            .iter()
            .filter_map(|t| Some((t.clone(), std::fs::metadata(t).ok()?.len())))
            .collect();
        self.looks += 1;
        for (head, bytes, end) in heads {
            match self.join(&head, bytes, end, length, &tails) {
                Some(whole) => found.push(whole),
                // Its other pieces may be on their way, for a while.
                None => undecided |= self.looks <= HEAD_WAIT_LOOKS,
            }
        }
        match self.one_of(found) {
            Some(Ok(copy)) => Looked::Copy(copy),
            Some(Err(())) => Looked::Undecided,
            None if undecided => Looked::Undecided,
            None => Looked::Nothing,
        }
    }

    /// The one copy among `found` (copies with the same bytes are one): `None` for none,
    /// `Err` for two that differ.
    fn one_of(&mut self, mut found: Vec<Vec<u8>>) -> Option<Result<Vec<u8>, ()>> {
        found.sort();
        found.dedup();
        match found.len() {
            0 => None,
            1 => found.pop().map(Ok),
            n => {
                if !self.told {
                    self.told = true;
                    info!("voice notes: listen: {n} cached copies fit; listening on");
                }
                Some(Err(()))
            }
        }
    }

    /// The one older copy of the message, if it matches what was heard.
    fn look_older(&mut self, length: f64, heard: &Heard) -> Option<Vec<u8>> {
        let whole = (length * MIN_RATE) as u64..=((length * MAX_RATE) as u64).min(MAX_FILE);
        let candidates: Vec<PathBuf> = self
            .older
            .iter()
            .filter(|(_, size)| *size == PIECE || whole.contains(size))
            .map(|(f, _)| f.clone())
            .collect();
        let mut found = Vec::new();
        let mut heads = Vec::new();
        for file in candidates {
            if self.rejected.contains(&file) {
                continue;
            }
            match self.read(&file, length) {
                Read::Rejected | Read::Fragmented { .. } | Read::Tail => {
                    self.rejected.insert(file);
                }
                Read::Growing => {}
                Read::Copy(bytes) => found.push(bytes),
                Read::Head { bytes, end } => heads.push((file, bytes, end)),
            }
        }
        let tails = self.older.clone();
        for (head, bytes, end) in heads {
            if let Some(whole) = self.join(&head, bytes, end, length, &tails) {
                found.push(whole);
            }
        }
        let copy = self.one_of(found)?.ok()?;
        let matched = match self.scores.get(&copy) {
            Some(matched) => *matched,
            None => {
                let windows = heard.needs()?;
                let matched = (self.levels)(&copy, windows)
                    .and_then(|levels| score(heard, &levels))
                    .unwrap_or(f32::MIN);
                self.scores.insert(copy.clone(), matched);
                info!(
                    "voice notes: listen: an older cached copy fits; it matches what was heard at {matched:.2}"
                );
                matched
            }
        };
        (matched >= MATCH).then_some(copy)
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
            return Read::Tail;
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
            Ok(Audio { end, .. }) if bytes.len() as u64 == PIECE && end > PIECE => {
                Read::Head { bytes, end }
            }
            Ok(_) | Err(NotAudio::NoMoovYet) => Read::Growing,
            Err(NotAudio::Fragmented) => Read::Fragmented {
                fits: fragmented_length(&bytes).is_some_and(|l| (l - length).abs() <= LENGTH_SLACK),
            },
            Err(NotAudio::Other) => Read::Rejected,
        }
    }
}

impl CacheWatch {
    /// The whole copy whose first piece is `head` (its `bytes`), `end` bytes long: the new
    /// files in the same cache whose sizes are exactly the pieces still missing, when only one
    /// set of files fits and it hasn't changed since the look before.
    fn join(
        &mut self,
        head: &Path,
        bytes: Vec<u8>,
        end: u64,
        length: f64,
        pool: &[(PathBuf, u64)],
    ) -> Option<Vec<u8>> {
        let pieces = end.div_ceil(PIECE);
        if pieces > MAX_PIECES {
            if !self.told {
                self.told = true;
                info!("voice notes: listen: the cached copy is in {pieces} pieces; listening on");
            }
            return None;
        }
        let last = end - (pieces - 1) * PIECE;
        let dir = head.parent()?;
        let sized: Vec<(&PathBuf, u64)> = pool
            .iter()
            .filter(|(t, _)| t.parent() == Some(dir) && t.as_path() != head)
            .map(|(t, size)| (t, *size))
            .collect();
        let of = |size: u64| -> Vec<PathBuf> {
            sized
                .iter()
                .filter(|(_, s)| *s == size)
                .map(|(t, _)| (*t).clone())
                .collect()
        };
        let order = match pieces {
            2 => vec![the_same(of(last))?],
            3 if last != PIECE => vec![the_same(of(PIECE))?, the_same(of(last))?],
            _ => return None,
        };
        // Pieces only reach their size when whole; one more look makes sure none is rewritten.
        let key = order.iter().fold(end, |k, p| k ^ hash(p));
        if self.sizes.insert(head.to_path_buf(), key) != Some(key) {
            return None;
        }
        let mut whole = bytes;
        for piece in &order {
            whole.extend(std::fs::read(piece).ok()?);
        }
        match audio_length(&whole) {
            Ok(audio) if audio.complete && (audio.length - length).abs() <= LENGTH_SLACK => {
                info!("voice notes: listen: the cached copy was in {pieces} pieces");
                Some(whole)
            }
            _ => None,
        }
    }
}

fn hash(p: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    p.hash(&mut h);
    h.finish()
}

/// What a look at the recent files found.
enum Looked {
    Copy(Vec<u8>),
    /// Nothing yet, but a file may still become the copy, or copies are in doubt.
    Undecided,
    Nothing,
}

/// What one new file is, at this look.
enum Read {
    Rejected,
    /// A fragmented MP4, never taken; `fits` when its own length is the message's.
    Fragmented {
        fits: bool,
    },
    /// Not the start of an MP4: maybe a later piece of one.
    Tail,
    Growing,
    Copy(Vec<u8>),
    /// The first piece of a copy kept in pieces, `end` bytes long in all.
    Head {
        bytes: Vec<u8>,
        end: u64,
    },
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::heard::tests::{heard_of, speech};
    use super::*;

    /// Nothing heard yet: no older copy can match.
    fn unheard() -> Heard<'static> {
        Heard {
            levels: &[],
            at: None,
        }
    }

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
        let audio = audio_length(cut).unwrap();
        assert_eq!((audio.length, audio.complete), (12.5, false));
        assert_eq!(audio.end, bytes.len() as u64);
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

    /// Writes `bytes` to `file` as if written `ago` before now.
    fn write_old(file: &Path, bytes: &[u8], ago: Duration) {
        std::fs::write(file, bytes).unwrap();
        std::fs::File::options()
            .write(true)
            .open(file)
            .unwrap()
            .set_modified(SystemTime::now() - ago)
            .unwrap();
    }

    #[test]
    fn only_a_recent_complete_copy_of_that_length_is_taken() {
        let root = temp("watch");
        let (exe, local, caches) = browser(&root);
        let message = Mp4::default().bytes();
        // Cached long before the press: never taken.
        write_old(&caches[0].join("f_000001"), &message, RECENT * 2);
        std::fs::write(caches[0].join("data_1"), b"index").unwrap();
        let mut watch = CacheWatch::start(cache_dirs(&exe, &local)).unwrap();
        assert_eq!(watch.look(12.5, &unheard()), None);
        assert_eq!(watch.look(12.5, &unheard()), None);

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
        assert_eq!(watch.look(12.5, &unheard()), None);
        // Whole now, but just grown: one more look.
        std::fs::write(caches[1].join("f_000005"), &message).unwrap();
        assert_eq!(watch.look(12.5, &unheard()), None);
        assert_eq!(watch.look(12.5, &unheard()), Some(message.clone()));
        // The slider's maximum may differ a little from the track's length.
        assert_eq!(
            watch.look(12.5 + LENGTH_SLACK - 0.01, &unheard()),
            Some(message.clone())
        );
        assert_eq!(watch.look(12.5 + LENGTH_SLACK + 0.01, &unheard()), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_copy_cached_just_before_the_press_is_taken() {
        let root = temp("preloaded");
        let (exe, local, caches) = browser(&root);
        let message = Mp4::default().bytes();
        // Instagram fetched it when it came on screen, a minute before the press.
        write_old(
            &caches[0].join("f_000001"),
            &message,
            Duration::from_secs(60),
        );
        let mut watch = CacheWatch::start(cache_dirs(&exe, &local)).unwrap();
        assert_eq!(watch.look(12.5, &unheard()), None);
        assert_eq!(watch.look(12.5, &unheard()), Some(message));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn two_copies_that_fit_are_one_if_the_same_else_none() {
        let root = temp("two");
        let (exe, local, caches) = browser(&root);
        let mut watch = CacheWatch::start(cache_dirs(&exe, &local)).unwrap();
        let message = Mp4::default().bytes();
        // The same message cached under two addresses.
        std::fs::write(caches[0].join("f_00000a"), &message).unwrap();
        std::fs::write(caches[1].join("f_00000b"), &message).unwrap();
        assert_eq!(watch.look(12.5, &unheard()), None);
        assert_eq!(watch.look(12.5, &unheard()), Some(message.clone()));
        // Another message of the same length, in a watch of its own.
        let root2 = temp("two-differ");
        let (exe2, local2, caches2) = browser(&root2);
        let mut watch = CacheWatch::start(cache_dirs(&exe2, &local2)).unwrap();
        let other = Mp4 {
            samples: vec![301; 540],
            ..Mp4::default()
        };
        std::fs::write(caches2[0].join("f_00000a"), &message).unwrap();
        std::fs::write(caches2[1].join("f_00000c"), other.bytes()).unwrap();
        assert!(watch.look(12.5, &unheard()).is_none());
        assert!(watch.look(12.5, &unheard()).is_none());
        let _ = std::fs::remove_dir_all(&root2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_same_pieces_cached_twice_are_joined_once() {
        let root = temp("twice");
        let (exe, local, caches) = browser(&root);
        let mut watch = CacheWatch::start(cache_dirs(&exe, &local)).unwrap();
        let (message, pieces) = in_pieces(1500);
        for (i, name) in ["f_000060", "f_000061", "f_000062", "f_000063"]
            .iter()
            .enumerate()
        {
            std::fs::write(caches[0].join(name), &pieces[i % 2]).unwrap();
        }
        assert_eq!(watch.look(12.5, &unheard()), None);
        assert_eq!(watch.look(12.5, &unheard()), Some(message));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A message of `samples` 1000-byte samples, cut into pieces as Chrome keeps it.
    fn in_pieces(samples: usize) -> (Vec<u8>, Vec<Vec<u8>>) {
        let message = Mp4 {
            samples: vec![1000; samples],
            ..Mp4::default()
        }
        .bytes();
        let pieces = message.chunks(PIECE as usize).map(<[u8]>::to_vec).collect();
        (message, pieces)
    }

    #[test]
    fn a_copy_in_two_pieces_is_joined() {
        let root = temp("two-pieces");
        let (exe, local, caches) = browser(&root);
        let mut watch = CacheWatch::start(cache_dirs(&exe, &local)).unwrap();
        let (message, pieces) = in_pieces(1500);
        assert_eq!(pieces.len(), 2);
        // The pieces, among a picture and another 1 MiB piece of something else.
        std::fs::write(caches[0].join("f_000010"), b"\xff\xd8\xff\xe0 jpeg").unwrap();
        std::fs::write(caches[0].join("f_000011"), &pieces[0]).unwrap();
        std::fs::write(caches[0].join("f_000012"), vec![7; PIECE as usize]).unwrap();
        std::fs::write(caches[0].join("f_000013"), &pieces[1]).unwrap();
        assert_eq!(watch.look(12.5, &unheard()), None);
        assert_eq!(watch.look(12.5, &unheard()), Some(message));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_copy_in_three_pieces_waits_for_its_last() {
        let root = temp("three-pieces");
        let (exe, local, caches) = browser(&root);
        let mut watch = CacheWatch::start(cache_dirs(&exe, &local)).unwrap();
        let (message, pieces) = in_pieces(2600);
        assert_eq!(pieces.len(), 3);
        // Arrival order isn't name order.
        std::fs::write(caches[0].join("f_000022"), &pieces[0]).unwrap();
        std::fs::write(caches[0].join("f_000020"), &pieces[1]).unwrap();
        let last = &pieces[2];
        std::fs::write(caches[0].join("f_000021"), &last[..last.len() / 2]).unwrap();
        assert_eq!(watch.look(12.5, &unheard()), None);
        assert_eq!(watch.look(12.5, &unheard()), None);
        std::fs::write(caches[0].join("f_000021"), last).unwrap();
        assert_eq!(watch.look(12.5, &unheard()), None);
        assert_eq!(watch.look(12.5, &unheard()), Some(message));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn pieces_that_could_go_together_two_ways_are_none() {
        let root = temp("ambiguous");
        let (exe, local, caches) = browser(&root);
        let mut watch = CacheWatch::start(cache_dirs(&exe, &local)).unwrap();
        let (_, pieces) = in_pieces(2600);
        for (name, piece) in ["f_000030", "f_000031", "f_000032"].iter().zip(&pieces) {
            std::fs::write(caches[0].join(name), piece).unwrap();
        }
        // Another 1 MiB piece: which one is the middle is in doubt.
        std::fs::write(caches[0].join("f_000033"), vec![7; PIECE as usize]).unwrap();
        for _ in 0..3 {
            assert_eq!(watch.look(12.5, &unheard()), None);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn too_many_pieces_or_pieces_elsewhere_are_none() {
        let root = temp("far");
        let (exe, local, caches) = browser(&root);
        let mut watch = CacheWatch::start(cache_dirs(&exe, &local)).unwrap();
        // Four pieces: listened to as before.
        let (_, pieces) = in_pieces(3200);
        assert_eq!(pieces.len(), 4);
        for (i, piece) in pieces.iter().enumerate() {
            std::fs::write(caches[0].join(format!("f_00004{i}")), piece).unwrap();
        }
        // Two pieces split across two profiles' caches.
        let (_, two) = in_pieces(1500);
        let (_, other) = in_pieces(1400);
        std::fs::write(caches[1].join("f_000050"), &other[0]).unwrap();
        std::fs::write(caches[0].join("f_000051"), &other[1]).unwrap();
        assert_ne!(two[1].len(), other[1].len());
        for _ in 0..3 {
            assert_eq!(watch.look(12.5, &unheard()), None);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The levels of the message these tests hear: 12.5 s of speech.
    fn ours(_: &[u8], windows: usize) -> Option<Vec<f32>> {
        Some(speech(7, 625).into_iter().take(windows).collect())
    }

    /// Another message's levels.
    fn theirs(_: &[u8], windows: usize) -> Option<Vec<f32>> {
        Some(speech(8, 625).into_iter().take(windows).collect())
    }

    /// Ours heard from its start for 1.5 s after 0.2 s of nothing, the slider read at 1.5 s.
    fn heard_ours() -> Vec<f32> {
        heard_of(&speech(7, 625), 0, 10, 75)
    }

    fn heard(levels: &[f32]) -> Heard<'_> {
        Heard {
            levels,
            at: Some((75, 1.2)),
        }
    }

    /// A watch over `root`'s browser with the message cached long before the press.
    fn with_older(root: &Path, levels: fn(&[u8], usize) -> Option<Vec<f32>>) -> CacheWatch {
        let (exe, local, caches) = browser(root);
        write_old(
            &caches[0].join("f_000001"),
            &Mp4::default().bytes(),
            RECENT * 4,
        );
        let mut watch = CacheWatch::start(cache_dirs(&exe, &local)).unwrap();
        watch.levels = levels;
        watch
    }

    /// A fragmented MP4's init segment as Instagram's videos come: `ftyp`, then a `moov` with
    /// an empty sample table and `mvex/mehd` giving `seconds` at 48 kHz.
    fn fragmented(seconds: u32) -> Vec<u8> {
        let plain = Mp4 {
            samples: Vec::new(),
            ..Mp4::default()
        }
        .bytes();
        // After version and flags: creation and modification times, then the timescale.
        let mut mvhd = vec![0; 8];
        mvhd.extend(u32s(&[48_000, 0]));
        mvhd.resize(96, 0);
        let mehd = full(0, &u32s(&[seconds * 48_000]));
        let mut out = Vec::new();
        for top in boxes(&plain, 0, plain.len()) {
            if &top.kind != b"moov" {
                out.extend_from_slice(&plain[top.start - 8..top.end]);
                continue;
            }
            let mut payload = mp4_box(b"mvhd", &full(0, &mvhd));
            payload.extend(mp4_box(b"mvex", &mp4_box(b"mehd", &mehd)));
            for inner in boxes(&plain, top.start, top.end) {
                if &inner.kind != b"mvhd" {
                    payload.extend_from_slice(&plain[inner.start - 8..inner.end]);
                }
            }
            out.extend(mp4_box(b"moov", &payload));
        }
        out
    }

    #[test]
    fn a_fragmented_copy_is_told_only_when_as_long_as_the_message() {
        let mp4 = fragmented(12);
        assert_eq!(audio_length(&mp4), Err(NotAudio::Fragmented));
        assert_eq!(fragmented_length(&mp4), Some(12.0));
        assert_eq!(fragmented_length(&Mp4::default().bytes()), None);
        for (length, told) in [(17.0, false), (12.2, true)] {
            let root = temp("fragmented");
            let (exe, local, caches) = browser(&root);
            let mut watch = CacheWatch::start(cache_dirs(&exe, &local)).unwrap();
            std::fs::write(caches[0].join("f_000009"), &mp4).unwrap();
            assert_eq!(watch.look(length, &unheard()), None);
            assert_eq!(watch.told, told, "a message {length} s long");
            let _ = std::fs::remove_dir_all(&root);
        }
        // An older one of that length is no sign of the message: often a video seen before.
        let mut padded = mp4.clone();
        padded.extend(mp4_box(b"free", &vec![0; 30_000]));
        let root = temp("fragmented-older");
        let (exe, local, caches) = browser(&root);
        write_old(&caches[0].join("f_000009"), &padded, RECENT * 4);
        let mut watch = CacheWatch::start(cache_dirs(&exe, &local)).unwrap();
        assert_eq!(watch.look(12.2, &unheard()), None);
        assert!(
            watch.rejected.contains(&caches[0].join("f_000009")),
            "read as a candidate"
        );
        assert!(!watch.told);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_older_copy_is_taken_when_it_sounds_like_what_was_heard() {
        let root = temp("older");
        let mut watch = with_older(&root, ours);
        let levels = heard_ours();
        // Not before enough was heard to tell.
        assert_eq!(watch.look(12.5, &unheard()), None);
        assert_eq!(watch.look(12.5, &unheard()), None);
        assert_eq!(
            watch.look(12.5, &heard(&levels)),
            Some(Mp4::default().bytes())
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_older_copy_that_sounds_otherwise_is_not_taken() {
        let root = temp("older-other");
        let mut watch = with_older(&root, theirs);
        let levels = heard_ours();
        for _ in 0..3 {
            assert_eq!(watch.look(12.5, &heard(&levels)), None);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_recent_copy_wins_and_one_on_its_way_is_waited_for() {
        let root = temp("older-recent");
        let mut watch = with_older(&root, ours);
        let caches = cache_dirs(
            &root.join("Program Files/Google/Chrome/Application/chrome.exe"),
            &root.join("Local"),
        );
        let levels = heard_ours();
        // Ours, being fetched again: while it grows the older one isn't looked at.
        let recent = Mp4 {
            samples: vec![301; 540],
            ..Mp4::default()
        }
        .bytes();
        let file = caches[1].join("f_000009");
        std::fs::write(&file, &recent[..recent.len() / 3]).unwrap();
        assert_eq!(watch.look(12.5, &heard(&levels)), None);
        std::fs::write(&file, &recent[..recent.len() / 2]).unwrap();
        assert_eq!(watch.look(12.5, &heard(&levels)), None);
        std::fs::write(&file, &recent).unwrap();
        assert_eq!(watch.look(12.5, &heard(&levels)), None);
        assert_eq!(watch.look(12.5, &heard(&levels)), Some(recent));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_download_left_half_done_does_not_hold_the_older_copy_back() {
        let root = temp("older-stalled");
        let mut watch = with_older(&root, ours);
        let caches = cache_dirs(
            &root.join("Program Files/Google/Chrome/Application/chrome.exe"),
            &root.join("Local"),
        );
        // A message of this length, cached in part a few minutes ago and never finished.
        let half = Mp4 {
            samples: vec![302; 540],
            ..Mp4::default()
        }
        .bytes();
        write_old(
            &caches[1].join("f_00000e"),
            &half[..half.len() - 5000],
            Duration::from_secs(300),
        );
        let levels = heard_ours();
        assert_eq!(watch.look(12.5, &heard(&levels)), None);
        assert_eq!(watch.look(12.5, &heard(&levels)), None);
        assert_eq!(
            watch.look(12.5, &heard(&levels)),
            Some(Mp4::default().bytes())
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn older_copies_of_another_size_or_in_doubt_are_not_taken() {
        // Too big for its length to be a voice message: not even opened.
        let root = temp("older-big");
        let (exe, local, caches) = browser(&root);
        let big = Mp4 {
            samples: vec![2_000; 540],
            ..Mp4::default()
        }
        .bytes();
        assert!(big.len() as f64 > 12.5 * MAX_RATE && (big.len() as u64) < MAX_FILE);
        write_old(&caches[0].join("f_000001"), &big, RECENT * 4);
        let mut watch = CacheWatch::start(cache_dirs(&exe, &local)).unwrap();
        watch.levels = ours;
        let levels = heard_ours();
        for _ in 0..3 {
            assert_eq!(watch.look(12.5, &heard(&levels)), None);
        }
        // Two older copies of this length that differ: in doubt.
        let root2 = temp("older-two");
        let (exe2, local2, caches2) = browser(&root2);
        write_old(
            &caches2[0].join("f_000001"),
            &Mp4::default().bytes(),
            RECENT * 4,
        );
        let other = Mp4 {
            samples: vec![303; 540],
            ..Mp4::default()
        };
        write_old(&caches2[1].join("f_000002"), &other.bytes(), RECENT * 3);
        let mut watch = CacheWatch::start(cache_dirs(&exe2, &local2)).unwrap();
        watch.levels = ours;
        for _ in 0..3 {
            assert_eq!(watch.look(12.5, &heard(&levels)), None);
        }
        let _ = std::fs::remove_dir_all(&root2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_older_copy_in_two_pieces_is_joined_and_checked() {
        let root = temp("older-pieces");
        let (exe, local, caches) = browser(&root);
        let (message, pieces) = in_pieces(1500);
        write_old(&caches[0].join("f_000011"), &pieces[0], RECENT * 4);
        write_old(&caches[0].join("f_000013"), &pieces[1], RECENT * 4);
        let mut watch = CacheWatch::start(cache_dirs(&exe, &local)).unwrap();
        watch.levels = ours;
        let levels = heard_ours();
        assert_eq!(watch.look(12.5, &heard(&levels)), None);
        assert_eq!(watch.look(12.5, &heard(&levels)), Some(message));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn no_cache_is_no_watch() {
        assert!(CacheWatch::start(Vec::new()).is_none());
    }
}
