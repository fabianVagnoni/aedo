//! The browser's volume while the shortcut listens to it: turned down to near-silence, and
//! always put back.
//!
//! Design: docs/superpowers/specs/2026-12-08-stickers-videos-design.md §5.5 steps 2–3 and §5.6
//! (all four layers). The rules enforced here:
//!
//! - **Refusals.** A browser with a session that is active and has a peak above
//!   [`PLAYING_PEAK`] is playing something: nothing is touched. A quieter active session is
//!   not playing: a hovered WhatsApp sound sticker keeps Chrome's session active near -93 dBFS. One whose sessions are all muted would capture
//!   silence. A browser with no session at all is the usual silent state, and is not refused.
//! - **Journal first.** Before any volume changes, `listen_volume.json` in the app data folder
//!   records, per program (image path) and output device, the original volume of its
//!   sessions, written atomically. A program with no original for a device is *pending* there.
//!   An original already journaled is kept, never re-read (re-reading would take [`QUIET`] as
//!   the original). A session found at [`QUIET`] ± [`LEFTOVER`] with no original is a left-over
//!   of ours and comes back to 1.0; any other low volume is the user's and is kept.
//! - **Every session.** All the browser's sessions on every active render endpoint go to
//!   [`QUIET`]; a session created while turned down is turned down at once from the
//!   session-created notification, then its original journaled (the program is journaled
//!   already, so a crash between the two is covered by the left-over rule).
//! - **Always back.** [`TurnedDown::restore`] and its `Drop` re-enumerate and put back every
//!   live session of the program (so one that appeared meanwhile comes back too), then drop
//!   the originals of the devices they reached; the entry goes once none is left (a device
//!   with no live session, say unplugged headphones, keeps its original). Whatever a restore
//!   leaves goes to the [`Keeper`] on `voice-notes-volume` ([`keep`]), which at start restores
//!   whatever the journal holds, and for the app's life watches for the sessions of the
//!   programs and devices no restore reached (a browser reopened, headphones plugged back in,
//!   an endpoint that becomes active later). At exit, [`restore_all`] puts back every
//!   journaled program, even one a guard still holds.
//! - **A guardian outlives a crash.** [`ensure_guardian`] starts, once per app session, a
//!   copy of the app as [`GUARDIAN_FLAG`] `<journal> <handle>` with an inherited SYNCHRONIZE
//!   handle to the app's process, in no job of ours (`main.rs` runs it before Tauri). When
//!   the app's process ends, however it ends, the guardian restores whatever the journal
//!   still holds and exits; after a clean exit that is nothing.
//! - **Nothing else.** Programs not in the journal are never touched. Mute, the system volume,
//!   the default device and the registry are never changed.
//!
//! All the browser's sessions share one in-memory journal ([`shared_journal`]) behind one
//! `Mutex`: the guard, its session-created callback and the start-up watch save through it, so
//! no save drops another's entry. That lock is held only to plan, save and commit, never
//! across a WASAPI call: a restore enumerates first, plans under the lock, sets the volumes
//! outside it and commits against the journal as it is then. A second lock, `WORK`,
//! serializes the volume work of our own threads (a turn-down's journaling and hold, every
//! restore); COM callbacks never take it, so a callback never waits on a thread inside WASAPI.
//!
//! WASAPI calls run on threads that started COM multithreaded themselves (session
//! notifications only reach an MTA). Logs hold counts and fixed strings only, never an exe
//! path, a session or device id, a pid or a volume.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, MutexGuard, OnceLock};

use log::warn;
use serde::{Deserialize, Serialize};

/// A turned-down session's volume.
pub(crate) const QUIET: f32 = 1e-4;
/// How far from [`QUIET`] a session may be and still count as left over by the app.
const LEFTOVER: f32 = 1e-5;

/// The journal's file name in the app data folder.
const JOURNAL_FILE: &str = "listen_volume.json";

/// One audio session on one render endpoint.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Session {
    /// The endpoint's id.
    pub device: String,
    /// The session instance id, unique to this session.
    pub id: String,
    pub pid: u32,
    /// The owning process's full image path; empty when it can't be read.
    pub exe: String,
    pub volume: f32,
    pub muted: bool,
    pub active: bool,
    /// The meter's peak when the session was read.
    pub peak: f32,
}

/// The sessions of every active render endpoint, and their volumes.
pub(crate) trait Mixer {
    fn sessions(&self) -> Vec<Session>;
    /// Sets one session's volume; `false` when it is gone or the call failed.
    fn set_volume(&self, device: &str, id: &str, volume: f32) -> bool;
}

/// What the app turned down and must put back: `listen_volume.json`.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
pub(crate) struct Journal {
    pub programs: Vec<Program>,
}

/// A program (by image path) and the original volume of its sessions per device. A device
/// with no [`Original`] is pending: its sessions come back by the left-over rule.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub(crate) struct Program {
    pub exe: String,
    pub devices: Vec<Original>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub(crate) struct Original {
    pub device: String,
    pub volume: f32,
}

impl Journal {
    /// The program's entry, added as pending when absent.
    fn program_mut(&mut self, exe: &str) -> &mut Program {
        let index = match self.programs.iter().position(|p| same_exe(&p.exe, exe)) {
            Some(index) => index,
            None => {
                self.programs.push(Program {
                    exe: exe.to_string(),
                    devices: Vec::new(),
                });
                self.programs.len() - 1
            }
        };
        &mut self.programs[index]
    }
}

impl Program {
    fn original(&self, device: &str) -> Option<f32> {
        self.devices
            .iter()
            .find(|o| o.device == device)
            .map(|o| o.volume)
    }

    /// Records `volume` as the device's original, unless one is already there.
    fn keep_original(&mut self, device: &str, volume: f32) {
        if self.original(device).is_none() {
            self.devices.push(Original {
                device: device.to_string(),
                volume,
            });
        }
    }
}

