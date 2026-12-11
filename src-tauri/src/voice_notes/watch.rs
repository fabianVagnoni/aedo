//! Watching Downloads for saved voice notes.
//!
//! The watcher is polled (every 250 ms by the module thread) and must cost almost nothing
//! when nothing happens: a folder is listed only when its last-write time changed, and only
//! the few candidates it found are probed on each tick. All file system access goes through
//! `Folder`, so the rules are tested with a fake folder and a clock passed in as arguments.
//!
//! Audio and video that no messenger names count only when a messenger's window was in front
//! (spec §5.2). That window is read through `Front`, and only on a tick that listed a folder,
//! before the new names are judged; the readings are kept 10 s as an app or nothing, never
//! the window's title or program. A name found while no reading in the last 10 s was a
//! messenger is ignored for good. Known limit: a browser download that takes more than 10 s
//! from its partial name to its final name, with the messenger no longer in front, isn't taken.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

#[cfg(windows)]
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

use super::files::{
    app_of, is_mono_opus, kind_of, max_bytes, messenger_in_front, wants, App, Kind, Wants,
};

/// How long a candidate may take to finish being written before it is given up on.
const CANDIDATE_TIMEOUT: Duration = Duration::from_secs(30);
/// The same for a video, which is bigger and can take longer to arrive.
const VIDEO_TIMEOUT: Duration = Duration::from_secs(120);
/// How long a reading of the foreground window counts for a name that appears.
const FRONT_WINDOW: Duration = Duration::from_secs(10);
/// The most of a window's title that is read.
#[cfg(windows)]
const MAX_TITLE: usize = 512;
/// The folder Telegram Desktop saves into, inside Downloads.
const TELEGRAM_FOLDER: &str = "Telegram Desktop";
/// Enough to hold the Ogg page header and the Opus header.
const HEAD_BYTES: u64 = 64;
/// A folder whose last-write time is this close to the moment it was listed may have
/// changed again within the same timestamp tick, so it is listed once more (git calls
/// such an entry "racily clean").
const RACY_WINDOW: Duration = Duration::from_secs(2);

/// What one look at a file tells.
#[derive(Clone, Debug)]
pub(crate) struct Probe {
    pub size: u64,
    /// A cloud placeholder: reading it would download it.
    pub cloud: bool,
    pub readable: bool,
    /// Another process holds the file open for writing (a sharing violation when opened
    /// for reading without letting writers in). It is not ready, however long it takes.
    pub in_use: bool,
    pub created: SystemTime,
    /// Never compared: Windows rewrites it on a file that did not change (Mark of the Web).
    /// The tests change it alone to show that.
    #[allow(dead_code)]
    pub modified: SystemTime,
}

/// The file system as the watcher sees it.
pub(crate) trait Folder {
    /// The folder's last-write time; None when it does not exist.
    fn last_write(&self, dir: &Path) -> Option<SystemTime>;
    /// The names of the entries in the folder; None when it cannot be read.
    fn names(&self, dir: &Path) -> Option<Vec<String>>;
    fn probe(&self, path: &Path) -> Option<Probe>;
    /// The first bytes of the file (at most 64).
    fn head(&self, path: &Path) -> Option<Vec<u8>>;
}

/// Opens the file for reading. On Windows the share mode is FILE_SHARE_READ only (the
/// literal 0x1), so the open fails with a sharing violation while any other process holds
/// the file open for writing: a writer that pauses between chunks is still not done.
fn open_for_probe(path: &Path) -> std::io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    options.share_mode(0x1);
    options.open(path)
}

/// ERROR_SHARING_VIOLATION. Always false off Windows.
fn is_sharing_violation(error: &std::io::Error) -> bool {
    cfg!(windows) && error.raw_os_error() == Some(32)
}

/// The real file system.
pub(crate) struct DiskFolder;

impl Folder for DiskFolder {
    fn last_write(&self, dir: &Path) -> Option<SystemTime> {
        std::fs::metadata(dir).ok()?.modified().ok()
    }

    fn names(&self, dir: &Path) -> Option<Vec<String>> {
        let mut names = Vec::new();
        for entry in std::fs::read_dir(dir).ok()? {
            // A name that is not UTF-8 can't be a voice note we know; skip it every time.
            if let Ok(name) = entry.ok()?.file_name().into_string() {
                names.push(name);
            }
        }
        Some(names)
    }

    fn probe(&self, path: &Path) -> Option<Probe> {
        // Metadata of the path itself: a listing entry's metadata can be stale on Windows.
        let meta = std::fs::metadata(path).ok()?;
        if !meta.is_file() {
            return None;
        }
        let modified = meta.modified().ok()?;
        #[cfg(windows)]
        let cloud = {
            // RECALL_ON_DATA_ACCESS, RECALL_ON_OPEN, OFFLINE.
            const CLOUD: u32 = 0x40_0000 | 0x4_0000 | 0x1000;
            meta.file_attributes() & CLOUD != 0
        };
        #[cfg(not(windows))]
        let cloud = false;
        // Opening a cloud placeholder would download it, and it is skipped anyway.
        let (readable, in_use) = if cloud {
            (false, false)
        } else {
            match open_for_probe(path) {
                Ok(_) => (true, false),
                Err(e) => (false, is_sharing_violation(&e)),
            }
        };
        Some(Probe {
            size: meta.len(),
            cloud,
            readable,
            in_use,
            created: meta.created().unwrap_or(modified),
            modified,
        })
    }

    fn head(&self, path: &Path) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        File::open(path)
            .ok()?
            .take(HEAD_BYTES)
            .read_to_end(&mut bytes)
            .ok()?;
        Some(bytes)
    }
}

/// The messenger in front of the screen, if any.
pub(crate) trait Front {
    fn messenger(&self) -> Option<App>;
}

/// The real foreground window: its program and title are matched in memory and dropped,
/// never logged or kept.
pub(crate) struct WindowFront;

