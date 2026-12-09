//! The read-aloud action: a tap of the `read_aloud` shortcut (Alt+Win on
//! Windows) reads the selected text aloud, and another tap stops it.
//!
//! The tap fires on release, so the shortcut's keys are up when the
//! selection is read, and not at all if another key went down while it was
//! held (Win+Alt+R is the Game Bar's, not ours). On the tap a thread of its
//! own captures the selection (`selection::capture_selection`, up to about
//! 300 ms), loads the engine if it isn't yet and starts a [`ReadAloud`] on
//! the output device; nothing blocks the hotkey or main thread. A watcher
//! thread waits for the read to end, then hides the overlay and reports a
//! failure as a notice. A dictation or the cancel shortcut stops the read.
//!
//! On Windows with the shortcut bound, the voice (the four
//! [`super::ASSETS`], about 394 MB) downloads in the background at app start
//! if it is missing, never on the dictation path, and the engine preloads
//! once it is there and speech-to-text has loaded; it stops again after
//! `model_unload_timeout` idle. See `docs/architecture.md` ("Read aloud").

use super::{ReadAloud, ReadError, Synth, TtsEngine, TtsError, ASSETS, STOP_FADE};
use crate::assets::{self, AssetState};
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use crate::selection::Selection;
use log::{debug, info, warn};
use rodio::MixerDeviceSink;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tts_rs::engines::kokoro::gpu::{pick_adapter, Adapter};

/// The shortcut binding's id.
pub const BINDING: &str = "read_aloud";

/// Retries inside one voice download, and the first pause between them.
const DOWNLOAD_RETRIES: u32 = 2;
const DOWNLOAD_BACKOFF: Duration = Duration::from_secs(2);
/// After a failed voice download, a tap starts another one only after this
/// long, so an offline machine isn't told so on every tap.
const DOWNLOAD_RETRY_AFTER: Duration = Duration::from_secs(10 * 60);

/// Why there is nothing to read; the overlay says so for a moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HintKind {
    /// Nothing is selected: "Select some text first".
    Empty,
    /// The selection can't be read here: "Couldn't read the selection here".
    Unsupported,
    /// The voice isn't downloaded yet: "Voice is still downloading".
    Downloading,
}

impl HintKind {
    /// The overlay's name for it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Unsupported => "unsupported",
            Self::Downloading => "downloading",
        }
    }
}

/// What a tap does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadAloudStep {
    Stop,
    Start(String),
    Hint(HintKind),
}

/// What a tap does: stop the read that is playing; else, without the voice,
/// say it is still downloading; else read the selected text, or say why
/// there is none.
pub fn read_aloud_decision(playing: bool, assets_ready: bool, sel: &Selection) -> ReadAloudStep {
    if playing {
        return ReadAloudStep::Stop;
    }
    if !assets_ready {
        return ReadAloudStep::Hint(HintKind::Downloading);
    }
    match sel {
        Selection::Text(text) => ReadAloudStep::Start(text.clone()),
        Selection::Empty => ReadAloudStep::Hint(HintKind::Empty),
        Selection::Unsupported => ReadAloudStep::Hint(HintKind::Unsupported),
    }
}

/// A press and release of the shortcut. It fires on release unless another
/// key went down while it was held: then the user was typing a chord.
#[derive(Debug, Default)]
struct Tap {
    held: bool,
    spoiled: bool,
}

impl Tap {
    fn press(&mut self) {
        // A repeated press (key repeat) keeps the tap as it is.
        if !self.held {
            self.held = true;
            self.spoiled = false;
        }
    }

    fn other_key(&mut self) {
        if self.held {
            self.spoiled = true;
        }
    }

    /// Whether the tap fires.
    fn release(&mut self) -> bool {
        let fire = self.held && !self.spoiled;
        *self = Self::default();
        fire
    }
}

/// The notice for a read that ended with `error`; none for a stop or the
/// app's exit.
fn notice_for(error: &ReadError) -> Option<NoticeCode> {
    match error {
        ReadError::Synthesis(e) => notice_for_engine(e),
        ReadError::OutputStopped => Some(NoticeCode::ReadAloudNoOutput),
        ReadError::Start(_) => Some(NoticeCode::ReadAloudFailed),
    }
}

/// The notice for an engine error, loading or reading; none for a stop, the
/// app's exit, or a missing voice (the tap shows a hint for that).
fn notice_for_engine(error: &TtsError) -> Option<NoticeCode> {
    match error {
        TtsError::WorkerCrashed(_) => Some(NoticeCode::ReadAloudStopped),
        TtsError::Load(_) | TtsError::Busy(_) | TtsError::Synthesis(_) => {
            Some(NoticeCode::ReadAloudFailed)
        }
        TtsError::Missing(_) | TtsError::Cancelled | TtsError::ShuttingDown => None,
    }
}

/// What the cancel shortcut (Esc) stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelTarget {
    /// The recording: the full cancel (`utils::cancel_current_operation`).
    Dictation,
    /// Only the read; a dictation still transcribing goes on.
    Read,
    Nothing,
}

/// What Esc stops: a recording gets the full cancel, as upstream; else a
/// read is stopped alone.
pub fn cancel_target(recording: bool, reading: bool) -> CancelTarget {
    if recording {
        CancelTarget::Dictation
    } else if reading {
        CancelTarget::Read
    } else {
        CancelTarget::Nothing
    }
}

/// Whether Esc stops a read: one is `playing`, or a tap is still capturing
/// the selection or loading the engine (`tap_pending`).
fn esc_stops_read(playing: bool, tap_pending: bool) -> bool {
    playing || tap_pending
}

/// Whether read aloud needs the cancel shortcut registered: a read's session
/// exists or a tap is still capturing or loading.
fn esc_wanted(session: bool, tap_pending: bool) -> bool {
    session || tap_pending
}

/// Whether a tap taken at `tap_epoch` may put its state on the overlay: not
/// once a dictation or a cancel has come since (the epoch moved), and not
/// over a dictation's overlay.
fn may_show(tap_epoch: u64, epoch_now: u64, dictation_showing: bool) -> bool {
    tap_epoch == epoch_now && !dictation_showing
}

/// The preload waits for the first speech-to-text load, or this long after
/// the start, whichever comes first, so the two loads don't compete.
const PRELOAD_AFTER: Duration = Duration::from_secs(30);

/// Whether read aloud's voice is wanted at all: the selection is read only
/// on Windows, and an unbound shortcut never reads.
fn wants_voice(windows: bool, binding: &str) -> bool {
    windows && !binding.trim().is_empty()
}

/// Whether the engine's preload may start now.
fn preload_may_start(stt_loaded: bool, since_start: Duration) -> bool {
    stt_loaded || since_start >= PRELOAD_AFTER
}

/// Whether to tell the user that read aloud runs on the CPU: once per app
/// session, after a move off a GPU that crashed, or when it started on the
/// CPU although this machine has a discrete GPU.
fn cpu_notice_due(on_cpu: bool, crashed_off_gpu: bool, discrete_gpu: bool, reported: bool) -> bool {
    !reported && on_cpu && (crashed_off_gpu || discrete_gpu)
}

/// Whether any adapter is a GPU Kokoro could use (by tts-rs's own rule,
/// whichever adapter DXGI lists first).
fn has_discrete_gpu(adapters: &[Adapter]) -> bool {
    adapters
        .iter()
        .any(|adapter| pick_adapter(std::slice::from_ref(adapter)).is_ok())
}

/// Whether the idle engine should be stopped: as cleanup's server, after
/// `model_unload_timeout` and no sooner than a minute, never while in use.
fn should_unload(idle: Duration, in_use: bool, timeout_secs: Option<u64>) -> bool {
    crate::cleanup::should_stop(idle, usize::from(in_use), timeout_secs)
}