/// Image paths from the same API, compared as Windows compares paths (ASCII case-insensitive).
pub(crate) fn same_exe(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// The journal at `path`; a missing or unreadable file is an empty journal. A `.tmp` left by
/// a crash mid-save is ignored.
pub(crate) fn load(path: &Path) -> Journal {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Saves atomically: `<path>.tmp`, flushed to disk, then renamed over `path`. An empty journal
/// deletes the file.
pub(crate) fn save(path: &Path, j: &Journal) -> io::Result<()> {
    let tmp = tmp_path(path);
    if j.programs.is_empty() {
        let _ = fs::remove_file(&tmp);
        return match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let text = serde_json::to_string(j).map_err(io::Error::other)?;
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
    }
    fs::rename(&tmp, path)
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(".tmp");
    PathBuf::from(name)
}

/// `root` and its direct children, from (pid, parent pid) pairs: a browser's main process and
/// its audio service.
pub(crate) fn tree_pids(root: u32, all: &[(u32, u32)]) -> HashSet<u32> {
    let mut pids: HashSet<u32> = all
        .iter()
        .filter(|&&(pid, parent)| parent == root && pid != root)
        .map(|&(pid, _)| pid)
        .collect();
    pids.insert(root);
    pids
}

/// Why the shortcut won't listen to the browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// A session is playing: turning it down would silence it for the user and capture it.
    Playing,
    /// Every session is muted: the capture would be silence.
    Muted,
}

/// The peak above which an active browser session is playing something: -60 dBFS, the
/// listen's own silence line.
pub(crate) const PLAYING_PEAK: f32 = 1e-3;

/// The refusal for these browser sessions, if any. `peaks_over_200ms[i]` is the highest peak
/// `browser[i]`'s meter showed over the refusal window; a session without one uses its own
/// `peak`. No session at all is a silent browser: not refused. Playing is checked first.
pub(crate) fn refusal(browser: &[Session], peaks_over_200ms: &[f32]) -> Option<Refusal> {
    let playing = browser.iter().enumerate().any(|(i, s)| {
        let peak = peaks_over_200ms.get(i).copied().unwrap_or(0.0).max(s.peak);
        s.active && peak > PLAYING_PEAK
    });
    if playing {
        Some(Refusal::Playing)
    } else if !browser.is_empty() && browser.iter().all(|s| s.muted) {
        Some(Refusal::Muted)
    } else {
        None
    }
}

/// The original to journal for a session found at `volume`: a left-over of ours comes back
/// to full volume, anything else is the user's.
pub(crate) fn original_of(volume: f32) -> f32 {
    if is_leftover(volume) {
        1.0
    } else {
        volume
    }
}

fn is_leftover(volume: f32) -> bool {
    (volume - QUIET).abs() <= LEFTOVER
}

/// Turning `exe`'s `browser` sessions down: the journal to save first, then the volumes to set
/// (device, session id, volume). The program is added even with no session (pending), each
/// device with a session and no original gets one, and an existing original is kept. A
/// session of another image (not expected from a browser's tree) is left alone: it could not
/// be put back by program.
pub(crate) fn plan_turn_down(
    j: &Journal,
    exe: &str,
    browser: &[Session],
) -> (Journal, Vec<(String, String, f32)>) {
    let mut next = j.clone();
    let program = next.program_mut(exe);
    let mut sets = Vec::new();
    for session in browser.iter().filter(|s| same_exe(&s.exe, exe)) {
        program.keep_original(&session.device, original_of(session.volume));
        sets.push((session.device.clone(), session.id.clone(), QUIET));
    }
    (next, sets)
}

/// A session of `exe` appeared on `device` while turned down, at `volume_now` (Windows has
/// already applied the program's remembered volume): the journal with its original.
pub(crate) fn plan_created(j: &Journal, exe: &str, device: &str, volume_now: f32) -> Journal {
    let mut next = j.clone();
    next.program_mut(exe)
        .keep_original(device, original_of(volume_now));
    next
}

/// Putting journaled programs back (only `exe` when given): every live session of the
/// program to its device's original, or by the left-over rule where pending. The originals
/// of devices that had live sessions are dropped; the others stay, since Windows may still
/// remember the quiet volume there. A program leaves the journal once it had live sessions
/// and no original remains; one with none (not running) stays whole. Programs not in the
/// journal are never touched. The restores themselves go program by program
/// ([`restore_with_work`]); this is their rule in one call, for the tests.
#[cfg(test)]
pub(crate) fn plan_restore(
    j: &Journal,
    live: &[Session],
    exe: Option<&str>,
) -> (Journal, Vec<(String, String, f32)>) {
    let mut sets = Vec::new();
    let mut next = j.clone();
    for program in &j.programs {
        if exe.is_some_and(|exe| !same_exe(&program.exe, exe)) {
            continue;
        }
        let plan = plan_program(program, live);
        forget(&mut next, &plan);
        sets.extend(plan.sets);
    }
    (next, sets)
}

/// Putting one program back: the volumes to set, and the devices its live sessions are on.
struct ProgramRestore {
    exe: String,
    sets: Vec<(String, String, f32)>,
    reached: HashSet<String>,
}

/// Every live session of `program` to its device's original, or by the left-over rule where
/// pending.
fn plan_program(program: &Program, live: &[Session]) -> ProgramRestore {
    let mut plan = ProgramRestore {
        exe: program.exe.clone(),
        sets: Vec::new(),
        reached: HashSet::new(),
    };
    for session in live.iter().filter(|s| same_exe(&s.exe, &program.exe)) {
        plan.reached.insert(session.device.clone());
        let target = match program.original(&session.device) {
            Some(original) => original,
            None if is_leftover(session.volume) => 1.0,
            None => continue,
        };
        if session.volume != target {
            plan.sets
                .push((session.device.clone(), session.id.clone(), target));
        }
    }
    plan
}

/// `j` once `plan` worked: the originals of the devices it reached are dropped, and the
/// program goes once it was reached and has no original left. Applied to the journal as it is
/// at commit time, so an original a session-created callback added meanwhile is kept.
fn forget(j: &mut Journal, plan: &ProgramRestore) {
    if plan.reached.is_empty() {
        return;
    }
    let Some(index) = j.programs.iter().position(|p| same_exe(&p.exe, &plan.exe)) else {
        return;
    };
    let program = &mut j.programs[index];
    program
        .devices
        .retain(|o| !plan.reached.contains(&o.device));
    if program.devices.is_empty() {
        j.programs.remove(index);
    }
}

/// Sets each volume; the number that failed.
fn apply<M: Mixer + ?Sized>(mixer: &M, sets: &[(String, String, f32)]) -> usize {
    sets.iter()
        .filter(|(device, id, volume)| !mixer.set_volume(device, id, *volume))
        .count()
}

/// Serializes the volume work of our own threads: a turn-down's journaling and hold, and every
/// restore. A restore then never puts a browser back while a listen turns it down, and a
/// restore that skips held programs sees every hold. Never taken by a COM callback. The
/// journal's lock, which callbacks do take, is held only to plan, save and commit, never
/// across a WASAPI call.
static WORK: Mutex<()> = Mutex::new(());

/// Puts back the journaled programs `which` picks, from the `live` sessions: plans under the
/// journal's lock, sets the volumes outside it, then commits each program whose sets all
/// worked against the journal as it is then (a program with a failed set keeps its entry).
/// The caller holds [`WORK`]. Returns the journal left.
fn restore_with_work<M: Mixer + ?Sized>(
    mixer: &M,
    journal: &Mutex<Journal>,
    path: &Path,
    live: &[Session],
    which: impl Fn(&str) -> bool,
) -> Journal {
    let plans: Vec<ProgramRestore> = lock(journal)
        .programs
        .iter()
        .filter(|p| which(&p.exe))
        .map(|p| plan_program(p, live))
        .collect();
    let worked: Vec<ProgramRestore> = plans
        .into_iter()
        .filter(|plan| {
            let ok = apply(mixer, &plan.sets) == 0;
            if !ok {
                warn!("voice notes: volume: a session could not be put back; kept in the journal");
            }
            ok
        })
        .collect();
    let mut j = lock(journal);
    let mut next = j.clone();
    for plan in &worked {
        forget(&mut next, plan);
    }
    commit(&mut j, next, path);
    j.clone()
}

/// Saves `next` and makes it the journal; on failure the journal stays as it was.
fn commit(journal: &mut Journal, next: Journal, path: &Path) {
    if next == *journal {
        return;
    }
    match save(path, &next) {
        Ok(()) => *journal = next,
        Err(_) => warn!("voice notes: volume: the journal could not be saved"),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The app's one in-memory journal, read from `path` on first use (always the same
/// [`journal_path`]).
pub(crate) fn shared_journal(path: &Path) -> &'static Mutex<Journal> {
    static JOURNAL: OnceLock<Mutex<Journal>> = OnceLock::new();
    JOURNAL.get_or_init(|| Mutex::new(load(path)))
}

/// Programs a [`TurnedDown`] holds right now (one entry per guard), changed under [`WORK`].
/// The journal's other restores leave them to their guard.
static TURNED_DOWN: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn is_turned_down(exe: &str) -> bool {
    lock(&TURNED_DOWN).iter().any(|e| same_exe(e, exe))
}

/// A browser turned down. [`TurnedDown::restore`] or dropping it (also in a panic) puts every
/// live session of the program back.
pub(crate) struct TurnedDown<'a, M: Mixer> {
    mixer: &'a M,
    journal: &'a Mutex<Journal>,
    journal_path: PathBuf,
    exe: String,
    restored: bool,
}

/// Turns `exe`'s `browser` sessions down to [`QUIET`]: saves the journal, and only then sets
/// the volumes. `Err` when the journal can't be saved; then nothing changed. The guard exists
/// before the first volume changes, so a panic while setting them restores and lets go.
pub(crate) fn turn_down<'a, M: Mixer>(
    mixer: &'a M,
    journal: &'a Mutex<Journal>,
    journal_path: &Path,
    exe: &str,
    browser: &[Session],
) -> Result<TurnedDown<'a, M>, ()> {
    let sets = {
        let _work = lock(&WORK);
        let mut j = lock(journal);
        let (next, sets) = plan_turn_down(&j, exe, browser);
        if save(journal_path, &next).is_err() {
            warn!("voice notes: volume: the journal could not be saved; nothing turned down");
            return Err(());
        }
        *j = next;
        lock(&TURNED_DOWN).push(exe.to_string());
        sets
    };
    // Outside both locks: restores skip a held program, so none can put these back meanwhile.
    let guard = TurnedDown {
        mixer,
        journal,
        journal_path: journal_path.to_path_buf(),
        exe: exe.to_string(),
        restored: false,
    };
    let failed = apply(mixer, &sets);
    if failed > 0 {
        warn!(
            "voice notes: volume: {failed} of {} sessions could not be turned down",
            sets.len()
        );
    }
    Ok(guard)
}

impl<M: Mixer> TurnedDown<'_, M> {
    /// A session of the program appeared on `device` at `volume_now`: turned down first, so
    /// no fsync delays its quiet, then its original journaled. The program is journaled
    /// already (pending at least), so a crash between the two brings the session back by the
    /// left-over rule; if the save fails, the restore does the same. Runs on the
    /// session-created callback's thread: it takes the journal's lock only, after the set,
    /// and no thread holds that lock across a WASAPI call.
    pub(crate) fn created(&self, device: &str, id: &str, volume_now: f32) {
        if !self.mixer.set_volume(device, id, QUIET) {
            warn!("voice notes: volume: a new session could not be turned down");
        }
        let mut j = lock(self.journal);
        let next = plan_created(&j, &self.exe, device, volume_now);
        commit(&mut j, next, &self.journal_path);
    }

    /// Puts every live session of the program back and drops the originals it reached.
    pub(crate) fn restore(mut self) {
        self.restore_once();
    }

    /// Restores once, panics caught; the program is then no longer held either way.
    fn restore_once(&mut self) {
        if std::mem::replace(&mut self.restored, true) {
            return;
        }
        let restored = catch_unwind(AssertUnwindSafe(|| {
            let _work = lock(&WORK);
            let live = self.mixer.sessions();
            let left =
                restore_with_work(self.mixer, self.journal, &self.journal_path, &live, |exe| {
                    same_exe(exe, &self.exe)
                });
            release(&self.exe);
            left
        }));
        match restored {
            // The browser closed or a device went away: the keeper puts them back later.
            Ok(left) if !left.programs.is_empty() => keep_watching(),
            Ok(_) => {}
            Err(_) => {
                warn!("voice notes: volume: restoring panicked");
                release(&self.exe);
                keep_watching();
            }
        }
    }
}

/// Drops one guard's hold on `exe`.
fn release(exe: &str) {
    let mut held = lock(&TURNED_DOWN);
    if let Some(index) = held.iter().position(|e| same_exe(e, exe)) {
        held.remove(index);
    }
}

impl<M: Mixer> Drop for TurnedDown<'_, M> {
    fn drop(&mut self) {
        self.restore_once();
    }
}

/// Puts back the sessions of every journaled program, except those a guard holds unless
/// `held_too`; the journal left.
fn restore_journaled<M: Mixer + ?Sized>(
    mixer: &M,
    journal: &Mutex<Journal>,
    path: &Path,
    held_too: bool,
) -> Journal {
    let _work = lock(&WORK);
    let live = mixer.sessions();
    restore_with_work(mixer, journal, path, &live, |exe| {
        held_too || !is_turned_down(exe)
    })
}

/// A session of a journaled program was created: it alone is put back to its device's
/// original (which then leaves the journal), unless a guard holds the program. Returns the
/// journal left.
fn restore_created<M: Mixer + ?Sized>(
    mixer: &M,
    journal: &Mutex<Journal>,
    path: &Path,
    new: &Session,
) -> Journal {
    let _work = lock(&WORK);
    restore_with_work(mixer, journal, path, std::slice::from_ref(new), |exe| {
        same_exe(exe, &new.exe) && !is_turned_down(exe)
    })
}

/// `<app data>/listen_volume.json`; `None` when the app data folder can't be resolved.
pub(crate) fn journal_path(app: &tauri::AppHandle) -> Option<PathBuf> {
    crate::portable::app_data_dir(app)
        .ok()
        .map(|dir| dir.join(JOURNAL_FILE))
}

/// What reaches the journal's keeper, `voice-notes-volume`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Keep {
    /// A restore left programs in the journal: put back what can be, watch for the rest.
    Recheck,
    /// A render endpoint was added or became active: watch it too.
    DeviceArrived,
    /// A session of a watched program was created on `device`, at `volume_now`.
    Created {
        device: String,
        id: String,
        exe: String,
        volume_now: f32,
    },
}