#[cfg(windows)]
impl Front for WindowFront {
    fn messenger(&self) -> Option<App> {
        use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, InternalGetWindowText};
        // SAFETY: plain Win32 queries on the handle they return; the buffer outlives the call.
        // `InternalGetWindowText` sends no message, so a hung window can't block it.
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_invalid() {
                return None;
            }
            let exe = crate::selection::windows_desktop::exe_name(hwnd)?;
            let mut buffer = [0u16; MAX_TITLE];
            let len = InternalGetWindowText(hwnd, &mut buffer).max(0) as usize;
            let title = String::from_utf16_lossy(&buffer[..len.min(MAX_TITLE)]);
            messenger_in_front(&exe, &title)
        }
    }
}

#[cfg(not(windows))]
impl Front for WindowFront {
    fn messenger(&self) -> Option<App> {
        None
    }
}

/// A saved file that has finished being written.
#[derive(Clone, Debug)]
pub(crate) struct Taken {
    pub path: PathBuf,
    pub size: u64,
    pub app: App,
    pub kind: Kind,
    pub created: SystemTime,
    pub too_big: bool,
}

/// One watched folder: when it last changed and which names it held then.
struct Dir {
    path: PathBuf,
    telegram: bool,
    /// The folder's last-write time at the last successful listing.
    last_write: Option<SystemTime>,
    /// When that listing happened.
    listed_at: Option<SystemTime>,
    seen: HashSet<String>,
    /// The next successful listing only learns what the folder holds. Set at start; kept
    /// for Downloads until a listing works, so files that were there before the watcher
    /// could read the folder are never taken as new.
    baseline: bool,
}

impl Dir {
    /// True when the last listing was so soon after the folder's last write that a
    /// further change could have left the same last-write time.
    fn racy(&self, last_write: SystemTime) -> bool {
        self.listed_at.is_some_and(|listed| {
            let gap = match listed.duration_since(last_write) {
                Ok(gap) => gap,
                // A last-write time slightly ahead of our clock counts as just now.
                Err(ahead) => ahead.duration(),
            };
            gap < RACY_WINDOW
        })
    }
}

/// A file that might be a voice note or a video, waiting for its size to settle.
struct Candidate {
    path: PathBuf,
    app: App,
    kind: Kind,
    wants: Wants,
    first_seen: Instant,
    last_size: Option<u64>,
}

/// Reads the foreground window at most once per tick, however many folders were listed.
struct FrontOnce<'a> {
    front: &'a dyn Front,
    read: bool,
}

impl<'a> FrontOnce<'a> {
    fn new(front: &'a dyn Front) -> Self {
        FrontOnce { front, read: false }
    }

    /// The reading, the first time it is asked for; `None` after that.
    fn read(&mut self) -> Option<Option<App>> {
        if std::mem::replace(&mut self.read, true) {
            None
        } else {
            Some(self.front.messenger())
        }
    }
}

/// Finds voice notes and videos saved into Downloads (and Downloads/Telegram Desktop).
pub(crate) struct Watcher {
    dirs: [Dir; 2],
    candidates: Vec<Candidate>,
    /// Files already handed out: path to (size, creation time). The modified time is not
    /// part of it: Windows rewrites it on a file that did not change (Mark of the Web).
    taken: HashMap<PathBuf, (u64, SystemTime)>,
    /// Files created at or after this are kept out of the baseline (see [`Self::new_since`]).
    fresh_since: Option<SystemTime>,
    /// What the foreground window was, each time a folder was listed, for the last 10 s.
    readings: VecDeque<(Instant, Option<App>)>,
}

impl Watcher {
    /// Starts watching. Everything already in the folders is taken as seen and never
    /// becomes a candidate. If Downloads can't be listed yet, its first listing that works
    /// is taken as that baseline instead. The `Telegram Desktop` folder is different:
    /// Telegram creates it with its first saved file, so what it holds when it is first
    /// seen after the start counts as new.
    pub fn new(downloads: PathBuf, folder: &dyn Folder) -> Self {
        Self::build(downloads, folder, None)
    }

    /// [`Self::new`], but a voice note created at or after `since` is not part of the
    /// baseline: it becomes a candidate like a new file. A claim's watch starts after the
    /// invoke, and the file WhatsApp saves may already be there.
    pub fn new_since(downloads: PathBuf, folder: &dyn Folder, since: SystemTime) -> Self {
        Self::build(downloads, folder, Some(since))
    }

    fn build(downloads: PathBuf, folder: &dyn Folder, fresh_since: Option<SystemTime>) -> Self {
        let telegram = downloads.join(TELEGRAM_FOLDER);
        let dir = |path, telegram| Dir {
            path,
            telegram,
            last_write: None,
            listed_at: None,
            seen: HashSet::new(),
            baseline: true,
        };
        let mut watcher = Watcher {
            dirs: [dir(downloads, false), dir(telegram, true)],
            candidates: Vec::new(),
            taken: HashMap::new(),
            fresh_since,
            readings: VecDeque::new(),
        };
        let now = Instant::now();
        for i in 0..watcher.dirs.len() {
            watcher.scan(i, folder, None, now);
        }
        watcher.dirs[1].baseline = false;
        watcher
    }

    /// One poll. Returns the files that finished being written since the last one.
    ///
    /// `front` is read only on a tick that listed a folder, once, before that tick's new
    /// names are judged.
    pub fn tick(&mut self, now: Instant, folder: &dyn Folder, front: &dyn Front) -> Vec<Taken> {
        let mut front = FrontOnce::new(front);
        for i in 0..self.dirs.len() {
            self.scan(i, folder, Some(&mut front), now);
        }
        let mut out = Vec::new();
        let taken = &mut self.taken;
        self.candidates.retain_mut(|c| {
            let timeout = match c.kind {
                Kind::Video => VIDEO_TIMEOUT,
                _ => CANDIDATE_TIMEOUT,
            };
            if now.saturating_duration_since(c.first_seen) > timeout {
                return false;
            }
            // A file that can't be looked at right now (a folder that went away, a lock)
            // may come back before the timeout.
            let Some(probe) = folder.probe(&c.path) else {
                return true;
            };
            let previous = c.last_size.replace(probe.size);
            if probe.in_use {
                // A writer still has it open, however slowly: wait for it to close.
                c.first_seen = now;
                return true;
            }
            let settled =
                probe.size > 0 && !probe.cloud && probe.readable && previous == Some(probe.size);
            if !settled {
                return true;
            }
            if c.wants == Wants::IfMonoOpus
                && !folder.head(&c.path).is_some_and(|h| is_mono_opus(&h))
            {
                return false;
            }
            taken.insert(c.path.clone(), (probe.size, probe.created));
            out.push(Taken {
                path: c.path.clone(),
                size: probe.size,
                app: c.app,
                kind: c.kind,
                created: probe.created,
                too_big: probe.size > max_bytes(c.kind),
            });
            false
        });
        out
    }

