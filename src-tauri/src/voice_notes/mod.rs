//! Voice notes: audio messages saved from a messenger into Downloads, picked up for transcription.
//!
//! Design: docs/superpowers/specs/2026-12-07-voice-notes-design.md.
//!
//! Three threads started by [`start`], and more per press of the shortcut:
//!
//! - `voice-notes` owns everything: the note list, the ids of our History entries
//!   ([`store::IdStore`]), the Downloads [`watch::Watcher`] and the last job status of recent
//!   History entries. It polls the watcher every 250 ms while [`watching`] (re-read every 2 s;
//!   each time it turns true the watcher starts over from a fresh baseline), does every
//!   History read and delete, and sends every [`VoiceNotesChanged`].
//! - `voice-notes-feed` hands taken files to upstream's file jobs one at a time: a copy under
//!   a neutral name (upstream logs and stores the name it is given), `transcribe_file`, then
//!   the copy is deleted. A video is first looked at through Media Foundation on this thread
//!   ([`frames::video_info`]): one with no sound track is never submitted. With descriptions
//!   on, its three frames are read then too ([`frames::video_frames`]), while the copy exists,
//!   and wait on its item. Videos, and what the shortcut listens to, may finish with no words
//!   ([`empty_ok`]).
//! - `voice-notes-pick` runs one press of Win+Alt+V ([`on_press`]): the pick on its UI
//!   Automation worker (`pick_uia`), then the hint, or [`Msg::Picked`]. The module thread then
//!   holds a [`claim::Claim`] that waits for the file WhatsApp saves: 10 s for a voice note,
//!   60 s for a video. A sound sticker, an Instagram voice message or a Telegram Web voice
//!   message or round video is listened to on that worker instead ([`listen`]):
//!   [`Msg::Listening`] shows its item, [`Msg::Listened`] brings the capture, written as a WAV
//!   under a neutral name in the copy folder and fed like a file.
//!   Win+Alt+V during a listen stops it.
//! - `voice-notes-describe` writes the descriptions of stickers and videos one at a time, after
//!   their words ([`describe`]). The module sends an item there once its job is done (or, for a
//!   video with no sound, once the feed found that out), and writes the answer into the item's
//!   History entry: the description, a blank line, the words ([`history_text`]).
//! - `voice-notes-tidy` moves that file to the Recycle Bin once its transcript is in History,
//!   when every rule of [`tidy`] holds: one short-lived thread per file, so the module thread
//!   never waits on COM.
//! - `voice-notes-outside` runs a low-level mouse hook while the card shows ([`outside`]) and
//!   sends [`Msg::OutsidePress`] for a press off it; the module closes the card as × does
//!   once every item is finished.
//! - `voice-notes-volume` keeps the volume journal ([`volume::keep`]): it puts back any
//!   browser volume a crash left turned down, and for the app's life watches for the sessions
//!   no restore could reach yet (a browser closed mid-listen, a program not running, a device
//!   unplugged or not yet active), a listen's leftovers included. At exit,
//!   `voice-notes-exit` puts back every journaled volume ([`on_exit`]).
//!
//! Upstream's job events arrive through a listener that only forwards them into the module
//! thread's channel: Tauri runs it on the emitting thread, sometimes a tokio worker inside an
//! async command, so it must never block. They can arrive late and out of order (Tauri holds
//! back an event emitted while another emit runs, and delivers it after the next one), so a
//! job never moves back: see [`stale`].
//!
//! A panic while handling one message, one tick or one file is caught and logged, so the
//! feature never stops silently.
//!
//! Logs hold History entry ids, counts, sizes in KB, timings in ms and fixed reasons, never a
//! file name, a path or an error's text (both can hold a contact's name).

#![cfg_attr(not(windows), allow(dead_code))]

pub(crate) mod card;
mod claim;
pub(crate) mod describe;
mod explorer;
mod files;
mod frames;
mod listen;
mod outside;
mod pick;
#[cfg(windows)]
mod pick_uia;
mod store;
mod tidy;
pub(crate) mod volume;
mod watch;

#[cfg(test)]
mod bench;

pub use volume::{is_guardian_invocation, run_guardian};

use std::collections::{HashSet, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use log::{debug, info, warn};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::async_runtime::block_on;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::language_detection::LanguageDecision;
use crate::managers::history::{HistoryEntry, HistoryManager};
use crate::managers::model::ModelManager;
use crate::managers::transcription_jobs::{
    TranscriptionJob, TranscriptionJobManager, TranscriptionJobStatus,
};
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use crate::vocabulary::capture::Rect;

use claim::{belongs, earliest_created, expired, Claim};
use files::{neutral_name, App, Kind};
use listen::ListenEnd;
use pick::{Found, Miss, Picked, PressTimings};
use store::{to_delete, to_delete_at_start, Entry, IdStore, KEEP};
use volume::Refusal;
use watch::{DiskFolder, Taken, Watcher, WindowFront};

/// How often the watcher looks at Downloads.
const POLL: Duration = Duration::from_millis(250);
/// How often the module re-reads whether it should watch (setting, onboarding, model).
const READINESS_EVERY: Duration = Duration::from_secs(2);
/// How many History entries' last job status are remembered.
const RECENT: usize = 64;
/// The folder in app data that holds a neutral copy while upstream decodes it.
const COPY_FOLDER: &str = "voice_notes";

/// A voice note's state, as the card shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum NoteState {
    /// The shortcut listens to a sticker or an Instagram voice message; the card counts from
    /// `since_ms`, Unix ms at the press.
    Listening {
        since_ms: u64,
    },
    /// A pick by the shortcut, before its file lands.
    Saving,
    /// A pick by the shortcut whose file never landed in Downloads.
    NotSaved,
    /// Queued behind other files, or behind a dictation.
    Waiting,
    Transcribing {
        percent: u8,
    },
    /// The text is in [`VoiceNote::text`].
    Done,
    Failed,
    /// No speech model installed, or one downloading: nothing was queued.
    ModelNotReady,
    /// A voice note over 32 MB: not transcribed by itself.
    TooLong,
    /// A video over 128 MB: not transcribed by itself.
    TooBig,
    /// A video with no sound track, or only silence.
    NoSound,
    /// Listening to a sticker or an Instagram message did not play it.
    CouldNotPlay,
}

/// Whether the description of an item is being written, or could not be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DescribeState {
    None,
    Describing,
    Failed,
}

/// One item on the card.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct VoiceNote {
    /// The card's id for the item (not a History id).
    pub id: u64,
    pub app: App,
    pub kind: Kind,
    /// The note's length, when the shortcut read it from WhatsApp.
    pub length_secs: Option<u32>,
    pub state: NoteState,
    /// The words. `Done` with empty text means no words.
    pub text: Option<String>,
    /// What a sticker or a video looks and sounds like, once described.
    pub description: Option<String>,
    pub describe: DescribeState,
    /// The one-time tip on turning off the browser's download popup shows under this note's
    /// text, until Got it or ×.
    pub tip: bool,
}

/// The card's items changed. Newest first.
#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct VoiceNotesChanged {
    pub notes: Vec<VoiceNote>,
}

/// What the module thread is told.
pub(crate) enum Msg {
    /// An upstream job event, forwarded as is.
    Job(TranscriptionJob),
    /// The feed handed a file to upstream: its History entry, or a failure. `frames_due`: a
    /// video's frames follow in [`Msg::Frames`], read after it was queued so that its words
    /// never wait for them.
    Queued {
        card_id: u64,
        result: Result<i64, ()>,
        frames_due: bool,
    },
    /// A queued video's frames (none with descriptions off, or when none could be read).
    Frames {
        card_id: u64,
        frames: Vec<frames::Png>,
    },
    /// The feed reached a file too big to transcribe by itself.
    TooBig { card_id: u64, kind: Kind },
    /// The feed found a video with no sound track: nothing was queued. Its frames when
    /// descriptions are on.
    NoSound {
        card_id: u64,
        frames: Vec<frames::Png>,
    },
    /// The feed dropped a file whose item was cancelled before its turn.
    Skipped { card_id: u64 },
    /// Read the setting, onboarding and the model again now.
    Recheck,
    /// The card's Cancel on an item.
    Cancel(u64),
    /// The card's ×.
    Close,
    /// The card's Got it on the download popup tip.
    TipSeen,
    /// Debug builds: one item per state ([`card::voice_notes_demo`]).
    Demo,
    /// The shortcut saved a voice note or a video: open its claim.
    Picked(Picked),
    /// The shortcut is listening to a sticker, or an Instagram or Telegram message: its item
    /// shows.
    Listening {
        card_id: u64,
        kind: Kind,
        app: App,
        anchor: card::Anchor,
        /// Unix ms at the press.
        since_ms: u64,
    },
    /// A listen ended; its item, if it showed, is `card_id`.
    Listened { card_id: u64, end: ListenEnd },
    /// A mouse button went down off the card while it shows ([`outside`]).
    OutsidePress,
    /// The shortcut over File Explorer: its selected audio and video files, each to the card
    /// as a file saved from a messenger is ([`explorer`]).
    Selected(Vec<Taken>),
    /// The describe thread's answer for the item `card_id`.
    Described {
        card_id: u64,
        result: Result<String, describe::DescribeError>,
    },
}

/// The shortcut's binding: Win+Alt+V on Windows.
pub(crate) const BINDING: &str = "transcribe_voice_note";

static NEXT_CARD: AtomicU64 = AtomicU64::new(0);

/// A new card item's id: one counter for the module's items and the listen's, which the pick's
/// worker names before the module hears of it.
pub(crate) fn next_card_id() -> u64 {
    NEXT_CARD.fetch_add(1, Ordering::SeqCst)
}

/// Now, in Unix ms.
pub(crate) fn unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Whether stickers and videos are described: a listen takes a sticker's frames, the feed a
/// video's, and a finished item goes to the describe thread.
pub(crate) fn describe_on(app: &AppHandle) -> bool {
    crate::settings::get_settings(app).describe_enabled
}

/// A pick in flight: a second press meanwhile is ignored.
#[derive(Default)]
pub(crate) struct Busy(AtomicBool);

/// Holds [`Busy`] until dropped.
pub(crate) struct BusyGuard<'a>(&'a Busy);

impl Busy {
    /// The guard, or `None` while another pick holds it.
    pub(crate) fn try_begin(&self) -> Option<BusyGuard<'_>> {
        self.0
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| BusyGuard(self))
    }
}

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0 .0.store(false, Ordering::SeqCst);
    }
}

/// The pick in flight, if any.
static BUSY: Busy = Busy(AtomicBool::new(false));

/// The overlay's hints (keys under `overlay.hint`).
const HINT_POINT: &str = "nothingToTranscribe";
const HINT_ALBUM: &str = "openVideoFirst";
const HINT_NO_LISTEN: &str = "stickersInChrome";
const HINT_SILENT_STICKER: &str = "stickerHasNoSound";
const HINT_NOT_SAVED: &str = "couldNotSaveVoiceNote";
const HINT_SLOW: &str = "whatsappSlow";
const HINT_MODEL: &str = "modelNotReady";
const HINT_BROWSER_PLAYING: &str = "browserPlaying";
const HINT_BROWSER_MUTED: &str = "browserMuted";
const HINT_COULD_NOT_PLAY: &str = "couldNotPlay";
const HINT_SELECT_FILE: &str = "selectAFile";

/// How long a press over File Explorer waits for its selection; Explorer answers on its own
/// thread, so a hung Explorer can't hold the shortcut.
#[cfg(windows)]
const EXPLORER_WAIT: Duration = Duration::from_secs(3);

/// The overlay's hint for a listen that ended with no item to show it on: the browser playing
/// or muted, no process loopback, or a failure before the item showed. `None` for an end the
/// card shows (or a cancel).
fn listen_hint(end: &ListenEnd) -> Option<&'static str> {
    match end {
        ListenEnd::Refused(Refusal::Playing) => Some(HINT_BROWSER_PLAYING),
        ListenEnd::Refused(Refusal::Muted) => Some(HINT_BROWSER_MUTED),
        ListenEnd::Unsupported | ListenEnd::CouldNotPlay => Some(HINT_COULD_NOT_PLAY),
        ListenEnd::Captured { .. } | ListenEnd::Cached { .. } | ListenEnd::Cancelled => None,
    }
}

/// What a press of Win+Alt+V does.
#[derive(Debug, PartialEq, Eq)]
enum PressRoute {
    /// A listen runs: the press stops it, and nothing else happens.
    StopListen,
    /// A dictation, a read aloud or a claim: ignored.
    Busy,
    /// Look under the pointer.
    Pick,
}

/// The route of a press, from whether a listen runs and whether the app is busy otherwise.
fn press_route(listening: bool, busy: bool) -> PressRoute {
    if listening {
        PressRoute::StopListen
    } else if busy {
        PressRoute::Busy
    } else {
        PressRoute::Pick
    }
}

/// The shortcut went down: `spoil_read_aloud_tap`, then `pick`. Win+Alt+V holds read aloud's
/// Alt+Win, so its tap must be spoiled before anything else, even when the key watcher that
/// usually spoils it runs after the blocking hook.
fn press_in_order(spoil_read_aloud_tap: impl FnOnce(), pick: impl FnOnce()) {
    spoil_read_aloud_tap();
    pick();
}

/// The shortcut's action: read aloud's tap is spoiled, then [`on_press`].
pub(crate) fn on_shortcut(app: &AppHandle) {
    press_in_order(
        || crate::tts::read_aloud::on_other_key(app),
        || on_press(app),
    );
}

fn ms_since(at: Instant) -> u128 {
    at.elapsed().as_millis()
}

/// The overlay's hint for a pick that missed.
fn hint_for(miss: Miss) -> &'static str {
    match miss {
        Miss::NotANote => HINT_POINT,
        Miss::Album => HINT_ALBUM,
        Miss::NoListen => HINT_NO_LISTEN,
        Miss::SilentSticker => HINT_SILENT_STICKER,
        Miss::CouldNotSave => HINT_NOT_SAVED,
        Miss::Slow => HINT_SLOW,
    }
}

/// A press of Win+Alt+V (spec §5.3). During a listen it stops the listen and does nothing
/// else. Ignored during a dictation, a read aloud, a pick or a claim; without a ready speech
/// model it only says so. Otherwise, if the pointer is over WhatsApp, Instagram or Telegram
/// Web (plain Win32, no UI Automation anywhere else), the pick runs on a thread of its own and
/// this returns at once. Logs ms from the press and fixed outcomes only, and one debug
/// line of stage timings per press that got past the busy checks.
pub(crate) fn on_press(app: &AppHandle) {
    let pressed = Instant::now();
    let Some(state) = app.try_state::<VoiceNotes>() else {
        return;
    };
    let busy = crate::tray::dictation_in_progress(app)
        || crate::tts::read_aloud::is_reading(app)
        || state.claim_open.load(Ordering::SeqCst);
    match press_route(listen::listening(), busy) {
        PressRoute::StopListen => {
            info!("voice notes: shortcut stops the listen");
            listen::stop();
            return;
        }
        PressRoute::Busy => {
            info!("voice notes: shortcut ignored, busy");
            return;
        }
        PressRoute::Pick => {}
    }
    let Some(guard) = BUSY.try_begin() else {
        info!("voice notes: shortcut ignored, a pick is running");
        return;
    };
    let ready = model_ready(app);
    let timings = PressTimings {
        checks: Some(ms_since(pressed)),
        ..PressTimings::default()
    };
    if !ready {
        info!("voice notes: shortcut, no model");
        debug!("{}", timings.line());
        crate::overlay::show_overlay_hint(app, HINT_MODEL);
        return;
    }
    start_pick(app, guard, pressed, timings);
}

#[cfg(windows)]
fn start_pick(app: &AppHandle, guard: BusyGuard<'static>, pressed: Instant, checked: PressTimings) {
    if let Some(root) = explorer::explorer_under_pointer() {
        start_explorer(app, guard, pressed, root);
        return;
    }
    let pointer = pick_uia::at_pointer();
    let checked = PressTimings {
        window: Some(ms_since(pressed)),
        ..checked
    };
    let Some(pointer) = pointer else {
        info!(
            "voice notes: pick, not a site of ours, {} ms",
            ms_since(pressed)
        );
        debug!("{}", checked.line());
        crate::overlay::show_overlay_hint(app, HINT_POINT);
        return;
    };
    let app = app.clone();
    let spawned = thread::Builder::new()
        .name("voice-notes-pick".into())
        .spawn(move || {
            // Held until the claim is marked open: no second pick slips in between.
            let _guard = guard;
            let (result, worked) = catch_unwind(AssertUnwindSafe(|| {
                pick_uia::run_pick(&app, pointer, pressed)
            }))
            .unwrap_or((Err(Miss::CouldNotSave), PressTimings::default()));
            let timings = PressTimings {
                checks: checked.checks,
                window: checked.window,
                ..worked
            };
            finish_pick(&app, result, pointer.window, pressed, &timings);
        });
    if spawned.is_err() {
        warn!("voice notes: the pick thread could not start");
    }
}