/// A laptop's discrete GPU powers itself off (D3, read from the device's
/// power data) once no app has used it for a while: here 10 to 65 s, less
/// when nothing else draws on it. The next chunk then takes about 1.5 s
/// instead of 0.27 s (`docs/benchmarks/tts.md`, "GPU idle"). So while the
/// engine is loaded on the GPU, a tiny synthesis runs every [`PING_AFTER`]
/// of idle, for [`KEEP_AWAKE`] after the last read.
const PING_AFTER: Duration = Duration::from_secs(5);
/// How long after the last read (or load) the GPU is kept awake: as long as
/// the default `model_unload_timeout` keeps the engine. Past it the GPU may
/// sleep, and save its power, until the next read.
const KEEP_AWAKE: Duration = Duration::from_secs(5 * 60);
/// How often the idle thread looks for a due keep-awake synthesis.
const PING_CHECK: Duration = Duration::from_secs(1);
/// What the keep-awake synthesis speaks (nothing plays it).
const PING_TEXT: &str = "Hi.";

/// Whether to run a keep-awake synthesis now: on the GPU, not during a read,
/// idle past [`PING_AFTER`] since the last use and the last ping, and within
/// [`KEEP_AWAKE`] of the last use.
fn should_ping(
    on_gpu: bool,
    in_use: bool,
    since_used: Duration,
    since_ping: Option<Duration>,
) -> bool {
    on_gpu
        && !in_use
        && since_used >= PING_AFTER
        && since_used < KEEP_AWAKE
        && since_ping.is_none_or(|since| since >= PING_AFTER)
}

/// Whether to start downloading the voice now. One onboarding `asked` for
/// starts even right after a failure: the user is waiting for it.
fn should_download(
    ready: bool,
    downloading: bool,
    since_failure: Option<Duration>,
    asked: bool,
) -> bool {
    !ready
        && !downloading
        && (asked || since_failure.is_none_or(|since| since >= DOWNLOAD_RETRY_AFTER))
}

/// Whether the voice download raises its notice: not during onboarding,
/// whose read-aloud screen shows the download inline.
fn announces_download(onboarding_completed: bool) -> bool {
    onboarding_completed
}

/// Where the voice download stands, for onboarding's inline progress. Sent
/// as the `voice-assets-progress` event while it runs and when it ends, and
/// returned by [`start_voice_assets_download`]. Sizes are in bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct VoiceAssetsProgress {
    pub state: VoiceAssetsState,
    pub downloaded: u64,
    pub total: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum VoiceAssetsState {
    Downloading,
    Ready,
    Failed,
    /// Read aloud can't be used here (not Windows, or no shortcut), so the
    /// voice isn't fetched.
    Unneeded,
}

/// The progress to report now: ready, the running download's `(done,
/// total)`, or a download that starts now with `missing` bytes to fetch.
fn progress_now(ready: bool, running: Option<(u64, u64)>, missing: u64) -> VoiceAssetsProgress {
    let (state, downloaded, total) = match (ready, running) {
        (true, _) => (VoiceAssetsState::Ready, 0, 0),
        (false, Some((done, total))) => (VoiceAssetsState::Downloading, done, total),
        (false, None) => (VoiceAssetsState::Downloading, 0, missing),
    };
    VoiceAssetsProgress {
        state,
        downloaded,
        total,
    }
}

/// Onboarding's ask for the voice: where it stands, and whether to start the
/// download now. Not where read aloud can't be used (`wanted` false: not
/// Windows, or no shortcut).
fn onboarding_download(
    wanted: bool,
    ready: bool,
    running: Option<(u64, u64)>,
    missing: u64,
) -> (VoiceAssetsProgress, bool) {
    if !wanted {
        let none = VoiceAssetsProgress {
            state: VoiceAssetsState::Unneeded,
            downloaded: 0,
            total: 0,
        };
        return (none, false);
    }
    let start = !ready && running.is_none();
    (progress_now(ready, running, missing), start)
}

/// Whole percent done; progress is sent when it changes.
pub(crate) fn percent(done: u64, total: u64) -> u64 {
    (done.min(total) * 100).checked_div(total).unwrap_or(0)
}

/// A read began: sent as `read-aloud-started` once its session is set up,
/// so onboarding's Try read knows the shortcut worked.
#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ReadAloudStarted {
    /// Characters in the text being read.
    pub chars: u32,
}

/// One read: the player and the output stream it plays through, which must
/// live as long as the read.
struct Session {
    id: u64,
    read: Arc<ReadAloud>,
    _output: MixerDeviceSink,
}