/// Starts what the keeper watches. Dropping the watch unregisters it.
pub(crate) trait Watches {
    type Watch;
    /// New sessions of `exes` on every active render endpoint, and endpoints turning active,
    /// each reported to the keeper as a [`Keep`].
    fn watch(&self, exes: Vec<String>) -> Self::Watch;
}

/// The journal's keeper (spec §5.6 layer 4, and after any restore that couldn't reach a
/// program or a device): puts back what it can and watches for the rest, for the app's life.
/// Runs on the one thread that owns its watch and handles every [`Keep`] in turn, so a watch
/// is registered and unregistered only there, never inside a callback; the callbacks only
/// send. The watch covers every program in the journal and is dropped once the journal is
/// empty. It is armed again when a program joins the journal or an endpoint arrives, and
/// every time it is armed the journal is restored once more, since a session created before
/// the watch sends no notification. A program a guard holds is left to its guard.
pub(crate) struct Keeper<'a, M: Mixer + ?Sized, W: Watches> {
    mixer: &'a M,
    journal: &'a Mutex<Journal>,
    path: PathBuf,
    watches: W,
    watch: Option<W::Watch>,
    watched: Vec<String>,
}

impl<'a, M: Mixer + ?Sized, W: Watches> Keeper<'a, M, W> {
    pub(crate) fn new(
        mixer: &'a M,
        journal: &'a Mutex<Journal>,
        path: PathBuf,
        watches: W,
    ) -> Self {
        Keeper {
            mixer,
            journal,
            path,
            watches,
            watch: None,
            watched: Vec::new(),
        }
    }

    pub(crate) fn handle(&mut self, msg: Keep) {
        match msg {
            Keep::Recheck => {
                restore_journaled(self.mixer, self.journal, &self.path, false);
                self.settle(false);
            }
            Keep::DeviceArrived => self.settle(true),
            Keep::Created {
                device,
                id,
                exe,
                volume_now,
            } => {
                let new = Session {
                    device,
                    id,
                    pid: 0,
                    exe,
                    volume: volume_now,
                    muted: false,
                    active: false,
                    peak: 0.0,
                };
                restore_created(self.mixer, self.journal, &self.path, &new);
                self.settle(false);
            }
        }
    }

    /// Watches every program the journal holds: drops the watch once it holds none, arms it
    /// again (unregistered first) when `rearm` or a program joined, then restores once more.
    fn settle(&mut self, rearm: bool) {
        let exes = self.journaled();
        if exes.is_empty() {
            self.unwatch();
            return;
        }
        let joined = exes
            .iter()
            .any(|exe| !self.watched.iter().any(|w| same_exe(w, exe)));
        if !(rearm || joined || self.watch.is_none()) {
            return;
        }
        self.unwatch();
        self.watch = Some(self.watches.watch(exes.clone()));
        self.watched = exes;
        restore_journaled(self.mixer, self.journal, &self.path, false);
        if self.journaled().is_empty() {
            self.unwatch();
        }
    }

    fn journaled(&self) -> Vec<String> {
        lock(self.journal)
            .programs
            .iter()
            .map(|p| p.exe.clone())
            .collect()
    }

    fn unwatch(&mut self) {
        self.watch = None;
        self.watched.clear();
    }
}

/// The keeper's inbox, once `voice-notes-volume` runs.
static KEEPER: OnceLock<Sender<Keep>> = OnceLock::new();

/// Tells the keeper the journal still holds programs. Never blocks: callable from any thread,
/// a COM callback's included.
fn keep_watching() {
    if let Some(keeper) = KEEPER.get() {
        let _ = keeper.send(Keep::Recheck);
    }
}

/// Layer 4, and the keeper of whatever a restore couldn't reach: runs the [`Keeper`] on the
/// `voice-notes-volume` thread, which starts COM multithreaded itself, for the app's life (this
/// call never returns). It first restores every live session the journal names.
pub(crate) fn keep(app: &tauri::AppHandle) {
    #[cfg(windows)]
    wasapi::keep(app);
    #[cfg(not(windows))]
    let _ = app;
}

/// Layer 2 at exit: puts back every journaled program, those a guard still holds too. Starts
/// COM multithreaded itself, so call it from a fresh thread of ours (tao's main thread is
/// already STA).
pub(crate) fn restore_all(path: &Path) {
    #[cfg(windows)]
    wasapi::restore_all(path);
    #[cfg(not(windows))]
    let _ = path;
}

/// The hidden first argument that turns the executable into the volume guardian (layer 3).
pub(crate) const GUARDIAN_FLAG: &str = "--volume-guardian";

/// The guardian's arguments: the flag, the journal's path, and the inherited handle to the
/// app's process, in decimal.
pub(crate) fn guardian_args(journal: &Path, handle: usize) -> Vec<String> {
    vec![
        GUARDIAN_FLAG.to_string(),
        journal.to_string_lossy().into_owned(),
        handle.to_string(),
    ]
}

/// The journal's path and the app's process handle from the arguments after the program name;
/// `None` unless they are exactly what [`guardian_args`] makes, with a path and a nonzero
/// handle.
fn parse_guardian_args(args: &[String]) -> Option<(PathBuf, usize)> {
    let [flag, journal, handle] = args else {
        return None;
    };
    if flag != GUARDIAN_FLAG || journal.is_empty() || !handle.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let handle: usize = handle.parse().ok()?;
    (handle != 0).then(|| (PathBuf::from(journal), handle))
}

/// Whether this process was started as the volume guardian. Checked in `main` before the CLI,
/// Tauri or single-instance handling, on every OS (always `false` off Windows).
pub fn is_guardian_invocation() -> bool {
    cfg!(windows)
        && std::env::args_os()
            .nth(1)
            .is_some_and(|arg| arg == GUARDIAN_FLAG)
}

/// Runs the guardian: waits for the app's process to end, then puts back whatever the journal
/// still holds. Returns the exit code: 0 when it ran, 1 when the wait failed (nothing is
/// touched), 2 for bad arguments or COM not starting (and always 2 off Windows).
pub fn run_guardian() -> i32 {
    #[cfg(windows)]
    return wasapi::run_guardian();
    #[cfg(not(windows))]
    2
}

/// What the guardian does once the app is gone: every program in the journal at `journal`
/// back, as at start; an empty or missing journal touches nothing. Returns the exit code.
fn guardian_restore(journal: &Path, mixer: &dyn Mixer) -> i32 {
    let held = Mutex::new(load(journal));
    if !lock(&held).programs.is_empty() {
        restore_journaled(mixer, &held, journal, true);
    }
    0
}

/// Starts the volume guardian once per app session, before the first listen turns a browser
/// down. If it can't start, a fixed reason is logged and listening goes on (layers 2 and 4
/// remain).
pub(crate) fn ensure_guardian(app: &tauri::AppHandle) {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        #[cfg(windows)]
        if let Err(reason) = journal_path(app)
            .ok_or("no journal path")
            .and_then(|path| wasapi::start_guardian(&path))
        {
            warn!(
                "voice notes: volume: the guardian could not start ({reason}); listening goes on"
            );
        }
        #[cfg(not(windows))]
        let _ = app;
    });
}

/// The real mixer: WASAPI sessions of every active render endpoint. Call from a thread with
/// COM started multithreaded.
pub(crate) struct WasapiMixer;

#[cfg(not(windows))]
impl Mixer for WasapiMixer {
    fn sessions(&self) -> Vec<Session> {
        Vec::new()
    }
    fn set_volume(&self, _device: &str, _id: &str, _volume: f32) -> bool {
        false
    }
}

/// The session-created notification on every active render endpoint, for some programs.
/// Created and dropped on the same MTA thread.
#[cfg(not(windows))]
pub(crate) struct SessionWatch;

#[cfg(not(windows))]
impl SessionWatch {
    pub(crate) fn start(
        _exes: Vec<String>,
        _on_created: impl Fn(&str, &str, &str, f32) + Send + Sync + 'static,
    ) -> Option<SessionWatch> {
        None
    }
}

/// (pid, parent pid) of every process, for [`tree_pids`].
#[cfg(not(windows))]
pub(crate) fn process_pairs() -> Vec<(u32, u32)> {
    Vec::new()
}

/// The full image path of process `pid`, as the journal names programs; `None` when it can't
/// be read (and always off Windows).
pub(crate) fn image_path(pid: u32) -> Option<String> {
    #[cfg(windows)]
    return wasapi::image_path(pid);
    #[cfg(not(windows))]
    {
        let _ = pid;
        None
    }
}

#[cfg(windows)]
pub(crate) use wasapi::{process_pairs, SessionWatch};

#[cfg(windows)]
mod wasapi {
    use std::cell::RefCell;
    use std::ffi::{c_void, OsString};
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::path::Path;
    use std::process::{Command, Stdio};
    use std::sync::mpsc::{self, Sender};
    use std::sync::Arc;