/// A press over File Explorer: the window's selected audio and video files go to the card, on
/// a thread of their own; nothing usable selected gives a hint. Logs counts and ms only.
#[cfg(windows)]
fn start_explorer(app: &AppHandle, guard: BusyGuard<'static>, pressed: Instant, root: isize) {
    let app = app.clone();
    let spawned = thread::Builder::new()
        .name("voice-notes-explorer".into())
        .spawn(move || {
            let _guard = guard;
            let (tx, rx) = mpsc::channel();
            let asked = thread::Builder::new()
                .name("voice-notes-explorer-shell".into())
                .spawn(move || {
                    let _ = tx.send(explorer::selected_paths(root));
                });
            let selected = asked.ok().and_then(|_| rx.recv_timeout(EXPLORER_WAIT).ok());
            let Some(Ok(paths)) = selected else {
                info!(
                    "voice notes: Explorer's selection not read, {} ms",
                    ms_since(pressed)
                );
                crate::overlay::show_overlay_hint(&app, HINT_SELECT_FILE);
                return;
            };
            let sized = paths
                .into_iter()
                .map(|path| {
                    let size = explorer::file_size(&path);
                    (path, size)
                })
                .collect();
            let taken = explorer::taken_from(sized, SystemTime::now());
            if taken.is_empty() {
                info!(
                    "voice notes: no audio or video selected in Explorer, {} ms",
                    ms_since(pressed)
                );
                crate::overlay::show_overlay_hint(&app, HINT_SELECT_FILE);
                return;
            }
            let Some(state) = app.try_state::<VoiceNotes>() else {
                return;
            };
            let count = taken.len();
            if lock(&state.tx).send(Msg::Selected(taken)).is_err() {
                warn!("voice notes: the module thread is gone");
                return;
            }
            info!(
                "voice notes: {count} file(s) selected in Explorer, {} ms",
                ms_since(pressed)
            );
        });
    if spawned.is_err() {
        warn!("voice notes: the Explorer thread could not start");
    }
}

#[cfg(not(windows))]
fn start_pick(
    _app: &AppHandle,
    _guard: BusyGuard<'static>,
    _pressed: Instant,
    _checked: PressTimings,
) {
}

/// What follows a pick's answer.
#[derive(Debug, PartialEq, Eq)]
enum PickEnd {
    /// A voice note or a video was saved: a claim waits for its file.
    Claim(Picked),
    /// A listen runs on the pick's worker; it opens no claim (it has no file to wait for), and
    /// its item comes with [`Msg::Listening`].
    Listening,
    /// Nothing to act on, or the save failed: a hint.
    Hint(Miss),
}

/// The pick's answer for a press over `window`, as what follows it.
fn after_pick(result: Result<Found, Miss>, window: Rect) -> PickEnd {
    match result {
        Ok(Found::Saved(saved, kind, invoked)) => PickEnd::Claim(Picked {
            kind,
            length_secs: saved.length_secs,
            bubble: saved.bubble,
            window,
            invoked,
        }),
        Ok(Found::Listening { .. }) => PickEnd::Listening,
        Err(miss) => PickEnd::Hint(miss),
    }
}

fn finish_pick(
    app: &AppHandle,
    result: Result<Found, Miss>,
    window: Rect,
    pressed: Instant,
    timings: &PressTimings,
) {
    // One line per press, for every outcome, so a stall shows where it happened.
    debug!("{}", timings.line());
    match after_pick(result, window) {
        PickEnd::Listening => info!("voice notes: pick, listening, {} ms", ms_since(pressed)),
        PickEnd::Claim(picked) => {
            let Some(state) = app.try_state::<VoiceNotes>() else {
                return;
            };
            state.claim_open.store(true, Ordering::SeqCst);
            if lock(&state.tx).send(Msg::Picked(picked)).is_err() {
                state.claim_open.store(false, Ordering::SeqCst);
                warn!("voice notes: the module thread is gone");
                return;
            }
            info!("voice notes: pick saved, {} ms", ms_since(pressed));
        }
        PickEnd::Hint(miss) => {
            match miss {
                Miss::NotANote => info!(
                    "voice notes: pick, nothing to transcribe, {} ms",
                    ms_since(pressed)
                ),
                Miss::Album => info!("voice notes: pick, an album, {} ms", ms_since(pressed)),
                Miss::NoListen => info!(
                    "voice notes: pick, no listening in this browser, {} ms",
                    ms_since(pressed)
                ),
                Miss::SilentSticker => info!(
                    "voice notes: pick, a sticker with no sound, {} ms",
                    ms_since(pressed)
                ),
                Miss::CouldNotSave => {
                    info!("voice notes: pick, not saved, {} ms", ms_since(pressed))
                }
                Miss::Slow => info!(
                    "voice notes: pick, the browser was slow, {} ms",
                    ms_since(pressed)
                ),
            }
            crate::overlay::show_overlay_hint(app, hint_for(miss));
        }
    }
}

/// Where a taken file goes.
#[derive(Debug, PartialEq, Eq)]
enum Route {
    /// To the open claim's item.
    Claimed,
    /// A new item of its own.
    Unclaimed,
    /// Nowhere: the watch runs only for a claim (the setting is off).
    Ignored,
}

/// Routes one poll's batch of taken files in order. The claim takes at most one file; whether
/// the watch runs only for the claim is read once for the whole batch, so a file after the
/// claimed one is still left alone when the setting is off.
fn route_batch(
    claim: Option<&Claim>,
    files: &[(&str, SystemTime)],
    now: Instant,
    claim_only: bool,
) -> Vec<Route> {
    let mut claim = claim;
    files
        .iter()
        .map(|&(name, created)| {
            let route = route(claim, name, created, now, claim_only);
            if route == Route::Claimed {
                claim = None;
            }
            route
        })
        .collect()
}

/// Whether the watcher a claim uses runs only for that claim: there is one, and Downloads is
/// not watched for its own sake.
fn claim_only(has_watcher: bool, watching: bool) -> bool {
    has_watcher && !watching
}

/// Each taken file goes to the open claim first; a watch that runs only for the claim takes
/// nothing else.
fn route(
    claim: Option<&Claim>,
    file_name: &str,
    created: SystemTime,
    now: Instant,
    claim_only: bool,
) -> Route {
    if claim.is_some_and(|claim| belongs(claim, file_name, created, now)) {
        Route::Claimed
    } else if claim_only {
        Route::Ignored
    } else {
        Route::Unclaimed
    }
}

fn file_name(path: &Path) -> &str {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or_default()
}

/// The module's managed state.
pub(crate) struct VoiceNotes {
    tx: Mutex<Sender<Msg>>,
    /// A copy of the module thread's list, for [`voice_notes_list`].
    notes: Mutex<Vec<VoiceNote>>,
    /// A claim waits for its file: the shortcut does nothing meanwhile. Set by the pick before
    /// it sends [`Msg::Picked`], cleared by the module when the claim ends.
    claim_open: AtomicBool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Starts the module: the listener for job events and the three threads. Returns at once.
/// Called once the managers exist and the event registry is mounted, never on the headless
/// `--transcribe-file` path. Voice notes run on Windows only.
pub(crate) fn start(app: &AppHandle) {
    if !cfg!(windows) {
        return;
    }
    let (tx, rx) = mpsc::channel();
    let (feed_tx, feed_rx) = mpsc::channel();
    let skip: Skip = Arc::default();
    app.manage(VoiceNotes {
        tx: Mutex::new(tx.clone()),
        notes: Mutex::new(Vec::new()),
        claim_open: AtomicBool::new(false),
    });
    app.manage(describe::DescribeEngine::default());
    card::create(app);
    // The first press then doesn't spend its find budget starting UI Automation.
    #[cfg(windows)]
    pick_uia::warm();

    let volume_app = app.clone();
    if thread::Builder::new()
        .name("voice-notes-volume".into())
        .spawn(move || volume::keep(&volume_app))
        .is_err()
    {
        warn!("voice notes: the volume thread could not start");
    }

    let feed_app = app.clone();
    let feed_msgs = tx.clone();
    let feed_skip = Arc::clone(&skip);
    if thread::Builder::new()
        .name("voice-notes-feed".into())
        .spawn(move || run_feed(feed_app, feed_rx, &feed_skip, feed_msgs))
        .is_err()
    {
        warn!("voice notes: the feed thread could not start");
        return;
    }
    let describe_tx = describe::start_queue(app, tx.clone());
    let module_app = app.clone();
    if thread::Builder::new()
        .name("voice-notes".into())
        .spawn(move || Module::new(module_app, feed_tx, skip, describe_tx).run(rx))
        .is_err()
    {
        warn!("voice notes: the module thread could not start");
        return;
    }

    // Only forwards: see the module docs.
    TranscriptionJob::listen_any(app, move |event| {
        let _ = tx.send(Msg::Job(event.payload));
    });
}

/// How long `RunEvent::Exit` waits for the browser's volume to be put back; the guardian
/// covers the rest.
const EXIT_RESTORE_WAIT: Duration = Duration::from_secs(2);
/// How long `RunEvent::Exit` waits for a cancelled listen to press its button again and put
/// the volume back itself.
const EXIT_LISTEN_WAIT: Duration = Duration::from_secs(1);

/// On `RunEvent::Exit`, the browser's volume first: no listen begins any more; the running one,
/// if any, is cancelled and given [`EXIT_LISTEN_WAIT`] to stop the browser's sound and put its
/// volume back; then every journaled browser volume is put back (spec §5.6 layer 2), on a fresh
/// thread that starts COM multithreaded (tao's main thread is already STA), waited for at most
/// [`EXIT_RESTORE_WAIT`]. Only then is the description server stopped.
pub(crate) fn on_exit(app: &AppHandle) {
    if cfg!(windows) {
        restore_volume_on_exit(app);
    }
    describe::stop_on_exit(app);
}

fn restore_volume_on_exit(app: &AppHandle) {
    // Before the look: a listen that began earlier is seen and cancelled.
    listen::shut();
    if listen::listening() {
        listen::cancel();
        let until = Instant::now() + EXIT_LISTEN_WAIT;
        while listen::listening() && Instant::now() < until {
            thread::sleep(Duration::from_millis(20));
        }
    }
    let Some(path) = volume::journal_path(app).filter(|path| path.exists()) else {
        return;
    };
    let (done_tx, done_rx) = mpsc::channel();
    let spawned = thread::Builder::new()
        .name("voice-notes-exit".into())
        .spawn(move || {
            volume::restore_all(&path);
            let _ = done_tx.send(());
        });
    if spawned.is_err() {
        warn!("voice notes: volume: the exit thread could not start");
    } else if done_rx.recv_timeout(EXIT_RESTORE_WAIT).is_err() {
        warn!("voice notes: volume: not put back in time at exit; left to the guardian");
    }
}

/// The selected speech model is installed and not downloading.
pub(crate) fn model_ready(app: &AppHandle) -> bool {
    model_ready_for(app, &crate::settings::get_settings(app).selected_model)
}

fn model_ready_for(app: &AppHandle, model_id: &str) -> bool {
    app.try_state::<Arc<ModelManager>>()
        .and_then(|models| models.get_model_info(model_id))
        .is_some_and(|info| info.is_downloaded && !info.is_downloading)
}

/// Downloads is watched: the setting is on, onboarding is done and the model is ready.
pub(crate) fn watching(app: &AppHandle) -> bool {
    let settings = crate::settings::get_settings(app);
    settings.voice_notes_enabled
        && settings.onboarding_completed
        && model_ready_for(app, &settings.selected_model)
}

#[tauri::command]
#[specta::specta]
pub fn change_voice_notes_enabled_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = crate::settings::get_settings(&app);
    settings.voice_notes_enabled = enabled;
    crate::settings::write_settings(&app, settings);
    // Turned off, no new file is taken from now on.
    if let Some(state) = app.try_state::<VoiceNotes>() {
        let _ = lock(&state.tx).send(Msg::Recheck);
    }
    Ok(())
}

/// Whether `folder` is a folder we can list.
fn readable_folder(folder: Option<&Path>) -> bool {
    folder.is_some_and(|folder| std::fs::read_dir(folder).is_ok())
}

/// Whether the Downloads folder resolves and can be read. General says so under the switch
/// when it doesn't, since nothing is watched then.
#[tauri::command]
#[specta::specta]
pub fn voice_notes_downloads_found(app: AppHandle) -> bool {
    readable_folder(app.path().download_dir().ok().as_deref())
}

/// The card's items, newest first.
#[tauri::command]
#[specta::specta]
pub fn voice_notes_list(app: AppHandle) -> Vec<VoiceNote> {
    app.try_state::<VoiceNotes>()
        .map(|state| lock(&state.notes).clone())
        .unwrap_or_default()
}

/// The item's state for a job status; `None` for `Finished`, which needs the entry read.
fn next_state(status: &TranscriptionJobStatus) -> Option<NoteState> {
    match status {
        TranscriptionJobStatus::Queued => Some(NoteState::Waiting),
        TranscriptionJobStatus::Running { percent } => {
            Some(NoteState::Transcribing { percent: *percent })
        }
        TranscriptionJobStatus::Failed { .. } => Some(NoteState::Failed),
        TranscriptionJobStatus::Finished => None,
    }
}

fn has_text(text: &str) -> bool {
    !text.trim().is_empty()
}

/// Whether an item of this kind may finish with no words (a laugh, music, a sticker that only
/// makes a sound): its job is not an error then, and the item stays on the card.
fn empty_ok(kind: Kind) -> bool {
    matches!(kind, Kind::Video | Kind::Sticker | Kind::VoiceMessage)
}

/// The item's state once its job finished, from the entry's text (`None`: the entry is
/// gone). Finished without text means cancelled and the item goes away, except for a kind
/// that may have no words: that one is `Done` with empty text.
fn on_finished(text: Option<&str>, kind: Kind) -> Option<NoteState> {
    match text {
        Some(text) if has_text(text) || empty_ok(kind) => Some(NoteState::Done),
        _ => None,
    }
}

/// Below this level (RMS, in dBFS) a video's sound counts as silence.
const SILENCE_DBFS: f32 = -50.0;

/// Whether `samples` are silent: their RMS is below -50 dBFS. No samples are silent.
pub(crate) fn is_silent(samples: &[f32]) -> bool {
    if samples.is_empty() {
        return true;
    }
    let mean_square = samples
        .iter()
        .map(|s| f64::from(*s) * f64::from(*s))
        .sum::<f64>()
        / samples.len() as f64;
    mean_square.sqrt() < 10f64.powf(f64::from(SILENCE_DBFS) / 20.0)
}

/// The state of an item that finished with no words: a video whose recording is silent has no
/// sound; anything else just has no words. `samples` reads the recording, and only runs for a
/// video.
fn no_words_state(kind: Kind, samples: impl FnOnce() -> Option<Vec<f32>>) -> NoteState {
    if kind == Kind::Video && samples().is_some_and(|samples| is_silent(&samples)) {
        NoteState::NoSound
    } else {
        NoteState::Done
    }
}

/// Whether an item that ended in `state` keeps its History entry. A video whose sound track is
/// silent keeps none (spec §5.2): there is no sound worth keeping and no words, so the entry
/// goes at once rather than at the next start's sweep.
fn keeps_entry(state: &NoteState) -> bool {
    *state != NoteState::NoSound
}

/// The card's state for a file too big to transcribe by itself.
fn too_big_state(kind: Kind) -> NoteState {
    match kind {
        Kind::Video => NoteState::TooBig,
        _ => NoteState::TooLong,
    }
}

/// Whether an item of `kind` gets a description: stickers and videos, while the setting is on.
/// Voice notes and voice messages (Instagram's, Telegram's) never do; a Telegram round video
/// is a video.
fn describes(kind: Kind, describe_on: bool) -> bool {
    describe_on && matches!(kind, Kind::Video | Kind::Sticker)
}

/// What History holds for a described item (spec §5.4 "Where it goes"), and what Copy copies:
/// the description, a blank line, then the words; the description alone without words.
pub(crate) fn history_text(description: &str, words: &str) -> String {
    let words = words.trim();
    if words.is_empty() {
        description.to_string()
    } else {
        format!("{description}\n\n{words}")
    }
}