/// Read aloud's managed state.
#[derive(Default)]
pub struct TtsState {
    /// The warm engine; dropped (its worker stopped) after it idles for
    /// `model_unload_timeout`, and loaded again by the next tap.
    engine: Mutex<Option<Arc<TtsEngine>>>,
    /// When the engine was last loaded or used.
    last_used: Mutex<Option<Instant>>,
    /// When the last keep-awake synthesis ran ([`should_ping`]).
    last_ping: Mutex<Option<Instant>>,
    /// Held while the engine loads, so it loads once.
    loading: Mutex<()>,
    /// The GPU crashed an engine off it this session: reloads use the CPU.
    gpu_off: AtomicBool,
    /// `ReadAloudOnCpu` was raised this session.
    cpu_reported: AtomicBool,
    /// Whether this machine has a GPU Kokoro could use (asked once).
    discrete_gpu: OnceLock<bool>,
    session: Mutex<Option<Session>>,
    tap: Mutex<Tap>,
    /// Held while a tap is handled, so taps take turns.
    turn: Mutex<()>,
    /// Bumped by [`stop_for_other`]: a tap still capturing or loading then
    /// starts nothing.
    epoch: AtomicU64,
    /// A tap is capturing the selection or loading the engine
    /// ([`PendingTap`]): Esc is registered for it.
    tap_pending: AtomicBool,
    next_id: AtomicU64,
    downloading: AtomicBool,
    /// The running download's `(done, total)` bytes, over all the assets.
    progress: Mutex<(u64, u64)>,
    download_failed_at: Mutex<Option<Instant>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl TtsState {
    /// Claims the voice download (single flight) and resets its progress
    /// under the progress lock, so a reader never sees the last download's
    /// bytes as this one's. False if one is running.
    fn claim_download(&self, total: u64) -> bool {
        let mut progress = lock(&self.progress);
        if self.downloading.swap(true, Ordering::SeqCst) {
            return false;
        }
        *progress = (0, total);
        true
    }

    /// The running download's `(done, total)` bytes, if one runs.
    fn running_progress(&self) -> Option<(u64, u64)> {
        let progress = lock(&self.progress);
        self.downloading.load(Ordering::SeqCst).then(|| *progress)
    }

    fn is_playing(&self) -> bool {
        lock(&self.session)
            .as_ref()
            .is_some_and(|session| session.read.is_playing())
    }

    /// The engine, loading it first if needed (seconds: call off the main
    /// and hotkey threads); at below-normal priority if `background`.
    fn engine(&self, app: &AppHandle, background: bool) -> Result<Arc<TtsEngine>, TtsError> {
        let _loading = lock(&self.loading);
        *lock(&self.last_used) = Some(Instant::now());
        if let Some(engine) = lock(&self.engine).as_ref() {
            return Ok(Arc::clone(engine));
        }
        let started = Instant::now();
        let prefer_gpu = !self.gpu_off.load(Ordering::SeqCst);
        let engine = Arc::new(TtsEngine::load(app, prefer_gpu, background)?);
        info!(
            "[read-aloud] engine loaded on the {:?} in {} ms",
            engine.device(),
            started.elapsed().as_millis()
        );
        *lock(&self.engine) = Some(Arc::clone(&engine));
        *lock(&self.last_used) = Some(Instant::now());
        Ok(engine)
    }

    /// How long the engine has been idle.
    fn idle(&self) -> Duration {
        lock(&self.last_used).map_or(Duration::ZERO, |at| at.elapsed())
    }

    /// Read `id` ended: restarts the engine's idle time, then takes the
    /// session if it is still the current one. Both under the session lock,
    /// so the idle check sees either the read or its fresh end, never a
    /// long read's stale start.
    fn read_ended(&self, id: u64) -> Option<Session> {
        let mut session = lock(&self.session);
        *lock(&self.last_used) = Some(Instant::now());
        match session.as_ref() {
            Some(current) if current.id == id => session.take(),
            _ => None,
        }
    }

    /// Stops the engine if it has idled long enough (see [`should_unload`]).
    /// A tap in progress keeps it, as does a read.
    fn unload_if_idle(&self, timeout_secs: Option<u64>) {
        let Ok(_turn) = self.turn.try_lock() else {
            return;
        };
        let _loading = lock(&self.loading);
        let in_use = lock(&self.session).is_some();
        let idle = self.idle();
        if !should_unload(idle, in_use, timeout_secs) {
            return;
        }
        let Some(engine) = lock(&self.engine).take() else {
            return;
        };
        if engine.gpu_disabled() {
            self.gpu_off.store(true, Ordering::SeqCst);
        }
        info!(
            "[read-aloud] stopping the engine after {} s idle",
            idle.as_secs()
        );
        // The worker stops when the last reference goes.
        drop(engine);
    }

    /// Runs a keep-awake synthesis if one is due ([`should_ping`]). Not while
    /// a tap is handled; a tap that comes during one captures meanwhile and
    /// waits at most the rest of it (tens of ms) for the engine.
    fn ping_if_due(&self) {
        let engine = {
            let Ok(_turn) = self.turn.try_lock() else {
                return;
            };
            let Some(engine) = lock(&self.engine).clone() else {
                return;
            };
            let in_use = lock(&self.session).is_some();
            let since_ping = lock(&self.last_ping).map(|at| at.elapsed());
            let on_gpu = engine.device() == super::Device::Gpu;
            if !should_ping(on_gpu, in_use, self.idle(), since_ping) {
                return;
            }
            *lock(&self.last_ping) = Some(Instant::now());
            engine
        };
        let started = Instant::now();
        match engine.synthesize(PING_TEXT, crate::tts::WARM_VOICES[0], 1.0) {
            Ok(_) => debug!(
                "[read-aloud] kept the GPU awake ({} ms)",
                started.elapsed().as_millis()
            ),
            Err(e) => debug!("[read-aloud] keep-awake synthesis failed: {e}"),
        }
    }

    /// Whether this machine has a GPU Kokoro could use.
    fn discrete_gpu(&self) -> bool {
        *self.discrete_gpu.get_or_init(|| {
            match tts_rs::engines::kokoro::gpu::high_performance_adapters() {
                Ok(adapters) => has_discrete_gpu(&adapters),
                Err(e) => {
                    debug!("[read-aloud] no adapter list: {e}");
                    false
                }
            }
        })
    }
}

fn state(app: &AppHandle) -> Option<tauri::State<'_, TtsState>> {
    app.try_state::<TtsState>()
}

fn assets_ready(app: &AppHandle) -> bool {
    ASSETS
        .iter()
        .all(|asset| matches!(assets::state(app, asset), AssetState::Ready(_)))
}

/// The shortcut went down.
pub fn on_press(app: &AppHandle) {
    if let Some(state) = state(app) {
        lock(&state.tap).press();
    }
}

/// Another key went down while the shortcut was held: no read on release.
pub fn on_other_key(app: &AppHandle) {
    if let Some(state) = state(app) {
        debug!("[read-aloud] another key went down during the hold; no read");
        lock(&state.tap).other_key();
    }
}

/// The shortcut came up: handle the tap on a thread of its own.
pub fn on_release(app: &AppHandle) {
    let released_at = Instant::now();
    let Some(state) = state(app) else { return };
    if !lock(&state.tap).release() {
        return;
    }
    if dictation_recording(app) {
        info!("[read-aloud] ignored: a dictation is recording");
        return;
    }
    let app = app.clone();
    let spawned = thread::Builder::new()
        .name("read-aloud-tap".into())
        .spawn(move || handle_tap(&app, released_at));
    if let Err(e) = spawned {
        warn!("[read-aloud] could not handle the tap: {e}");
    }
}

/// Whether a dictation is recording.
fn dictation_recording(app: &AppHandle) -> bool {
    app.try_state::<Arc<crate::managers::audio::AudioRecordingManager>>()
        .is_some_and(|recorder| recorder.is_recording())
}

/// Whether a read is playing, or a tap is still capturing or loading (the
/// cancel shortcut then stops it).
pub fn is_reading(app: &AppHandle) -> bool {
    state(app).is_some_and(|state| {
        esc_stops_read(state.is_playing(), state.tap_pending.load(Ordering::SeqCst))
    })
}

/// A tap capturing the selection or loading the engine, before its read has
/// a session: Esc is registered from its start, so a cold load (up to about
/// 25 s) can be cancelled like a read. Dropped when the tap ends; Esc is
/// then given up unless a read's session holds it.
struct PendingTap<'a> {
    app: &'a AppHandle,
    state: &'a TtsState,
}

impl<'a> PendingTap<'a> {
    fn begin(app: &'a AppHandle, state: &'a TtsState) -> Self {
        state.tap_pending.store(true, Ordering::SeqCst);
        crate::shortcut::set_cancel_for_reading(app, true);
        Self { app, state }
    }
}

impl Drop for PendingTap<'_> {
    fn drop(&mut self) {
        // Under the session lock, as every other change of the cancel
        // shortcut for reading.
        let session = lock(&self.state.session);
        self.state.tap_pending.store(false, Ordering::SeqCst);
        if !esc_wanted(session.is_some(), false) {
            crate::shortcut::set_cancel_for_reading(self.app, false);
        }
    }
}

/// Stops a read for a dictation or the cancel shortcut, which own the
/// overlay from now on, and keeps a tap still capturing or loading from
/// starting one. Returns at once.
pub fn stop_for_other(app: &AppHandle) {
    let Some(state) = state(app) else { return };
    let taken = {
        let mut session = lock(&state.session);
        state.epoch.fetch_add(1, Ordering::SeqCst);
        let taken = session.take();
        // A pending tap is cancelled by the new epoch: it needs no Esc
        // either, even while its engine still loads.
        if esc_wanted(taken.is_some(), state.tap_pending.load(Ordering::SeqCst)) {
            crate::shortcut::set_cancel_for_reading(app, false);
        }
        taken
    };
    let Some(session) = taken else { return };
    let was_playing = session.read.is_playing();
    session.read.stop();
    if was_playing {
        info!("[read-aloud] stopped for a dictation or a cancel");
    }
    // Let the stop fade play out before the output stream closes.
    thread::spawn(move || {
        thread::sleep(STOP_FADE * 3);
        drop(session);
    });
}

/// The user stopped the read (Esc, or the overlay's stop button): stop it
/// and hide its overlay state, touching nothing else.
pub fn stop_by_user(app: &AppHandle) {
    info!("[read-aloud] stopped by the user");
    stop_for_other(app);
    hide(app);
}