    use log::{info, warn};
    use windows::core::{implement, Interface, Ref, Result, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{
        CloseHandle, DuplicateHandle, DUPLICATE_HANDLE_OPTIONS, HANDLE, PROPERTYKEY, WAIT_FAILED,
    };
    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    use windows::Win32::Media::Audio::{
        eRender, AudioSessionStateActive, EDataFlow, ERole, IAudioSessionControl,
        IAudioSessionControl2, IAudioSessionManager2, IAudioSessionNotification,
        IAudioSessionNotification_Impl, IMMDevice, IMMDeviceEnumerator, IMMNotificationClient,
        IMMNotificationClient_Impl, ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE,
        DEVICE_STATE_ACTIVE,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, INFINITE,
        PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    };

    use super::{
        guardian_args, guardian_restore, journal_path, lock, parse_guardian_args,
        restore_journaled, same_exe, shared_journal, Keep, Keeper, Mixer, Session, WasapiMixer,
        Watches, KEEPER,
    };

    impl Mixer for WasapiMixer {
        fn sessions(&self) -> Vec<Session> {
            let Some(enumerator) = enumerator() else {
                return Vec::new();
            };
            let mut all = Vec::new();
            for (device_id, device) in endpoints(&enumerator) {
                for control in controls(&device) {
                    if let Some(session) = read(&device_id, &control) {
                        all.push(session);
                    }
                }
            }
            all
        }

        fn set_volume(&self, device: &str, id: &str, volume: f32) -> bool {
            let volume = volume.clamp(0.0, 1.0);
            // Inside a session-created callback, the new session is at hand: no enumeration
            // on the session manager's thread, and no delay before its first sound.
            let at_hand = CREATED.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .filter(|c| c.device == device && c.id == id)
                    .map(|c| c.volume.clone())
            });
            if let Some(simple) = at_hand {
                return set(&simple, volume);
            }
            let Some(enumerator) = enumerator() else {
                return false;
            };
            let wide: Vec<u16> = device.encode_utf16().chain([0]).collect();
            // SAFETY: `wide` is a NUL-terminated UTF-16 string that outlives the call.
            let Ok(endpoint) = (unsafe { enumerator.GetDevice(PCWSTR(wide.as_ptr())) }) else {
                return false;
            };
            controls(&endpoint)
                .into_iter()
                .find(|control| instance_id(control).as_deref() == Some(id))
                .and_then(|control| control.cast::<ISimpleAudioVolume>().ok())
                .is_some_and(|simple| set(&simple, volume))
        }
    }

    /// The session a session-created callback is reporting, on that callback's thread.
    struct Created {
        device: String,
        id: String,
        volume: ISimpleAudioVolume,
    }

    thread_local! {
        static CREATED: RefCell<Option<Created>> = const { RefCell::new(None) };
    }

    fn set(simple: &ISimpleAudioVolume, volume: f32) -> bool {
        // SAFETY: a valid COM interface; a null event context is allowed.
        unsafe { simple.SetMasterVolume(volume, std::ptr::null()) }.is_ok()
    }

    fn enumerator() -> Option<IMMDeviceEnumerator> {
        // SAFETY: plain COM creation on a thread that started COM.
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()
    }

    /// Every active render endpoint, with its id.
    pub(super) fn endpoints(enumerator: &IMMDeviceEnumerator) -> Vec<(String, IMMDevice)> {
        // SAFETY: valid COM interfaces; indices stay below the collection's count.
        unsafe {
            let Ok(collection) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
                return Vec::new();
            };
            let count = collection.GetCount().unwrap_or(0);
            (0..count)
                .filter_map(|i| collection.Item(i).ok())
                .filter_map(|device| Some((take_string(device.GetId().ok()?), device)))
                .collect()
        }
    }

    /// Copies and frees a string COM allocated.
    ///
    /// # Safety
    /// `text` must be a NUL-terminated string from `CoTaskMemAlloc`, freed here.
    unsafe fn take_string(text: PWSTR) -> String {
        let copy = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0 as _));
        copy
    }

    fn manager(device: &IMMDevice) -> Option<IAudioSessionManager2> {
        // SAFETY: a valid device; no activation parameters.
        unsafe { device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) }.ok()
    }

    fn controls(device: &IMMDevice) -> Vec<IAudioSessionControl2> {
        let Some(manager) = manager(device) else {
            return Vec::new();
        };
        // SAFETY: valid COM interfaces; indices stay below the enumerator's count.
        unsafe {
            let Ok(sessions) = manager.GetSessionEnumerator() else {
                return Vec::new();
            };
            let count = sessions.GetCount().unwrap_or(0);
            (0..count)
                .filter_map(|i| sessions.GetSession(i).ok())
                .filter_map(|control| control.cast::<IAudioSessionControl2>().ok())
                .collect()
        }
    }

    fn instance_id(control: &IAudioSessionControl2) -> Option<String> {
        // SAFETY: the returned string is COM-allocated and freed by `take_string`.
        unsafe { Some(take_string(control.GetSessionInstanceIdentifier().ok()?)) }
    }

    fn read(device: &str, control: &IAudioSessionControl2) -> Option<Session> {
        let id = instance_id(control)?;
        let simple = control.cast::<ISimpleAudioVolume>().ok()?;
        // SAFETY: valid COM interfaces.
        unsafe {
            let pid = control.GetProcessId().unwrap_or(0);
            let peak = control
                .cast::<IAudioMeterInformation>()
                .ok()
                .and_then(|meter| meter.GetPeakValue().ok())
                .unwrap_or(0.0);
            Some(Session {
                device: device.to_string(),
                id,
                pid,
                exe: image_path(pid).unwrap_or_default(),
                volume: simple.GetMasterVolume().ok()?,
                muted: simple.GetMute().ok()?.as_bool(),
                active: control.GetState().ok() == Some(AudioSessionStateActive),
                peak,
            })
        }
    }

    /// The process's full image path.
    pub(super) fn image_path(pid: u32) -> Option<String> {
        if pid == 0 {
            return None;
        }
        // SAFETY: the handle is closed below; the buffer outlives the call and its length is
        // passed in.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buffer = [0u16; 1024];
            let mut len = buffer.len() as u32;
            let read = QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(buffer.as_mut_ptr()),
                &mut len,
            );
            let _ = CloseHandle(process);
            read.ok()?;
            Some(String::from_utf16_lossy(&buffer[..len as usize]))
        }
    }

    /// (pid, parent pid) of every process.
    pub(crate) fn process_pairs() -> Vec<(u32, u32)> {
        let mut pairs = Vec::new();
        // SAFETY: the snapshot handle is closed below; the entry's size is set as required.
        unsafe {
            let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return pairs;
            };
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
            while more {
                pairs.push((entry.th32ProcessID, entry.th32ParentProcessID));
                more = Process32NextW(snapshot, &mut entry).is_ok();
            }
            let _ = CloseHandle(snapshot);
        }
        pairs
    }

    type OnCreated = dyn Fn(&str, &str, &str, f32) + Send + Sync;

    /// The session-created notification on every active render endpoint, for the sessions of
    /// some programs. Created and dropped on the same MTA thread; dropping it unregisters.
    pub(crate) struct SessionWatch {
        registrations: Vec<(IAudioSessionManager2, IAudioSessionNotification)>,
    }

    impl SessionWatch {
        /// Watches every active render endpoint. `on_created(device, id, exe, volume_now)`
        /// runs inline on the notification's thread for each new session of one of `exes`,
        /// panics caught. `None` when no endpoint could be watched.
        pub(crate) fn start(
            exes: Vec<String>,
            on_created: impl Fn(&str, &str, &str, f32) + Send + Sync + 'static,
        ) -> Option<SessionWatch> {
            let enumerator = enumerator()?;
            let exes = Arc::new(exes);
            let on_created: Arc<OnCreated> = Arc::new(on_created);
            let mut registrations = Vec::new();
            for (device_id, device) in endpoints(&enumerator) {
                let Some(manager) = manager(&device) else {
                    continue;
                };
                // Windows sends no notification until the client has read the session list.
                // SAFETY: valid COM interfaces.
                let listed = unsafe {
                    manager
                        .GetSessionEnumerator()
                        .and_then(|sessions| sessions.GetCount())
                };
                if listed.is_err() {
                    continue;
                }
                let notifier: IAudioSessionNotification = Notifier {
                    device: device_id,
                    exes: Arc::clone(&exes),
                    on_created: Arc::clone(&on_created),
                }
                .into();
                // SAFETY: valid COM interfaces; unregistered in `Drop` on this thread.
                if unsafe { manager.RegisterSessionNotification(&notifier) }.is_ok() {
                    registrations.push((manager, notifier));
                }
            }
            (!registrations.is_empty()).then_some(SessionWatch { registrations })
        }
    }

    impl Drop for SessionWatch {
        fn drop(&mut self) {
            for (manager, notifier) in &self.registrations {
                // SAFETY: registered on this thread by `start`.
                let _ = unsafe { manager.UnregisterSessionNotification(notifier) };
            }
        }
    }

    #[implement(IAudioSessionNotification)]
    struct Notifier {
        device: String,
        exes: Arc<Vec<String>>,
        on_created: Arc<OnCreated>,
    }

    impl Notifier {
        fn report(&self, control: &IAudioSessionControl) -> Option<()> {
            let control = control.cast::<IAudioSessionControl2>().ok()?;
            // SAFETY: a valid COM interface.
            let pid = unsafe { control.GetProcessId() }.ok()?;
            let exe = image_path(pid)?;
            if !self.exes.iter().any(|e| same_exe(e, &exe)) {
                return None;
            }
            let id = instance_id(&control)?;
            let simple = control.cast::<ISimpleAudioVolume>().ok()?;
            // SAFETY: a valid COM interface.
            let volume_now = unsafe { simple.GetMasterVolume() }.ok()?;
            CREATED.with(|slot| {
                *slot.borrow_mut() = Some(Created {
                    device: self.device.clone(),
                    id: id.clone(),
                    volume: simple,
                })
            });
            (self.on_created)(&self.device, &id, &exe, volume_now);
            Some(())
        }
    }

    impl IAudioSessionNotification_Impl for Notifier_Impl {
        fn OnSessionCreated(&self, newsession: Ref<'_, IAudioSessionControl>) -> Result<()> {
            if let Ok(control) = newsession.ok() {
                if catch_unwind(AssertUnwindSafe(|| self.report(control))).is_err() {
                    warn!("voice notes: volume: a session-created callback panicked");
                }
            }
            CREATED.with(|slot| slot.borrow_mut().take());
            Ok(())
        }
    }

    pub(super) fn keep(app: &tauri::AppHandle) {
        let Some(path) = journal_path(app) else {
            return;
        };
        // COM stays up for the keeper's life, which is the app's.
        if !start_com() {
            warn!("voice notes: volume: COM could not start; journal not kept");
            return;
        }
        let (tx, inbox) = mpsc::channel();
        if KEEPER.set(tx.clone()).is_err() {
            return;
        }
        let journal = shared_journal(&path);
        let held = lock(journal).programs.len();
        let mut keeper = Keeper::new(&WasapiMixer, journal, path, LiveWatches { keeper: tx });
        keeper.handle(Keep::Recheck);
        if held > 0 {
            let left = lock(journal).programs.len();
            info!(
                "voice notes: volume: restored {} of {held} journaled programs at start",
                held.saturating_sub(left)
            );
        }
        // Never ends: `KEEPER` keeps a sender for the app's life.
        for msg in inbox {
            if catch_unwind(AssertUnwindSafe(|| keeper.handle(msg))).is_err() {
                warn!("voice notes: volume: keeping the journal panicked");
            }
        }
    }

    /// The keeper's watches: new sessions and arriving endpoints, each sent to the keeper.
    struct LiveWatches {
        keeper: Sender<Keep>,
    }

    /// What the keeper holds; dropping it unregisters both, on the keeper's thread.
    pub(super) struct KeeperWatch {
        _sessions: Option<SessionWatch>,
        _endpoints: Option<EndpointWatch>,
    }

    impl Watches for LiveWatches {
        type Watch = KeeperWatch;

        fn watch(&self, exes: Vec<String>) -> KeeperWatch {
            let keeper = self.keeper.clone();
            let sessions = SessionWatch::start(exes, move |device, id, exe, volume_now| {
                let _ = keeper.send(Keep::Created {
                    device: device.to_string(),
                    id: id.to_string(),
                    exe: exe.to_string(),
                    volume_now,
                });
            });
            if sessions.is_none() {
                warn!("voice notes: volume: could not watch for new sessions");
            }
            let endpoints = EndpointWatch::start(self.keeper.clone());
            if endpoints.is_none() {
                warn!("voice notes: volume: could not watch for output devices");
            }
            KeeperWatch {
                _sessions: sessions,
                _endpoints: endpoints,
            }
        }
    }

    /// Endpoints added or turning active, sent to the keeper as [`Keep::DeviceArrived`].
    /// Created and dropped on the keeper's thread; dropping it unregisters.
    struct EndpointWatch {
        enumerator: IMMDeviceEnumerator,
        client: IMMNotificationClient,
    }

    impl EndpointWatch {
        fn start(keeper: Sender<Keep>) -> Option<EndpointWatch> {
            let enumerator = enumerator()?;
            let client: IMMNotificationClient = Arrivals { keeper }.into();
            // SAFETY: valid COM interfaces on a thread that started COM; unregistered in
            // `Drop` on this thread.
            unsafe { enumerator.RegisterEndpointNotificationCallback(&client) }.ok()?;
            Some(EndpointWatch { enumerator, client })
        }
    }

    impl Drop for EndpointWatch {
        fn drop(&mut self) {
            // SAFETY: registered by `start` on this thread.
            let _ = unsafe {
                self.enumerator
                    .UnregisterEndpointNotificationCallback(&self.client)
            };
        }
    }

    /// Only sends: the keeper arms its watch again on its own thread.
    #[implement(IMMNotificationClient)]
    struct Arrivals {
        keeper: Sender<Keep>,
    }

    impl IMMNotificationClient_Impl for Arrivals_Impl {
        fn OnDeviceStateChanged(&self, _device: &PCWSTR, state: DEVICE_STATE) -> Result<()> {
            if state == DEVICE_STATE_ACTIVE {
                let _ = self.keeper.send(Keep::DeviceArrived);
            }
            Ok(())
        }

        fn OnDeviceAdded(&self, _device: &PCWSTR) -> Result<()> {
            let _ = self.keeper.send(Keep::DeviceArrived);
            Ok(())
        }

        fn OnDeviceRemoved(&self, _device: &PCWSTR) -> Result<()> {
            Ok(())
        }

        fn OnDefaultDeviceChanged(
            &self,
            _flow: EDataFlow,
            _role: ERole,
            _device: &PCWSTR,
        ) -> Result<()> {
            Ok(())
        }

        fn OnPropertyValueChanged(&self, _device: &PCWSTR, _key: &PROPERTYKEY) -> Result<()> {
            Ok(())
        }
    }

    /// Starts COM multithreaded on this thread; `false` when it can't.
    pub(super) fn start_com() -> bool {
        // SAFETY: called on threads of ours, balanced by `CoUninitialize` or left until the
        // thread (or the guardian's process) ends.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
            .ok()
            .is_ok()
    }

    pub(super) fn restore_all(path: &Path) {
        if !start_com() {
            warn!("voice notes: volume: COM could not start; journal not restored at exit");
            return;
        }
        let journal = shared_journal(path);
        let held = lock(journal).programs.len();
        let left = restore_journaled(&WasapiMixer, journal, path, true);
        info!(
            "voice notes: volume: restored {} of {held} journaled programs at exit",
            held.saturating_sub(left.programs.len())
        );
        // SAFETY: balances `start_com`; no COM object of ours is alive.
        unsafe { CoUninitialize() };
    }

    pub(super) fn run_guardian() -> i32 {
        let Ok(args) = std::env::args_os()
            .skip(1)
            .map(OsString::into_string)
            .collect::<std::result::Result<Vec<String>, _>>()
        else {
            return 2;
        };
        let Some((journal, handle)) = parse_guardian_args(&args) else {
            return 2;
        };
        if !start_com() {
            return 2;
        }
        let app_process = HANDLE(handle as *mut c_void);
        let code = guard(app_process, &journal, &WasapiMixer);
        // SAFETY: the inherited handle is ours; nothing uses it after `guard`.
        unsafe {
            let _ = CloseHandle(app_process);
        }
        code
    }

    /// Waits for the app's process to end, then puts back whatever the journal still holds.
    /// After a clean exit the app has emptied it, so nothing is touched. A failed wait (a bad
    /// handle) returns 1 without touching anything: the app may still be listening.
    pub(super) fn guard(app_process: HANDLE, journal: &Path, mixer: &dyn Mixer) -> i32 {
        // SAFETY: a process handle with SYNCHRONIZE access, owned by the caller.
        if unsafe { WaitForSingleObject(app_process, INFINITE) } == WAIT_FAILED {
            return 1;
        }
        guardian_restore(journal, mixer)
    }

    /// Spawns this executable as the guardian with an inheritable SYNCHRONIZE handle to this
    /// process (`std::process::Command` creates the child with handle inheritance on), with no
    /// window and in no job of ours, then closes this process's copy of the handle.
    pub(super) fn start_guardian(journal: &Path) -> std::result::Result<(), &'static str> {
        let exe = std::env::current_exe().map_err(|_| "no executable path")?;
        let mut handle = HANDLE::default();
        // SAFETY: the pseudo-handles need no closing; `handle` is closed below.
        unsafe {
            let me = GetCurrentProcess();
            DuplicateHandle(
                me,
                me,
                me,
                &mut handle,
                PROCESS_SYNCHRONIZE.0,
                true,
                DUPLICATE_HANDLE_OPTIONS(0),
            )
        }
        .map_err(|_| "no handle to the app")?;
        let mut command = Command::new(exe);
        command
            .args(guardian_args(journal, handle.0 as usize))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        crate::helper_process::hide_window(&mut command);
        let spawned = command.spawn();
        // SAFETY: duplicated above; the guardian has its own inherited copy.
        unsafe {
            let _ = CloseHandle(handle);
        }
        // Dropping the `Child` leaves the guardian running.
        spawned.map(drop).map_err(|_| "not spawned")
    }

    #[cfg(test)]
    impl WasapiMixer {
        /// The ids of every active render endpoint.
        pub(super) fn endpoint_ids() -> Vec<String> {
            enumerator()
                .map(|e| endpoints(&e).into_iter().map(|(id, _)| id).collect())
                .unwrap_or_default()
        }
    }
}