/// The description job of an item that just finished, if it gets one ([`describes`], and not
/// described yet): a `Done` item from its History entry (`history`: its id and recording), its
/// words and its frames; a video with no sound from its frames alone, written nowhere (there is
/// no sound to keep). The item is then Describing, and its frames move into the job.
fn describe_job(
    item: &mut Item,
    describe_on: bool,
    history: Option<(i64, PathBuf)>,
) -> Option<describe::Job> {
    let note = &item.note;
    if !describes(note.kind, describe_on)
        || note.describe != DescribeState::None
        || note.description.is_some()
    {
        return None;
    }
    let (entry_id, wav, words) = match note.state {
        NoteState::Done => {
            let (entry_id, wav) = history?;
            (
                Some(entry_id),
                Some(wav),
                note.text.clone().unwrap_or_default(),
            )
        }
        NoteState::NoSound if !item.frames.is_empty() => (None, None, String::new()),
        _ => return None,
    };
    let card_id = note.id;
    item.note.describe = DescribeState::Describing;
    Some(describe::Job {
        card_id,
        entry_id,
        wav,
        words,
        frames: std::mem::take(&mut item.frames),
    })
}

/// What the describe thread's answer does to the card.
#[derive(Debug, PartialEq, Eq)]
enum Described {
    /// Its item is gone (× or closed) or no longer waits for one: the answer is dropped.
    Ignored,
    /// Shown on the card only: it failed (no notice: the words are the result), or the item has
    /// no History entry to hold it.
    Shown,
    /// Shown, and to be written into the History entry as `text` ([`history_text`]).
    Write { entry_id: i64, text: String },
}

/// Applies the describe thread's answer for `card_id` to its item, if it still waits for one.
/// Only a `Done` item writes into History: a video with no sound has nothing there to keep.
fn on_described(
    items: &mut [Item],
    card_id: u64,
    result: Result<String, describe::DescribeError>,
) -> Described {
    let Some(item) = items.iter_mut().find(|item| item.note.id == card_id) else {
        return Described::Ignored;
    };
    if item.note.describe != DescribeState::Describing {
        return Described::Ignored;
    }
    let Ok(description) = result else {
        item.note.describe = DescribeState::Failed;
        return Described::Shown;
    };
    item.note.describe = DescribeState::None;
    let write = match (item.note.state == NoteState::Done, item.entry) {
        (true, Some(entry_id)) => Described::Write {
            entry_id,
            text: history_text(&description, item.note.text.as_deref().unwrap_or_default()),
        },
        _ => Described::Shown,
    };
    item.note.description = Some(description);
    write
}

/// Where the neutral copy of a file goes: `<base>/<millis>/Voice note from <App>.<ext>`
/// (`Video from <App>` for a video).
fn copy_path(base: &Path, millis: u128, app: App, kind: Kind, ext: &str) -> PathBuf {
    base.join(millis.to_string())
        .join(neutral_name(app, kind, ext))
}

/// The last job status of the most recent History entries. `transcribe_file` emits `Queued`
/// before it returns the entry's id, so events can come before the module knows the id is
/// one of its own; they can also come after it (see the module docs).
#[derive(Default)]
struct Recent {
    last: VecDeque<(i64, TranscriptionJobStatus)>,
}

impl Recent {
    fn record(&mut self, entry_id: i64, status: TranscriptionJobStatus) {
        self.last.retain(|(id, _)| *id != entry_id);
        self.last.push_back((entry_id, status));
        if self.last.len() > RECENT {
            self.last.pop_front();
        }
    }

    fn get(&self, entry_id: i64) -> Option<&TranscriptionJobStatus> {
        self.last
            .iter()
            .find(|(id, _)| *id == entry_id)
            .map(|(_, status)| status)
    }
}

/// True when a job event arrived after a later one and must be dropped. A job only moves
/// forward: `Queued`, `Running` with a rising percent, then one of `Finished` or `Failed`.
/// After an end only `Queued` counts: that is a retry from History.
fn stale(previous: Option<&TranscriptionJobStatus>, next: &TranscriptionJobStatus) -> bool {
    use TranscriptionJobStatus::{Failed, Finished, Queued, Running};
    match (previous, next) {
        (Some(Finished | Failed { .. }), Queued) => false,
        (Some(Finished | Failed { .. }), _) => true,
        (Some(Running { .. }), Queued) => true,
        (Some(Running { percent: was }), Running { percent }) => percent < was,
        _ => false,
    }
}

/// Upstream's jobs as the events tell them.
#[derive(Default)]
struct Tracker {
    recent: Recent,
    /// History entries queued or running.
    in_flight: HashSet<i64>,
}

impl Tracker {
    /// Records a job event; false when it is [`stale`] and was dropped.
    fn accept(&mut self, entry_id: i64, status: &TranscriptionJobStatus) -> bool {
        if stale(self.recent.get(entry_id), status) {
            return false;
        }
        match status {
            TranscriptionJobStatus::Queued | TranscriptionJobStatus::Running { .. } => {
                self.in_flight.insert(entry_id);
            }
            _ => {
                self.in_flight.remove(&entry_id);
            }
        }
        self.recent.record(entry_id, status.clone());
        true
    }

    fn last(&self, entry_id: i64) -> Option<&TranscriptionJobStatus> {
        self.recent.get(entry_id)
    }

    fn in_flight(&self, entry_id: i64) -> bool {
        self.in_flight.contains(&entry_id)
    }
}

/// A taken file and its card item.
type Feed = (u64, Taken);

/// Card ids whose items were cancelled while their files waited for the feed.
type Skip = Arc<Mutex<HashSet<u64>>>;

/// `<app data>/voice_notes`, where neutral copies and listened WAVs wait for the feed.
fn copy_folder(app: &AppHandle) -> Option<PathBuf> {
    crate::portable::app_data_dir(app)
        .ok()
        .map(|dir| dir.join(COPY_FOLDER))
}

/// The folder of its own a file of ours has in the copy folder `dir` (`<dir>/<millis>/`), or
/// `None` for a file anywhere else.
fn own_folder<'a>(dir: &Path, path: &'a Path) -> Option<&'a Path> {
    path.parent().filter(|folder| folder.parent() == Some(dir))
}

/// What a listen brought back: its capture, or the browser's own copy of an Instagram message.
#[derive(Clone, Copy)]
enum Heard<'a> {
    Wav(&'a [f32]),
    Mp4(&'a [u8]),
}

/// Writes what a listen brought back as `<dir>/<millis>/Sticker from WhatsApp.wav` (or
/// `Voice message from Instagram.wav`, or `.m4a` for the browser's copy), already neutral: the
/// feed submits it as it is. The file as the feed takes it; `None` when it can't be written
/// (its folder is removed then).
fn listened_file(dir: &Path, millis: u128, app: App, kind: Kind, heard: Heard) -> Option<Taken> {
    let ext = match heard {
        Heard::Wav(_) => "wav",
        Heard::Mp4(_) => "m4a",
    };
    let path = copy_path(dir, millis, app, kind, ext);
    let folder = own_folder(dir, &path)?;
    // The error can hold the path: it is never logged.
    let written = std::fs::create_dir_all(folder).is_ok_and(|()| match heard {
        Heard::Wav(samples) => crate::audio_toolkit::save_wav_file(&path, samples).is_ok(),
        Heard::Mp4(bytes) => std::fs::write(&path, bytes).is_ok(),
    });
    if !written {
        let _ = std::fs::remove_dir_all(folder);
        return None;
    }
    let size = std::fs::metadata(&path).map_or(0, |m| m.len());
    Some(Taken {
        path,
        size,
        app,
        kind,
        created: SystemTime::now(),
        too_big: false,
    })
}

/// The feed thread: copies the neutral copy, then hands it to upstream.
fn run_feed(app: AppHandle, rx: Receiver<Feed>, skip: &Mutex<HashSet<u64>>, tx: Sender<Msg>) {
    let dir = copy_folder(&app);
    match &dir {
        // A crash can leave a copy behind; nothing else is ever in there.
        Some(dir) => empty_folder(dir),
        None => warn!("voice notes: no app data folder"),
    }
    let jobs = Arc::clone(&app.state::<Arc<TranscriptionJobManager>>());
    feed_loop(
        rx,
        dir.as_deref(),
        skip,
        // Media Foundation starts COM on this thread, which no object of ours holds.
        frames::video_info,
        |copy: &Path, duration: Duration| {
            if describe_on(&app) {
                frames::video_frames(copy, duration)
            } else {
                Vec::new()
            }
        },
        // The error can hold the path: it is never logged.
        |copy: &Path, kind: Kind| {
            let path = copy.to_path_buf();
            if empty_ok(kind) {
                jobs.transcribe_file_empty_ok(path)
            } else {
                jobs.transcribe_file(path)
            }
            .map(|entry| entry.id)
            .map_err(|_| ())
        },
        |msg| {
            let _ = tx.send(msg);
        },
    );
}

fn empty_folder(dir: &Path) {
    match std::fs::remove_dir_all(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => warn!("voice notes: the copy folder could not be emptied"),
    }
}

/// What the feed did with a file.
#[derive(Debug, PartialEq, Eq)]
enum Handed {
    /// Upstream has it: its History entry.
    Queued(i64),
    /// A video with no sound track: nothing was queued. Its frames, none with descriptions off.
    NoSound(Vec<frames::Png>),
}

/// A queued video's copy, kept until its frames are read: after its entry is sent, so the
/// words never wait for the frames.
struct Pending {
    folder: PathBuf,
    copy: PathBuf,
    duration: Duration,
}

/// Takes files in the order they were taken, one at a time: a file is handed over only
/// after the one before it was decoded and queued (`submit` returns then). A file whose
/// card id is in `skip` is dropped before anything is copied (a listened WAV, with its
/// folder). `info` looks at a video's copy
/// first (`None`: it can't be opened, and it is submitted anyway); `submit` gets the copy and
/// its kind. `look` reads a video's frames from the copy at its length (none with descriptions
/// off): a video with no sound track's at once, a queued one's after its entry was sent, so
/// that its words never wait for them, in a [`Msg::Frames`] of their own.
fn feed_loop(
    rx: Receiver<Feed>,
    dir: Option<&Path>,
    skip: &Mutex<HashSet<u64>>,
    mut info: impl FnMut(&Path) -> Option<frames::VideoInfo>,
    mut look: impl FnMut(&Path, Duration) -> Vec<frames::Png>,
    mut submit: impl FnMut(&Path, Kind) -> Result<i64, ()>,
    mut send: impl FnMut(Msg),
) {
    for (card_id, taken) in rx {
        if lock(skip).remove(&card_id) {
            if let Some(folder) = dir.and_then(|dir| own_folder(dir, &taken.path)) {
                let _ = std::fs::remove_dir_all(folder);
            }
            send(Msg::Skipped { card_id });
            continue;
        }
        if taken.too_big {
            send(Msg::TooBig {
                card_id,
                kind: taken.kind,
            });
            continue;
        }
        let result = catch_unwind(AssertUnwindSafe(|| {
            feed_one(dir, &taken, &mut info, &mut look, &mut submit)
        }))
        .unwrap_or_else(|_| {
            warn!("voice note: handing the file over panicked");
            // Only one copy exists at a time: whatever the panic left is this file's.
            if let Some(dir) = dir {
                empty_folder(dir);
            }
            Err(())
        });
        let (handed, mut pending) = match result {
            Ok((handed, pending)) => (Ok(handed), pending),
            Err(()) => (Err(()), None),
        };
        // Cancelled while it was queued (the module takes the card out of `skip` only once it
        // has its entry): the entry goes, and its frames aren't worth the wait of the next file.
        if pending.is_some() && lock(skip).contains(&card_id) {
            if let Some(pending) = pending.take() {
                if std::fs::remove_dir_all(&pending.folder).is_err() {
                    warn!("voice note: the copy could not be deleted");
                }
            }
        }
        send(match handed {
            Ok(Handed::NoSound(frames)) => Msg::NoSound { card_id, frames },
            Ok(Handed::Queued(entry_id)) => Msg::Queued {
                card_id,
                result: Ok(entry_id),
                frames_due: pending.is_some(),
            },
            Err(()) => Msg::Queued {
                card_id,
                result: Err(()),
                frames_due: false,
            },
        });
        if let Some(pending) = pending {
            let frames = catch_unwind(AssertUnwindSafe(|| {
                look_at(&pending.copy, pending.duration, &mut look)
            }))
            .unwrap_or_else(|_| {
                warn!("voice note: reading the frames panicked");
                Vec::new()
            });
            if std::fs::remove_dir_all(&pending.folder).is_err() {
                warn!("voice note: the copy could not be deleted");
            }
            send(Msg::Frames { card_id, frames });
        }
    }
}

/// A video's frames from its copy, with the time they took logged.
fn look_at(
    copy: &Path,
    duration: Duration,
    look: &mut impl FnMut(&Path, Duration) -> Vec<frames::Png>,
) -> Vec<frames::Png> {
    let looked = Instant::now();
    let frames = look(copy, duration);
    if !frames.is_empty() {
        info!(
            "voice note: {} frames of a video, {} ms",
            frames.len(),
            looked.elapsed().as_millis()
        );
    }
    frames
}

/// Hands one file over: a neutral copy in its own folder, submitted, then the folder goes,
/// except a queued video's, returned as [`Pending`] for its frames. A listened WAV already
/// sits in a folder of its own under its neutral name: it is submitted as it is, and its
/// folder goes the same way.
fn feed_one(
    dir: Option<&Path>,
    taken: &Taken,
    info: &mut impl FnMut(&Path) -> Option<frames::VideoInfo>,
    look: &mut impl FnMut(&Path, Duration) -> Vec<frames::Png>,
    submit: &mut impl FnMut(&Path, Kind) -> Result<i64, ()>,
) -> Result<(Handed, Option<Pending>), ()> {
    let started = Instant::now();
    let Some(dir) = dir else {
        return Err(());
    };
    if let Some(folder) = own_folder(dir, &taken.path) {
        // A sticker's frames came with its listen.
        let result = submit(&taken.path, taken.kind);
        if std::fs::remove_dir_all(folder).is_err() {
            warn!("voice note: the listened sound could not be deleted");
        }
        if let Ok(entry_id) = result {
            info!(
                "voice note: entry {entry_id} queued from a listen, {} KB, {} ms",
                taken.size / 1024,
                started.elapsed().as_millis()
            );
        }
        return result.map(|entry_id| (Handed::Queued(entry_id), None));
    }
    let ext = taken
        .path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    let copy = copy_path(dir, millis, taken.app, taken.kind, &ext);
    let folder = dir.join(millis.to_string());
    let copied = std::fs::create_dir_all(&folder).and_then(|()| std::fs::copy(&taken.path, &copy));
    let mut pending = None;
    let result = match copied {
        Ok(_) if taken.kind == Kind::Video => match info(&copy) {
            Some(video) if !video.has_audio => {
                info!("voice note: a video with no sound track");
                // Read now, while the copy exists: it is deleted below.
                Ok(Handed::NoSound(look_at(&copy, video.duration, look)))
            }
            video => {
                let result = submit(&copy, taken.kind).map(Handed::Queued);
                // A video that can't be opened has no length to take frames at.
                if let (Ok(_), Some(video)) = (&result, video) {
                    pending = Some(Pending {
                        folder: folder.clone(),
                        copy: copy.clone(),
                        duration: video.duration,
                    });
                }
                result
            }
        },
        Ok(_) => submit(&copy, taken.kind).map(Handed::Queued),
        Err(_) => {
            warn!("voice note: the file could not be copied");
            Err(())
        }
    };
    // Upstream has its own recording by now; the copy was only there to be decoded, and for
    // a queued video's frames, read once its entry is sent.
    if pending.is_none() && std::fs::remove_dir_all(&folder).is_err() {
        warn!("voice note: the copy could not be deleted");
    }
    if let Ok(Handed::Queued(entry_id)) = result {
        info!(
            "voice note: entry {entry_id} queued, {} KB, {} ms",
            taken.size / 1024,
            started.elapsed().as_millis()
        );
    }
    result.map(|handed| (handed, pending))
}

/// An item and the History entry behind it, once queued.
struct Item {
    note: VoiceNote,
    entry: Option<i64>,
    /// The file a press made WhatsApp save, as it was taken: it goes to the Recycle Bin once
    /// its transcript is in History ([`tidy`]). `None` for a file the user saved.
    saved: Option<tidy::Saved>,
    /// A press saved it: only such a note can carry the download popup tip.
    claimed: bool,
    /// A sticker's frames from its listen, or a video's from the feed, as PNG: they wait here
    /// for its description, which takes them.
    frames: Vec<frames::Png>,
    /// Whether a queued video's frames are still to come from the feed.
    due: Due,
}

/// Holds a finished item's description while its frames are still being read, keeping the
/// name of its History recording (`wav`) for when they come. True when held. An item that will
/// get a description (one that ended `Done`, or `NoSound` with a silent track: [`describe_job`]
/// makes no job for a failed one) already shows "Describing…" meanwhile, so a click outside the card doesn't close it and drop the
/// description on its way ([`outside::closes_on_outside_press`]).
fn held_for_frames(item: &mut Item, wav: Option<&str>, describe_on: bool) -> bool {
    if item.due == Due::Nothing {
        return false;
    }
    item.due = Due::Held(wav.map(str::to_owned));
    if describes(item.note.kind, describe_on)
        && matches!(item.note.state, NoteState::Done | NoteState::NoSound)
        && item.note.describe == DescribeState::None
    {
        item.note.describe = DescribeState::Describing;
    }
    true
}

/// Gives the item the frames the feed read. `Some(wav)` when its description was held for
/// them: it goes ahead now, with that recording, its job not yet made ([`describe_job`]).
fn frames_came(item: &mut Item, frames: Vec<frames::Png>) -> Option<Option<String>> {
    item.frames = frames;
    match std::mem::replace(&mut item.due, Due::Nothing) {
        Due::Held(wav) => {
            if item.note.describe == DescribeState::Describing {
                item.note.describe = DescribeState::None;
            }
            Some(wav)
        }
        Due::Nothing | Due::Frames => None,
    }
}

/// A queued video's frames, which the feed reads after it sent the video's entry.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Due {
    /// None are coming: the item has all it will get.
    Nothing,
    /// The feed is reading them.
    Frames,
    /// The feed is reading them and the words are done: the description waits for the frames,
    /// with the name of History's recording of the entry.
    Held(Option<String>),
}