/// The overlay's stop button while reading.
#[tauri::command]
#[specta::specta]
pub fn stop_read_aloud(app: AppHandle) {
    stop_by_user(&app);
}

fn handle_tap(app: &AppHandle, released_at: Instant) {
    let Some(state) = state(app) else { return };
    let _turn = lock(&state.turn);
    let epoch = state.epoch.load(Ordering::SeqCst);
    let playing = state.is_playing();
    let ready = assets_ready(app);
    // Esc can stop this tap from its capture on, not only once it plays.
    let _pending = (!playing && ready).then(|| PendingTap::begin(app, &state));
    // A read may follow: open the output device (tens of ms) while the
    // selection is captured. Unused, it closes on its own thread.
    let output = (!playing && ready).then(|| {
        let app = app.clone();
        thread::spawn(move || crate::audio_feedback::open_output_sink(&app))
    });
    let selection = if playing || !ready {
        Selection::Empty
    } else {
        // Asked right before Ctrl+C: a dictation that started recording or
        // a cancel since the tap gets no keys under its feet.
        crate::selection::capture_selection(app, || {
            state.epoch.load(Ordering::SeqCst) == epoch && !dictation_recording(app)
        })
    };
    if !playing && ready {
        debug!(
            "[read-aloud] selection captured {} ms after the release",
            released_at.elapsed().as_millis()
        );
    }
    match read_aloud_decision(playing, ready, &selection) {
        ReadAloudStep::Stop => {
            info!("[read-aloud] stopped by the shortcut");
            if let Some(session) = lock(&state.session).as_ref() {
                session.read.stop();
            }
        }
        ReadAloudStep::Hint(kind) => {
            info!("[read-aloud] nothing to read: {}", kind.as_str());
            if kind == HintKind::Downloading {
                download_if_wanted(app);
            }
            show_if_ours(app, &state, epoch, |app| show_hint(app, kind));
        }
        ReadAloudStep::Start(text) => {
            let output = match output.map(|opening| opening.join()) {
                Some(Ok(opened)) => opened,
                Some(Err(_)) => Err("opening the output device panicked".to_string()),
                None => crate::audio_feedback::open_output_sink(app),
            };
            start(app, &state, text, output, released_at, epoch)
        }
    }
}

/// An output stream and the player on it, or why there is none.
type Output = Result<(MixerDeviceSink, rodio::Player), String>;

fn start(
    app: &AppHandle,
    state: &TtsState,
    text: String,
    output: Output,
    released_at: Instant,
    epoch: u64,
) {
    // The previous read has ended (or this would be a stop); end it for good.
    let old = {
        let mut session = lock(&state.session);
        let old = session.take();
        // This tap is pending, so Esc stays for it.
        if old.is_some() && !esc_wanted(false, state.tap_pending.load(Ordering::SeqCst)) {
            crate::shortcut::set_cancel_for_reading(app, false);
        }
        old
    };
    if let Some(old) = old {
        old.read.stop();
    }
    // A dictation or a cancel since the tap owns the overlay from then on.
    let still_ours = || state.epoch.load(Ordering::SeqCst) == epoch;
    show_if_ours(app, state, epoch, show_reading);
    let engine = match state.engine(app, false) {
        Ok(engine) => engine,
        Err(e) => {
            warn!("[read-aloud] the engine did not load: {e}");
            hide(app);
            if let TtsError::Missing(_) = e {
                show_if_ours(app, state, epoch, |app| {
                    show_hint(app, HintKind::Downloading)
                });
            }
            if let Some(code) = notice_for_engine(&e) {
                raise(app, code, e.to_string());
            }
            return;
        }
    };
    let (output, player) = match output {
        Ok(sink) => sink,
        Err(e) => {
            warn!("[read-aloud] no audio output: {e}");
            hide(app);
            raise(app, NoticeCode::ReadAloudNoOutput, e);
            return;
        }
    };
    debug!(
        "[read-aloud] engine and output ready {} ms after the release",
        released_at.elapsed().as_millis()
    );
    let speed = crate::settings::get_settings(app).read_aloud_speed();
    let chars = u32::try_from(text.chars().count()).unwrap_or(u32::MAX);
    let id = state.next_id.fetch_add(1, Ordering::SeqCst);
    // This read is the source's next success: clear before it can fail, so
    // any notice from now on is about it.
    notices::clear(app, NoticeSource::ReadAloud);
    let read = {
        // Checked under the lock `stop_for_other` bumps the epoch under, so
        // a dictation's start can't slip between the check and the read.
        let mut session = lock(&state.session);
        if !still_ours() {
            info!("[read-aloud] not started: a dictation or a cancel came first");
            drop(session);
            // Only if our state is still what the overlay shows.
            hide(app);
            return;
        }
        let read = Arc::new(ReadAloud::start(
            Arc::clone(&engine) as Arc<dyn Synth>,
            player,
            text,
            speed,
        ));
        *session = Some(Session {
            id,
            read: Arc::clone(&read),
            _output: output,
        });
        // The cancel shortcut follows the session, under its lock.
        crate::shortcut::set_cancel_for_reading(app, true);
        read
    };
    if let Err(e) = (ReadAloudStarted { chars }).emit(app) {
        debug!("[read-aloud] could not send the start: {e}");
    }

    let app = app.clone();
    let spawned = thread::Builder::new()
        .name("read-aloud-end".into())
        .spawn(move || watch(&app, id, &read, &engine, released_at));
    if let Err(e) = spawned {
        warn!("[read-aloud] could not watch the read: {e}");
    }
}

/// Waits for read `id` to end, then cleans up after it and reports how it
/// ended.
fn watch(app: &AppHandle, id: u64, read: &ReadAloud, engine: &TtsEngine, released_at: Instant) {
    let result = read.wait();
    match read.first_audio() {
        Some(at) => info!(
            "[read-aloud] first audio {} ms after the shortcut's release",
            at.saturating_duration_since(released_at).as_millis()
        ),
        None => debug!("[read-aloud] ended before any audio"),
    }
    let Some(state) = state(app) else { return };
    let mine = state.read_ended(id);
    // Unless a new tap is capturing or loading, which keeps Esc.
    if mine.is_some() && !esc_wanted(false, state.tap_pending.load(Ordering::SeqCst)) {
        crate::shortcut::set_cancel_for_reading(app, false);
    }
    // Taken by a dictation or a newer read otherwise, which then own the
    // overlay and the cancel shortcut.
    if let Some(session) = mine {
        thread::sleep(STOP_FADE * 3);
        drop(session);
        hide(app);
    }
    match &result {
        Ok(()) => info!("[read-aloud] read ended"),
        Err(e) => {
            warn!("[read-aloud] read ended early: {e}");
            if let Some(code) = notice_for(e) {
                raise(app, code, e.to_string());
            }
        }
    }
    report_cpu(app, &state, engine);
}

/// Raises `ReadAloudOnCpu` once per app session if `engine` runs on the
/// CPU where a GPU could have served ([`cpu_notice_due`]), with the reason.
fn report_cpu(app: &AppHandle, state: &TtsState, engine: &TtsEngine) {
    let crashed = engine.take_cpu_fallback();
    if crashed {
        state.gpu_off.store(true, Ordering::SeqCst);
    }
    let on_cpu = crashed || engine.device() == super::Device::Cpu;
    if !on_cpu || state.cpu_reported.load(Ordering::SeqCst) {
        return;
    }
    // The adapter list is read only now that it matters.
    let discrete_gpu = crashed || state.discrete_gpu();
    if cpu_notice_due(on_cpu, crashed, discrete_gpu, false)
        && !state.cpu_reported.swap(true, Ordering::SeqCst)
    {
        let reason = if crashed {
            "the worker crashed on the GPU twice".to_string()
        } else {
            engine
                .cpu_reason()
                .unwrap_or("the GPU was not used")
                .to_string()
        };
        warn!("[read-aloud] runs on the CPU: {reason}");
        raise(app, NoticeCode::ReadAloudOnCpu, reason);
    }
}