    /// Lists folder `i` if its last-write time changed (or it just appeared, or it was
    /// changed so recently that the time may not show a further change), turning new
    /// voice-note names into candidates. A listing that takes the folder's baseline turns
    /// nothing into a candidate.
    ///
    /// A folder that is missing or can't be read is left as it was, so that when it is
    /// back, files it held before are not mistaken for new ones.
    fn scan(&mut self, i: usize, folder: &dyn Folder, front: Option<&mut FrontOnce>, now: Instant) {
        let dir = &mut self.dirs[i];
        let Some(last_write) = folder.last_write(&dir.path) else {
            return;
        };
        if dir.last_write == Some(last_write) && !dir.racy(last_write) {
            return;
        }
        let Some(names) = folder.names(&dir.path) else {
            return;
        };
        dir.last_write = Some(last_write);
        dir.listed_at = Some(SystemTime::now());
        let baseline = std::mem::take(&mut dir.baseline);
        let listed: HashSet<String> = names.into_iter().collect();
        // A folder was listed: the window in front is read before its names are judged.
        if let Some(reading) = front.and_then(|front| front.read()) {
            self.readings.push_back((now, reading));
        }
        while self
            .readings
            .front()
            .is_some_and(|(at, _)| now.saturating_duration_since(*at) > FRONT_WINDOW)
        {
            self.readings.pop_front();
        }
        let messenger = self.readings.iter().rev().find_map(|(_, app)| *app);

        let fresh_since = self.fresh_since;
        // Only voice-note names are probed, and only while taking the baseline.
        let fresh = |path: &Path| {
            fresh_since.is_some_and(|since| folder.probe(path).is_some_and(|p| p.created >= since))
        };
        let mut found = Vec::new();
        for name in &listed {
            let path = dir.path.join(name);
            let is_new = !dir.seen.contains(name);
            let wants = wants(name, dir.telegram);
            // A baseline never takes a name that depends on the window in front: no reading
            // was made when it appeared.
            if wants == Wants::No
                || (is_new && baseline && (wants == Wants::IfMessengerInFront || !fresh(&path)))
            {
                continue;
            }
            if is_new {
                found.push((name.clone(), path, wants));
            } else if let Some(&(size, created)) = self.taken.get(&path) {
                // Handed out before and still there: it counts again only if it is another file.
                if folder
                    .probe(&path)
                    .is_some_and(|p| (p.size, p.created) != (size, created))
                {
                    self.taken.remove(&path);
                    found.push((name.clone(), path, wants));
                }
            }
        }
        for (name, path, wants) in found {
            if self.candidates.iter().any(|c| c.path == path) {
                continue;
            }
            let app = if wants == Wants::IfMessengerInFront {
                // The window that was in front is the messenger it came from; with none,
                // the name is ignored for good (it is in `seen`).
                match messenger {
                    Some(app) => app,
                    None => continue,
                }
            } else {
                app_of(&name, dir.telegram)
            };
            self.candidates.push(Candidate {
                app,
                kind: kind_of(&name),
                wants,
                path,
                first_seen: now,
                last_size: None,
            });
        }

        let dir_path = dir.path.clone();
        self.taken.retain(|path, _| {
            path.parent() != Some(dir_path.as_path())
                || path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| listed.contains(n))
        });
        dir.seen = listed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice_notes::files::{MAX_AUTO_BYTES, MAX_VIDEO_BYTES};
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    fn fixture() -> Vec<u8> {
        std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/tone_440hz_mono.opus"
        ))
        .unwrap()
    }

    /// The fixture's head with the Opus channel count changed.
    fn head_with_channels(channels: u8) -> Vec<u8> {
        let mut head = fixture();
        let p = head.windows(8).position(|w| w == b"OpusHead").unwrap();
        head[p + 9] = channels;
        head
    }

    struct Entry {
        probe: Probe,
        head: Vec<u8>,
    }

    /// A file system in memory. Adding or removing a file changes its folder's last-write
    /// time; growing one does not (as on NTFS).
    #[derive(Default)]
    struct FakeFolder {
        files: RefCell<HashMap<PathBuf, Entry>>,
        stamps: RefCell<HashMap<PathBuf, SystemTime>>,
        clock: Cell<u64>,
        names_calls: Cell<usize>,
        names_fail: Cell<bool>,
    }

    impl FakeFolder {
        fn bump(&self, dir: &Path) {
            self.clock.set(self.clock.get() + 1);
            let stamp = SystemTime::UNIX_EPOCH + Duration::from_secs(self.clock.get());
            self.set_stamp(dir, stamp);
        }
        fn set_stamp(&self, dir: &Path, stamp: SystemTime) {
            self.stamps.borrow_mut().insert(dir.to_path_buf(), stamp);
        }
        /// The folder goes away (its files are still remembered for when it comes back).
        fn rmdir(&self, dir: &Path) {
            self.stamps.borrow_mut().remove(dir);
        }
        fn mkdir(&self, dir: &Path) {
            self.bump(dir);
        }
        fn add(&self, dir: &Path, name: &str, size: u64, head: Vec<u8>) {
            self.put(dir, name, size, head);
            self.bump(dir);
        }
        /// Adds a file without changing the folder's last-write time.
        fn put(&self, dir: &Path, name: &str, size: u64, head: Vec<u8>) {
            let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000 + self.clock.get());
            let probe = Probe {
                size,
                cloud: false,
                readable: true,
                in_use: false,
                created: at,
                modified: at,
            };
            self.files
                .borrow_mut()
                .insert(dir.join(name), Entry { probe, head });
        }
        fn rename(&self, dir: &Path, from: &str, to: &str) {
            let entry = self.files.borrow_mut().remove(&dir.join(from)).unwrap();
            self.files.borrow_mut().insert(dir.join(to), entry);
            self.bump(dir);
        }
        fn remove(&self, dir: &Path, name: &str) {
            self.files.borrow_mut().remove(&dir.join(name));
            self.bump(dir);
        }
        fn change(&self, path: &Path, f: impl FnOnce(&mut Probe)) {
            f(&mut self.files.borrow_mut().get_mut(path).unwrap().probe);
        }
        fn set_size(&self, path: &Path, size: u64) {
            self.change(path, |p| p.size = size);
        }
    }

    impl Folder for FakeFolder {
        fn last_write(&self, dir: &Path) -> Option<SystemTime> {
            self.stamps.borrow().get(dir).copied()
        }
        fn names(&self, dir: &Path) -> Option<Vec<String>> {
            self.names_calls.set(self.names_calls.get() + 1);
            if self.names_fail.get() {
                return None;
            }
            Some(
                self.files
                    .borrow()
                    .keys()
                    .filter(|p| p.parent() == Some(dir))
                    .map(|p| p.file_name().unwrap().to_str().unwrap().to_owned())
                    .collect(),
            )
        }
        fn probe(&self, path: &Path) -> Option<Probe> {
            Some(self.files.borrow().get(path)?.probe.clone())
        }
        fn head(&self, path: &Path) -> Option<Vec<u8>> {
            let files = self.files.borrow();
            let head = &files.get(path)?.head;
            Some(head[..head.len().min(64)].to_vec())
        }
    }

    /// No messenger is ever in front.
    struct NoFront;
    impl Front for NoFront {
        fn messenger(&self) -> Option<App> {
            None
        }
    }

    /// A window that tests change, and a count of how often it was read.
    #[derive(Default)]
    struct FakeFront {
        app: Cell<Option<App>>,
        reads: Cell<usize>,
    }
    impl Front for FakeFront {
        fn messenger(&self) -> Option<App> {
            self.reads.set(self.reads.get() + 1);
            self.app.get()
        }
    }

    const NOTE: &str = "WhatsApp Ptt 2026-12-05 at 15.48.07.ogg";

    fn dl() -> PathBuf {
        PathBuf::from("/dl")
    }
    fn tg() -> PathBuf {
        dl().join(TELEGRAM_FOLDER)
    }
    fn at(t0: Instant, k: u64) -> Instant {
        t0 + Duration::from_millis(250 * k)
    }
    /// A fake with Downloads existing and empty, and a watcher over it.
    fn setup() -> (FakeFolder, Watcher, Instant) {
        let fake = FakeFolder::default();
        fake.mkdir(&dl());
        let watcher = Watcher::new(dl(), &fake);
        (fake, watcher, Instant::now())
    }

    #[test]
    fn baseline_files_are_never_taken() {
        let fake = FakeFolder::default();
        fake.add(&dl(), NOTE, 500, fixture());
        fake.add(&tg(), "audio_1.ogg", 500, fixture());
        let mut w = Watcher::new(dl(), &fake);
        let t0 = Instant::now();
        // Even if the folders change (something else is added), old files stay old.
        fake.add(&dl(), "report.pdf", 10, vec![]);
        for k in 1..=5 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty());
        }
    }

    #[test]
    fn a_file_created_since_the_invoke_is_not_baseline() {
        let fake = FakeFolder::default();
        fake.add(&dl(), "WhatsApp Ptt old.ogg", 500, fixture());
        // Created after the first one (the fake's times grow with each change).
        fake.add(&dl(), NOTE, 500, fixture());
        let since = fake.probe(&dl().join(NOTE)).unwrap().created;
        let mut w = Watcher::new_since(dl(), &fake, since);
        let t0 = Instant::now();
        assert!(w.tick(at(t0, 1), &fake, &NoFront).is_empty());
        let taken = w.tick(at(t0, 2), &fake, &NoFront);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].path, dl().join(NOTE));
        assert!(w.tick(at(t0, 3), &fake, &NoFront).is_empty());

        // Without `since`, both are baseline.
        let mut w = Watcher::new(dl(), &fake);
        for k in 1..=3 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty());
        }
    }

    #[test]
    fn new_file_is_taken_once_when_stable() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), NOTE, 500, fixture());
        assert!(w.tick(at(t0, 1), &fake, &NoFront).is_empty());
        let taken = w.tick(at(t0, 2), &fake, &NoFront);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].path, dl().join(NOTE));
        assert_eq!(taken[0].size, 500);
        assert_eq!(taken[0].app, App::WhatsApp);
        assert_eq!(taken[0].kind, Kind::VoiceNote);
        assert!(!taken[0].too_big);
        assert!(taken[0].created > SystemTime::UNIX_EPOCH);
        assert!(w.tick(at(t0, 3), &fake, &NoFront).is_empty());
        assert!(w.tick(at(t0, 4), &fake, &NoFront).is_empty());
    }

    #[test]
    fn renamed_partial_is_taken_once_when_stable() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), "x.crdownload", 500, fixture());
        assert!(w.tick(at(t0, 1), &fake, &NoFront).is_empty());
        assert!(w.tick(at(t0, 2), &fake, &NoFront).is_empty());
        fake.rename(&dl(), "x.crdownload", NOTE);
        assert!(w.tick(at(t0, 3), &fake, &NoFront).is_empty());
        assert_eq!(w.tick(at(t0, 4), &fake, &NoFront).len(), 1);
        assert!(w.tick(at(t0, 5), &fake, &NoFront).is_empty());
    }

    #[test]
    fn growing_file_waits_then_times_out() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), NOTE, 10, fixture());
        let path = dl().join(NOTE);
        // 31 s of ticks, a different size every time.
        for k in 1..=124 {
            fake.set_size(&path, 10 * k);
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty(), "tick {k}");
        }
        // Given up on: it does not come back once it stops growing.
        for k in 125..=130 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty(), "tick {k}");
        }
    }

    #[test]
    fn zero_byte_placeholder_is_rechecked() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), NOTE, 0, fixture());
        assert!(w.tick(at(t0, 1), &fake, &NoFront).is_empty());
        assert!(w.tick(at(t0, 2), &fake, &NoFront).is_empty());
        // No change to the folder from here on: the candidate is rechecked on its own.
        fake.set_size(&dl().join(NOTE), 500);
        assert!(w.tick(at(t0, 3), &fake, &NoFront).is_empty());
        let taken = w.tick(at(t0, 4), &fake, &NoFront);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].size, 500);
    }

    #[test]
    fn stereo_or_vorbis_ogg_is_skipped() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), "stereo.ogg", 500, head_with_channels(2));
        let mut vorbis = fixture();
        let p = vorbis.windows(8).position(|w| w == b"OpusHead").unwrap();
        vorbis[p..p + 8].copy_from_slice(b"\x01vorbisX");
        fake.add(&dl(), "vorbis.ogg", 500, vorbis);
        for k in 1..=5 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty(), "tick {k}");
        }
    }

    #[test]
    fn messenger_audio_skips_the_header_check() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), "WhatsApp Audio 2026.m4a", 500, vec![0; 64]);
        assert!(w.tick(at(t0, 1), &fake, &NoFront).is_empty());
        assert_eq!(w.tick(at(t0, 2), &fake, &NoFront).len(), 1);
    }

    #[test]
    fn unrelated_files_are_ignored() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), "song.mp3", 500, fixture());
        fake.add(&dl(), "report.pdf", 500, fixture());
        for k in 1..=4 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty());
        }
    }

    #[test]
    fn cloud_placeholder_is_skipped() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), NOTE, 500, fixture());
        let path = dl().join(NOTE);
        fake.change(&path, |p| p.cloud = true);
        for k in 1..=6 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty(), "tick {k}");
        }
        // Once it is a real file it counts.
        fake.change(&path, |p| p.cloud = false);
        assert_eq!(w.tick(at(t0, 7), &fake, &NoFront).len(), 1);
    }

    #[test]
    fn unreadable_then_readable_is_taken() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), NOTE, 500, fixture());
        let path = dl().join(NOTE);
        fake.change(&path, |p| p.readable = false);
        for k in 1..=4 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty(), "tick {k}");
        }
        fake.change(&path, |p| p.readable = true);
        assert_eq!(w.tick(at(t0, 5), &fake, &NoFront).len(), 1);
        assert!(w.tick(at(t0, 6), &fake, &NoFront).is_empty());
    }

    #[test]
    fn too_big_is_flagged() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), NOTE, MAX_AUTO_BYTES + 1, fixture());
        fake.add(&dl(), "WhatsApp Audio at limit.m4a", MAX_AUTO_BYTES, vec![]);
        assert!(w.tick(at(t0, 1), &fake, &NoFront).is_empty());
        let taken = w.tick(at(t0, 2), &fake, &NoFront);
        assert_eq!(taken.len(), 2);
        for t in taken {
            assert_eq!(t.too_big, t.size > MAX_AUTO_BYTES);
            assert_eq!(t.too_big, t.path.ends_with(NOTE));
        }
    }

    #[test]
    fn telegram_folder_appearing_later_counts() {
        let (fake, mut w, t0) = setup();
        assert!(w.tick(at(t0, 1), &fake, &NoFront).is_empty());
        // The folder appears together with its first file.
        fake.add(&tg(), "audio_2026-12-05_15-48-07.ogg", 500, fixture());
        assert!(w.tick(at(t0, 2), &fake, &NoFront).is_empty());
        let taken = w.tick(at(t0, 3), &fake, &NoFront);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].app, App::Telegram);
        assert_eq!(taken[0].path, tg().join("audio_2026-12-05_15-48-07.ogg"));
    }

    #[test]
    fn unchanged_directory_is_not_listed() {
        let (fake, mut w, t0) = setup();
        fake.names_calls.set(0);
        for k in 1..=20 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty());
        }
        assert_eq!(fake.names_calls.get(), 0);
        fake.add(&dl(), "report.pdf", 10, vec![]);
        w.tick(at(t0, 21), &fake, &NoFront);
        assert_eq!(fake.names_calls.get(), 1);
    }

    #[test]
    fn a_taken_file_is_not_taken_again_when_the_folder_changes() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), NOTE, 500, fixture());
        w.tick(at(t0, 1), &fake, &NoFront);
        assert_eq!(w.tick(at(t0, 2), &fake, &NoFront).len(), 1);
        fake.add(&dl(), "report.pdf", 10, vec![]);
        for k in 3..=6 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty(), "tick {k}");
        }
    }

    #[test]
    fn a_file_replaced_under_the_same_name_is_taken_again() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), NOTE, 500, fixture());
        w.tick(at(t0, 1), &fake, &NoFront);
        assert_eq!(w.tick(at(t0, 2), &fake, &NoFront).len(), 1);
        // Saved again before the folder was looked at: same name, other content.
        fake.add(&dl(), NOTE, 700, fixture());
        assert!(w.tick(at(t0, 3), &fake, &NoFront).is_empty());
        let taken = w.tick(at(t0, 4), &fake, &NoFront);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].size, 700);
        assert!(w.tick(at(t0, 5), &fake, &NoFront).is_empty());
    }

    #[test]
    fn a_file_deleted_and_saved_again_is_taken_again() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), NOTE, 500, fixture());
        w.tick(at(t0, 1), &fake, &NoFront);
        assert_eq!(w.tick(at(t0, 2), &fake, &NoFront).len(), 1);
        fake.remove(&dl(), NOTE);
        assert!(w.tick(at(t0, 3), &fake, &NoFront).is_empty());
        fake.add(&dl(), NOTE, 500, fixture());
        assert!(w.tick(at(t0, 4), &fake, &NoFront).is_empty());
        assert_eq!(w.tick(at(t0, 5), &fake, &NoFront).len(), 1);
    }

    #[test]
    fn a_second_change_with_the_same_last_write_is_still_found() {
        let fake = FakeFolder::default();
        // The folder changed just now, so a later change may leave the same time.
        fake.set_stamp(&dl(), SystemTime::now());
        let mut w = Watcher::new(dl(), &fake);
        let t0 = Instant::now();
        fake.put(&dl(), NOTE, 500, fixture());
        assert!(w.tick(at(t0, 1), &fake, &NoFront).is_empty());
        assert_eq!(w.tick(at(t0, 2), &fake, &NoFront).len(), 1);
    }

    #[test]
    fn a_folder_that_settled_is_not_listed_again() {
        let fake = FakeFolder::default();
        fake.set_stamp(&dl(), SystemTime::now() - Duration::from_secs(10));
        let mut w = Watcher::new(dl(), &fake);
        let t0 = Instant::now();
        fake.names_calls.set(0);
        fake.put(&dl(), NOTE, 500, fixture());
        for k in 1..=4 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty());
        }
        assert_eq!(fake.names_calls.get(), 0);
    }

    #[test]
    fn downloads_gone_then_back_old_files_are_not_taken() {
        let fake = FakeFolder::default();
        fake.add(&dl(), "WhatsApp Ptt old.ogg", 500, fixture());
        let mut w = Watcher::new(dl(), &fake);
        let t0 = Instant::now();
        fake.add(&dl(), NOTE, 500, fixture());
        w.tick(at(t0, 1), &fake, &NoFront);
        assert_eq!(w.tick(at(t0, 2), &fake, &NoFront).len(), 1);
        fake.rmdir(&dl());
        for k in 3..=5 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty());
        }
        fake.bump(&dl());
        for k in 6..=10 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty(), "tick {k}");
        }
    }

    #[test]
    fn names_fails_listing_is_retried_and_nothing_is_rearmed() {
        let fake = FakeFolder::default();
        fake.add(&dl(), "WhatsApp Ptt old.ogg", 500, fixture());
        let mut w = Watcher::new(dl(), &fake);
        let t0 = Instant::now();
        fake.add(&dl(), NOTE, 500, fixture());
        fake.names_fail.set(true);
        fake.names_calls.set(0);
        assert!(w.tick(at(t0, 1), &fake, &NoFront).is_empty());
        assert!(w.tick(at(t0, 2), &fake, &NoFront).is_empty());
        // Tried again on the second tick: the change was not marked as handled.
        assert_eq!(fake.names_calls.get(), 2);
        fake.names_fail.set(false);
        assert!(w.tick(at(t0, 3), &fake, &NoFront).is_empty());
        let taken = w.tick(at(t0, 4), &fake, &NoFront);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].path, dl().join(NOTE));
        for k in 5..=8 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty(), "tick {k}");
        }
    }

    #[test]
    fn downloads_unreadable_at_start_then_readable_is_a_baseline() {
        let fake = FakeFolder::default();
        fake.add(&dl(), "WhatsApp Ptt old.ogg", 500, fixture());
        fake.names_fail.set(true);
        let mut w = Watcher::new(dl(), &fake);
        let t0 = Instant::now();
        assert!(w.tick(at(t0, 1), &fake, &NoFront).is_empty());
        // The first listing that works only learns what was already there.
        fake.names_fail.set(false);
        for k in 2..=5 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty(), "tick {k}");
        }
        // From then on a new file counts.
        fake.add(&dl(), NOTE, 500, fixture());
        assert!(w.tick(at(t0, 6), &fake, &NoFront).is_empty());
        let taken = w.tick(at(t0, 7), &fake, &NoFront);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].path, dl().join(NOTE));
    }

    #[test]
    fn downloads_missing_at_start_then_present_is_a_baseline() {
        let fake = FakeFolder::default();
        fake.put(&dl(), "WhatsApp Ptt old.ogg", 500, fixture());
        let mut w = Watcher::new(dl(), &fake);
        let t0 = Instant::now();
        assert!(w.tick(at(t0, 1), &fake, &NoFront).is_empty());
        fake.mkdir(&dl());
        for k in 2..=5 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty(), "tick {k}");
        }
        fake.add(&dl(), NOTE, 500, fixture());
        assert!(w.tick(at(t0, 6), &fake, &NoFront).is_empty());
        assert_eq!(w.tick(at(t0, 7), &fake, &NoFront).len(), 1);
    }

    #[test]
    fn telegram_folder_back_after_a_gap_keeps_what_it_held() {
        let fake = FakeFolder::default();
        fake.add(&tg(), "audio_old.ogg", 500, fixture());
        let mut w = Watcher::new(dl(), &fake);
        let t0 = Instant::now();
        fake.rmdir(&tg());
        assert!(w.tick(at(t0, 1), &fake, &NoFront).is_empty());
        fake.bump(&tg());
        for k in 2..=5 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty(), "tick {k}");
        }
    }

    #[test]
    fn a_change_to_the_modified_time_alone_is_not_a_new_file() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), NOTE, 500, fixture());
        w.tick(at(t0, 1), &fake, &NoFront);
        assert_eq!(w.tick(at(t0, 2), &fake, &NoFront).len(), 1);
        // Mark of the Web and the like rewrite the time, not the file.
        fake.change(&dl().join(NOTE), |p| {
            p.modified += Duration::from_secs(60);
        });
        fake.bump(&dl());
        for k in 3..=6 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty(), "tick {k}");
        }
    }

    #[test]
    fn file_still_open_for_writing_is_not_taken() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), NOTE, 4_000, fixture());
        let path = dl().join(NOTE);
        fake.change(&path, |p| p.in_use = true);
        // The writer pauses: the size stays the same for many polls.
        for k in 1..=40 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty(), "tick {k}");
        }
        // It writes more, pauses again, still open.
        fake.set_size(&path, 9_000);
        for k in 41..=80 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty(), "tick {k}");
        }
        fake.set_size(&path, 48_000);
        // Closed: taken once, at its final size.
        fake.change(&path, |p| p.in_use = false);
        let mut taken = Vec::new();
        for k in 81..=90 {
            taken.extend(w.tick(at(t0, k), &fake, &NoFront));
        }
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].size, 48_000);
    }

    #[test]
    fn slow_writer_outlives_the_candidate_timeout() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), NOTE, 4_000, fixture());
        let path = dl().join(NOTE);
        fake.change(&path, |p| p.in_use = true);
        // 60 s of polls, twice the timeout.
        for k in 1..=240 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty(), "tick {k}");
        }
        assert_eq!(w.candidates.len(), 1);
        fake.change(&path, |p| p.in_use = false);
        let mut taken = Vec::new();
        for k in 241..=250 {
            taken.extend(w.tick(at(t0, k), &fake, &NoFront));
        }
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].size, 4_000);
    }

    #[test]
    fn a_file_that_cannot_be_probed_for_a_while_is_kept() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), NOTE, 500, fixture());
        assert!(w.tick(at(t0, 1), &fake, &NoFront).is_empty());
        let entry = fake.files.borrow_mut().remove(&dl().join(NOTE)).unwrap();
        assert!(w.tick(at(t0, 2), &fake, &NoFront).is_empty());
        fake.files.borrow_mut().insert(dl().join(NOTE), entry);
        assert_eq!(w.tick(at(t0, 3), &fake, &NoFront).len(), 1);
    }

    // Videos, and names that count only with a messenger in front.

    const VIDEO: &str = "WhatsApp Video 2026-12-08 at 10.00.00.mp4";

    #[test]
    fn messenger_named_video_is_taken_as_video() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), VIDEO, 500, vec![0; 64]);
        fake.add(&tg(), "holiday.mp4", 500, vec![0; 64]);
        assert!(w.tick(at(t0, 1), &fake, &NoFront).is_empty());
        let taken = w.tick(at(t0, 2), &fake, &NoFront);
        assert_eq!(taken.len(), 2);
        let by = |path: PathBuf| taken.iter().find(|t| t.path == path).unwrap();
        let named = by(dl().join(VIDEO));
        assert_eq!((named.kind, named.app), (Kind::Video, App::WhatsApp));
        assert!(!named.too_big);
        // Any video in Telegram's folder, whatever its name.
        let in_folder = by(tg().join("holiday.mp4"));
        assert_eq!(
            (in_folder.kind, in_folder.app),
            (Kind::Video, App::Telegram)
        );
    }

    #[test]
    fn unknown_name_counts_when_a_messenger_was_in_front() {
        let (fake, mut w, t0) = setup();
        let front = FakeFront::default();
        front.app.set(Some(App::Telegram));
        fake.add(&dl(), "Unconfirmed 1.crdownload", 500, vec![0; 64]);
        assert!(w.tick(at(t0, 1), &fake, &front).is_empty());
        // Three seconds on, something else is in front as the download ends.
        front.app.set(None);
        fake.rename(&dl(), "Unconfirmed 1.crdownload", "clip.mp4");
        assert!(w.tick(at(t0, 13), &fake, &front).is_empty());
        let taken = w.tick(at(t0, 14), &fake, &front);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].app, App::Telegram);
        assert_eq!(taken[0].kind, Kind::Video);
    }

    #[test]
    fn audio_from_a_messenger_in_front_is_a_voice_note() {
        let (fake, mut w, t0) = setup();
        let front = FakeFront::default();
        front.app.set(Some(App::WhatsApp));
        fake.add(&dl(), "song.mp3", 500, vec![0; 64]);
        assert!(w.tick(at(t0, 1), &fake, &front).is_empty());
        let taken = w.tick(at(t0, 2), &fake, &front);
        assert_eq!(taken.len(), 1);
        assert_eq!(
            (taken[0].kind, taken[0].app),
            (Kind::VoiceNote, App::WhatsApp)
        );
    }

    #[test]
    fn unknown_name_without_a_messenger_is_ignored() {
        let (fake, mut w, t0) = setup();
        let front = FakeFront::default();
        fake.add(&dl(), "clip.mp4", 500, vec![0; 64]);
        fake.add(&dl(), "song.mp3", 500, vec![0; 64]);
        for k in 1..=6 {
            assert!(w.tick(at(t0, k), &fake, &front).is_empty(), "tick {k}");
        }
        // Ignored for good: not taken when a messenger comes to the front later.
        front.app.set(Some(App::Signal));
        fake.add(&dl(), "report.pdf", 10, vec![]);
        for k in 7..=12 {
            assert!(w.tick(at(t0, k), &fake, &front).is_empty(), "tick {k}");
        }
    }

    #[test]
    fn reading_older_than_ten_seconds_does_not_count() {
        let (fake, mut w, t0) = setup();
        let front = FakeFront::default();
        front.app.set(Some(App::Telegram));
        fake.add(&dl(), "Unconfirmed 1.crdownload", 500, vec![0; 64]);
        assert!(w.tick(at(t0, 1), &fake, &front).is_empty());
        // 11 s later, with the messenger gone from the front.
        front.app.set(None);
        fake.rename(&dl(), "Unconfirmed 1.crdownload", "clip.mp4");
        for k in 45..=50 {
            assert!(w.tick(at(t0, k), &fake, &front).is_empty(), "tick {k}");
        }
    }

    #[test]
    fn reading_just_inside_ten_seconds_counts() {
        let (fake, mut w, t0) = setup();
        let front = FakeFront::default();
        front.app.set(Some(App::Signal));
        fake.add(&dl(), "Unconfirmed 1.crdownload", 500, vec![0; 64]);
        assert!(w.tick(at(t0, 1), &fake, &front).is_empty());
        front.app.set(None);
        fake.rename(&dl(), "Unconfirmed 1.crdownload", "clip.mp4");
        assert!(w.tick(at(t0, 40), &fake, &front).is_empty());
        let taken = w.tick(at(t0, 41), &fake, &front);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].app, App::Signal);
    }

    #[test]
    fn front_is_read_only_when_a_folder_changed() {
        let (fake, mut w, t0) = setup();
        let front = FakeFront::default();
        for k in 1..=20 {
            assert!(w.tick(at(t0, k), &fake, &front).is_empty());
        }
        assert_eq!(front.reads.get(), 0);
        // Both folders change in the same tick: still one reading.
        fake.add(&dl(), "report.pdf", 10, vec![]);
        fake.add(&tg(), "notes.txt", 10, vec![]);
        w.tick(at(t0, 21), &fake, &front);
        assert_eq!(front.reads.get(), 1);
        for k in 22..=30 {
            w.tick(at(t0, k), &fake, &front);
        }
        assert_eq!(front.reads.get(), 1);
    }

    #[test]
    fn a_claim_baseline_never_takes_a_name_that_needs_a_messenger() {
        let fake = FakeFolder::default();
        fake.add(&dl(), "old.mp4", 500, vec![0; 64]);
        fake.add(&dl(), "clip.mp4", 500, vec![0; 64]);
        fake.add(&dl(), VIDEO, 500, vec![0; 64]);
        let since = fake.probe(&dl().join("clip.mp4")).unwrap().created;
        let mut w = Watcher::new_since(dl(), &fake, since);
        let t0 = Instant::now();
        let front = FakeFront::default();
        front.app.set(Some(App::WhatsApp));
        assert!(w.tick(at(t0, 1), &fake, &front).is_empty());
        let taken = w.tick(at(t0, 2), &fake, &front);
        // Only the messenger-named video: its name needs no window.
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].path, dl().join(VIDEO));
    }

    #[test]
    fn slow_video_is_taken_when_stable_after_sixty_seconds() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), VIDEO, 10, vec![0; 64]);
        let path = dl().join(VIDEO);
        for k in 1..=240 {
            fake.set_size(&path, 10 * k);
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty(), "tick {k}");
        }
        // The size held still for one poll: done. A voice note would have been given up on
        // at 30 s.
        let taken = w.tick(at(t0, 241), &fake, &NoFront);
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].size, 2_400);
    }

    #[test]
    fn video_is_given_up_on_after_two_minutes() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), VIDEO, 10, vec![0; 64]);
        let path = dl().join(VIDEO);
        for k in 1..=484 {
            fake.set_size(&path, 10 * k);
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty(), "tick {k}");
        }
        for k in 485..=490 {
            assert!(w.tick(at(t0, k), &fake, &NoFront).is_empty(), "tick {k}");
        }
        assert!(w.candidates.is_empty());
    }

    #[test]
    fn video_over_128_mb_is_too_big() {
        let (fake, mut w, t0) = setup();
        fake.add(&dl(), VIDEO, MAX_VIDEO_BYTES + 1, vec![0; 64]);
        fake.add(
            &dl(),
            "signal-2026-12-08-100000.mp4",
            MAX_VIDEO_BYTES,
            vec![],
        );
        assert!(w.tick(at(t0, 1), &fake, &NoFront).is_empty());
        let taken = w.tick(at(t0, 2), &fake, &NoFront);
        assert_eq!(taken.len(), 2);
        for t in taken {
            assert_eq!(t.too_big, t.size > MAX_VIDEO_BYTES);
            assert_eq!(t.too_big, t.path.ends_with(VIDEO));
        }
    }

    // The real file system.

    /// A temp directory removed on drop, so a failed assertion leaves nothing behind.
    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!("lv-{tag}-{}-{nanos}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn disk_folder_reads_a_real_directory() {
        let tmp = TempDir::new("watch");
        let dir = tmp.0.clone();
        let partial = dir.join("x.crdownload");
        std::fs::write(&partial, fixture()).unwrap();
        let mut w = Watcher::new(dir.clone(), &DiskFolder);
        let t0 = Instant::now();
        let note = dir.join("WhatsApp Ptt x.ogg");
        std::fs::rename(&partial, &note).unwrap();

        let mut taken = Vec::new();
        for k in 1..=6 {
            taken.extend(w.tick(at(t0, k), &DiskFolder, &NoFront));
        }
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].path, note);
        assert_eq!(taken[0].size, fixture().len() as u64);
        assert_eq!(taken[0].app, App::WhatsApp);
    }

    #[cfg(windows)]
    #[test]
    fn disk_folder_sees_a_file_held_open_for_writing() {
        let tmp = TempDir::new("inuse");
        let path = tmp.0.join("WhatsApp Ptt x.ogg");
        // std's default share mode lets readers in; our probe's read-only share mode must
        // still fail against this writer.
        let writer = File::create(&path).unwrap();
        let probe = DiskFolder.probe(&path).unwrap();
        assert!(probe.in_use);
        assert!(!probe.readable);
        drop(writer);
        let probe = DiskFolder.probe(&path).unwrap();
        assert!(!probe.in_use);
        assert!(probe.readable);
    }

    #[test]
    #[ignore = "timing measurement"]
    fn watcher_idle_cost_with_5000_files() {
        let tmp = TempDir::new("idle");
        for i in 0..5000 {
            std::fs::write(tmp.0.join(format!("file {i}.txt")), b"x").unwrap();
        }
        // A folder changed a moment ago is listed again for a while; measure it at rest.
        std::thread::sleep(RACY_WINDOW + Duration::from_millis(200));
        let mut w = Watcher::new(tmp.0.clone(), &DiskFolder);
        let t0 = Instant::now();
        let start = Instant::now();
        for k in 1..=400 {
            assert!(w.tick(at(t0, k), &DiskFolder, &NoFront).is_empty());
        }
        let elapsed = start.elapsed();
        println!("400 idle ticks over 5000 files: {elapsed:?}");
        assert!(elapsed < Duration::from_millis(100), "{elapsed:?}");
    }
}