/// The claimed file as the watcher took it, with the slider's length: what [`tidy`] checks
/// before it moves the file. Only a claimed item has one.
fn claimed_file(slider_secs: Option<u32>, taken: &Taken) -> tidy::Saved {
    tidy::Saved {
        path: taken.path.clone(),
        size: taken.size,
        created: taken.created,
        slider_secs,
    }
}

/// The item for a file the user saved: no tidy record, so its file is never moved.
fn unclaimed_item(card_id: u64, app: App, kind: Kind, state: NoteState) -> Item {
    Item {
        note: VoiceNote {
            id: card_id,
            app,
            kind,
            length_secs: None,
            state,
            text: None,
            description: None,
            describe: DescribeState::None,
            tip: false,
        },
        entry: None,
        saved: None,
        claimed: false,
        frames: Vec::new(),
        due: Due::Nothing,
    }
}

/// A finished job's History entry, as read: its text and WAV name; `Ok(None)` when it is
/// gone, `Err` when it can't be read.
type FinishedRead = Result<Option<(String, String)>, ()>;

/// Once a note's job ended, what its claimed file's tidy needs: whether the transcript in
/// History has text, and the name of History's WAV. `None` while the job is queued or runs.
/// `read` is the entry read for `Finished`; a failed job, a cancel (finished without text),
/// an entry gone or one that can't be read all have no text.
fn job_end(
    status: &TranscriptionJobStatus,
    read: Option<&FinishedRead>,
) -> Option<(bool, Option<String>)> {
    match status {
        TranscriptionJobStatus::Queued | TranscriptionJobStatus::Running { .. } => None,
        TranscriptionJobStatus::Failed { .. } => Some((false, None)),
        TranscriptionJobStatus::Finished => Some(match read {
            Some(Ok(Some((text, wav)))) => (has_text(text), Some(wav.clone())),
            _ => (false, None),
        }),
    }
}

/// Whether Cancel or Close deletes an entry it believes unfinished, from the entry as read
/// now (`Ok(None)`: gone). Only an entry without text goes: one with text is a finished
/// transcript, whatever the card thought (a late event, or a retry of a done note). An entry
/// that can't be read is kept; one left empty is cleared at the next start.
fn delete_on_cancel(read: Result<Option<&str>, ()>) -> bool {
    matches!(read, Ok(Some(text)) if !has_text(text))
}

/// Whether the card hides after items left it by a cancel, a skip or an entry gone: only
/// when that left it empty. Close hides the card itself, in its command. The module never
/// sends Close for the user: it would cancel a note that arrived meanwhile.
fn hides_card(before: usize, after: usize) -> bool {
    before > 0 && after == 0
}

/// Whether an item is still at work: its job waits or runs, or its description is being
/// written. Cancel and × stop that work.
fn unfinished(note: &VoiceNote) -> bool {
    matches!(
        note.state,
        NoteState::Waiting | NoteState::Transcribing { .. }
    ) || note.describe == DescribeState::Describing
}

/// Whether an item's file still waits for the feed: Cancel and × have the feed drop it.
fn waits_for_feed(item: &Item) -> bool {
    item.entry.is_none() && item.note.state == NoteState::Waiting
}

/// Whether the item is being listened to: × cancels the listen.
fn is_listening(state: &NoteState) -> bool {
    matches!(state, NoteState::Listening { .. })
}

/// Whether the download popup tip goes on a note whose job just ended in `state`: one a press
/// saved (the browser showed its popup for it), done with text, while the tip was never shown
/// for good and no item on the card carries it.
fn gets_tip(claimed: bool, state: &NoteState, tip_shown: bool, tip_on_card: bool) -> bool {
    claimed && *state == NoteState::Done && !tip_shown && !tip_on_card
}

/// Whether a close counts the download popup tip as seen for good: it shows on the card (one
/// on a note a retry from History sent back to waiting is not showing).
fn tip_showing(items: &[Item]) -> bool {
    items
        .iter()
        .any(|item| item.note.tip && item.note.state == NoteState::Done)
}

/// The `voice-notes` thread's state.
struct Module {
    app: AppHandle,
    feed: Sender<Feed>,
    /// Shared with the feed: items cancelled while their files wait for it.
    skip: Skip,
    store: IdStore,
    /// Newest first.
    items: Vec<Item>,
    jobs: Tracker,
    watcher: Option<Watcher>,
    /// The watcher runs only for the open claim (the setting is off): it takes only the
    /// claimed file, and stops with the claim.
    claim_only_watcher: bool,
    /// A pick waiting for its file.
    claim: Option<Claim>,
    checked_at: Option<Instant>,
    told_no_downloads: bool,
    /// The download popup tip was shown for good (`download_tip_shown`).
    tip_shown: bool,
    /// When an item was last added, reached a finished state or got its description: an
    /// outside press within [`outside::SETTLE`] of it is ignored.
    last_change: Instant,
    /// The describe thread; `None` if it couldn't start (a description then fails at once).
    describe: Option<Sender<describe::Job>>,
}

impl Module {
    fn new(
        app: AppHandle,
        feed: Sender<Feed>,
        skip: Skip,
        describe: Option<Sender<describe::Job>>,
    ) -> Self {
        let store = IdStore::load(&app);
        let tip_shown = store::tip_shown(&app);
        Self {
            app,
            feed,
            skip,
            store,
            items: Vec::new(),
            jobs: Tracker::default(),
            watcher: None,
            claim_only_watcher: false,
            claim: None,
            checked_at: None,
            told_no_downloads: false,
            tip_shown,
            last_change: Instant::now(),
            describe,
        }
    }