fn raise(app: &AppHandle, code: NoticeCode, detail: String) {
    let detail = (!detail.is_empty()).then_some(detail);
    notices::raise(
        app,
        Notice::new(code, NoticeSource::ReadAloud).with_detail(detail),
    );
}

/// Runs `show` if the tap taken at `epoch` may still use the overlay
/// ([`may_show`]). Under the session lock, which [`stop_for_other`] bumps
/// the epoch under: a dictation starting now stops the read first and
/// queues its own overlay after ours, so it ends up on top.
fn show_if_ours(app: &AppHandle, state: &TtsState, epoch: u64, show: impl FnOnce(&AppHandle)) {
    let _session = lock(&state.session);
    let now = state.epoch.load(Ordering::SeqCst);
    // A dictation still transcribing keeps the overlay (it would hide ours
    // when it ends); the read plays all the same.
    if may_show(epoch, now, crate::overlay::is_session_showing()) {
        show(app);
    } else {
        debug!("[read-aloud] the overlay belongs to a dictation; not shown");
    }
}

/// Shows the reading state on the overlay (through [`show_if_ours`]).
fn show_reading(app: &AppHandle) {
    crate::overlay::show_reading_overlay(app);
}

/// Shows `kind` on the overlay for a moment (through [`show_if_ours`]).
fn show_hint(app: &AppHandle, kind: HintKind) {
    crate::overlay::show_overlay_hint(app, kind.as_str());
}

/// Hides the reading state, unless something newer is on the overlay.
fn hide(app: &AppHandle) {
    crate::overlay::hide_reading_overlay(app);
}

/// Whether the voice is wanted with the current settings ([`wants_voice`]).
fn voice_wanted(app: &AppHandle) -> bool {
    let settings = crate::settings::get_settings(app);
    let binding = settings
        .bindings
        .get(BINDING)
        .map_or("", |binding| binding.current_binding.as_str());
    wants_voice(cfg!(windows), binding)
}

/// At app start, if read aloud can be used (Windows, a bound shortcut):
/// download the voice if it is missing, then preload the engine once
/// speech-to-text has loaded (or after [`PRELOAD_AFTER`]), all in the
/// background; and stop the engine whenever it idles too long.
pub fn on_app_start(app: &AppHandle) {
    if state(app).is_none() || !cfg!(windows) {
        return;
    }
    // Also with no shortcut yet: one bound later loads the engine on its
    // first tap, and that engine should stop when idle too.
    let watcher = app.clone();
    let spawned = thread::Builder::new()
        .name("read-aloud-idle".into())
        .spawn(move || watch_idle(&watcher));
    if let Err(e) = spawned {
        warn!("[read-aloud] could not watch the engine's idle time: {e}");
    }
    if !voice_wanted(app) {
        info!("[read-aloud] no shortcut: the voice is neither downloaded nor loaded");
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let started = Instant::now();
        if !assets_ready(&app) && !download(&app, false).await {
            return;
        }
        preload_in_turn(&app, started).await;
    });
}

/// Preloads the engine once speech-to-text has loaded (or [`PRELOAD_AFTER`]
/// from `started`), so the two loads don't compete; not if the shortcut was
/// unbound meanwhile.
async fn preload_in_turn(app: &AppHandle, started: Instant) {
    while !preload_may_start(stt_loaded(app), started.elapsed()) {
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    if voice_wanted(app) {
        preload(app).await;
    }
}

/// Whether speech-to-text has a model loaded.
fn stt_loaded(app: &AppHandle) -> bool {
    app.try_state::<Arc<crate::managers::transcription::TranscriptionManager>>()
        .is_some_and(|tm| tm.is_model_loaded())
}

/// How often the idle engine is checked.
const IDLE_CHECK: Duration = Duration::from_secs(10);

/// Stops the engine after `model_unload_timeout` idle (see
/// [`TtsState::unload_if_idle`]); runs for the app's life.
fn watch_idle(app: &AppHandle) {
    let mut unload_checked = Instant::now();
    loop {
        thread::sleep(PING_CHECK);
        let Some(state) = state(app) else { return };
        state.ping_if_due();
        if unload_checked.elapsed() >= IDLE_CHECK {
            unload_checked = Instant::now();
            let timeout = crate::settings::get_settings(app)
                .model_unload_timeout
                .to_seconds();
            state.unload_if_idle(timeout);
        }
    }
}

/// A tap found no voice: start a download if none is running and the last
/// one didn't fail just now.
fn download_if_wanted(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if download(&app, false).await {
            preload(&app).await;
        }
    });
}

/// Downloads the voice, single flight, reporting it as `voice-assets-progress`
/// and (after onboarding) as one notice that carries its size. `asked` (by
/// onboarding) skips the wait after a failure. Returns whether it is there;
/// false also for a caller that found one already running.
async fn download(app: &AppHandle, asked: bool) -> bool {
    let Some(state) = state(app) else {
        return false;
    };
    let since_failure = lock(&state.download_failed_at).map(|at| at.elapsed());
    let downloading = state.downloading.load(Ordering::SeqCst);
    if !should_download(assets_ready(app), downloading, since_failure, asked) {
        return assets_ready(app);
    }
    let states: Vec<_> = ASSETS.iter().map(|a| (a, assets::state(app, a))).collect();
    let total = assets::missing_bytes(&states);
    // Claimed atomically: a tap during the start's download starts none.
    if !state.claim_download(total) {
        return false;
    }
    info!("[read-aloud] downloading the voice ({total} bytes) in the background");
    if announces_download(crate::settings::get_settings(app).onboarding_completed) {
        raise(app, NoticeCode::VoiceDownloading, total.to_string());
    }
    let send = |kind, downloaded| {
        let progress = VoiceAssetsProgress {
            state: kind,
            downloaded,
            total,
        };
        if let Err(e) = progress.emit(app) {
            debug!("[read-aloud] could not send the download's progress: {e}");
        }
    };
    send(VoiceAssetsState::Downloading, 0);
    let sent_percent = AtomicU64::new(0);
    // Bytes of the assets this download already fetched.
    let mut fetched_before = 0;
    let mut result = Ok(());
    for (asset, was) in &states {
        let on_progress = |done: u64, _: u64| {
            let downloaded = (fetched_before + done).min(total);
            *lock(&state.progress) = (downloaded, total);
            let now = percent(downloaded, total);
            if sent_percent.swap(now, Ordering::SeqCst) != now {
                send(VoiceAssetsState::Downloading, downloaded);
            }
        };
        let fetched = assets::ensure_with_retry(
            || assets::ensure(app, asset, on_progress),
            DOWNLOAD_RETRIES,
            DOWNLOAD_BACKOFF,
        )
        .await;
        if let Err(e) = fetched {
            result = Err(format!("{}: {e}", asset.id));
            break;
        }
        if !matches!(was, AssetState::Ready(_)) {
            fetched_before += asset.size;
        }
    }
    let downloaded = lock(&state.progress).0;
    state.downloading.store(false, Ordering::SeqCst);
    match result {
        Ok(()) => {
            info!("[read-aloud] voice downloaded and verified");
            *lock(&state.download_failed_at) = None;
            send(VoiceAssetsState::Ready, total);
            // Only our own notice: a newer one stays.
            notices::clear_matching(
                app,
                NoticeSource::ReadAloud,
                Some(NoticeCode::VoiceDownloading),
            );
            true
        }
        Err(e) => {
            warn!("[read-aloud] voice download failed: {e}");
            *lock(&state.download_failed_at) = Some(Instant::now());
            send(VoiceAssetsState::Failed, downloaded);
            raise(app, NoticeCode::VoiceDownloadFailed, e);
            false
        }
    }
}