/// Starts a program that plays a quiet 440 Hz tone (−40 dBFS) for `secs`: the only kind of
/// program a test may turn down is one it started itself. For later tasks' device tests.
#[cfg(all(test, windows))]
pub(crate) fn play_tone_child(secs: u32) -> std::process::Child {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("lv-tone-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("tone.wav");
    let rate = 44_100u32;
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: rate,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(&wav, spec).unwrap();
    let amplitude = 0.01 * f32::from(i16::MAX); // −40 dBFS
    for n in 0..rate * secs {
        let t = n as f32 / rate as f32;
        let sample = amplitude * (2.0 * std::f32::consts::PI * 440.0 * t).sin();
        writer.write_sample(sample as i16).unwrap();
    }
    writer.finalize().unwrap();
    std::process::Command::new("powershell")
        .args([
            "-NoProfile",
            "-Command",
            &format!(
                "(New-Object Media.SoundPlayer '{}').PlaySync()",
                wav.display()
            ),
        ])
        .spawn()
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const CHROME: &str = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
    const EDGE: &str = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe";
    const OTHER: &str = r"C:\Apps\player.exe";

    fn session(device: &str, id: &str, exe: &str, volume: f32) -> Session {
        Session {
            device: device.into(),
            id: id.into(),
            pid: 7,
            exe: exe.into(),
            volume,
            muted: false,
            active: false,
            peak: 0.0,
        }
    }

    /// Sessions in a `RefCell`, a log of sets, and the journal on disk at each set.
    struct FakeMixer {
        sessions: RefCell<Vec<Session>>,
        sets: RefCell<Vec<(String, String, f32)>>,
        journal_path: PathBuf,
        journal_at_set: RefCell<Vec<Journal>>,
    }

    impl FakeMixer {
        fn new(journal_path: &Path, sessions: Vec<Session>) -> Self {
            FakeMixer {
                sessions: RefCell::new(sessions),
                sets: RefCell::default(),
                journal_path: journal_path.to_path_buf(),
                journal_at_set: RefCell::default(),
            }
        }

        fn volume(&self, id: &str) -> f32 {
            self.sessions
                .borrow()
                .iter()
                .find(|s| s.id == id)
                .unwrap()
                .volume
        }
    }

    impl Mixer for FakeMixer {
        fn sessions(&self) -> Vec<Session> {
            self.sessions.borrow().clone()
        }

        fn set_volume(&self, device: &str, id: &str, volume: f32) -> bool {
            self.journal_at_set
                .borrow_mut()
                .push(load(&self.journal_path));
            self.sets
                .borrow_mut()
                .push((device.into(), id.into(), volume));
            let mut sessions = self.sessions.borrow_mut();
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

    fn program(exe: &str, devices: &[(&str, f32)]) -> Program {
        Program {
            exe: exe.into(),
            devices: devices
                .iter()
                .map(|&(device, volume)| Original {
                    device: device.into(),
                    volume,
                })
                .collect(),
        }
    }

    fn journal(programs: Vec<Program>) -> Journal {
        Journal { programs }
    }

    #[test]
    fn first_turn_down_journals_the_original_first() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL_FILE);
        let mixer = FakeMixer::new(&path, vec![session("d1", "s1", CHROME, 0.7)]);
        let shared = Mutex::new(Journal::default());
        let guard = turn_down(&mixer, &shared, &path, CHROME, &mixer.sessions()).unwrap();
        let expected = journal(vec![program(CHROME, &[("d1", 0.7)])]);
        assert_eq!(*mixer.journal_at_set.borrow(), vec![expected.clone()]);
        assert_eq!(*lock(&shared), expected);
        assert_eq!(mixer.volume("s1"), QUIET);
        guard.restore();
        assert_eq!(mixer.volume("s1"), 0.7);
        assert!(!path.exists());
    }

    #[test]
    fn turn_down_with_no_sessions_journals_the_program_as_pending() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL_FILE);
        let mixer = FakeMixer::new(&path, vec![]);
        let shared = Mutex::new(Journal::default());
        let guard = turn_down(&mixer, &shared, &path, CHROME, &[]).unwrap();
        assert_eq!(load(&path), journal(vec![program(CHROME, &[])]));
        assert!(mixer.sets.borrow().is_empty());
        // No live session at the end: the pending entry stays for the guardian and the start.
        guard.restore();
        assert_eq!(load(&path), journal(vec![program(CHROME, &[])]));
    }

    #[test]
    fn session_created_mid_listen_is_turned_down_before_it_is_journaled() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL_FILE);
        let mixer = FakeMixer::new(&path, vec![]);
        let shared = Mutex::new(Journal::default());
        let guard = turn_down(&mixer, &shared, &path, CHROME, &[]).unwrap();
        mixer
            .sessions
            .borrow_mut()
            .push(session("d1", "s1", CHROME, 0.6));
        guard.created("d1", "s1", 0.6);
        // At the set the program was journaled as pending only: no fsync delayed the quiet.
        assert_eq!(
            mixer.journal_at_set.borrow().last().unwrap(),
            &journal(vec![program(CHROME, &[])])
        );
        assert_eq!(load(&path), journal(vec![program(CHROME, &[("d1", 0.6)])]));
        assert_eq!(mixer.volume("s1"), QUIET);
        guard.restore();
        assert_eq!(mixer.volume("s1"), 0.6);
        assert!(!path.exists());
    }

    #[test]
    fn pending_program_restores_a_quiet_session_to_full() {
        let j = journal(vec![program(CHROME, &[])]);
        let live = [session("d1", "s1", CHROME, QUIET)];
        let (next, sets) = plan_restore(&j, &live, None);
        assert_eq!(sets, vec![("d1".into(), "s1".into(), 1.0)]);
        assert_eq!(next, Journal::default());
    }

    #[test]
    fn existing_entry_keeps_its_original() {
        let j = journal(vec![program(CHROME, &[("d1", 0.8)])]);
        let live = [session("d1", "s1", CHROME, QUIET)];
        let (next, sets) = plan_turn_down(&j, CHROME, &live);
        assert_eq!(next, j);
        assert_eq!(sets, vec![("d1".into(), "s1".into(), QUIET)]);
        let next = plan_created(&next, CHROME, "d1", QUIET);
        assert_eq!(next, j);
        let (_, sets) = plan_restore(&next, &live, Some(CHROME));
        assert_eq!(sets, vec![("d1".into(), "s1".into(), 0.8)]);
    }

    #[test]
    fn quiet_session_without_entry_is_a_leftover() {
        let live = [session("d1", "s1", CHROME, QUIET + 5e-6)];
        let (next, _) = plan_turn_down(&Journal::default(), CHROME, &live);
        assert_eq!(next, journal(vec![program(CHROME, &[("d1", 1.0)])]));
        let next = plan_created(&Journal::default(), CHROME, "d2", QUIET - 5e-6);
        assert_eq!(next, journal(vec![program(CHROME, &[("d2", 1.0)])]));
    }

    #[test]
    fn user_low_volume_is_kept() {
        let live = [session("d1", "s1", CHROME, 0.05)];
        let (next, _) = plan_turn_down(&Journal::default(), CHROME, &live);
        assert_eq!(next, journal(vec![program(CHROME, &[("d1", 0.05)])]));
        let turned = [session("d1", "s1", CHROME, QUIET)];
        let (_, sets) = plan_restore(&next, &turned, None);
        assert_eq!(sets, vec![("d1".into(), "s1".into(), 0.05)]);
        // Not journaled: never touched, whatever its volume.
        let others = [
            session("d1", "o1", OTHER, 0.05),
            session("d1", "o2", OTHER, QUIET),
        ];
        let (after, sets) = plan_restore(&next, &others, None);
        assert!(sets.is_empty());
        assert_eq!(after, next);
    }

    #[test]
    fn two_programs_keep_separate_entries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL_FILE);
        let mixer = FakeMixer::new(
            &path,
            vec![
                session("d1", "c1", CHROME, 0.7),
                session("d1", "e1", EDGE, 0.4),
            ],
        );
        let shared = Mutex::new(Journal::default());
        let chrome = turn_down(&mixer, &shared, &path, CHROME, &mixer.sessions()[..1]).unwrap();
        let edge = turn_down(&mixer, &shared, &path, EDGE, &mixer.sessions()[1..]).unwrap();
        assert_eq!(
            load(&path),
            journal(vec![
                program(CHROME, &[("d1", 0.7)]),
                program(EDGE, &[("d1", 0.4)]),
            ])
        );
        chrome.restore();
        assert_eq!(mixer.volume("c1"), 0.7);
        assert_eq!(mixer.volume("e1"), QUIET);
        assert_eq!(load(&path), journal(vec![program(EDGE, &[("d1", 0.4)])]));
        edge.restore();
        assert_eq!(mixer.volume("e1"), 0.4);
        assert!(!path.exists());
    }

    #[test]
    fn restore_reaches_a_session_that_appeared_later() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL_FILE);
        let mixer = FakeMixer::new(&path, vec![session("d1", "s1", CHROME, 0.7)]);
        let shared = Mutex::new(Journal::default());
        let guard = turn_down(&mixer, &shared, &path, CHROME, &mixer.sessions()).unwrap();
        // Appeared with Windows' remembered (quiet) volume, without a notification.
        mixer
            .sessions
            .borrow_mut()
            .push(session("d1", "s2", CHROME, QUIET));
        guard.restore();
        assert_eq!(mixer.volume("s1"), 0.7);
        assert_eq!(mixer.volume("s2"), 0.7);
    }

    #[test]
    fn restore_keeps_programs_not_running() {
        // Image names of this test only: other tests' guards share the turned-down list.
        let running = r"C:\restore-keeps\running.exe";
        let stopped = r"C:\restore-keeps\stopped.exe";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL_FILE);
        let before = journal(vec![
            program(running, &[("d1", 0.9)]),
            program(stopped, &[("d1", 0.5)]),
        ]);
        save(&path, &before).unwrap();
        let mixer = FakeMixer::new(&path, vec![session("d1", "s1", running, QUIET)]);
        let shared = Mutex::new(load(&path));
        let left = restore_journaled(&mixer, &shared, &path, false);
        assert_eq!(mixer.volume("s1"), 0.9);
        let expected = journal(vec![program(stopped, &[("d1", 0.5)])]);
        assert_eq!(left, expected);
        assert_eq!(load(&path), expected);
    }

    #[test]
    fn restore_keeps_the_originals_of_devices_it_didnt_reach() {
        let j = journal(vec![program(CHROME, &[("d1", 0.7), ("d2", 0.5)])]);
        // The headphones (d2) were unplugged mid-listen: only d1 has a live session.
        let live = [session("d1", "s1", CHROME, QUIET)];
        let (next, sets) = plan_restore(&j, &live, Some(CHROME));
        assert_eq!(sets, vec![("d1".into(), "s1".into(), 0.7)]);
        assert_eq!(next, journal(vec![program(CHROME, &[("d2", 0.5)])]));
        // Plugged back in, Windows brings the remembered quiet volume back on d2.
        let live = [
            session("d1", "s1", CHROME, 0.7),
            session("d2", "s2", CHROME, QUIET),
        ];
        let (last, sets) = plan_restore(&next, &live, None);
        assert_eq!(sets, vec![("d2".into(), "s2".into(), 0.5)]);
        assert_eq!(last, Journal::default());
    }

    #[test]
    fn a_new_session_restored_alone_keeps_the_other_devices_original() {
        // Image names of this test only: other tests' guards share the turned-down list.
        let exe = r"C:\new-session-alone\browser.exe";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL_FILE);
        save(
            &path,
            &journal(vec![program(exe, &[("d1", 0.7), ("d2", 0.5)])]),
        )
        .unwrap();
        // The start-up watch restores the one session it was told about.
        let new = session("d1", "s1", exe, QUIET);
        let mixer = FakeMixer::new(&path, vec![new.clone()]);
        let shared = Mutex::new(load(&path));
        let left = restore_created(&mixer, &shared, &path, &new);
        assert_eq!(mixer.volume("s1"), 0.7);
        let expected = journal(vec![program(exe, &[("d2", 0.5)])]);
        assert_eq!(left, expected);
        assert_eq!(load(&path), expected);
    }

    type Lines = std::rc::Rc<RefCell<Vec<String>>>;

    /// Watches that log when they are armed (with how many sets the mixer had seen) and
    /// dropped.
    struct FakeWatches<'a> {
        mixer: &'a FakeMixer,
        log: Lines,
    }

    struct FakeWatch {
        log: Lines,
    }

    impl Drop for FakeWatch {
        fn drop(&mut self) {
            self.log.borrow_mut().push("dropped".into());
        }
    }

    impl Watches for FakeWatches<'_> {
        type Watch = FakeWatch;

        fn watch(&self, exes: Vec<String>) -> FakeWatch {
            let sets = self.mixer.sets.borrow().len();
            self.log
                .borrow_mut()
                .push(format!("watch {} after {sets} sets", exes.len()));
            FakeWatch {
                log: Lines::clone(&self.log),
            }
        }
    }

    fn keeper<'a>(
        mixer: &'a FakeMixer,
        shared: &'a Mutex<Journal>,
        path: &Path,
    ) -> (Keeper<'a, FakeMixer, FakeWatches<'a>>, Lines) {
        let log = Lines::default();
        let watches = FakeWatches {
            mixer,
            log: Lines::clone(&log),
        };
        (Keeper::new(mixer, shared, path.to_path_buf(), watches), log)
    }

    fn created(device: &str, id: &str, exe: &str, volume_now: f32) -> Keep {
        Keep::Created {
            device: device.into(),
            id: id.into(),
            exe: exe.into(),
            volume_now,
        }
    }

    #[test]
    fn a_restore_with_the_browser_gone_is_watched_until_it_returns() {
        // Image name of this test only: the turned-down list is shared.
        let exe = r"C:\keeper-closed\browser.exe";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL_FILE);
        let mixer = FakeMixer::new(&path, vec![session("d1", "s1", exe, 0.7)]);
        let shared = Mutex::new(Journal::default());
        let guard = turn_down(&mixer, &shared, &path, exe, &mixer.sessions()).unwrap();
        // The browser closed mid-listen: the restore reaches no session and keeps the entry.
        mixer.sessions.borrow_mut().clear();
        guard.restore();
        let kept = journal(vec![program(exe, &[("d1", 0.7)])]);
        assert_eq!(load(&path), kept);
        let (mut keeper, log) = keeper(&mixer, &shared, &path);
        keeper.handle(Keep::Recheck);
        assert_eq!(*log.borrow(), vec!["watch 1 after 1 sets"]);
        assert_eq!(load(&path), kept);
        // Reopened: Windows gives the new session the quiet volume it remembers there.
        mixer
            .sessions
            .borrow_mut()
            .push(session("d1", "s2", exe, QUIET));
        keeper.handle(created("d1", "s2", exe, QUIET));
        assert_eq!(mixer.volume("s2"), 0.7);
        assert!(!path.exists());
        // The journal is empty: nothing left to watch.
        assert_eq!(*log.borrow(), vec!["watch 1 after 1 sets", "dropped"]);
    }

    #[test]
    fn an_endpoint_that_arrives_later_is_watched() {
        let exe = r"C:\keeper-endpoint\browser.exe";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL_FILE);
        // The headphones (d2) went away mid-listen and kept their original.
        let kept = journal(vec![program(exe, &[("d2", 0.5)])]);
        save(&path, &kept).unwrap();
        let mixer = FakeMixer::new(&path, vec![]);
        let shared = Mutex::new(load(&path));
        let (mut keeper, log) = keeper(&mixer, &shared, &path);
        keeper.handle(Keep::Recheck);
        assert_eq!(*log.borrow(), vec!["watch 1 after 0 sets"]);
        // Plugged back in: the endpoint's session came up before any watch covered it, so no
        // session-created notification will come for it.
        mixer
            .sessions
            .borrow_mut()
            .push(session("d2", "s2", exe, QUIET));
        keeper.handle(Keep::DeviceArrived);
        // Armed again (covering the new endpoint) before the restore that reached it.
        assert_eq!(
            *log.borrow(),
            vec![
                "watch 1 after 0 sets",
                "dropped",
                "watch 1 after 0 sets",
                "dropped"
            ]
        );
        assert_eq!(mixer.volume("s2"), 0.5);
        assert!(!path.exists());
        // With nothing journaled, an arrival arms nothing.
        keeper.handle(Keep::DeviceArrived);
        assert_eq!(log.borrow().len(), 4);
    }

    #[test]
    fn a_session_of_a_held_program_is_left_to_its_guard() {
        let exe = r"C:\keeper-held\browser.exe";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL_FILE);
        let mixer = FakeMixer::new(&path, vec![session("d1", "s1", exe, 0.7)]);
        let shared = Mutex::new(Journal::default());
        let guard = turn_down(&mixer, &shared, &path, exe, &mixer.sessions()).unwrap();
        let (mut keeper, log) = keeper(&mixer, &shared, &path);
        keeper.handle(Keep::Recheck);
        let sets = mixer.sets.borrow().len();
        // A listen holds the program: the keeper's watch reports its new session, which the
        // guard's own callback turns down.
        mixer
            .sessions
            .borrow_mut()
            .push(session("d2", "s2", exe, QUIET));
        keeper.handle(created("d2", "s2", exe, 0.6));
        keeper.handle(Keep::Recheck);
        assert_eq!(mixer.sets.borrow().len(), sets);
        assert_eq!(mixer.volume("s1"), QUIET);
        assert_eq!(load(&path), journal(vec![program(exe, &[("d1", 0.7)])]));
        // Once the guard lets go, every session is back and the watch goes.
        guard.restore();
        keeper.handle(Keep::Recheck);
        assert_eq!(mixer.volume("s1"), 0.7);
        assert!(!path.exists());
        assert_eq!(log.borrow().last().unwrap(), "dropped");
    }

    #[test]
    fn mute_is_never_changed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL_FILE);
        let mut muted = session("d1", "s1", CHROME, 0.7);
        muted.muted = true;
        let mixer = FakeMixer::new(&path, vec![muted, session("d1", "s2", CHROME, 0.7)]);
        let shared = Mutex::new(Journal::default());
        let guard = turn_down(&mixer, &shared, &path, CHROME, &mixer.sessions()).unwrap();
        guard.restore();
        let mutes: Vec<bool> = mixer.sessions().iter().map(|s| s.muted).collect();
        assert_eq!(mutes, vec![true, false]);
    }

    #[test]
    fn turn_down_guard_restores_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL_FILE);
        let mixer = FakeMixer::new(&path, vec![session("d1", "s1", CHROME, 0.7)]);
        let shared = Mutex::new(Journal::default());
        {
            let _guard = turn_down(&mixer, &shared, &path, CHROME, &mixer.sessions()).unwrap();
            assert_eq!(mixer.volume("s1"), QUIET);
        }
        assert_eq!(mixer.volume("s1"), 0.7);
        assert!(!path.exists());

        let panicked = catch_unwind(AssertUnwindSafe(|| {
            let _guard = turn_down(&mixer, &shared, &path, CHROME, &mixer.sessions()).unwrap();
            assert_eq!(mixer.volume("s1"), QUIET);
            panic!("inside the guarded scope");
        }));
        assert!(panicked.is_err());
        assert_eq!(mixer.volume("s1"), 0.7);
        assert!(!path.exists());
    }

    /// Counts the mixer calls made while the journal's lock was held: a COM callback waiting
    /// on that lock must never wait on a thread inside WASAPI.
    struct LockWatch<'a> {
        inner: &'a FakeMixer,
        journal: &'a Mutex<Journal>,
        under_lock: std::cell::Cell<usize>,
    }

    impl LockWatch<'_> {
        fn check(&self) {
            if self.journal.try_lock().is_err() {
                self.under_lock.set(self.under_lock.get() + 1);
            }
        }
    }

    impl Mixer for LockWatch<'_> {
        fn sessions(&self) -> Vec<Session> {
            self.check();
            self.inner.sessions()
        }

        fn set_volume(&self, device: &str, id: &str, volume: f32) -> bool {
            self.check();
            self.inner.set_volume(device, id, volume)
        }
    }

    #[test]
    fn no_mixer_call_runs_under_the_journals_lock() {
        // Image name of this test only: other tests' guards share the turned-down list.
        let exe = r"C:\under-lock\browser.exe";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL_FILE);
        let fake = FakeMixer::new(&path, vec![session("d1", "s1", exe, 0.7)]);
        let shared = Mutex::new(Journal::default());
        let mixer = LockWatch {
            inner: &fake,
            journal: &shared,
            under_lock: Default::default(),
        };
        let guard = turn_down(&mixer, &shared, &path, exe, &fake.sessions()).unwrap();
        fake.sessions
            .borrow_mut()
            .push(session("d2", "s2", exe, 0.6));
        guard.created("d2", "s2", 0.6);
        guard.restore();
        assert_eq!(fake.volume("s1"), 0.7);
        assert_eq!(fake.volume("s2"), 0.6);
        // The journal's restores (start, exit, guardian) too.
        let pending = journal(vec![program(exe, &[])]);
        save(&path, &pending).unwrap();
        *lock(&shared) = pending;
        fake.sessions
            .borrow_mut()
            .push(session("d1", "s3", exe, QUIET));
        restore_journaled(&mixer, &shared, &path, true);
        assert_eq!(fake.volume("s3"), 1.0);
        assert_eq!(mixer.under_lock.get(), 0);
    }

    #[test]
    fn a_panic_while_turning_down_puts_back_and_lets_go() {
        // Image name of this test only: the turned-down list is shared.
        let exe = r"C:\turn-down-panic\browser.exe";
        struct Panicking<'a>(&'a FakeMixer);
        impl Mixer for Panicking<'_> {
            fn sessions(&self) -> Vec<Session> {
                self.0.sessions()
            }
            fn set_volume(&self, device: &str, id: &str, volume: f32) -> bool {
                assert!(volume != QUIET, "the turn-down's set panics");
                self.0.set_volume(device, id, volume)
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL_FILE);
        let fake = FakeMixer::new(&path, vec![session("d1", "s1", exe, 0.7)]);
        let shared = Mutex::new(Journal::default());
        let panicked = catch_unwind(AssertUnwindSafe(|| {
            let _ = turn_down(&Panicking(&fake), &shared, &path, exe, &fake.sessions());
        }));
        assert!(panicked.is_err());
        assert!(!is_turned_down(exe), "the hold leaked");
        assert_eq!(fake.volume("s1"), 0.7);
        assert!(!path.exists(), "the journal kept the entry");
    }

    #[test]
    fn save_is_atomic() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL_FILE);
        // A crash mid-save left a partial `.tmp` and no journal.
        fs::write(tmp_path(&path), "{\"programs\":[{\"exe\":").unwrap();
        assert_eq!(load(&path), Journal::default());
        let j = journal(vec![program(CHROME, &[("d1", 0.7)])]);
        save(&path, &j).unwrap();
        assert_eq!(load(&path), j);
        assert!(!tmp_path(&path).exists());
        // A partial `.tmp` beside a good journal doesn't break it either.
        fs::write(tmp_path(&path), "garbage").unwrap();
        assert_eq!(load(&path), j);
        fs::write(&path, "not json").unwrap();
        assert_eq!(load(&path), Journal::default());
        save(&path, &j).unwrap();
        save(&path, &Journal::default()).unwrap();
        assert!(!path.exists());
        save(&path, &Journal::default()).unwrap();
    }

    #[test]
    fn tree_is_root_and_direct_children() {
        let all = [(1, 0), (10, 1), (11, 1), (100, 10), (5, 0), (1, 1)];
        assert_eq!(tree_pids(1, &all), HashSet::from([1, 10, 11]));
        assert_eq!(tree_pids(42, &all), HashSet::from([42]));
    }

    fn browser(active: bool, peak: f32, muted: bool) -> Session {
        let mut s = session("d1", "s1", CHROME, 1.0);
        s.active = active;
        s.peak = peak;
        s.muted = muted;
        s
    }

    #[test]
    fn playing_browser_is_refused() {
        let sessions = [browser(false, 0.0, false), browser(true, 0.0, false)];
        assert_eq!(refusal(&sessions, &[0.0, 0.2]), Some(Refusal::Playing));
        assert_eq!(
            refusal(&[browser(true, 0.3, false)], &[]),
            Some(Refusal::Playing)
        );
    }

    #[test]
    fn muted_browser_is_refused() {
        let sessions = [browser(false, 0.0, true), browser(true, 0.0, true)];
        assert_eq!(refusal(&sessions, &[0.0, 0.0]), Some(Refusal::Muted));
        let partly = [browser(false, 0.0, true), browser(false, 0.0, false)];
        assert_eq!(refusal(&partly, &[0.0, 0.0]), None);
    }

    #[test]
    fn browser_without_sessions_is_not_refused() {
        assert_eq!(refusal(&[], &[]), None);
    }

    #[test]
    fn a_near_silent_stream_is_not_playing() {
        // A hovered WhatsApp sound sticker keeps Chrome's session active at about -93 dBFS.
        let hovered = [browser(true, 0.0, false)];
        assert_eq!(refusal(&hovered, &[2.3e-5]), None);
        assert_eq!(refusal(&hovered, &[2e-3]), Some(Refusal::Playing));
    }

    #[test]
    fn quiet_browser_is_not_refused() {
        // Active but silent over the window, or with sound from an inactive session: not
        // playing.
        let sessions = [browser(true, 0.0, false), browser(false, 0.5, false)];
        assert_eq!(refusal(&sessions, &[0.0, 0.5]), None);
    }

    #[test]
    fn guardian_args_round_trip() {
        let journal = Path::new(r"C:\Users\someone\AppData\Roaming\app\listen_volume.json");
        let args = guardian_args(journal, 1234);
        assert_eq!(
            args,
            vec![
                GUARDIAN_FLAG.to_string(),
                journal.display().to_string(),
                "1234".to_string(),
            ]
        );
        assert_eq!(
            parse_guardian_args(&args),
            Some((journal.to_path_buf(), 1234))
        );
    }

    #[test]
    fn guardian_rejects_bad_args() {
        let args = |list: &[&str]| -> Vec<String> { list.iter().map(|s| s.to_string()).collect() };
        for bad in [
            args(&[]),
            args(&[GUARDIAN_FLAG]),
            args(&[GUARDIAN_FLAG, "journal.json"]),
            args(&["--tts-worker", "journal.json", "12"]),
            args(&[GUARDIAN_FLAG, "", "12"]),
            args(&[GUARDIAN_FLAG, "journal.json", "0"]),
            args(&[GUARDIAN_FLAG, "journal.json", "-12"]),
            args(&[GUARDIAN_FLAG, "journal.json", "0x0c"]),
            args(&[GUARDIAN_FLAG, "journal.json", "12", "extra"]),
        ] {
            assert_eq!(parse_guardian_args(&bad), None, "{bad:?}");
        }
    }

    #[test]
    fn guardian_after_a_clean_exit_does_nothing() {
        // Image name of this test only: other tests' guards share the turned-down list.
        let exe = r"C:\guardian-clean\browser.exe";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL_FILE);
        let mixer = FakeMixer::new(&path, vec![session("d1", "s1", exe, 0.7)]);
        let shared = Mutex::new(Journal::default());
        let guard = turn_down(&mixer, &shared, &path, exe, &mixer.sessions()).unwrap();
        // The app restored and emptied the journal before it exited.
        guard.restore();
        assert!(!path.exists());
        mixer.sets.borrow_mut().clear();
        // A session at the quiet volume the journal doesn't name is not the guardian's.
        mixer
            .sessions
            .borrow_mut()
            .push(session("d1", "o1", OTHER, QUIET));
        assert_eq!(guardian_restore(&path, &mixer), 0);
        assert!(mixer.sets.borrow().is_empty());
        assert!(!path.exists());
    }

    #[test]
    fn guardian_after_a_kill_restores_a_session_created_mid_listen() {
        // Image name of this test only: the forgotten guard stays on the turned-down list.
        let exe = r"C:\guardian-kill\browser.exe";
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL_FILE);
        let mixer = FakeMixer::new(&path, vec![]);
        let shared = Mutex::new(Journal::default());
        // Turned down with no session (pending), then a session appeared on d2 at 0.7.
        let guard = turn_down(&mixer, &shared, &path, exe, &[]).unwrap();
        mixer
            .sessions
            .borrow_mut()
            .push(session("d2", "s2", exe, 0.7));
        guard.created("d2", "s2", 0.7);
        // The app is killed: no restore runs.
        std::mem::forget(guard);
        assert_eq!(load(&path), journal(vec![program(exe, &[("d2", 0.7)])]));
        // A session on d1 came up at the quiet volume Windows remembered.
        mixer
            .sessions
            .borrow_mut()
            .push(session("d1", "s1", exe, QUIET));
        mixer.sets.borrow_mut().clear();
        assert_eq!(guardian_restore(&path, &mixer), 0);
        assert_eq!(mixer.volume("s2"), 0.7);
        assert_eq!(mixer.volume("s1"), 1.0);
        assert_eq!(mixer.sets.borrow().len(), 2);
        assert!(!path.exists());
    }

    /// The guardian puts a turned-down program back when the "app" process dies. The program
    /// is a tone this test plays itself (quiet, 10 s); the "app" is a `Start-Sleep` it starts
    /// and kills. Run alone with `--exact --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore = "device: plays a quiet tone for ~10 s and turns it down"]
    fn guardian_restores_when_the_app_dies() {
        use std::process::{Child, Command};
        use std::time::{Duration, Instant};
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};

        /// Kills the children and puts the tone's session back, also when the test fails.
        struct Cleanup {
            children: Vec<Child>,
            tone: Option<(String, String, f32)>,
        }
        impl Drop for Cleanup {
            fn drop(&mut self) {
                if let Some((device, id, volume)) = &self.tone {
                    WasapiMixer.set_volume(device, id, *volume);
                }
                for child in &mut self.children {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
        }

        assert!(wasapi::start_com());
        let mut cleanup = Cleanup {
            children: vec![play_tone_child(10)],
            tone: None,
        };
        let tone_pid = cleanup.children[0].id();
        let deadline = Instant::now() + Duration::from_secs(8);
        let tone = loop {
            if let Some(s) = WasapiMixer
                .sessions()
                .into_iter()
                .find(|s| s.pid == tone_pid)
            {
                break s;
            }
            assert!(
                Instant::now() < deadline,
                "the tone's session never appeared"
            );
            std::thread::sleep(Duration::from_millis(100));
        };
        assert!(!tone.exe.is_empty());
        // Restoring puts back every session of the image: only the tone's may exist.
        let same_image = WasapiMixer
            .sessions()
            .into_iter()
            .filter(|s| same_exe(&s.exe, &tone.exe))
            .count();
        assert_eq!(
            same_image, 1,
            "another program of the tone's image has a session"
        );
        let original = original_of(tone.volume);
        cleanup.tone = Some((tone.device.clone(), tone.id.clone(), original));

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(JOURNAL_FILE);
        let shared = Mutex::new(Journal::default());
        let guard = turn_down(
            &WasapiMixer,
            &shared,
            &path,
            &tone.exe,
            std::slice::from_ref(&tone),
        )
        .unwrap();
        let volume_of_tone = || {
            WasapiMixer
                .sessions()
                .into_iter()
                .find(|s| s.id == tone.id)
                .map(|s| s.volume)
        };
        assert!(volume_of_tone().is_some_and(is_leftover));
        // As a crash would: the guard never restores.
        std::mem::forget(guard);

        let stand_in = Command::new("powershell")
            .args(["-NoProfile", "-Command", "Start-Sleep 30"])
            .spawn()
            .unwrap();
        let stand_in_pid = stand_in.id();
        cleanup.children.push(stand_in);
        // SAFETY: closed below, after the guardian thread is done with it.
        let app = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, stand_in_pid) }.unwrap();
        let app_raw = app.0 as usize;
        let guardian_path = path.clone();
        let guardian = std::thread::spawn(move || {
            assert!(wasapi::start_com());
            wasapi::guard(HANDLE(app_raw as _), &guardian_path, &WasapiMixer)
        });
        std::thread::sleep(Duration::from_millis(500));
        assert!(
            !guardian.is_finished(),
            "the guardian didn't wait for the app"
        );

        cleanup.children[1].kill().unwrap();
        let killed = Instant::now();
        let back = loop {
            let back = volume_of_tone().is_some_and(|v| (v - original).abs() < 1e-3);
            if back || killed.elapsed() > Duration::from_secs(1) {
                break back;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let restored_in = killed.elapsed();
        assert_eq!(guardian.join().unwrap(), 0);
        // SAFETY: opened above; the guardian thread has returned.
        unsafe {
            let _ = CloseHandle(app);
        }
        let end = volume_of_tone();
        println!(
            "restored: {back} in {} ms; tone session volume at the end: {end:?}",
            restored_in.as_millis()
        );
        assert!(back, "the tone's volume was not put back within 1 s");
        assert!(!path.exists());
    }

    /// Lists the sessions of every active render endpoint and prints counts only; changes
    /// nothing. Run alone with `--exact --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore = "device: reads this machine's audio sessions"]
    fn wasapi_lists_sessions_on_every_active_endpoint() {
        assert!(wasapi::start_com());
        let endpoints = WasapiMixer::endpoint_ids();
        let sessions = WasapiMixer.sessions();
        let devices: HashSet<&str> = sessions.iter().map(|s| s.device.as_str()).collect();
        assert!(devices.iter().all(|d| endpoints.iter().any(|e| e == d)));
        let active = sessions.iter().filter(|s| s.active).count();
        let with_image = sessions.iter().filter(|s| !s.exe.is_empty()).count();
        println!(
            "{} active endpoints, {} with sessions; {} sessions, {active} active, {with_image} \
             with an image path",
            endpoints.len(),
            devices.len(),
            sessions.len()
        );
        assert!(!endpoints.is_empty());
    }
}