    fn run(mut self, rx: Receiver<Msg>) {
        if catch_unwind(AssertUnwindSafe(|| self.clean_at_start())).is_err() {
            warn!("voice notes: the start cleanup panicked");
        }
        let mut next_tick = Instant::now();
        loop {
            // Ticks keep their pace while job events stream in.
            let now = Instant::now();
            if now >= next_tick {
                if catch_unwind(AssertUnwindSafe(|| self.tick(now))).is_err() {
                    warn!("voice notes: a tick panicked");
                }
                next_tick = now + POLL;
            }
            match rx.recv_timeout(next_tick.saturating_duration_since(Instant::now())) {
                Ok(msg) => {
                    if catch_unwind(AssertUnwindSafe(|| self.handle(msg))).is_err() {
                        warn!("voice notes: handling a message panicked");
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn tick(&mut self, now: Instant) {
        if self
            .checked_at
            .is_none_or(|at| now.saturating_duration_since(at) >= READINESS_EVERY)
        {
            self.check_readiness(now);
        }
        let taken = match self.watcher.as_mut() {
            Some(watcher) => watcher.tick(now, &DiskFolder, &WindowFront),
            None => Vec::new(),
        };
        let routes = {
            let files: Vec<(&str, SystemTime)> = taken
                .iter()
                .map(|taken| (file_name(&taken.path), taken.created))
                .collect();
            route_batch(self.claim.as_ref(), &files, now, self.claim_only_watcher)
        };
        for (taken, route) in taken.into_iter().zip(routes) {
            self.on_taken(taken, route);
        }
        if self.claim.as_ref().is_some_and(|claim| expired(claim, now)) {
            info!("voice notes: claim expired without a file");
            if let Some(claim) = self.end_claim() {
                if self.is_saving(claim.card_id) {
                    self.set_state(claim.card_id, NoteState::NotSaved);
                }
            }
        }
        // After the batch: a watcher that ran only for a claim that ended stops now.
        if self.claim.is_none() && self.claim_only_watcher {
            self.watcher = None;
            self.claim_only_watcher = false;
        }
    }

    /// Starts or stops the watcher as [`watching`] says. One that runs for an open claim
    /// goes on until the claim ends, taking only the claimed file.
    fn check_readiness(&mut self, now: Instant) {
        self.checked_at = Some(now);
        if !watching(&self.app) {
            if self.claim.is_some() {
                self.claim_only_watcher = self.watcher.is_some();
            } else if self.watcher.take().is_some() {
                info!("voice notes: stopped watching Downloads");
            }
        } else {
            self.claim_only_watcher = false;
            if self.watcher.is_none() {
                self.watcher = self.new_watcher(None);
            }
        }
    }

    /// The shortcut saved a voice note or a video: a "Saving" item beside its bubble, and a
    /// claim that waits for the file. Without a watcher, one runs for the claim; its baseline leaves out
    /// files created since the invoke, so the claimed file can't hide in it.
    fn on_picked(&mut self, picked: Picked) {
        // The claim first: whatever fails below, the claim still ends (and with it
        // `claim_open`, which the pick set) when it expires.
        let old = self.claim.take();
        let card_id = next_card_id();
        let anchor = card::Anchor::Bubble {
            bubble: picked.bubble,
            window: picked.window,
        };
        self.claim = Some(Claim {
            kind: picked.kind,
            invoked: picked.invoked,
            opened: Instant::now(),
            length_secs: picked.length_secs,
            anchor,
            card_id,
        });
        if let Some(old) = old {
            // The shortcut is off while a claim is open; should one be left, it ends here.
            if self.is_saving(old.card_id) {
                self.set_state(old.card_id, NoteState::NotSaved);
            }
        }
        if self.watcher.is_none() {
            self.watcher = self.new_watcher(Some(earliest_created(picked.invoked)));
        }
        self.claim_only_watcher = claim_only(self.watcher.is_some(), watching(&self.app));
        self.items.insert(
            0,
            Item {
                note: VoiceNote {
                    id: card_id,
                    app: App::WhatsApp,
                    kind: picked.kind,
                    length_secs: picked.length_secs,
                    state: NoteState::Saving,
                    text: None,
                    description: None,
                    describe: DescribeState::None,
                    tip: false,
                },
                entry: None,
                saved: None,
                claimed: true,
                frames: Vec::new(),
                due: Due::Nothing,
            },
        );
        self.mark_changed();
        card::show(&self.app, anchor);
        self.publish();
        info!("voice notes: claim opened");
    }

    /// Ends the open claim: the shortcut works again. A watcher that ran only for it stops
    /// at the end of the tick, after the rest of its batch.
    fn end_claim(&mut self) -> Option<Claim> {
        let claim = self.claim.take()?;
        if let Some(state) = self.app.try_state::<VoiceNotes>() {
            state.claim_open.store(false, Ordering::SeqCst);
        }
        Some(claim)
    }

    /// Whether the card item `card_id` still says "Saving".
    fn is_saving(&self, card_id: u64) -> bool {
        self.items
            .iter()
            .any(|item| item.note.id == card_id && item.note.state == NoteState::Saving)
    }

    /// A watcher with a fresh baseline: files already in Downloads are never taken, except
    /// voice notes created at or after `fresh_since`.
    fn new_watcher(&mut self, fresh_since: Option<SystemTime>) -> Option<Watcher> {
        let Ok(downloads) = self.app.path().download_dir() else {
            if !self.told_no_downloads {
                warn!("voice notes: the Downloads folder could not be found");
                self.told_no_downloads = true;
            }
            return None;
        };
        let started = Instant::now();
        let watcher = match fresh_since {
            Some(since) => Watcher::new_since(downloads, &DiskFolder, since),
            None => Watcher::new(downloads, &DiskFolder),
        };
        info!(
            "voice notes: watching Downloads, baseline in {} ms",
            started.elapsed().as_millis()
        );
        Some(watcher)
    }

    fn on_taken(&mut self, taken: Taken, route: Route) {
        match route {
            Route::Claimed => {
                if let Some(claim) = self.end_claim() {
                    self.on_claimed(claim, taken);
                }
            }
            Route::Unclaimed => self.on_unclaimed(taken),
            Route::Ignored => info!("voice notes: a file not for the claim, left alone"),
        }
    }

    /// Hands a taken file to the feed: the item's state.
    fn queue(&mut self, card_id: u64, taken: Taken) -> NoteState {
        info!("voice notes: took a file, {} KB", taken.size / 1024);
        if !model_ready(&self.app) {
            NoteState::ModelNotReady
        } else if self.feed.send((card_id, taken)).is_err() {
            warn!("voice notes: the feed thread is gone");
            NoteState::Failed
        } else {
            NoteState::Waiting
        }
    }

    /// The claim's file: its "Saving" item takes it, beside the bubble. If the user closed
    /// that item meanwhile, the file is left alone.
    fn on_claimed(&mut self, claim: Claim, taken: Taken) {
        if !self.is_saving(claim.card_id) {
            info!("voice notes: the claimed file's item was closed; file left alone");
            return;
        }
        let saved = claimed_file(claim.length_secs, &taken);
        let kind = taken.kind;
        let state = self.queue(claim.card_id, taken);
        if outside::is_finished(&state) {
            self.mark_changed();
        }
        if let Some(item) = self
            .items
            .iter_mut()
            .find(|item| item.note.id == claim.card_id)
        {
            item.note.state = state;
            item.note.kind = kind;
            item.note.length_secs = claim.length_secs;
            item.saved = Some(saved);
        }
        info!("voice notes: claim met");
        card::show(&self.app, claim.anchor);
        self.publish();
    }

    fn on_unclaimed(&mut self, taken: Taken) {
        let card_id = next_card_id();
        let (app, kind) = (taken.app, taken.kind);
        let state = self.queue(card_id, taken);
        self.items
            .insert(0, unclaimed_item(card_id, app, kind, state));
        self.mark_changed();
        // Before the list goes out: the page's height report for it then reveals the card.
        card::show(&self.app, card::Anchor::Corner);
        self.publish();
    }

    fn handle(&mut self, msg: Msg) {
        if let Msg::Queued { card_id, .. }
        | Msg::TooBig { card_id, .. }
        | Msg::NoSound { card_id, .. } = msg
        {
            // The feed is done with the card: a cancel that came too late is forgotten.
            lock(&self.skip).remove(&card_id);
        }
        match msg {
            Msg::Job(job) => self.on_job(job),
            Msg::Queued {
                card_id,
                result: Ok(entry_id),
                frames_due,
            } => self.on_queued(card_id, entry_id, frames_due),
            Msg::Frames { card_id, frames } => self.on_frames(card_id, frames),
            Msg::Queued {
                card_id,
                result: Err(()),
                ..
            } => {
                warn!("voice note: could not queue");
                if self.set_state(card_id, NoteState::Failed) {
                    // No detail: it could hold the path.
                    notices::raise(
                        &self.app,
                        Notice::new(NoticeCode::FileTranscriptionFailed, NoticeSource::File),
                    );
                }
            }
            Msg::TooBig { card_id, kind } => {
                self.set_state(card_id, too_big_state(kind));
            }
            Msg::NoSound { card_id, frames } => self.on_no_sound(card_id, frames),
            Msg::Skipped { card_id } => {
                if let Some(pos) = self.items.iter().position(|item| item.note.id == card_id) {
                    self.remove_item(pos);
                    self.publish();
                }
            }
            Msg::Recheck => self.check_readiness(Instant::now()),
            Msg::Cancel(card_id) => self.cancel(card_id),
            Msg::Close => self.close(),
            Msg::TipSeen => self.tip_seen(),
            Msg::Demo => self.demo(),
            Msg::Picked(picked) => self.on_picked(picked),
            Msg::Selected(taken) => {
                info!("voice notes: {} file(s) from Explorer", taken.len());
                for file in taken {
                    self.on_unclaimed(file);
                }
            }
            Msg::Listening {
                card_id,
                kind,
                app,
                anchor,
                since_ms,
            } => self.on_listening(card_id, kind, app, anchor, since_ms),
            Msg::Listened { card_id, end } => self.on_listened(card_id, end),
            Msg::OutsidePress => self.on_outside_press(),
            Msg::Described { card_id, result } => self.on_described(card_id, result),
        }
    }

    /// The feed found a video with no sound track: it says so, and with descriptions on it is
    /// described from its frames.
    fn on_no_sound(&mut self, card_id: u64, frames: Vec<frames::Png>) {
        let Some(pos) = self.items.iter().position(|item| item.note.id == card_id) else {
            return;
        };
        self.items[pos].frames = frames;
        self.items[pos].note.state = NoteState::NoSound;
        self.describe_finished(pos, None);
        self.mark_changed();
        self.publish();
    }

    /// The feed read a queued video's frames: a description that waited for them goes ahead.
    fn on_frames(&mut self, card_id: u64, frames: Vec<frames::Png>) {
        let Some(pos) = self.items.iter().position(|item| item.note.id == card_id) else {
            return;
        };
        if let Some(wav) = frames_came(&mut self.items[pos], frames) {
            self.describe_finished(pos, wav.as_deref());
            self.publish();
        }
    }

    /// Sends a finished item to the describe thread, when it gets a description
    /// ([`describe_job`]). `wav` names its History recording. A video whose frames are still
    /// being read waits for them ([`Self::on_frames`]).
    fn describe_finished(&mut self, pos: usize, wav: Option<&str>) {
        let item = &mut self.items[pos];
        if held_for_frames(item, wav, describe_on(&self.app)) {
            return;
        }
        // Only a sticker or a video reads the setting.
        if !describes(item.note.kind, true) {
            return;
        }
        let history = item.entry.zip(wav).map(|(entry_id, wav)| {
            let history = self.app.state::<Arc<HistoryManager>>();
            (entry_id, history.get_audio_file_path(wav))
        });
        let Some(job) = describe_job(item, describe_on(&self.app), history) else {
            return;
        };
        let sent = self
            .describe
            .as_ref()
            .is_some_and(|describe| describe.send(job).is_ok());
        if !sent {
            warn!("voice notes: the describe thread is gone");
            item.note.describe = DescribeState::Failed;
        }
    }

    /// The describe thread answered: the card shows the description (or that there is none),
    /// and History's entry gets it. An answer for an item no longer waiting is dropped.
    fn on_described(&mut self, card_id: u64, result: Result<String, describe::DescribeError>) {
        match on_described(&mut self.items, card_id, result) {
            Described::Ignored => {
                info!("voice notes: a description for an item no longer waiting, dropped");
                return;
            }
            Described::Shown => {}
            Described::Write { entry_id, text } => self.write_description(entry_id, text),
        }
        self.mark_changed();
        self.publish();
    }

    /// Writes a described item's text into its History entry, keeping the entry's
    /// post-processing and language as they are.
    fn write_description(&mut self, entry_id: i64, text: String) {
        let entry = match self.read_entry(entry_id) {
            Ok(Some(entry)) => entry,
            Ok(None) => {
                info!("voice note: entry {entry_id} is gone; its description stays on the card");
                return;
            }
            Err(()) => return,
        };
        let language = entry.language_source.map(|source| LanguageDecision {
            language: entry.language,
            source,
        });
        let history = Arc::clone(&self.app.state::<Arc<HistoryManager>>());
        match history.update_transcription(
            entry_id,
            text,
            entry.post_processed_text,
            entry.post_process_prompt,
            language,
        ) {
            Ok(_) => info!("voice note: entry {entry_id} has its description"),
            // The error can hold the text: it is never logged.
            Err(_) => warn!("voice notes: could not write the description of entry {entry_id}"),
        }
    }

    /// A listen turned the browser down and presses its button: its item shows, beside the
    /// sticker or the player.
    fn on_listening(
        &mut self,
        card_id: u64,
        kind: Kind,
        app: App,
        anchor: card::Anchor,
        since_ms: u64,
    ) {
        let item = unclaimed_item(card_id, app, kind, NoteState::Listening { since_ms });
        self.items.insert(0, item);
        self.mark_changed();
        card::show(&self.app, anchor);
        self.publish();
        info!("voice notes: listening");
    }

    /// A listen ended. Its capture is written and fed like a file; an end with no item to show
    /// it on is a hint; a cancel takes its item off the card.
    fn on_listened(&mut self, card_id: u64, end: ListenEnd) {
        let pos = self.items.iter().position(|item| item.note.id == card_id);
        match (end, pos) {
            (ListenEnd::Captured { samples, frames }, Some(_)) => {
                self.on_captured(card_id, Heard::Wav(&samples), frames)
            }
            (ListenEnd::Cached { mp4 }, Some(_)) => {
                self.on_captured(card_id, Heard::Mp4(&mp4), Vec::new())
            }
            (ListenEnd::Captured { .. } | ListenEnd::Cached { .. }, None) => {
                info!("voice notes: the listened item was closed; its sound is discarded")
            }
            (ListenEnd::Cancelled, Some(pos)) => {
                self.remove_item(pos);
                self.publish();
            }
            (ListenEnd::CouldNotPlay, Some(_)) => {
                self.set_state(card_id, NoteState::CouldNotPlay);
            }
            (end, pos) => {
                if let Some(pos) = pos {
                    self.remove_item(pos);
                    self.publish();
                }
                if let Some(hint) = listen_hint(&end) {
                    crate::overlay::show_overlay_hint(&self.app, hint);
                }
            }
        }
    }

    /// What the listen brought back becomes a file in the copy folder, fed as a file of the
    /// item's kind; the frames wait on the item.
    fn on_captured(&mut self, card_id: u64, heard: Heard, frames: Vec<frames::Png>) {
        let Some(item) = self.items.iter().find(|item| item.note.id == card_id) else {
            return;
        };
        let (app, kind) = (item.note.app, item.note.kind);
        let millis = u128::from(unix_ms());
        let taken =
            copy_folder(&self.app).and_then(|dir| listened_file(&dir, millis, app, kind, heard));
        let state = match taken {
            Some(taken) => {
                let path = taken.path.clone();
                let state = self.queue(card_id, taken);
                if state != NoteState::Waiting {
                    // Never fed: nothing else would delete it.
                    if let Some(folder) = path.parent() {
                        let _ = std::fs::remove_dir_all(folder);
                    }
                }
                state
            }
            None => {
                warn!("voice notes: the listened sound could not be written");
                NoteState::Failed
            }
        };
        if let Some(item) = self.items.iter_mut().find(|item| item.note.id == card_id) {
            item.frames = frames;
        }
        self.set_state(card_id, state);
    }

    fn on_job(&mut self, job: TranscriptionJob) {
        let TranscriptionJob { entry_id, status } = job;
        if !self.jobs.accept(entry_id, &status) {
            return;
        }
        if self.items.iter().any(|item| item.entry == Some(entry_id)) {
            self.apply(entry_id, &status);
        }
    }

    fn on_queued(&mut self, card_id: u64, entry_id: i64, frames_due: bool) {
        let Some(item) = self.items.iter_mut().find(|item| item.note.id == card_id) else {
            // Cancelled or closed while it was being decoded.
            self.delete(&[entry_id]);
            return;
        };
        item.entry = Some(entry_id);
        // A video's frames follow; a sticker's came with its listen.
        if frames_due {
            item.due = Due::Frames;
        }
        self.store.add(&self.app, entry_id);
        // Events that came before the id was known; later ones are applied as they come.
        match self.jobs.last(entry_id).cloned() {
            Some(status) => self.apply(entry_id, &status),
            None => self.publish(),
        }
    }

    /// Moves the entry's item to the state a job status gives.
    fn apply(&mut self, entry_id: i64, status: &TranscriptionJobStatus) {
        let Some(pos) = self
            .items
            .iter()
            .position(|item| item.entry == Some(entry_id))
        else {
            return;
        };
        let kind = self.items[pos].note.kind;
        let read: Option<FinishedRead> =
            matches!(status, TranscriptionJobStatus::Finished).then(|| {
                self.read_entry(entry_id)
                    .map(|entry| entry.map(|e| (e.transcription_text, e.file_name)))
            });
        let wav_name = match &read {
            Some(Ok(Some((_, wav)))) => Some(wav.clone()),
            _ => None,
        };
        let (state, text) = match next_state(status) {
            Some(state) => (Some(state), None),
            None => match &read {
                Some(Ok(entry)) => {
                    let text = entry.as_ref().map(|(text, _)| text.clone());
                    let wav = entry.as_ref().map(|(_, wav)| wav.as_str());
                    (self.finished_state(text.as_deref(), kind, wav), text)
                }
                _ => (Some(NoteState::Failed), None),
            },
        };
        if let Some((has_text, wav)) = job_end(status, read.as_ref()) {
            // The job ended: the claimed file's one chance at the Recycle Bin. A file the user
            // saved has no record, and is never looked at.
            if let Some(saved) = self.items[pos].saved.take() {
                self.tidy(&saved, has_text, wav.as_deref());
            }
        }
        match state {
            Some(state) => {
                if outside::is_finished(&state) {
                    self.mark_changed();
                }
                let ended = matches!(
                    state,
                    NoteState::Done | NoteState::Failed | NoteState::NoSound
                );
                let tip_on_card = self.items.iter().any(|item| item.note.tip);
                let tip = gets_tip(self.items[pos].claimed, &state, self.tip_shown, tip_on_card);
                let note = &mut self.items[pos].note;
                if state == NoteState::Done {
                    note.text = text;
                }
                note.tip |= tip;
                note.state = state;
                if ended {
                    info!("voice note: entry {entry_id} ended");
                    if !keeps_entry(&self.items[pos].note.state) {
                        self.items[pos].entry = None;
                        self.delete(&[entry_id]);
                    }
                    // Its words are known: the description, if it gets one, follows them.
                    self.describe_finished(pos, wav_name.as_deref());
                    self.retain();
                }
            }
            None => {
                info!("voice note: entry {entry_id} cancelled");
                self.remove_item(pos);
            }
        }
        self.publish();
    }

    /// The item's state once its job finished ([`on_finished`]); a video with no words is
    /// `NoSound` when History's recording of it (`wav`) is silent. The recording is read only
    /// then, and nothing about it is logged.
    fn finished_state(
        &self,
        text: Option<&str>,
        kind: Kind,
        wav: Option<&str>,
    ) -> Option<NoteState> {
        let state = on_finished(text, kind)?;
        if text.is_some_and(has_text) {
            return Some(state);
        }
        let history = Arc::clone(&self.app.state::<Arc<HistoryManager>>());
        Some(no_words_state(kind, || {
            let path = history.get_audio_file_path(wav?);
            crate::audio_toolkit::read_wav_samples(path).ok()
        }))
    }

    /// A note's job ended: its claimed file goes to the Recycle Bin when every rule of
    /// [`tidy::decide`] holds, on a thread of its own. `wav` names History's copy of the
    /// audio, which gives the decoded length.
    fn tidy(&self, saved: &tidy::Saved, has_text: bool, wav: Option<&str>) {
        let history = Arc::clone(&self.app.state::<Arc<HistoryManager>>());
        let wav = wav.map(|name| history.get_audio_file_path(name));
        match tidy::decide(saved, has_text, wav.as_deref()) {
            Ok(()) => tidy::spawn(saved.clone()),
            Err(keep) => tidy::log_kept(keep),
        }
    }

    /// Takes an item off the card; an empty card hides (see [`hides_card`]). The hide goes
    /// through the same main-thread queue as [`card::show`], so a note that comes next
    /// shows the card again.
    fn remove_item(&mut self, pos: usize) -> Item {
        let before = self.items.len();
        let item = self.items.remove(pos);
        if hides_card(before, self.items.len()) {
            card::hide(&self.app);
        }
        item
    }

    /// Sets a card item's state; false when the item is gone.
    fn set_state(&mut self, card_id: u64, state: NoteState) -> bool {
        let Some(item) = self.items.iter_mut().find(|item| item.note.id == card_id) else {
            return false;
        };
        let finished = outside::is_finished(&state);
        item.note.state = state;
        if finished {
            self.mark_changed();
        }
        self.publish();
        true
    }

    fn cancel(&mut self, card_id: u64) {
        let Some(pos) = self.items.iter().position(|item| item.note.id == card_id) else {
            return;
        };
        let item = self.remove_item(pos);
        if is_listening(&item.note.state) {
            listen::cancel();
        }
        // A description being written is dropped with the item: its answer finds no item.
        if unfinished(&item.note) {
            if let Some(entry_id) = item.entry {
                self.delete_unless_done(&[entry_id]);
            } else if waits_for_feed(&item) {
                lock(&self.skip).insert(card_id);
            }
        }
        self.publish();
    }

    /// Clears the card: unfinished notes are cancelled and their entries deleted unless they hold
    /// words; finished ones stay in History, within retention. A description being written is
    /// dropped (its answer finds no item), and its item's words stay. A tip showing on the card
    /// counts as seen (one on a note a retry from History sent back to waiting is not showing).
    fn close(&mut self) {
        if tip_showing(&self.items) {
            self.tip_shown_for_good();
        }
        if self.items.iter().any(|item| is_listening(&item.note.state)) {
            listen::cancel();
        }
        let pending: Vec<&Item> = self
            .items
            .iter()
            .filter(|item| unfinished(&item.note))
            .collect();
        let unfinished_entries: Vec<i64> = pending.iter().filter_map(|i| i.entry).collect();
        // Those still waiting for the feed: it drops their files.
        lock(&self.skip).extend(
            pending
                .iter()
                .filter(|item| waits_for_feed(item))
                .map(|item| item.note.id),
        );
        self.items.clear();
        self.delete_unless_done(&unfinished_entries);
        self.retain();
        self.publish();
    }

    /// A press off the card: once every item is finished, it closes the card as × does (the
    /// hide, then [`Self::close`]); while one is unfinished or being described, or within
    /// [`outside::SETTLE`] of the items' last change, it does nothing.
    fn on_outside_press(&mut self) {
        if outside::outside_press_counts(self.last_change, Instant::now())
            && outside::closes_on_outside_press(self.items.iter().map(|item| &item.note))
        {
            info!("voice notes: closed by an outside click");
            card::hide(&self.app);
            self.close();
        }
    }

    /// An item was added, reached a finished state or got its description.
    fn mark_changed(&mut self) {
        self.last_change = Instant::now();
    }

    /// Got it on the download popup tip: shown for good, and off the card.
    fn tip_seen(&mut self) {
        self.tip_shown_for_good();
        for item in &mut self.items {
            item.note.tip = false;
        }
        self.publish();
    }

    fn tip_shown_for_good(&mut self) {
        if !self.tip_shown {
            self.tip_shown = true;
            store::mark_tip_shown(&self.app);
            info!("voice notes: the download tip was seen");
        }
    }

    /// Debug builds: one item per state, with no file or History entry behind them.
    fn demo(&mut self) {
        for mut note in card::demo_notes().into_iter().rev() {
            note.id = next_card_id();
            self.items.insert(
                0,
                Item {
                    note,
                    entry: None,
                    saved: None,
                    claimed: false,
                    frames: Vec::new(),
                    due: Due::Nothing,
                },
            );
        }
        self.mark_changed();
        card::show(&self.app, card::Anchor::Corner);
        self.publish();
    }

    /// `Ok(None)` when the entry is gone.
    fn read_entry(&mut self, entry_id: i64) -> Result<Option<HistoryEntry>, ()> {
        let history = Arc::clone(&self.app.state::<Arc<HistoryManager>>());
        match block_on(history.get_entry_by_id(entry_id)) {
            Ok(Some(entry)) => Ok(Some(entry)),
            Ok(None) => {
                self.store.remove(&self.app, &[entry_id]);
                Ok(None)
            }
            Err(_) => {
                warn!("voice notes: could not read History entry {entry_id}");
                Err(())
            }
        }
    }

    /// Our History entries that still exist, newest first. Ids whose entries are gone are
    /// forgotten. At start an entry counts as finished when it has text; during a session,
    /// when its job is neither queued nor running.
    fn our_entries(&mut self, at_start: bool) -> Vec<Entry> {
        let history = Arc::clone(&self.app.state::<Arc<HistoryManager>>());
        let mut entries = Vec::new();
        let mut gone = Vec::new();
        for &id in self.store.ids() {
            match block_on(history.get_entry_by_id(id)) {
                Ok(Some(entry)) => {
                    let has_text = has_text(&entry.transcription_text);
                    entries.push(Entry {
                        id,
                        finished: if at_start {
                            has_text
                        } else {
                            !self.jobs.in_flight(id)
                        },
                        saved: entry.saved,
                        has_text,
                    });
                }
                Ok(None) => gone.push(id),
                Err(_) => warn!("voice notes: could not read History entry {id}"),
            }
        }
        if !gone.is_empty() {
            self.store.remove(&self.app, &gone);
        }
        entries
    }

    fn clean_at_start(&mut self) {
        let entries = self.our_entries(true);
        let ids = to_delete_at_start(&entries, KEEP);
        self.delete(&ids);
    }

    /// Keeps our newest finished entries, never one on the card.
    fn retain(&mut self) {
        let entries = self.our_entries(false);
        let on_card: Vec<i64> = self.items.iter().filter_map(|item| item.entry).collect();
        let ids = to_delete(&entries, &on_card, KEEP);
        self.delete(&ids);
    }

    /// Cancels the jobs of entries the card shows unfinished, and deletes those that have
    /// no text: a finished transcript is never deleted (see [`delete_on_cancel`]).
    fn delete_unless_done(&mut self, ids: &[i64]) {
        let mut doomed = Vec::new();
        for &id in ids {
            let read = self.read_entry(id);
            let text = read
                .as_ref()
                .map(|e| e.as_ref().map(|e| e.transcription_text.as_str()));
            if delete_on_cancel(text.map_err(|_| ())) {
                doomed.push(id);
            } else {
                Arc::clone(&self.app.state::<Arc<TranscriptionJobManager>>()).cancel(id);
                info!("voice note: entry {id} kept");
            }
        }
        self.delete(&doomed);
    }

    /// Deletes History entries as the History page does: cancel the job, then delete.
    fn delete(&mut self, ids: &[i64]) {
        if ids.is_empty() {
            return;
        }
        let jobs = Arc::clone(&self.app.state::<Arc<TranscriptionJobManager>>());
        let history = Arc::clone(&self.app.state::<Arc<HistoryManager>>());
        let mut deleted = Vec::new();
        for &id in ids {
            jobs.cancel(id);
            match block_on(history.delete_entry(id)) {
                Ok(()) => deleted.push(id),
                Err(_) => warn!("voice notes: could not delete History entry {id}"),
            }
        }
        // One that could not be deleted stays recorded, to be tried again.
        self.store.remove(&self.app, &deleted);
        info!("voice notes: deleted {} History entries", deleted.len());
    }

    /// Shares the list with [`voice_notes_list`] and the card.
    fn publish(&self) {
        let notes: Vec<VoiceNote> = self.items.iter().map(|item| item.note.clone()).collect();
        if let Some(state) = self.app.try_state::<VoiceNotes>() {
            *lock(&state.notes) = notes.clone();
        }
        if (VoiceNotesChanged { notes }).emit(&self.app).is_err() {
            warn!("voice notes: the list could not be sent");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::managers::transcription_jobs::TranscriptionJobStatus;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::time::{Duration, SystemTime};

    #[test]
    fn each_miss_has_its_own_hint() {
        assert_eq!(hint_for(Miss::Slow), "whatsappSlow");
        assert_eq!(hint_for(Miss::CouldNotSave), "couldNotSaveVoiceNote");
        assert_eq!(hint_for(Miss::NotANote), "nothingToTranscribe");
    }

    #[test]
    fn albums_and_stickers_in_other_browsers_have_their_hints() {
        assert_eq!(hint_for(Miss::Album), "openVideoFirst");
        assert_eq!(hint_for(Miss::NoListen), "stickersInChrome");
        assert_eq!(hint_for(Miss::SilentSticker), "stickerHasNoSound");
    }

    #[test]
    fn each_listen_end_without_an_item_has_its_hint() {
        assert_eq!(
            listen_hint(&ListenEnd::Refused(Refusal::Playing)),
            Some("browserPlaying")
        );
        assert_eq!(
            listen_hint(&ListenEnd::Refused(Refusal::Muted)),
            Some("browserMuted")
        );
        assert_eq!(listen_hint(&ListenEnd::Unsupported), Some("couldNotPlay"));
        assert_eq!(listen_hint(&ListenEnd::CouldNotPlay), Some("couldNotPlay"));
        assert_eq!(listen_hint(&ListenEnd::Cancelled), None);
        let captured = ListenEnd::Captured {
            samples: Vec::new(),
            frames: Vec::new(),
        };
        assert_eq!(listen_hint(&captured), None);
    }

    #[test]
    fn press_during_listen_stops_it() {
        // A listen runs: the press stops it, whatever else is going on, and picks nothing.
        assert_eq!(press_route(true, false), PressRoute::StopListen);
        assert_eq!(press_route(true, true), PressRoute::StopListen);
        assert_eq!(press_route(false, true), PressRoute::Busy);
        assert_eq!(press_route(false, false), PressRoute::Pick);
    }

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn pick_reply_for_a_listen_opens_no_claim() {
        let window = rect(0, 0, 1600, 1000);
        assert_eq!(
            after_pick(Ok(Found::Listening { card_id: 4 }), window),
            PickEnd::Listening
        );
        // A saved note still opens its claim, with the window the press was over.
        let saved = pick::Saved {
            length_secs: Some(12),
            bubble: rect(100, 200, 400, 260),
        };
        let invoked = SystemTime::now();
        assert_eq!(
            after_pick(Ok(Found::Saved(saved, Kind::Video, invoked)), window),
            PickEnd::Claim(Picked {
                kind: Kind::Video,
                length_secs: Some(12),
                bubble: saved.bubble,
                window,
                invoked,
            })
        );
        assert_eq!(
            after_pick(Err(Miss::NoListen), window),
            PickEnd::Hint(Miss::NoListen)
        );
    }

    #[test]
    fn card_ids_are_never_reused() {
        let a = next_card_id();
        let b = next_card_id();
        assert!(b > a);
    }

    #[test]
    fn downloads_found_only_when_the_folder_lists() {
        let dir = tempfile::tempdir().unwrap();
        assert!(readable_folder(Some(dir.path())));
        assert!(!readable_folder(Some(&dir.path().join("missing"))));
        assert!(!readable_folder(None));
    }

    #[test]
    fn second_press_during_a_pick_is_ignored() {
        let busy = Busy::default();
        let first = busy.try_begin();
        assert!(first.is_some());
        assert!(busy.try_begin().is_none());
        drop(first);
        assert!(busy.try_begin().is_some());
    }

    /// No seam reaches read aloud's tap state without an app, so the order of the two calls
    /// the action makes is asserted instead.
    #[test]
    fn voice_note_press_spoils_read_aloud_tap() {
        let calls = std::cell::RefCell::new(Vec::new());
        press_in_order(
            || calls.borrow_mut().push("spoil the tap"),
            || calls.borrow_mut().push("pick"),
        );
        assert_eq!(calls.into_inner(), vec!["spoil the tap", "pick"]);
    }

    #[test]
    fn a_taken_file_goes_to_the_open_claim_first() {
        let opened = Instant::now();
        let invoked = SystemTime::now();
        let claim = Claim {
            kind: Kind::VoiceNote,
            invoked,
            opened,
            length_secs: Some(94),
            anchor: card::Anchor::Corner,
            card_id: 4,
        };
        let now = opened + Duration::from_secs(2);
        let created = invoked + Duration::from_secs(1);
        let ptt = "WhatsApp Ptt 2026-12-05 at 15.48.07.ogg";
        let other = "voice.ogg";
        for claim_only in [false, true] {
            assert_eq!(
                route(Some(&claim), ptt, created, now, claim_only),
                Route::Claimed
            );
        }
        // Not the claim's file: a note of its own, unless the watch runs only for the claim.
        assert_eq!(
            route(Some(&claim), other, created, now, false),
            Route::Unclaimed
        );
        assert_eq!(
            route(Some(&claim), other, created, now, true),
            Route::Ignored
        );
        // No claim: every file is a note of its own.
        assert_eq!(route(None, ptt, created, now, false), Route::Unclaimed);

        // One poll can hold the claimed file and others. The claim takes one; with the
        // setting off the rest stay ignored, even after the claim ended in the batch.
        let ptt2 = "WhatsApp Ptt 2026-12-05 at 15.48.09.ogg";
        assert_eq!(
            route_batch(
                Some(&claim),
                &[(ptt, created), (other, created), (ptt2, created)],
                now,
                true
            ),
            vec![Route::Claimed, Route::Ignored, Route::Ignored]
        );
        assert_eq!(
            route_batch(
                Some(&claim),
                &[(other, created), (ptt, created), (ptt2, created)],
                now,
                false
            ),
            vec![Route::Unclaimed, Route::Claimed, Route::Unclaimed]
        );
    }

    #[test]
    fn a_claim_watches_on_its_own_only_when_downloads_is_not_watched() {
        // The setting off: the watcher made for the claim takes only the claimed file.
        assert!(claim_only(true, false));
        // The setting on but no watcher yet (the readiness check hadn't run): the one the
        // claim makes is the module's watcher from then on.
        assert!(!claim_only(true, true));
        // No watcher could be made (no Downloads): nothing to stop.
        assert!(!claim_only(false, false));
    }

    #[test]
    fn job_events_map_to_note_states() {
        assert_eq!(
            next_state(&TranscriptionJobStatus::Queued),
            Some(NoteState::Waiting)
        );
        assert_eq!(
            next_state(&TranscriptionJobStatus::Running { percent: 40 }),
            Some(NoteState::Transcribing { percent: 40 })
        );
        assert_eq!(
            next_state(&TranscriptionJobStatus::Failed {
                error: "boom".into()
            }),
            Some(NoteState::Failed)
        );
        // Finished needs the entry read: text, or a cancel.
        assert_eq!(next_state(&TranscriptionJobStatus::Finished), None);
    }

    #[test]
    fn cancel_never_deletes_a_transcript() {
        // Still being transcribed: no text yet, so it goes.
        assert!(delete_on_cancel(Ok(Some(""))));
        assert!(delete_on_cancel(Ok(Some(
            " 
"
        ))));
        // It has text (a late Queued made it look unfinished, or a retry of a done note).
        assert!(!delete_on_cancel(Ok(Some("Hola, ¿qué tal?"))));
        // Gone already, or unreadable: nothing is deleted on a guess.
        assert!(!delete_on_cancel(Ok(None)));
        assert!(!delete_on_cancel(Err(())));
    }

    #[test]
    fn the_card_hides_only_when_a_removal_empties_it() {
        assert!(hides_card(1, 0));
        assert!(!hides_card(2, 1));
        // Nothing was there: no hide (a stray cancel must not hide a card being shown).
        assert!(!hides_card(0, 0));
    }

    #[test]
    fn finished_without_text_removes_the_item() {
        let note = Kind::VoiceNote;
        assert_eq!(on_finished(None, note), None);
        assert_eq!(on_finished(Some(""), note), None);
        assert_eq!(on_finished(Some("  \n"), note), None);
        assert_eq!(
            on_finished(Some("Hola, ¿qué tal?"), note),
            Some(NoteState::Done)
        );
    }

    #[test]
    fn videos_and_listened_items_may_have_no_words() {
        assert!(empty_ok(Kind::Video));
        assert!(empty_ok(Kind::Sticker));
        assert!(empty_ok(Kind::VoiceMessage));
        assert!(!empty_ok(Kind::VoiceNote));
    }

    #[test]
    fn finished_without_text_keeps_an_empty_ok_item() {
        assert_eq!(on_finished(Some(""), Kind::Video), Some(NoteState::Done));
        assert_eq!(
            on_finished(Some(" \n"), Kind::Sticker),
            Some(NoteState::Done)
        );
        assert_eq!(
            on_finished(Some("hola"), Kind::VoiceMessage),
            Some(NoteState::Done)
        );
        // The entry is gone: nothing to keep, whatever the kind.
        assert_eq!(on_finished(None, Kind::Video), None);
        // A voice note with no words is a cancel, unchanged.
        assert_eq!(on_finished(Some(""), Kind::VoiceNote), None);
    }

    /// Half a second of 16 kHz noise whose RMS is `rms`.
    fn noise(rms: f32) -> Vec<f32> {
        (0..8000)
            .map(|i| if i % 2 == 0 { rms } else { -rms })
            .collect()
    }

    #[test]
    fn silence_is_an_rms_below_minus_50_dbfs() {
        assert!(is_silent(&[]));
        assert!(is_silent(&vec![0.0; 16_000]));
        // -50 dBFS is 0.00316.
        assert!(is_silent(&noise(0.003)));
        assert!(!is_silent(&noise(0.0035)));
        assert!(!is_silent(&noise(0.1)));
    }

    #[test]
    fn a_silent_video_keeps_no_history_entry() {
        let silent = no_words_state(Kind::Video, || Some(vec![0.0; 16_000]));
        assert!(!keeps_entry(&silent));
        assert!(keeps_entry(&NoteState::Done));
        assert!(keeps_entry(&NoteState::Failed));
    }

    #[test]
    fn silent_video_without_words_has_no_sound() {
        // Zeros: a sound track with nothing in it.
        assert_eq!(
            no_words_state(Kind::Video, || Some(vec![0.0; 16_000])),
            NoteState::NoSound
        );
        // Speech-level noise the model found no words in: it has sound.
        assert_eq!(
            no_words_state(Kind::Video, || Some(noise(0.05))),
            NoteState::Done
        );
        // A recording that can't be read is not called silent.
        assert_eq!(no_words_state(Kind::Video, || None), NoteState::Done);
        // Only a video's recording is read: a sticker listened to has its own states.
        for kind in [Kind::Sticker, Kind::VoiceMessage] {
            assert_eq!(no_words_state(kind, || panic!("not read")), NoteState::Done);
        }
    }

    #[test]
    fn too_big_video_is_too_big_not_too_long() {
        assert_eq!(too_big_state(Kind::Video), NoteState::TooBig);
        assert_eq!(too_big_state(Kind::VoiceNote), NoteState::TooLong);
    }

    #[test]
    fn copy_path_never_contains_the_original_stem() {
        let original = "WhatsApp Ptt 2026-12-05 at 15.48.07.ogg";
        let base = Path::new("C:/data/voice_notes");
        let copy = copy_path(
            base,
            1_765_000_000_123,
            App::WhatsApp,
            Kind::VoiceNote,
            "ogg",
        );
        assert_eq!(
            copy,
            base.join("1765000000123")
                .join("Voice note from WhatsApp.ogg")
        );
        let text = copy.to_string_lossy();
        assert!(!text.contains(original.trim_end_matches(".ogg")));
        assert!(!text.contains("15.48.07"));
        assert!(!text.contains("Ptt"));
    }

    #[test]
    fn copy_path_uses_the_kind() {
        let base = Path::new("C:/data/voice_notes");
        let copy = copy_path(base, 7, App::WhatsApp, Kind::Video, "mp4");
        assert_eq!(copy, base.join("7").join("Video from WhatsApp.mp4"));
    }

    #[test]
    fn early_events_are_applied_after_mapping() {
        let mut recent = Recent::default();
        // Upstream emits Queued inside transcribe_file, before the entry id is ours.
        recent.record(7, TranscriptionJobStatus::Queued);
        recent.record(7, TranscriptionJobStatus::Running { percent: 40 });
        recent.record(8, TranscriptionJobStatus::Queued);
        assert_eq!(
            recent.get(7).and_then(next_state),
            Some(NoteState::Transcribing { percent: 40 })
        );
        assert_eq!(recent.get(8).and_then(next_state), Some(NoteState::Waiting));
        assert!(recent.get(9).is_none());
    }

    #[test]
    fn recent_keeps_only_64() {
        let mut recent = Recent::default();
        for id in 1..=65 {
            recent.record(id, TranscriptionJobStatus::Queued);
        }
        assert!(recent.get(1).is_none());
        for id in 2..=65 {
            assert!(recent.get(id).is_some(), "id {id}");
        }
        // A newer status for a known id replaces it and keeps the others.
        recent.record(2, TranscriptionJobStatus::Finished);
        assert_eq!(recent.get(2), Some(&TranscriptionJobStatus::Finished));
        assert!(recent.get(3).is_some());
    }

    #[test]
    fn finished_then_running_keeps_the_item_done() {
        let mut jobs = Tracker::default();
        assert!(jobs.accept(7, &TranscriptionJobStatus::Queued));
        assert!(jobs.accept(7, &TranscriptionJobStatus::Running { percent: 10 }));
        assert!(jobs.in_flight(7));
        assert!(jobs.accept(7, &TranscriptionJobStatus::Finished));
        assert!(!jobs.in_flight(7));
        // A Running that Tauri held back and delivered after Finished changes nothing.
        assert!(!jobs.accept(7, &TranscriptionJobStatus::Running { percent: 90 }));
        assert!(!jobs.accept(7, &TranscriptionJobStatus::Failed { error: "x".into() }));
        assert!(!jobs.in_flight(7));
        assert_eq!(jobs.last(7), Some(&TranscriptionJobStatus::Finished));
        // A retry from History starts over with Queued.
        assert!(jobs.accept(7, &TranscriptionJobStatus::Queued));
        assert!(jobs.in_flight(7));
    }

    #[test]
    fn late_events_never_move_a_job_back() {
        let mut jobs = Tracker::default();
        assert!(jobs.accept(3, &TranscriptionJobStatus::Running { percent: 40 }));
        // The Queued emitted before it, delivered late.
        assert!(!jobs.accept(3, &TranscriptionJobStatus::Queued));
        assert!(!jobs.accept(3, &TranscriptionJobStatus::Running { percent: 20 }));
        assert!(jobs.accept(3, &TranscriptionJobStatus::Running { percent: 60 }));
        assert_eq!(
            jobs.last(3).and_then(next_state),
            Some(NoteState::Transcribing { percent: 60 })
        );
        assert!(jobs.accept(3, &TranscriptionJobStatus::Failed { error: "x".into() }));
        assert!(!jobs.accept(3, &TranscriptionJobStatus::Finished));
        assert_eq!(jobs.last(3).and_then(next_state), Some(NoteState::Failed));
    }

    /// Source files `0..n` in `downloads`, each holding its card id, sent to a feed channel.
    fn feed_of(downloads: &Path, n: u64, too_big: &[u64]) -> mpsc::Receiver<Feed> {
        std::fs::create_dir_all(downloads).unwrap();
        let (feed_tx, feed_rx) = mpsc::channel();
        for card_id in 0..n {
            let path = downloads.join(format!("WhatsApp Ptt {card_id}.ogg"));
            std::fs::write(&path, card_id.to_le_bytes()).unwrap();
            let taken = Taken {
                path,
                size: 8,
                app: App::WhatsApp,
                kind: Kind::VoiceNote,
                created: SystemTime::now(),
                too_big: too_big.contains(&card_id),
            };
            feed_tx.send((card_id, taken)).unwrap();
        }
        feed_rx
    }

    fn copies_left(copies: &Path) -> usize {
        std::fs::read_dir(copies)
            .map(|d| d.count())
            .unwrap_or_default()
    }

    #[test]
    fn cancelled_files_are_skipped_before_decoding() {
        let tmp = TempDir::new();
        let copies = tmp.0.join("voice_notes");
        let feed_rx = feed_of(&tmp.0.join("Downloads"), 10, &[7]);
        let skip = Mutex::new(HashSet::from([3, 7]));
        let mut submitted = Vec::new();
        let mut out = Vec::new();
        feed_loop(
            feed_rx,
            Some(&copies),
            &skip,
            |_| None,
            |_, _| Vec::new(),
            |copy: &Path, _| {
                let bytes = std::fs::read(copy).unwrap();
                let card_id = u64::from_le_bytes(bytes.try_into().unwrap());
                submitted.push(card_id);
                Ok(card_id as i64)
            },
            |msg| out.push(msg),
        );
        assert_eq!(submitted, vec![0, 1, 2, 4, 5, 6, 8, 9]);
        let skipped: Vec<u64> = out
            .iter()
            .filter_map(|msg| match msg {
                Msg::Skipped { card_id } => Some(*card_id),
                _ => None,
            })
            .collect();
        assert_eq!(skipped, vec![3, 7]);
        assert_eq!(out.len(), 10);
        assert!(lock(&skip).is_empty());
        assert_eq!(copies_left(&copies), 0);
    }

    #[test]
    fn a_panic_on_one_file_fails_only_that_file() {
        let tmp = TempDir::new();
        let copies = tmp.0.join("voice_notes");
        let feed_rx = feed_of(&tmp.0.join("Downloads"), 4, &[]);
        let skip = Mutex::new(HashSet::new());
        let mut out = Vec::new();
        feed_loop(
            feed_rx,
            Some(&copies),
            &skip,
            |_| None,
            |_, _| Vec::new(),
            |copy: &Path, _| {
                let bytes = std::fs::read(copy).unwrap();
                let card_id = u64::from_le_bytes(bytes.try_into().unwrap());
                if card_id == 1 {
                    panic!("decoder blew up");
                }
                Ok(card_id as i64)
            },
            |msg| out.push(msg),
        );
        let results: Vec<(u64, Result<i64, ()>)> = out
            .iter()
            .map(|msg| match msg {
                Msg::Queued {
                    card_id, result, ..
                } => (*card_id, *result),
                _ => panic!("unexpected message"),
            })
            .collect();
        assert_eq!(
            results,
            vec![(0, Ok(0)), (1, Err(())), (2, Ok(2)), (3, Ok(3))]
        );
        // The copy the panic left behind is gone too.
        assert_eq!(copies_left(&copies), 0);
    }

    /// Video files `0..n` in `downloads`, as the watcher takes them.
    fn video_feed_of(downloads: &Path, n: u64, too_big: &[u64]) -> mpsc::Receiver<Feed> {
        std::fs::create_dir_all(downloads).unwrap();
        let (feed_tx, feed_rx) = mpsc::channel();
        for card_id in 0..n {
            let path = downloads.join(format!("WhatsApp Video {card_id}.mp4"));
            std::fs::write(&path, card_id.to_le_bytes()).unwrap();
            let taken = Taken {
                path,
                size: 8,
                app: App::WhatsApp,
                kind: Kind::Video,
                created: SystemTime::now(),
                too_big: too_big.contains(&card_id),
            };
            feed_tx.send((card_id, taken)).unwrap();
        }
        feed_rx
    }

    fn info(has_audio: bool) -> Option<frames::VideoInfo> {
        Some(frames::VideoInfo {
            duration: Duration::from_secs(5),
            has_audio,
        })
    }

    #[test]
    fn video_without_sound_is_not_submitted() {
        let tmp = TempDir::new();
        let copies = tmp.0.join("voice_notes");
        // 0 has sound, 1 has none, 2 can't be opened (submitted anyway), 3 is too big.
        let feed_rx = video_feed_of(&tmp.0.join("Downloads"), 4, &[3]);
        let skip = Mutex::new(HashSet::new());
        let mut looked_at = Vec::new();
        let framed = std::cell::RefCell::new(Vec::new());
        let submitted = std::cell::RefCell::new(Vec::new());
        let mut out = Vec::new();
        feed_loop(
            feed_rx,
            Some(&copies),
            &skip,
            |copy: &Path| {
                // The copy under its neutral name is what is looked at.
                assert_eq!(
                    copy.file_name().unwrap().to_str().unwrap(),
                    "Video from WhatsApp.mp4"
                );
                let card_id = u64::from_le_bytes(std::fs::read(copy).unwrap().try_into().unwrap());
                looked_at.push(card_id);
                match card_id {
                    0 => info(true),
                    1 => info(false),
                    _ => None,
                }
            },
            |copy: &Path, duration| {
                // Read from the copy at the video's length: after a video with sound was
                // submitted (its words never wait for its frames), and before the copy goes.
                let card_id = u64::from_le_bytes(std::fs::read(copy).unwrap().try_into().unwrap());
                if card_id == 0 {
                    assert_eq!(submitted.borrow().len(), 1);
                }
                framed.borrow_mut().push((card_id, duration));
                vec![vec![card_id as u8]]
            },
            |copy: &Path, kind| {
                let card_id = u64::from_le_bytes(std::fs::read(copy).unwrap().try_into().unwrap());
                submitted.borrow_mut().push((card_id, kind));
                Ok(card_id as i64)
            },
            |msg| out.push(msg),
        );
        assert_eq!(looked_at, vec![0, 1, 2]);
        // A video that can't be opened has no length to take frames at.
        let five = Duration::from_secs(5);
        assert_eq!(framed.into_inner(), vec![(0, five), (1, five)]);
        assert_eq!(
            submitted.into_inner(),
            vec![(0, Kind::Video), (2, Kind::Video)]
        );
        assert_eq!(out.len(), 5);
        // The entry goes first, and the frames follow it, for its description.
        assert!(matches!(
            &out[0],
            Msg::Queued {
                card_id: 0,
                result: Ok(0),
                frames_due: true,
            }
        ));
        assert!(matches!(
            &out[1],
            Msg::Frames { card_id: 0, frames } if frames == &vec![vec![0u8]]
        ));
        assert!(matches!(
            &out[2],
            Msg::NoSound { card_id: 1, frames } if frames == &vec![vec![1u8]]
        ));
        assert!(matches!(
            &out[3],
            Msg::Queued {
                card_id: 2,
                result: Ok(2),
                frames_due: false,
            }
        ));
        assert!(matches!(
            out[4],
            Msg::TooBig {
                card_id: 3,
                kind: Kind::Video
            }
        ));
        assert_eq!(copies_left(&copies), 0);
    }

    #[test]
    fn a_video_cancelled_while_queued_has_no_frames_read() {
        let tmp = TempDir::new();
        let copies = tmp.0.join("voice_notes");
        let feed_rx = video_feed_of(&tmp.0.join("Downloads"), 1, &[]);
        let skip = Mutex::new(HashSet::new());
        let mut out = Vec::new();
        feed_loop(
            feed_rx,
            Some(&copies),
            &skip,
            |_| info(true),
            |_, _| panic!("a cancelled video's frames are not read"),
            |_, _| {
                // × while upstream decodes it.
                lock(&skip).insert(0);
                Ok(9)
            },
            |msg| out.push(msg),
        );
        assert_eq!(out.len(), 1);
        assert!(matches!(
            out[0],
            Msg::Queued {
                card_id: 0,
                result: Ok(9),
                frames_due: false,
            }
        ));
        assert_eq!(copies_left(&copies), 0);
    }

    #[test]
    fn listened_capture_is_fed_as_empty_ok() {
        let tmp = TempDir::new();
        let dir = tmp.0.join("voice_notes");
        let samples = vec![0.25f32; 16_000];
        let taken = listened_file(
            &dir,
            1_765_000_000_123,
            App::WhatsApp,
            Kind::Sticker,
            Heard::Wav(&samples),
        )
        .expect("written");
        // The feed, faked: what the module sends it.
        let (feed, fed) = mpsc::channel::<Feed>();
        feed.send((9, taken)).unwrap();
        drop(feed);
        let (card_id, taken) = fed.recv().unwrap();
        assert_eq!(card_id, 9);
        assert_eq!(taken.kind, Kind::Sticker);
        assert_eq!(taken.app, App::WhatsApp);
        assert!(empty_ok(taken.kind));
        assert!(!taken.too_big);
        assert_eq!(
            taken.path,
            dir.join("1765000000123").join("Sticker from WhatsApp.wav")
        );
        // A 16 kHz WAV of the capture, as upstream reads it back.
        let read = crate::audio_toolkit::read_wav_samples(&taken.path).unwrap();
        assert_eq!(read.len(), samples.len());
        assert!(taken.size > 32_000);

        let wav = Heard::Wav(&samples);
        let taken = listened_file(&dir, 5, App::Instagram, Kind::VoiceMessage, wav).unwrap();
        assert_eq!(file_name(&taken.path), "Voice message from Instagram.wav");

        // The browser's copy of an Instagram message: its bytes as they are, as an .m4a.
        let mp4 = Heard::Mp4(b"\0\0\0\x08ftyp");
        let taken = listened_file(&dir, 6, App::Instagram, Kind::VoiceMessage, mp4).unwrap();
        assert_eq!(file_name(&taken.path), "Voice message from Instagram.m4a");
        assert_eq!(std::fs::read(&taken.path).unwrap(), b"\0\0\0\x08ftyp");
        assert_eq!(taken.size, 8);
    }

    #[test]
    fn listened_wav_is_not_copied_again() {
        let tmp = TempDir::new();
        let dir = tmp.0.join("voice_notes");
        let (feed_tx, feed_rx) = mpsc::channel();
        let samples = vec![0.1f32; 3200];
        let wav = Heard::Wav(&samples);
        let first = listened_file(&dir, 1, App::WhatsApp, Kind::Sticker, wav).unwrap();
        let skipped = listened_file(&dir, 2, App::WhatsApp, Kind::Sticker, wav).unwrap();
        let first_path = first.path.clone();
        feed_tx.send((1, first)).unwrap();
        feed_tx.send((2, skipped)).unwrap();
        drop(feed_tx);
        let skip = Mutex::new(HashSet::from([2]));
        let mut submitted = Vec::new();
        let mut out = Vec::new();
        feed_loop(
            feed_rx,
            Some(&dir),
            &skip,
            |_| panic!("a listened WAV is never looked at as a video"),
            |_, _| panic!("a listened WAV has no frames to read"),
            |path: &Path, kind| {
                // The WAV's own path, still there while upstream decodes it.
                assert!(path.exists());
                submitted.push((path.to_path_buf(), kind, empty_ok(kind)));
                Ok(77)
            },
            |msg| out.push(msg),
        );
        assert_eq!(submitted, vec![(first_path, Kind::Sticker, true)]);
        assert!(matches!(
            out[0],
            Msg::Queued {
                card_id: 1,
                result: Ok(77),
                ..
            }
        ));
        assert!(matches!(out[1], Msg::Skipped { card_id: 2 }));
        // Both folders are gone: the one fed, and the one skipped.
        assert_eq!(copies_left(&dir), 0);
    }

    #[test]
    fn a_voice_note_is_never_looked_at_as_a_video() {
        let tmp = TempDir::new();
        let copies = tmp.0.join("voice_notes");
        let feed_rx = feed_of(&tmp.0.join("Downloads"), 2, &[]);
        let skip = Mutex::new(HashSet::new());
        let mut out = Vec::new();
        feed_loop(
            feed_rx,
            Some(&copies),
            &skip,
            |_| panic!("only a video is looked at"),
            |_, _| panic!("only a video has frames"),
            |_, kind| {
                assert_eq!(kind, Kind::VoiceNote);
                Ok(1)
            },
            |msg| out.push(msg),
        );
        assert_eq!(out.len(), 2);
    }

    /// A temp directory removed on drop.
    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            let nanos = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!("lv-feed-{}-{nanos}", std::process::id()));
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
    fn files_are_fed_in_order_one_at_a_time() {
        let tmp = TempDir::new();
        let downloads = tmp.0.join("Downloads");
        let copies = tmp.0.join("voice_notes");
        std::fs::create_dir_all(&downloads).unwrap();

        let (feed_tx, feed_rx) = mpsc::channel();
        for card_id in 0..20u64 {
            let path = downloads.join(format!("WhatsApp Ptt {card_id}.ogg"));
            std::fs::write(&path, card_id.to_le_bytes()).unwrap();
            let taken = Taken {
                path,
                size: 8,
                app: App::WhatsApp,
                kind: Kind::VoiceNote,
                created: SystemTime::now(),
                too_big: card_id == 5,
            };
            feed_tx.send((card_id, taken)).unwrap();
        }
        drop(feed_tx);

        let busy = AtomicBool::new(false);
        let skip = Mutex::new(HashSet::new());
        let mut submitted = Vec::new();
        let mut out = Vec::new();
        feed_loop(
            feed_rx,
            Some(&copies),
            &skip,
            |_| None,
            |_, _| Vec::new(),
            |copy: &Path, _| {
                assert!(!busy.swap(true, Ordering::SeqCst), "two files at once");
                // The neutral copy exists while upstream decodes it, under a neutral name.
                let bytes = std::fs::read(copy).unwrap();
                assert_eq!(
                    copy.file_name().unwrap().to_str().unwrap(),
                    "Voice note from WhatsApp.ogg"
                );
                std::thread::sleep(Duration::from_millis(1));
                let card_id = u64::from_le_bytes(bytes.try_into().unwrap());
                submitted.push(card_id);
                busy.store(false, Ordering::SeqCst);
                Ok(100 + card_id as i64)
            },
            |msg| out.push(msg),
        );

        let expected: Vec<u64> = (0..20).filter(|&c| c != 5).collect();
        assert_eq!(submitted, expected);
        assert_eq!(out.len(), 20);
        for (card_id, msg) in out.iter().enumerate() {
            let card_id = card_id as u64;
            match msg {
                Msg::TooBig { card_id: c, kind } => {
                    assert_eq!((*c, card_id, *kind), (5, 5, Kind::VoiceNote))
                }
                Msg::Queued {
                    card_id: c, result, ..
                } => {
                    assert_eq!(*c, card_id);
                    assert_eq!(*result, Ok(100 + card_id as i64));
                }
                _ => panic!("unexpected message for card {card_id}"),
            }
        }
        // Every copy's folder is gone once its file was handed over.
        let left = std::fs::read_dir(&copies)
            .map(|d| d.count())
            .unwrap_or_default();
        assert_eq!(left, 0);
        // The originals stay where they were.
        assert_eq!(std::fs::read_dir(&downloads).unwrap().count(), 20);
    }

    #[test]
    fn only_an_ended_job_tidies_and_only_with_text() {
        use TranscriptionJobStatus::{Failed, Finished, Queued, Running};
        let read = |text: &str| -> FinishedRead { Ok(Some((text.into(), "e.wav".into()))) };
        // Still queued or running: nothing yet.
        assert_eq!(job_end(&Queued, None), None);
        assert_eq!(job_end(&Running { percent: 40 }, None), None);
        // Finished with text: tidied, with History's WAV for the length.
        assert_eq!(
            job_end(&Finished, Some(&read("hola"))),
            Some((true, Some("e.wav".into())))
        );
        // Finished with empty or blank text (a cancel): no text.
        assert_eq!(
            job_end(&Finished, Some(&read(""))),
            Some((false, Some("e.wav".into())))
        );
        assert_eq!(
            job_end(
                &Finished,
                Some(&read(
                    "  
"
                ))
            ),
            Some((false, Some("e.wav".into())))
        );
        // The entry gone, unreadable, or not read: no text.
        assert_eq!(job_end(&Finished, Some(&Ok(None))), Some((false, None)));
        assert_eq!(job_end(&Finished, Some(&Err(()))), Some((false, None)));
        assert_eq!(job_end(&Finished, None), Some((false, None)));
        // Failed: no text.
        let failed = Failed { error: "x".into() };
        assert_eq!(job_end(&failed, None), Some((false, None)));
    }

    #[test]
    fn tip_goes_on_the_first_claimed_note_only() {
        let done = NoteState::Done;
        // The first note a press saved, done with text: it gets the tip.
        assert!(gets_tip(true, &done, false, false));
        // A second one while the first still shows it: no.
        assert!(!gets_tip(true, &done, false, true));
        // Once shown for good: never again.
        assert!(!gets_tip(true, &done, true, false));
        // A note the user saved by hand never gets it.
        assert!(!gets_tip(false, &done, false, false));
        // Only a note that ended with text.
        assert!(!gets_tip(true, &NoteState::Failed, false, false));
        assert!(!gets_tip(
            true,
            &NoteState::Transcribing { percent: 40 },
            false,
            false
        ));
        // Over a run of notes, only the first claimed one to finish carries it.
        let mut on_card = false;
        let tips: Vec<bool> = [(false, true), (true, false), (true, true), (true, true)]
            .iter()
            .map(|&(claimed, with_text)| {
                let state = if with_text {
                    done.clone()
                } else {
                    NoteState::Failed
                };
                let tip = gets_tip(claimed, &state, false, on_card);
                on_card |= tip;
                tip
            })
            .collect();
        assert_eq!(tips, vec![false, false, true, false]);
    }

    #[test]
    fn outside_press_closes_like_x_and_persists_tip() {
        let mut done = unclaimed_item(1, App::WhatsApp, Kind::VoiceNote, NoteState::Done);
        done.note.tip = true;
        let items = vec![
            done,
            unclaimed_item(2, App::Signal, Kind::VoiceNote, NoteState::Failed),
        ];
        // Every item finished: the press closes the card through ×'s close, which counts
        // the tip showing on it as seen for good.
        assert!(outside::closes_on_outside_press(
            items.iter().map(|item| &item.note)
        ));
        assert!(tip_showing(&items));
        // No tip showing: nothing to persist.
        assert!(!tip_showing(&items[1..]));
        // A tip on a note sent back to waiting is not showing, and the press leaves that
        // card alone.
        let mut waiting = unclaimed_item(3, App::WhatsApp, Kind::VoiceNote, NoteState::Waiting);
        waiting.note.tip = true;
        let items = vec![waiting];
        assert!(!tip_showing(&items));
        assert!(!outside::closes_on_outside_press(
            items.iter().map(|item| &item.note)
        ));
    }

    #[test]
    fn unclaimed_items_carry_no_tidy_record() {
        let item = unclaimed_item(7, App::WhatsApp, Kind::VoiceNote, NoteState::Waiting);
        assert!(item.saved.is_none());
        assert_eq!(item.note.id, 7);
        assert_eq!(item.note.length_secs, None);
    }

    #[test]
    fn a_claimed_file_is_remembered_as_taken() {
        let created = SystemTime::UNIX_EPOCH + Duration::from_secs(1_765_000_000);
        let taken = Taken {
            path: PathBuf::from("downloads").join("WhatsApp Ptt 1.ogg"),
            size: 41_000,
            app: App::WhatsApp,
            kind: Kind::VoiceNote,
            created,
            too_big: false,
        };
        let saved = claimed_file(Some(94), &taken);
        assert_eq!(saved.path, taken.path);
        assert_eq!(saved.size, 41_000);
        assert_eq!(saved.created, created);
        assert_eq!(saved.slider_secs, Some(94));
    }

    #[test]
    fn history_text_with_and_without_words() {
        assert_eq!(
            history_text("A dog barks twice.", "Hola, ¿qué tal?"),
            "A dog barks twice.\n\nHola, ¿qué tal?"
        );
        assert_eq!(history_text("A dog barks twice.", ""), "A dog barks twice.");
        assert_eq!(
            history_text("A dog barks twice.", " \n"),
            "A dog barks twice."
        );
    }

    /// A finished item of `kind` in `state`, with History entry 40 and two frames.
    fn finished_item(kind: Kind, state: NoteState, words: &str) -> Item {
        let mut item = unclaimed_item(5, App::WhatsApp, kind, state);
        item.entry = Some(40);
        item.note.text = Some(words.to_string());
        item.frames = vec![vec![1], vec![2]];
        item
    }

    #[test]
    fn a_description_waits_for_frames_still_being_read() {
        let mut item = finished_item(Kind::Video, NoteState::Done, "hola");
        item.frames.clear();
        // No frames coming: nothing is held.
        assert!(!held_for_frames(&mut item, Some("e.wav"), true));
        // The feed is reading them: the finished words hold the description, with History's
        // recording, until they come, and the card shows it on its way meanwhile, so a click
        // outside doesn't close the card.
        item.due = Due::Frames;
        assert!(held_for_frames(&mut item, Some("e.wav"), true));
        assert_eq!(item.due, Due::Held(Some("e.wav".into())));
        assert_eq!(item.note.describe, DescribeState::Describing);
        assert!(!outside::closes_on_outside_press([&item.note]));
        assert_eq!(
            frames_came(&mut item, vec![vec![7]]),
            Some(Some("e.wav".into()))
        );
        assert_eq!(item.frames, vec![vec![7]]);
        assert_eq!(item.due, Due::Nothing);
        // Its job is still to make.
        assert_eq!(item.note.describe, DescribeState::None);
        assert!(describe_job(&mut item, true, recording()).is_some());
        // Frames that come before the words are done are only kept.
        let mut item = finished_item(Kind::Video, NoteState::Done, "hola");
        item.due = Due::Frames;
        assert_eq!(frames_came(&mut item, vec![vec![8]]), None);
        assert_eq!(item.frames, vec![vec![8]]);
        assert!(!held_for_frames(&mut item, Some("e.wav"), true));
        // With descriptions off, nothing shows as on its way.
        let mut item = finished_item(Kind::Video, NoteState::Done, "hola");
        item.due = Due::Frames;
        assert!(held_for_frames(&mut item, Some("e.wav"), false));
        assert_eq!(item.note.describe, DescribeState::None);
        // A silent track ends with no sound: its frames alone are described, so it shows too.
        let mut item = finished_item(Kind::Video, NoteState::NoSound, "");
        item.due = Due::Frames;
        assert!(held_for_frames(&mut item, None, true));
        assert_eq!(item.note.describe, DescribeState::Describing);
        assert!(!outside::closes_on_outside_press([&item.note]));
        assert_eq!(frames_came(&mut item, vec![vec![9]]), Some(None));
        assert!(describe_job(&mut item, true, None).is_some());
        // Nor for a failed job, which gets no description.
        let mut item = finished_item(Kind::Video, NoteState::Failed, "");
        item.due = Due::Frames;
        assert!(held_for_frames(&mut item, None, true));
        assert_eq!(item.note.describe, DescribeState::None);
        assert!(outside::closes_on_outside_press([&item.note]));
    }

    fn recording() -> Option<(i64, PathBuf)> {
        Some((40, PathBuf::from("recordings").join("entry-40.wav")))
    }

    #[test]
    fn voice_notes_and_instagram_messages_are_never_described() {
        assert!(describes(Kind::Sticker, true));
        assert!(describes(Kind::Video, true));
        assert!(!describes(Kind::VoiceNote, true));
        assert!(!describes(Kind::VoiceMessage, true));
        for kind in [
            Kind::Sticker,
            Kind::Video,
            Kind::VoiceNote,
            Kind::VoiceMessage,
        ] {
            assert!(!describes(kind, false), "{kind:?} with the setting off");
        }
        for kind in [Kind::VoiceNote, Kind::VoiceMessage] {
            let mut item = finished_item(kind, NoteState::Done, "hola");
            assert!(describe_job(&mut item, true, recording()).is_none());
            assert_eq!(item.note.describe, DescribeState::None);
            assert_eq!(item.frames.len(), 2, "nothing taken");
        }
    }

    #[test]
    fn a_done_sticker_is_described_from_its_entry() {
        let mut item = finished_item(Kind::Sticker, NoteState::Done, "feliz cumpleaños");
        let job = describe_job(&mut item, true, recording()).expect("a job");
        assert_eq!(job.card_id, 5);
        assert_eq!(job.entry_id, Some(40));
        assert_eq!(job.wav, recording().map(|(_, wav)| wav));
        assert_eq!(job.words, "feliz cumpleaños");
        assert_eq!(job.frames, vec![vec![1], vec![2]]);
        assert_eq!(item.note.describe, DescribeState::Describing);
        assert!(item.frames.is_empty(), "the frames moved into the job");
        // Never twice: a retry from History that finishes again sends nothing.
        assert!(describe_job(&mut item, true, recording()).is_none());

        // With no words, still described: from its sound and frames.
        let mut wordless = finished_item(Kind::Video, NoteState::Done, "");
        let job = describe_job(&mut wordless, true, recording()).expect("a job");
        assert_eq!(job.words, "");

        // The setting off, a failed job, or an entry that couldn't be read: nothing.
        let mut off = finished_item(Kind::Sticker, NoteState::Done, "hola");
        assert!(describe_job(&mut off, false, recording()).is_none());
        let mut failed = finished_item(Kind::Sticker, NoteState::Failed, "");
        assert!(describe_job(&mut failed, true, recording()).is_none());
        let mut unread = finished_item(Kind::Sticker, NoteState::Done, "hola");
        assert!(describe_job(&mut unread, true, None).is_none());
        assert_eq!(unread.note.describe, DescribeState::None);
    }

    #[test]
    fn no_sound_video_is_described_without_history() {
        // No sound track: the feed's NoSound, no History entry.
        let mut item = unclaimed_item(6, App::Telegram, Kind::Video, NoteState::NoSound);
        item.frames = vec![vec![7]];
        let job = describe_job(&mut item, true, None).expect("a job");
        assert_eq!((job.entry_id, job.wav.as_ref()), (None, None));
        assert_eq!(job.words, "");
        assert_eq!(job.frames, vec![vec![7]]);
        assert_eq!(item.note.describe, DescribeState::Describing);
        // Its answer is shown, and written nowhere.
        let mut items = vec![item];
        assert_eq!(
            on_described(&mut items, 6, Ok("A beach at sunset.".into())),
            Described::Shown
        );
        assert_eq!(
            items[0].note.description.as_deref(),
            Some("A beach at sunset.")
        );
        assert_eq!(items[0].note.describe, DescribeState::None);

        // A silent sound track: its entry holds no sound worth keeping, so it isn't written
        // either, and the frames alone are sent.
        let mut silent = finished_item(Kind::Video, NoteState::NoSound, "");
        let job = describe_job(&mut silent, true, recording()).expect("a job");
        assert_eq!((job.entry_id, job.wav.as_ref()), (None, None));
        let mut items = vec![silent];
        assert_eq!(
            on_described(&mut items, 5, Ok("A beach at sunset.".into())),
            Described::Shown
        );

        // No frames either: nothing to describe it from.
        let mut bare = unclaimed_item(8, App::Telegram, Kind::Video, NoteState::NoSound);
        assert!(describe_job(&mut bare, true, None).is_none());
    }

    #[test]
    fn a_description_is_written_before_the_words() {
        let mut item = finished_item(Kind::Sticker, NoteState::Done, "feliz cumpleaños");
        item.note.describe = DescribeState::Describing;
        let mut items = vec![item];
        assert_eq!(
            on_described(&mut items, 5, Ok("Un gato canta.".into())),
            Described::Write {
                entry_id: 40,
                text: "Un gato canta.\n\nfeliz cumpleaños".into()
            }
        );
        assert_eq!(items[0].note.description.as_deref(), Some("Un gato canta."));
        assert_eq!(items[0].note.describe, DescribeState::None);
        // The words stay as they were on the card.
        assert_eq!(items[0].note.text.as_deref(), Some("feliz cumpleaños"));

        let mut wordless = finished_item(Kind::Sticker, NoteState::Done, "");
        wordless.note.describe = DescribeState::Describing;
        let mut items = vec![wordless];
        assert_eq!(
            on_described(&mut items, 5, Ok("Un gato canta.".into())),
            Described::Write {
                entry_id: 40,
                text: "Un gato canta.".into()
            }
        );
    }

    #[test]
    fn a_failed_description_keeps_the_words() {
        for error in [
            describe::DescribeError::NotDownloaded,
            describe::DescribeError::StartFailed,
            describe::DescribeError::Request,
            describe::DescribeError::Timeout,
        ] {
            let mut item = finished_item(Kind::Video, NoteState::Done, "nos vemos el jueves");
            item.note.describe = DescribeState::Describing;
            let mut items = vec![item];
            assert_eq!(on_described(&mut items, 5, Err(error)), Described::Shown);
            assert_eq!(items[0].note.describe, DescribeState::Failed);
            assert_eq!(items[0].note.description, None);
            assert_eq!(items[0].note.text.as_deref(), Some("nos vemos el jueves"));
        }
    }

    #[test]
    fn closed_item_ignores_its_late_description() {
        // × took every item off the card while the description was being written.
        let mut items: Vec<Item> = Vec::new();
        assert_eq!(
            on_described(&mut items, 5, Ok("Un gato canta.".into())),
            Described::Ignored
        );
        // Another item is on the card now: the answer isn't its.
        let mut other = finished_item(Kind::Sticker, NoteState::Done, "hola");
        other.note.id = 9;
        other.note.describe = DescribeState::Describing;
        let mut items = vec![other];
        assert_eq!(
            on_described(&mut items, 5, Ok("Un gato canta.".into())),
            Described::Ignored
        );
        assert_eq!(items[0].note.description, None);
        assert_eq!(items[0].note.describe, DescribeState::Describing);
        // An item that isn't waiting for one (a retry made it wait again) ignores it too.
        let mut waiting = finished_item(Kind::Sticker, NoteState::Waiting, "");
        waiting.note.describe = DescribeState::None;
        let mut items = vec![waiting];
        assert_eq!(
            on_described(&mut items, 5, Ok("Un gato canta.".into())),
            Described::Ignored
        );
        assert_eq!(items[0].note.description, None);
    }

    #[test]
    fn describing_counts_as_unfinished_but_its_file_is_not_waiting() {
        let mut item = finished_item(Kind::Sticker, NoteState::Done, "hola");
        assert!(!unfinished(&item.note));
        item.note.describe = DescribeState::Describing;
        assert!(unfinished(&item.note));
        // × deletes its entry only without words (delete_on_cancel), and never asks the feed.
        assert!(!waits_for_feed(&item));
        let mut silent = unclaimed_item(6, App::Telegram, Kind::Video, NoteState::NoSound);
        silent.note.describe = DescribeState::Describing;
        assert!(unfinished(&silent.note));
        assert!(!waits_for_feed(&silent));
        // A file still waiting for the feed.
        let waiting = unclaimed_item(7, App::WhatsApp, Kind::VoiceNote, NoteState::Waiting);
        assert!(unfinished(&waiting.note));
        assert!(waits_for_feed(&waiting));
    }
}