/// Stores the speed asked for, within [`crate::settings::READ_ALOUD_SPEEDS`]
/// (1.0 for a value that isn't a number), as the getter would read it.
fn set_speed(settings: &mut crate::settings::AppSettings, speed: f32) {
    settings.read_aloud_speed = speed;
    settings.read_aloud_speed = settings.read_aloud_speed();
}

/// The voice speed slider. The next read uses it.
#[tauri::command]
#[specta::specta]
pub fn change_read_aloud_speed_setting(app: AppHandle, speed: f32) -> Result<(), String> {
    let mut settings = crate::settings::get_settings(&app);
    set_speed(&mut settings, speed);
    crate::settings::write_settings(&app, settings);
    Ok(())
}

/// Onboarding's read-aloud screen: starts the voice download, or joins the
/// one running (the app start's, say), and returns where it stands;
/// `voice-assets-progress` follows it from there. Only where read aloud can
/// be used (Windows, a bound shortcut), as at app start.
#[tauri::command]
#[specta::specta]
pub fn start_voice_assets_download(app: AppHandle) -> VoiceAssetsProgress {
    let started = Instant::now();
    let wanted = voice_wanted(&app);
    let state = state(&app).filter(|_| wanted);
    let ready = assets_ready(&app);
    let running = state.as_ref().and_then(|state| state.running_progress());
    let states: Vec<_> = ASSETS.iter().map(|a| (a, assets::state(&app, a))).collect();
    let missing = assets::missing_bytes(&states);
    let (now, start) = onboarding_download(state.is_some(), ready, running, missing);
    if start {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            if download(&app, true).await {
                preload_in_turn(&app, started).await;
            }
        });
    }
    now
}

/// Loads the engine in the background, so the first tap doesn't wait for
/// it. A failure is only logged: the next tap tries again and reports it.
async fn preload(app: &AppHandle) {
    let app = app.clone();
    let loaded = tauri::async_runtime::spawn_blocking(move || {
        let state = state(&app)?;
        match state.engine(&app, true) {
            Ok(engine) => report_cpu(&app, &state, &engine),
            Err(e) => warn!("[read-aloud] the engine did not preload: {e}"),
        }
        Some(())
    })
    .await;
    if let Err(e) = loaded {
        warn!("[read-aloud] the engine preload stopped: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notices::NoticeLevel;

    #[test]
    fn a_speed_from_the_slider_is_stored_within_range() {
        for (asked, stored) in [(2.0, 1.5), (0.1, 0.8), (1.25, 1.25), (f32::NAN, 1.0)] {
            let mut settings = crate::settings::get_default_settings();
            set_speed(&mut settings, asked);
            assert_eq!(settings.read_aloud_speed, stored, "{asked}");
        }
    }

    #[test]
    fn the_voice_is_wanted_only_on_windows_with_a_shortcut() {
        assert!(wants_voice(true, "alt+super"));
        assert!(!wants_voice(true, ""));
        assert!(!wants_voice(true, "  "));
        assert!(!wants_voice(false, "alt+super"));
    }

    #[test]
    fn the_preload_waits_for_speech_to_text_or_half_a_minute() {
        let second = Duration::from_secs(1);
        assert!(!preload_may_start(false, second));
        assert!(!preload_may_start(false, second * 29));
        assert!(preload_may_start(false, second * 30));
        assert!(preload_may_start(true, second));
    }

    #[test]
    fn the_cpu_is_reported_once_and_only_where_a_gpu_could_do_better() {
        // Started on the CPU next to a discrete GPU (DLLs missing, adapter
        // refused, session failed).
        assert!(cpu_notice_due(true, false, true, false));
        // Moved off a GPU that crashed twice.
        assert!(cpu_notice_due(true, true, false, false));
        // No discrete GPU: the CPU is all there is.
        assert!(!cpu_notice_due(true, false, false, false));
        // On the GPU, or already said this session.
        assert!(!cpu_notice_due(false, false, true, false));
        assert!(!cpu_notice_due(true, true, true, true));
    }

    #[test]
    fn a_discrete_gpu_anywhere_in_the_list_counts() {
        const GIB: u64 = 1024 * 1024 * 1024;
        let adapter = |name: &str, vendor_id, dedicated_vram, software| Adapter {
            name: name.into(),
            vendor_id,
            dedicated_vram,
            software,
        };
        let intel_igpu = adapter("Intel UHD", 0x8086, 128 << 20, false);
        let rtx = adapter("NVIDIA RTX 5070", 0x10DE, 8 * GIB, false);
        let basic = adapter("Microsoft Basic Render Driver", 0x1414, 0, true);
        assert!(has_discrete_gpu(&[intel_igpu.clone(), rtx.clone()]));
        assert!(has_discrete_gpu(&[rtx]));
        assert!(!has_discrete_gpu(&[intel_igpu, basic.clone()]));
        assert!(!has_discrete_gpu(&[basic]));
        assert!(!has_discrete_gpu(&[]));
    }

    #[test]
    fn a_read_that_just_ended_is_not_idle() {
        let state = TtsState::default();
        // The engine was loaded an hour ago and read for all of it.
        *lock(&state.last_used) = Some(Instant::now() - Duration::from_secs(3600));
        assert!(state.read_ended(7).is_none());
        assert!(!should_unload(state.idle(), false, Some(60)));
    }

    #[test]
    fn the_idle_engine_stops_like_the_cleanup_server() {
        let second = Duration::from_secs(1);
        // "Immediately" still waits a minute.
        assert!(!should_unload(second * 59, false, Some(0)));
        assert!(should_unload(second * 60, false, Some(0)));
        assert!(!should_unload(second * 299, false, Some(300)));
        assert!(should_unload(second * 300, false, Some(300)));
        // "Never", and never while a read uses it.
        assert!(!should_unload(second * 86_400, false, None));
        assert!(!should_unload(second * 86_400, true, Some(60)));
    }

    #[test]
    fn a_tap_overtaken_by_a_dictation_leaves_the_overlay_alone() {
        assert!(may_show(3, 3, false));
        // Ctrl+Win (or Esc) during the capture bumped the epoch.
        assert!(!may_show(3, 4, false));
        // A dictation's overlay is up (recording or transcribing).
        assert!(!may_show(3, 3, true));
        assert!(!may_show(3, 4, true));
    }

    #[test]
    fn esc_while_reading_stops_only_the_read() {
        // A transcription in flight isn't a recording: Esc stops the read
        // and leaves the transcription alone.
        assert_eq!(cancel_target(false, true), CancelTarget::Read);
        assert_eq!(cancel_target(true, false), CancelTarget::Dictation);
        assert_eq!(cancel_target(true, true), CancelTarget::Dictation);
        assert_eq!(cancel_target(false, false), CancelTarget::Nothing);
    }

    /// Review fix (M2): Esc is registered for a tap from its capture on, so
    /// it can stop a read whose engine is still cold-loading, and it is
    /// given up once nothing needs it.
    #[test]
    fn esc_stops_a_tap_still_capturing_or_loading() {
        assert!(esc_stops_read(false, true), "capturing or loading");
        assert!(esc_stops_read(true, false), "playing");
        assert!(!esc_stops_read(false, false), "nothing going on");
        assert_eq!(
            cancel_target(false, esc_stops_read(false, true)),
            CancelTarget::Read
        );

        assert!(esc_wanted(false, true), "a tap capturing or loading");
        assert!(esc_wanted(true, false), "a read playing");
        assert!(!esc_wanted(false, false), "the tap ended without a read");
    }

    fn selections() -> [Selection; 3] {
        [
            Selection::Text("Hello there.".into()),
            Selection::Empty,
            Selection::Unsupported,
        ]
    }

    #[test]
    fn a_tap_while_reading_stops_it() {
        for ready in [true, false] {
            for sel in selections() {
                assert_eq!(
                    read_aloud_decision(true, ready, &sel),
                    ReadAloudStep::Stop,
                    "{sel:?}"
                );
            }
        }
    }

    /// Review focus 4: without the voice there is nothing to read with,
    /// whatever is selected.
    #[test]
    fn without_the_voice_a_tap_says_it_is_still_downloading() {
        for sel in selections() {
            assert_eq!(
                read_aloud_decision(false, false, &sel),
                ReadAloudStep::Hint(HintKind::Downloading),
                "{sel:?}"
            );
        }
    }

    #[test]
    fn selected_text_is_read() {
        assert_eq!(
            read_aloud_decision(false, true, &Selection::Text("Hello there.".into())),
            ReadAloudStep::Start("Hello there.".into())
        );
    }

    #[test]
    fn no_selection_gives_a_hint() {
        assert_eq!(
            read_aloud_decision(false, true, &Selection::Empty),
            ReadAloudStep::Hint(HintKind::Empty)
        );
        assert_eq!(
            read_aloud_decision(false, true, &Selection::Unsupported),
            ReadAloudStep::Hint(HintKind::Unsupported)
        );
    }

    #[test]
    fn a_clean_tap_fires_on_release_once() {
        let mut tap = Tap::default();
        tap.press();
        assert!(tap.release());
        assert!(!tap.release(), "a second release without a press");
    }

    /// Ruling: Win+Alt+R (Game Bar) is a chord, not a tap.
    #[test]
    fn another_key_during_the_hold_cancels_the_tap() {
        let mut tap = Tap::default();
        tap.press();
        tap.other_key();
        assert!(!tap.release());
        // The next tap is clean again.
        tap.press();
        assert!(tap.release());
    }

    #[test]
    fn a_key_before_the_hold_or_a_repeated_press_changes_nothing() {
        let mut tap = Tap::default();
        tap.other_key();
        tap.press();
        assert!(tap.release());

        tap.press();
        tap.other_key();
        tap.press(); // key repeat
        assert!(!tap.release());
    }

    #[test]
    fn failures_are_warnings_but_a_stop_or_the_exit_says_nothing() {
        let warning = |error: ReadError| {
            let code = notice_for(&error).unwrap_or_else(|| panic!("no notice: {error:?}"));
            assert_eq!(
                Notice::new(code, NoticeSource::ReadAloud).level,
                NoticeLevel::Warning
            );
            code
        };
        assert_eq!(
            warning(ReadError::Synthesis(TtsError::WorkerCrashed("x".into()))),
            NoticeCode::ReadAloudStopped
        );
        assert_eq!(
            warning(ReadError::Synthesis(TtsError::Synthesis("x".into()))),
            NoticeCode::ReadAloudFailed
        );
        assert_eq!(
            warning(ReadError::OutputStopped),
            NoticeCode::ReadAloudNoOutput
        );
        assert_eq!(
            warning(ReadError::Start("x".into())),
            NoticeCode::ReadAloudFailed
        );
        for quiet in [TtsError::Cancelled, TtsError::ShuttingDown] {
            assert_eq!(notice_for(&ReadError::Synthesis(quiet.clone())), None);
            assert_eq!(notice_for_engine(&quiet), None);
        }
        assert_eq!(notice_for_engine(&TtsError::Missing("x")), None);
        assert_eq!(
            notice_for_engine(&TtsError::Busy("1618".into())),
            Some(NoticeCode::ReadAloudFailed)
        );
        assert_eq!(
            notice_for_engine(&TtsError::WorkerCrashed("x".into())),
            Some(NoticeCode::ReadAloudStopped)
        );
        assert_eq!(
            Notice::new(NoticeCode::ReadAloudOnCpu, NoticeSource::ReadAloud).level,
            NoticeLevel::Warning
        );
    }

    #[test]
    fn the_voice_downloads_once_and_waits_after_a_failure() {
        let minute = Duration::from_secs(60);
        assert!(should_download(false, false, None, false));
        assert!(!should_download(true, false, None, false), "already there");
        assert!(
            !should_download(false, true, None, false),
            "already running"
        );
        assert!(!should_download(false, false, Some(minute), false));
        assert!(should_download(false, false, Some(minute * 10), false));
    }

    #[test]
    fn a_download_onboarding_asks_for_does_not_wait_after_a_failure() {
        let minute = Duration::from_secs(60);
        assert!(should_download(false, false, Some(minute), true));
        assert!(!should_download(true, false, None, true), "already there");
        // It joins the one running instead.
        assert!(!should_download(false, true, None, true), "already running");
    }

    #[test]
    fn onboarding_shows_the_voice_download_inline_not_as_a_notice() {
        assert!(!announces_download(false));
        assert!(announces_download(true));
    }

    #[test]
    fn the_progress_says_where_the_download_stands() {
        let progress = |state, downloaded, total| VoiceAssetsProgress {
            state,
            downloaded,
            total,
        };
        assert_eq!(
            progress_now(true, None, 0),
            progress(VoiceAssetsState::Ready, 0, 0)
        );
        // Joined: the running download's bytes.
        assert_eq!(
            progress_now(false, Some((10, 100)), 100),
            progress(VoiceAssetsState::Downloading, 10, 100)
        );
        // Started now, from nothing.
        assert_eq!(
            progress_now(false, None, 394),
            progress(VoiceAssetsState::Downloading, 0, 394)
        );
    }

    #[test]
    fn progress_is_sent_once_per_percent() {
        assert_eq!(percent(0, 0), 0);
        assert_eq!(percent(50, 100), 50);
        assert_eq!(percent(393, 394), 99);
        assert_eq!(percent(394, 394), 100);
        // A resumed asset can briefly report more than the pinned total.
        assert_eq!(percent(500, 394), 100);
    }

    #[test]
    fn onboarding_downloads_the_voice_only_where_read_aloud_works() {
        let progress = |state, downloaded, total| VoiceAssetsProgress {
            state,
            downloaded,
            total,
        };
        // Not Windows, or no shortcut: nothing starts, and it isn't a
        // failure (Home would offer a retry for it).
        assert_eq!(
            onboarding_download(false, false, None, 394),
            (progress(VoiceAssetsState::Unneeded, 0, 0), false)
        );
        // Missing, none running: starts now.
        assert_eq!(
            onboarding_download(true, false, None, 394),
            (progress(VoiceAssetsState::Downloading, 0, 394), true)
        );
        // Running: joined, not started again.
        assert_eq!(
            onboarding_download(true, false, Some((10, 100)), 100),
            (progress(VoiceAssetsState::Downloading, 10, 100), false)
        );
        assert_eq!(
            onboarding_download(true, true, None, 0),
            (progress(VoiceAssetsState::Ready, 0, 0), false)
        );
    }

    #[test]
    fn a_new_download_never_shows_the_last_ones_bytes() {
        let state = TtsState::default();
        // Where the last download stopped.
        *lock(&state.progress) = (900, 1000);
        assert_eq!(state.running_progress(), None);
        assert!(state.claim_download(394));
        assert_eq!(state.running_progress(), Some((0, 394)));
        // Single flight.
        assert!(!state.claim_download(394));
        assert_eq!(state.running_progress(), Some((0, 394)));
    }

    /// The headless read-aloud path, as a tap takes it after the capture:
    /// decision, split and voice, the engine in its worker, and the player
    /// into a recorder that pulls samples as a sound card would (never the
    /// speakers). Writes the first read to `.bench/tts-out/read-aloud-tap.wav`
    /// and prints the time from the "release" to the first audio for a warm
    /// engine, 10 reads. Run:
    /// `cargo test --lib read_aloud::tests::a_tap_reads_into_a_recorder -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the TTS assets and the built app (docs/benchmarks/tts.md)"]
    fn a_tap_reads_into_a_recorder() {
        use super::super::player::tests::Recorder;

        let assets = super::super::engine::tests::assets_dir();
        let loading = Instant::now();
        let engine = Arc::new(TtsEngine::load_from(&assets).expect("load the engine"));
        eprintln!(
            "engine loaded on the {:?} in {} ms",
            engine.device(),
            loading.elapsed().as_millis()
        );
        let selected = Selection::Text(
            "Read aloud reads the selected text with a local voice. The first words play              almost at once, and the next sentence is synthesized while this one plays."
                .into(),
        );
        let mut first_audio_ms = Vec::new();
        for take in 0..10 {
            let released_at = Instant::now();
            let ReadAloudStep::Start(text) = read_aloud_decision(false, true, &selected) else {
                panic!("selected text must start a read");
            };
            let (player, output) = rodio::Player::new();
            let recorder = Recorder::start(output);
            let read = ReadAloud::start(Arc::clone(&engine) as Arc<dyn Synth>, player, text, 1.0);
            if take == 0 {
                read.wait().expect("the first read plays to the end");
                let samples = lock(&recorder.samples).clone();
                let out = assets.join("../tts-out");
                std::fs::create_dir_all(&out).unwrap();
                let spec = hound::WavSpec {
                    channels: 1,
                    sample_rate: super::super::SAMPLE_RATE,
                    bits_per_sample: 32,
                    sample_format: hound::SampleFormat::Float,
                };
                let mut wav =
                    hound::WavWriter::create(out.join("read-aloud-tap.wav"), spec).unwrap();
                for sample in samples {
                    wav.write_sample(sample).unwrap();
                }
                wav.finalize().unwrap();
            } else {
                let deadline = Instant::now() + Duration::from_secs(5);
                while read.first_audio().is_none() {
                    assert!(Instant::now() < deadline, "no audio within 5 s");
                    thread::sleep(Duration::from_millis(2));
                }
                read.stop();
                assert_eq!(read.wait(), Ok(()));
            }
            let first_audio = read.first_audio().expect("audio") - released_at;
            first_audio_ms.push(first_audio.as_millis());
            eprintln!(
                "take {take}: first audio {} ms after the release",
                first_audio.as_millis()
            );
            // A stopped read's chunk in flight finishes in the worker; leave
            // it idle, as between two taps.
            thread::sleep(Duration::from_millis(1500));
        }
        let mut sorted = first_audio_ms.clone();
        sorted.sort_unstable();
        eprintln!(
            "first audio over {} reads: min {} ms, p50 {} ms, max {} ms",
            sorted.len(),
            sorted[0],
            sorted[sorted.len() / 2],
            sorted[sorted.len() - 1]
        );
        assert!(sorted[sorted.len() / 2] < 400, "p50 over the 400 ms target");
    }

    /// Whether an idle GPU makes the first chunk slow, and whether the
    /// keep-awake synthesis ([`should_ping`]) prevents it: a 5-word
    /// synthesis after 2 min idle without it, then after 2 and 4 min with
    /// it run as `watch_idle` runs it, each taken 4 s after the last ping.
    /// A slept GPU shows as a ping or a take of about 1.5 s. Only telling
    /// while no other app uses the GPU (it then never sleeps). Prints the
    /// times. Run:
    /// `cargo test --lib read_aloud::tests::first_chunk_after_idle -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the TTS assets and the built app; takes about 13 minutes"]
    fn first_chunk_after_idle() {
        let assets = super::super::engine::tests::assets_dir();
        let engine = TtsEngine::load_from(&assets).expect("load the engine");
        eprintln!("engine on the {:?}", engine.device());
        let time = |text: &str| {
            let started = Instant::now();
            engine
                .synthesize(text, super::super::WARM_VOICES[0], 1.0)
                .expect("synthesize");
            started.elapsed().as_millis()
        };
        let sentence = "Here is the first sentence.";
        eprintln!("warm: {} ms", time(sentence));
        for take in 0..2 {
            thread::sleep(Duration::from_secs(120));
            eprintln!("after 120 s idle, take {take}: {} ms", time(sentence));
        }
        for (take, gap) in [120u64, 120, 240].into_iter().enumerate() {
            let used = Instant::now();
            let mut pinged: Option<Instant> = None;
            let mut pings = Vec::new();
            while used.elapsed() < Duration::from_secs(gap) {
                thread::sleep(PING_CHECK);
                if should_ping(true, false, used.elapsed(), pinged.map(|at| at.elapsed())) {
                    pinged = Some(Instant::now());
                    pings.push(time(PING_TEXT));
                }
            }
            // As a tap would come: a while after the last ping.
            if let Some(at) = pinged {
                thread::sleep(Duration::from_secs(4).saturating_sub(at.elapsed()));
            }
            pings.sort_unstable();
            eprintln!(
                "after {gap} s kept awake, take {take}: {} ms ({} pings, {} to {} ms)",
                time(sentence),
                pings.len(),
                pings.first().unwrap_or(&0),
                pings.last().unwrap_or(&0)
            );
        }
    }

    #[test]
    fn the_gpu_is_kept_awake_for_a_while_after_a_read() {
        let s = Duration::from_secs;
        // Just used: the read itself keeps the GPU awake.
        assert!(!should_ping(true, false, s(2), None));
        // Due: idle past PING_AFTER, within KEEP_AWAKE, no ping yet.
        assert!(should_ping(true, false, PING_AFTER, None));
        // A ping since then resets the clock.
        assert!(!should_ping(true, false, s(90), Some(s(3))));
        assert!(should_ping(true, false, s(90), Some(PING_AFTER)));
        // Never past KEEP_AWAKE: the GPU may sleep then.
        assert!(!should_ping(true, false, KEEP_AWAKE, None));
        // Not on the CPU, and not during a read.
        assert!(!should_ping(false, false, s(50), None));
        assert!(!should_ping(true, true, s(50), None));
        // Well inside the GPU's own idle time (10 s at the least here),
        // checked often enough to keep to it.
        assert!(PING_AFTER + PING_CHECK <= s(7));
    }

    #[test]
    fn the_overlay_has_english_text_for_reading_and_every_hint() {
        let en: serde_json::Value = serde_json::from_str(include_str!(
            "../../../src/i18n/locales/en/translation.json"
        ))
        .unwrap();
        let overlay = &en["overlay"];
        assert!(overlay["reading"].is_string());
        for kind in [
            HintKind::Empty,
            HintKind::Unsupported,
            HintKind::Downloading,
        ] {
            assert!(overlay["hint"][kind.as_str()].is_string(), "{kind:?}");
        }
    }

    #[test]
    fn the_download_notice_counts_about_394_mb() {
        let missing: Vec<_> = ASSETS.iter().map(|a| (a, AssetState::Missing)).collect();
        assert_eq!(assets::missing_bytes(&missing), 393_740_973);
    }
}
