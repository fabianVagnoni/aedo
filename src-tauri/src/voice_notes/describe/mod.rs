//! Descriptions of stickers and videos (spec §5.4): the description server's assets and
//! lifecycle, the request ([`request`]), the setting and its downloads ([`download`]), and the
//! `voice-notes-describe` thread that writes one description at a time ([`start_queue`]).
//!
//! Rules enforced here:
//! - Two assets, fixed URL and SHA-256 ([`DESCRIBE_MODEL`], [`DESCRIBE_PROJECTOR`]), next to
//!   the server binary cleanup downloads ([`LLAMA_SERVER`]). Only [`download`] downloads, when the
//!   owner turns the setting on: a missing asset is [`DescribeError::NotDownloaded`].
//! - The server starts on demand, one start at a time, on cleanup's device choice (its cached
//!   `--list-devices` output and `choose_vulkan_device`), and never without a device. A failed
//!   start is not tried again for [`START_RETRY_AFTER`]; one that blames a file drops that
//!   file's verified marker, so the next turn-on downloads it again.
//! - It stops after [`server::IDLE_STOP`] without a request, and on the app's exit; a start
//!   still in flight then stops its own server.
//! - Available on Windows x64 only, with the GPU test cleanup uses ([`available`]).
//! - Every entry point reaches the engine through `app.try_state`, so a call on another OS, where
//!   none is managed, does nothing.
//! - Logs hold milliseconds and fixed reasons, never a path, a prompt, an answer or the key.
//!
//! The queue (spec §5.4 "Order", "Server"):
//! - Descriptions run one at a time, in the order the module sends them, each after its item's
//!   words: the module sends a [`Job`] once Parakeet is done.
//! - The sound is History's recording, read on this thread; Parakeet's words are cut to the
//!   share of the first 30 s ([`request::cut_words`]) before the body is built.
//! - Dictation comes first: a request waits, looking every [`DICTATION_POLL`], while a
//!   dictation records or transcribes. Only then is the server started or found
//!   ([`DescribeEngine::ensure_running`]), so the idle stop never counts a wait as a use, and
//!   the request is marked done ([`DescribeEngine::touch`]) when it ends, whatever its outcome.
//! - A failed start fails every job already queued at that moment, without another start (Review
//!   Focus 5): ten stickers behind a server that can't start get their answer at once.
//! - The answer goes back to the module as [`Msg::Described`]; there is no notice, the words are
//!   the result.

#[cfg(test)]
mod bench;
pub(crate) mod download;
mod request;
mod server;
mod tagger;

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use log::{debug, info, warn};
use serde_json::Value;
use tauri::async_runtime::block_on;
use tauri::{AppHandle, Manager};

use super::frames::Png;
use super::{lock, Msg};
use crate::assets::{self, Asset, AssetState};
use crate::cleanup::server::{choose_vulkan_device, http_client, BadAsset, Running};
use crate::cleanup::{keep_unless_exiting, CleanupEngine, LLAMA_SERVER};
use request::{DescribeInput, Lang};

/// Gemma 4 E4B-it, Q4_0 (Apache-2.0).
pub const DESCRIBE_MODEL: Asset = Asset {
    id: "describe-model",
    url:
        "https://huggingface.co/ggml-org/gemma-4-E4B-it-GGUF/resolve/main/gemma-4-E4B-it-Q4_0.gguf",
    sha256: "a555b900214b477d8880e7832e0b8925e139b0159640036b09fe472b6f2097f2",
    size: 4_590_807_392,
    dest: "describe/gemma-4-E4B-it-Q4_0.gguf",
    unzip: false,
};

/// Gemma 4 E4B-it's audio and vision projector, Q8_0 (Apache-2.0).
pub const DESCRIBE_PROJECTOR: Asset = Asset {
    id: "describe-projector",
    url: "https://huggingface.co/ggml-org/gemma-4-E4B-it-GGUF/resolve/main/mmproj-gemma-4-E4B-it-Q8_0.gguf",
    sha256: "9257f21a0f5358204b4a612cff83fad2e56412f4f607f0049331ce60c0cf9d34",
    size: 559_874_848,
    dest: "describe/mmproj-gemma-4-E4B-it-Q8_0.gguf",
    unzip: false,
};

/// CED-mini, the sound tagger (Apache-2.0): AudioSet's 527 labels, from the waveform.
pub const DESCRIBE_TAGGER: Asset = Asset {
    id: "describe-tagger",
    url: "https://huggingface.co/mispeech/ced-mini/resolve/26c3ebcae85d4330f4fc26763f029539a3afcda0/model.onnx",
    sha256: "2a86374dbe1fa03e96b0acf6a02618ac71852d12aa3d72a030b062ff1e5c5434",
    size: 10_890_069,
    dest: "describe/ced-mini.onnx",
    unzip: false,
};

/// The tagger's `config.json`: its labels (`id2label`).
pub const DESCRIBE_TAGGER_LABELS: Asset = Asset {
    id: "describe-tagger-labels",
    url: "https://huggingface.co/mispeech/ced-mini/resolve/26c3ebcae85d4330f4fc26763f029539a3afcda0/config.json",
    sha256: "4036cba16f3759f5588e731029327969ff30a475fe23268fa698530cd7fd10ea",
    size: 25_058,
    dest: "describe/ced-mini.json",
    unzip: false,
};

/// After a failed start, no new start for this long: a failure that persists (the GPU memory
/// full) would otherwise reload 5 GB for every item. Each item meanwhile keeps its words.
const START_RETRY_AFTER: Duration = Duration::from_secs(60);
/// How often the idle thread looks.
const IDLE_CHECK: Duration = Duration::from_secs(5);
/// How often a description waiting for a dictation looks again.
const DICTATION_POLL: Duration = Duration::from_millis(100);
/// History's recordings are 16 kHz mono.
const SAMPLE_RATE: f32 = 16_000.0;

/// Why there is no description. Codes only: the card shows its own text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DescribeError {
    /// The model, the projector or the server binary isn't downloaded and verified.
    NotDownloaded,
    /// The server didn't start (or did lately and failed, see [`START_RETRY_AFTER`]).
    StartFailed,
    /// The request failed or was refused.
    Request,
    /// The request took longer than [`server::REQUEST_TIMEOUT`].
    Timeout,
}

impl DescribeError {
    /// A fixed reason for the log.
    fn reason(self) -> &'static str {
        match self {
            DescribeError::NotDownloaded => "not downloaded",
            DescribeError::StartFailed => "the server didn't start",
            DescribeError::Request => "the request failed",
            DescribeError::Timeout => "the request timed out",
        }
    }

    /// Whether no server could be had: every job queued behind this one would fail the same way.
    fn no_server(self) -> bool {
        matches!(
            self,
            DescribeError::NotDownloaded | DescribeError::StartFailed
        )
    }
}

/// The description server, started on demand and stopped when idle or on exit. Managed by
/// [`super::start`]; cheap to clone.
#[derive(Clone, Default)]
pub(crate) struct DescribeEngine {
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    /// Serializes starts, so two callers never spawn two servers.
    starting: tokio::sync::Mutex<()>,
    running: Mutex<Option<Running>>,
    /// The last request handed out or finished.
    last_used: Mutex<Option<Instant>>,
    /// When the server last failed to start, if it hasn't started since.
    start_failed_at: Mutex<Option<Instant>>,
    /// The idle thread is running.
    watcher: AtomicBool,
    /// Set on the app's exit: no server is kept from then on.
    exiting: AtomicBool,
    /// The model's download, if one runs.
    download: download::Download,
}

/// Whether a start may be tried, `since_failure` after the last failed one (`None`: none since
/// the last success).
fn may_start(since_failure: Option<Duration>) -> bool {
    since_failure.is_none_or(|since| since >= START_RETRY_AFTER)
}

/// Whether the idle stop is due, `idle` after the last use (`None`: never used).
fn idle_stop_due(idle: Option<Duration>) -> bool {
    idle.is_some_and(|idle| idle >= server::IDLE_STOP)
}

impl DescribeEngine {
    /// The server's base URL (`http://127.0.0.1:<port>/v1`) and API key, starting it if it isn't
    /// running. Counts as a use; call [`Self::touch`] when the request is done.
    pub(crate) async fn ensure_running(
        &self,
        app: &AppHandle,
    ) -> Result<(String, String), DescribeError> {
        if self.exiting() {
            return Err(DescribeError::StartFailed);
        }
        if let Some(found) = self.endpoint() {
            return Ok(found);
        }
        let _turn = self.shared.starting.lock().await;
        if let Some(found) = self.endpoint() {
            return Ok(found);
        }
        if !self.start_allowed() {
            return Err(DescribeError::StartFailed);
        }
        let (server_dir, model, projector) =
            ready_assets(app).ok_or(DescribeError::NotDownloaded)?;

        let listed = match app.try_state::<CleanupEngine>() {
            Some(cleanup) => cleanup.device_listing(&server_dir).await,
            None => {
                crate::cleanup::server::list_devices(&crate::cleanup::server::exe_path(&server_dir))
                    .await
            }
        };
        let gpu = crate::cleanup::transcription_gpu_name(app).await;
        let Some(device) = choose_vulkan_device(&listed, gpu.as_deref()) else {
            warn!("voice notes: describe: no GPU for the server");
            self.failed_start();
            return Err(DescribeError::StartFailed);
        };

        let started = Instant::now();
        match server::start(
            &server_dir,
            &model,
            &projector,
            Some(device),
            &log_path(app),
        )
        .await
        {
            Ok(running) => {
                let kept = {
                    let mut slot = lock(&self.shared.running);
                    let kept = keep_unless_exiting(&mut slot, &self.shared.exiting, running);
                    if kept.is_ok() {
                        self.touch();
                    }
                    kept
                };
                if let Err(late) = kept {
                    info!("voice notes: describe: the app is exiting; stopping the new server");
                    drop(late);
                    return Err(DescribeError::StartFailed);
                }
                *lock(&self.shared.start_failed_at) = None;
                info!(
                    "voice notes: describe: server ready on Vulkan{device} in {} ms",
                    started.elapsed().as_millis()
                );
                self.start_idle_thread();
                self.endpoint().ok_or(DescribeError::StartFailed)
            }
            Err(failure) => {
                warn!(
                    "voice notes: describe: the server didn't start after {} ms ({})",
                    started.elapsed().as_millis(),
                    match failure.bad_asset {
                        Some(BadAsset::Server) => "bad server binary",
                        Some(BadAsset::Model) => "bad model",
                        Some(BadAsset::Projector) => "bad projector",
                        None => "no file to blame",
                    }
                );
                if let Some(asset) = failure.bad_asset.map(asset_for) {
                    if assets::invalidate(app, asset).is_err() {
                        warn!("voice notes: describe: a verified marker could not be dropped");
                    }
                }
                self.failed_start();
                Err(DescribeError::StartFailed)
            }
        }
    }

    /// Marks a use: a request handed out or finished. The idle stop counts from the last one.
    pub(crate) fn touch(&self) {
        *lock(&self.shared.last_used) = Some(Instant::now());
    }

    /// Kills the server and keeps a start still in flight from keeping one: called on
    /// `RunEvent::Exit`. The latch is set under the `running` lock, where a start stores its
    /// server, as in cleanup.
    fn stop_for_exit(&self) {
        let running = {
            let mut slot = lock(&self.shared.running);
            self.shared.exiting.store(true, Ordering::SeqCst);
            slot.take()
        };
        drop(running);
    }

    fn exiting(&self) -> bool {
        self.shared.exiting.load(Ordering::SeqCst)
    }

    /// Whether a start may be tried now ([`START_RETRY_AFTER`]).
    fn start_allowed(&self) -> bool {
        may_start(lock(&self.shared.start_failed_at).map(|at| at.elapsed()))
    }

    fn failed_start(&self) {
        *lock(&self.shared.start_failed_at) = Some(Instant::now());
    }

    /// How long since the last use.
    fn idle_for(&self) -> Option<Duration> {
        lock(&self.shared.last_used).map(|at| at.elapsed())
    }

    /// The live server's URL and key, counted as a use; forgets a server that died. Decided
    /// under the `running` lock, as the idle stop is, so it never hands out a server being
    /// stopped.
    fn endpoint(&self) -> Option<(String, String)> {
        let mut slot = lock(&self.shared.running);
        if slot.as_mut().and_then(Running::exited).is_some() {
            warn!("voice notes: describe: the server exited on its own; it will start again");
            *slot = None;
        }
        let live = slot.as_ref()?;
        self.touch();
        Some((live.base_url(), live.api_key().to_string()))
    }

    /// One thread per engine that stops the server after [`server::IDLE_STOP`] without a use.
    fn start_idle_thread(&self) {
        if self.shared.watcher.swap(true, Ordering::SeqCst) {
            return;
        }
        let engine = self.clone();
        let spawned = thread::Builder::new()
            .name("voice-notes-describe-idle".into())
            .spawn(move || {
                while !engine.exiting() {
                    thread::sleep(IDLE_CHECK);
                    // Decided and taken under the `running` lock; dropped (killed) after it.
                    let stopped = {
                        let mut slot = lock(&engine.shared.running);
                        if slot.is_some() && idle_stop_due(engine.idle_for()) {
                            slot.take()
                        } else {
                            None
                        }
                    };
                    if let Some(running) = stopped {
                        info!("voice notes: describe: idle for two minutes; stopping the server");
                        drop(running);
                    }
                }
            });
        if spawned.is_err() {
            warn!("voice notes: describe: the idle thread could not start");
            self.shared.watcher.store(false, Ordering::SeqCst);
        }
    }
}

/// The asset a failed start blames.
fn asset_for(bad: BadAsset) -> &'static Asset {
    match bad {
        BadAsset::Server => &LLAMA_SERVER,
        BadAsset::Model => &DESCRIBE_MODEL,
        BadAsset::Projector => &DESCRIBE_PROJECTOR,
    }
}

/// The server directory, the model and the projector, when all three are verified.
fn ready_assets(app: &AppHandle) -> Option<(PathBuf, PathBuf, PathBuf)> {
    let ready = |asset: &Asset| match assets::state(app, asset) {
        AssetState::Ready(path) => Some(path),
        _ => None,
    };
    Some((
        ready(&LLAMA_SERVER)?,
        ready(&DESCRIBE_MODEL)?,
        ready(&DESCRIBE_PROJECTOR)?,
    ))
}

/// The server's output, overwritten on each start, next to cleanup's.
fn log_path(app: &AppHandle) -> PathBuf {
    let dir = crate::portable::app_log_dir(app).unwrap_or_else(|_| std::env::temp_dir());
    let _ = std::fs::create_dir_all(&dir);
    dir.join("llama-server-describe.log")
}

/// Stops the server when the app exits. The Windows job object covers a crash.
pub(crate) fn stop_on_exit(app: &AppHandle) {
    if let Some(engine) = app.try_state::<DescribeEngine>() {
        engine.stop_for_exit();
    }
}

/// Whether descriptions can run here: Windows x64, and a GPU by cleanup's test (before the
/// server's device listing, a discrete GPU among transcription's devices; after it, a device
/// `choose_vulkan_device` finds). `false` elsewhere. May block while transcription first probes
/// its devices, so call it from a blocking task or a std thread.
pub(crate) fn available(app: &AppHandle) -> bool {
    if !cfg!(all(windows, target_arch = "x86_64")) {
        return false;
    }
    let Some(cleanup) = app.try_state::<CleanupEngine>() else {
        return false;
    };
    use crate::managers::transcription::{
        transcription_devices, transcription_gpu_name, TranscriptionManager,
    };
    let transcription = app.try_state::<Arc<TranscriptionManager>>();
    let gpu = transcription
        .as_ref()
        .and_then(|tm| transcription_gpu_name(tm));
    let devices = transcription
        .as_ref()
        .and_then(|tm| transcription_devices(tm))
        .unwrap_or_default();
    cleanup.would_use_gpu(gpu.as_deref(), &devices)
}

/// One description to write, sent by the module once the item's words are known.
pub(crate) struct Job {
    pub card_id: u64,
    /// The History entry the description goes into, for the log; `None` for a video with no
    /// sound, which keeps nothing in History.
    pub entry_id: Option<i64>,
    /// History's recording of the item, read on the describe thread; `None`: no sound.
    pub wav: Option<PathBuf>,
    /// Parakeet's words for the whole media, possibly empty.
    pub words: String,
    pub frames: Vec<Png>,
}

/// What the queue needs from the app, so the order and failure rules run in tests with a fake.
trait Describer {
    /// A dictation records or transcribes.
    fn dictating(&self) -> bool;
    /// History's recording, 16 kHz mono; `None` when it can't be read.
    fn sound(&self, wav: &Path) -> Option<Vec<f32>>;
    /// The prompts' language.
    fn lang(&self) -> Lang;
    /// The sound tagger's best labels for `samples`; empty without a tagger.
    fn tags(&self, samples: &[f32]) -> Vec<request::Tag>;
    /// The server's base URL and key, started if it isn't running.
    fn ensure_running(&self) -> Result<(String, String), DescribeError>;
    /// Sends `body` to the server at `endpoint`: the answer's text.
    fn request(&self, endpoint: &(String, String), body: &Value) -> Result<String, DescribeError>;
    /// A request ended.
    fn touch(&self);
}

/// Starts the `voice-notes-describe` thread: it writes the descriptions of the jobs sent on the
/// returned channel, one at a time and in order, and answers each with [`Msg::Described`] on
/// `msgs`. `None` when the thread can't start.
pub(crate) fn start_queue(app: &AppHandle, msgs: Sender<Msg>) -> Option<Sender<Job>> {
    let (tx, rx) = mpsc::channel();
    let describer = AppDescriber {
        app: app.clone(),
        client: http_client(server::REQUEST_TIMEOUT).ok(),
        tagger: std::cell::RefCell::new(None),
        tagger_missed: std::cell::Cell::new(None),
    };
    let spawned = thread::Builder::new()
        .name("voice-notes-describe".into())
        .spawn(move || {
            describe_loop(rx, &describer, |card_id, result| {
                let _ = msgs.send(Msg::Described { card_id, result });
            });
        });
    match spawned {
        Ok(_) => Some(tx),
        Err(_) => {
            warn!("voice notes: describe: the queue thread could not start");
            None
        }
    }
}

/// Runs the jobs from `rx` in order until the channel closes; `done` gets each one's answer. A
/// job whose server couldn't be had fails, with the same error, every job queued behind it at
/// that moment, which is never started again for them.
fn describe_loop(
    rx: Receiver<Job>,
    describer: &impl Describer,
    mut done: impl FnMut(u64, Result<String, DescribeError>),
) {
    while let Ok(job) = rx.recv() {
        let card_id = job.card_id;
        let result = catch_unwind(AssertUnwindSafe(|| describe_one(describer, job)))
            .unwrap_or_else(|_| {
                warn!("voice notes: describe: a description panicked");
                Err(DescribeError::Request)
            });
        // Taken now, before the answer goes out: what is queued at the moment of the failure.
        let mut queued = Vec::new();
        let no_server = result.as_ref().err().copied().filter(|e| e.no_server());
        if no_server.is_some() {
            while let Ok(job) = rx.try_recv() {
                queued.push(job.card_id);
            }
        }
        done(card_id, result);
        if let (Some(error), false) = (no_server, queued.is_empty()) {
            info!(
                "voice notes: describe: {} queued descriptions failed with it",
                queued.len()
            );
            for card_id in queued {
                done(card_id, Err(error));
            }
        }
    }
}

/// One description: the input built and the words cut, then the dictation waited out, then the
/// server and the request.
fn describe_one(describer: &impl Describer, job: Job) -> Result<String, DescribeError> {
    let started = Instant::now();
    let samples = match job.wav.as_deref() {
        // An unreadable recording would be sent as silence, and described as silent.
        Some(wav) => describer.sound(wav).ok_or_else(|| {
            warn!("voice notes: describe: the recording could not be read");
            DescribeError::Request
        })?,
        None => Vec::new(),
    };
    let media_secs = samples.len() as f32 / SAMPLE_RATE;
    let tags = describer.tags(&samples);
    let input = DescribeInput {
        words: request::cut_words(&job.words, media_secs),
        samples,
        frames: job.frames,
        tags,
    };
    let requests = request::requests(&input, describer.lang());
    drop(input);

    while describer.dictating() {
        thread::sleep(DICTATION_POLL);
    }
    let result = describer.ensure_running().and_then(|endpoint| {
        let answer = ask_both(describer, &endpoint, &requests);
        describer.touch();
        answer
    });
    let what = match job.entry_id {
        Some(id) => format!("entry {id}"),
        None => "a video with no sound".to_string(),
    };
    match &result {
        Ok(_) => info!(
            "voice notes: describe: {what} described in {} ms",
            started.elapsed().as_millis()
        ),
        Err(error) => warn!(
            "voice notes: describe: {what} not described after {} ms ({})",
            started.elapsed().as_millis(),
            error.reason()
        ),
    }
    result
}

/// What is heard (asked, unless silent), then what is seen. A failed question about the frames
/// leaves what is heard: half a description beats none.
fn ask_both(
    describer: &impl Describer,
    endpoint: &(String, String),
    requests: &request::Requests,
) -> Result<String, DescribeError> {
    let heard = match &requests.heard {
        request::Heard::Silent(line) => (*line).to_string(),
        request::Heard::Ask(body) => describer.request(endpoint, body)?,
    };
    let seen = match &requests.seen {
        Some(body) => match describer.request(endpoint, body) {
            Ok(seen) => Some(seen),
            Err(error) => {
                warn!(
                    "voice notes: describe: the frames were not described ({})",
                    error.reason()
                );
                None
            }
        },
        None => None,
    };
    Ok(request::compose(&heard, seen.as_deref()))
}

/// The app's describer: History's WAV, the engine, the settings' language and a loopback client.
struct AppDescriber {
    app: AppHandle,
    /// Built once, with [`server::REQUEST_TIMEOUT`]; `None` if it couldn't be.
    client: Option<reqwest::Client>,
    /// Loaded on first use, on the describe thread; `None` until then or while it can't be.
    tagger: std::cell::RefCell<Option<tagger::Tagger>>,
    /// When the tagger last couldn't be had: it is tried again only [`START_RETRY_AFTER`] later,
    /// not (with a warning) for every description.
    tagger_missed: std::cell::Cell<Option<Instant>>,
}

impl AppDescriber {
    /// The tagger, loaded now if its files are verified. `None` (a failed load is warned about)
    /// when it isn't downloaded or doesn't load: the description goes on without tags. One not
    /// downloaded is fetched in the background, as turning the setting on would (an owner who
    /// turned it on before the tagger existed has it on already).
    fn load_tagger(&self) -> Option<tagger::Tagger> {
        let ready = |asset: &Asset| match assets::state(&self.app, asset) {
            AssetState::Ready(path) => Some(path),
            _ => None,
        };
        let files = (
            ready(&crate::tts::ONNX_RUNTIME),
            ready(&DESCRIBE_TAGGER),
            ready(&DESCRIBE_TAGGER_LABELS),
        );
        let (Some(runtime), Some(model), Some(labels)) = files else {
            let engine = self.app.try_state::<DescribeEngine>();
            if let Some(engine) = engine.filter(|_| crate::voice_notes::describe_on(&self.app)) {
                info!("voice notes: describe: the tagger isn't downloaded; fetching it");
                engine.on_in_background(&self.app);
            }
            return None;
        };
        let runtime = runtime
            .join("onnxruntime")
            .join("capi")
            .join("onnxruntime.dll");
        let started = Instant::now();
        match tagger::Tagger::load(&runtime, &model, &labels) {
            Ok(tagger) => {
                info!(
                    "voice notes: describe: tagger loaded in {} ms",
                    started.elapsed().as_millis()
                );
                Some(tagger)
            }
            Err(reason) => {
                warn!("voice notes: describe: no tagger ({reason})");
                None
            }
        }
    }
}

impl Describer for AppDescriber {
    fn dictating(&self) -> bool {
        crate::tray::dictation_in_progress(&self.app)
    }

    fn sound(&self, wav: &Path) -> Option<Vec<f32>> {
        // The error can hold the path: it is never logged.
        crate::audio_toolkit::read_wav_samples(wav).ok()
    }

    fn lang(&self) -> Lang {
        Lang::from_app_language(&crate::settings::get_settings(&self.app).app_language)
    }

    fn tags(&self, samples: &[f32]) -> Vec<request::Tag> {
        let mut slot = self.tagger.borrow_mut();
        let missed = self.tagger_missed.get().map(|at| at.elapsed());
        if slot.is_none() && may_start(missed) {
            *slot = self.load_tagger();
            self.tagger_missed.set(slot.is_none().then(Instant::now));
        }
        let Some(tagger) = slot.as_mut() else {
            return Vec::new();
        };
        let started = Instant::now();
        match tagger.tags(samples) {
            Ok(tags) => {
                debug!(
                    "voice notes: describe: tagged in {} ms",
                    started.elapsed().as_millis()
                );
                tags
            }
            Err(reason) => {
                warn!("voice notes: describe: not tagged ({reason})");
                Vec::new()
            }
        }
    }

    fn ensure_running(&self) -> Result<(String, String), DescribeError> {
        let engine = self
            .app
            .try_state::<DescribeEngine>()
            .ok_or(DescribeError::StartFailed)?;
        block_on(engine.ensure_running(&self.app))
    }

    fn request(
        &self,
        (base_url, key): &(String, String),
        body: &Value,
    ) -> Result<String, DescribeError> {
        let client = self.client.as_ref().ok_or(DescribeError::Request)?;
        let failure = |e: reqwest::Error| {
            if e.is_timeout() {
                DescribeError::Timeout
            } else {
                DescribeError::Request
            }
        };
        block_on(async {
            let response = client
                .post(format!("{base_url}/chat/completions"))
                .bearer_auth(key)
                .json(body)
                .send()
                .await
                .map_err(failure)?;
            if !response.status().is_success() {
                return Err(DescribeError::Request);
            }
            let answer: Value = response.json().await.map_err(failure)?;
            request::parse(&answer).ok_or(DescribeError::Request)
        })
    }

    fn touch(&self) {
        if let Some(engine) = self.app.try_state::<DescribeEngine>() {
            engine.touch();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::time::{Duration, Instant};

    #[test]
    fn describe_assets_match_the_spec() {
        let base = "https://huggingface.co/ggml-org/gemma-4-E4B-it-GGUF/resolve/main/";
        assert_eq!(DESCRIBE_MODEL.id, "describe-model");
        assert_eq!(DESCRIBE_MODEL.dest, "describe/gemma-4-E4B-it-Q4_0.gguf");
        assert_eq!(
            DESCRIBE_MODEL.url,
            format!("{base}gemma-4-E4B-it-Q4_0.gguf")
        );
        assert_eq!(DESCRIBE_MODEL.size, 4_590_807_392);
        assert_eq!(
            DESCRIBE_MODEL.sha256,
            "a555b900214b477d8880e7832e0b8925e139b0159640036b09fe472b6f2097f2"
        );
        assert!(!DESCRIBE_MODEL.unzip);

        assert_eq!(DESCRIBE_PROJECTOR.id, "describe-projector");
        assert_eq!(
            DESCRIBE_PROJECTOR.dest,
            "describe/mmproj-gemma-4-E4B-it-Q8_0.gguf"
        );
        assert_eq!(
            DESCRIBE_PROJECTOR.url,
            format!("{base}mmproj-gemma-4-E4B-it-Q8_0.gguf")
        );
        assert_eq!(DESCRIBE_PROJECTOR.size, 559_874_848);
        assert_eq!(
            DESCRIBE_PROJECTOR.sha256,
            "9257f21a0f5358204b4a612cff83fad2e56412f4f607f0049331ce60c0cf9d34"
        );
        assert!(!DESCRIBE_PROJECTOR.unzip);

        // The tagger and its labels, from one pinned revision of mispeech/ced-mini.
        let ced = "https://huggingface.co/mispeech/ced-mini/resolve/26c3ebcae85d4330f4fc26763f029539a3afcda0/";
        assert_eq!(DESCRIBE_TAGGER.id, "describe-tagger");
        assert_eq!(DESCRIBE_TAGGER.dest, "describe/ced-mini.onnx");
        assert_eq!(DESCRIBE_TAGGER.url, format!("{ced}model.onnx"));
        assert_eq!(DESCRIBE_TAGGER.size, 10_890_069);
        assert_eq!(
            DESCRIBE_TAGGER.sha256,
            "2a86374dbe1fa03e96b0acf6a02618ac71852d12aa3d72a030b062ff1e5c5434"
        );
        assert_eq!(DESCRIBE_TAGGER_LABELS.id, "describe-tagger-labels");
        assert_eq!(DESCRIBE_TAGGER_LABELS.dest, "describe/ced-mini.json");
        assert_eq!(DESCRIBE_TAGGER_LABELS.url, format!("{ced}config.json"));
        assert_eq!(DESCRIBE_TAGGER_LABELS.size, 25_058);
        assert_eq!(
            DESCRIBE_TAGGER_LABELS.sha256,
            "4036cba16f3759f5588e731029327969ff30a475fe23268fa698530cd7fd10ea"
        );
        const { assert!(!DESCRIBE_TAGGER.unzip && !DESCRIBE_TAGGER_LABELS.unzip) };
    }

    #[test]
    fn a_failed_start_waits_sixty_seconds() {
        let second = Duration::from_secs(1);
        assert!(may_start(None), "no failure since the last start");
        assert!(!may_start(Some(Duration::ZERO)));
        assert!(!may_start(Some(second * 59)));
        assert!(may_start(Some(second * 60)));

        let engine = DescribeEngine::default();
        assert!(engine.start_allowed());
        *lock(&engine.shared.start_failed_at) = Some(Instant::now());
        assert!(!engine.start_allowed());
        *lock(&engine.shared.start_failed_at) = Instant::now().checked_sub(second * 60);
        assert!(engine.start_allowed());
    }

    /// A request begins with [`DescribeEngine::ensure_running`], which counts as a use, and
    /// ends with [`DescribeEngine::touch`]; it lasts at most `REQUEST_TIMEOUT`, so the idle
    /// stop, two minutes after the last use, never takes the server from under it.
    #[test]
    fn idle_stop_after_two_minutes_spares_a_request_in_flight() {
        let second = Duration::from_secs(1);
        assert!(!idle_stop_due(None), "never used: nothing to stop");
        assert!(!idle_stop_due(Some(second * 119)));
        assert!(idle_stop_due(Some(second * 120)));
        const { assert!(server::REQUEST_TIMEOUT.as_secs() < server::IDLE_STOP.as_secs()) };

        let engine = DescribeEngine::default();
        *lock(&engine.shared.last_used) = Instant::now().checked_sub(second * 120);
        assert!(
            idle_stop_due(engine.idle_for()),
            "two minutes without a request"
        );
        // A request handed out now, still in flight a full request timeout later.
        engine.touch();
        let in_flight = engine.idle_for().map(|idle| idle + server::REQUEST_TIMEOUT);
        assert!(!idle_stop_due(in_flight));
    }

    #[test]
    fn the_exit_latches() {
        let engine = DescribeEngine::default();
        assert!(!engine.exiting());
        engine.stop_for_exit();
        assert!(engine.exiting());
    }

    /// A describer that records what the queue asks of it, in order.
    #[derive(Default)]
    struct Fake {
        events: RefCell<Vec<String>>,
        /// How many more looks find a dictation running.
        dictating_for: RefCell<u32>,
        starts: RefCell<u32>,
        fail_first_start: bool,
        /// The length of every recording, in seconds.
        sound_secs: usize,
        /// What the tagger says of every recording.
        tags: Vec<request::Tag>,
    }

    impl Describer for Fake {
        fn dictating(&self) -> bool {
            let mut left = self.dictating_for.borrow_mut();
            if *left == 0 {
                return false;
            }
            *left -= 1;
            self.events.borrow_mut().push("dictating".into());
            true
        }

        fn sound(&self, _wav: &Path) -> Option<Vec<f32>> {
            Some(vec![0.5; self.sound_secs * 16_000])
        }

        fn lang(&self) -> Lang {
            Lang::En
        }

        fn tags(&self, _samples: &[f32]) -> Vec<request::Tag> {
            self.tags.clone()
        }

        fn ensure_running(&self) -> Result<(String, String), DescribeError> {
            let mut starts = self.starts.borrow_mut();
            *starts += 1;
            self.events.borrow_mut().push("start".into());
            if self.fail_first_start && *starts == 1 {
                Err(DescribeError::StartFailed)
            } else {
                Ok(("http://127.0.0.1:1/v1".into(), "key".into()))
            }
        }

        fn request(
            &self,
            _endpoint: &(String, String),
            body: &Value,
        ) -> Result<String, DescribeError> {
            let text = body["messages"][1]["content"]
                .as_array()
                .and_then(|parts| parts.last())
                .and_then(|part| part["text"].as_str())
                .unwrap_or_default()
                .to_string();
            self.events.borrow_mut().push(format!("request {text}"));
            Ok(text)
        }

        fn touch(&self) {
            self.events.borrow_mut().push("touch".into());
        }
    }

    fn job(card_id: u64, words: &str) -> Job {
        Job {
            card_id,
            entry_id: Some(card_id as i64),
            wav: Some(PathBuf::from("entry.wav")),
            words: words.to_string(),
            frames: vec![vec![1, 2, 3]],
        }
    }

    /// Runs `jobs`, all queued before the thread looks, through `fake`: each card id's answer.
    fn run(fake: &Fake, jobs: Vec<Job>) -> Vec<(u64, Result<String, DescribeError>)> {
        let (tx, rx) = mpsc::channel();
        for job in jobs {
            tx.send(job).unwrap();
        }
        drop(tx);
        let mut answers = Vec::new();
        describe_loop(rx, fake, |card_id, result| answers.push((card_id, result)));
        answers
    }

    #[test]
    fn describe_queue_is_ordered() {
        let fake = Fake {
            dictating_for: RefCell::new(2),
            sound_secs: 2,
            ..Fake::default()
        };
        let jobs = (0..10).map(|n| job(n, &format!("word{n}"))).collect();
        let answers = run(&fake, jobs);

        let expected: Vec<(u64, Result<String, DescribeError>)> = (0..10)
            .map(|n| {
                let text = format!(
                    "Automatic speech transcript: \"word{n}\"\nDescribe this audio. Describe what is seen."
                );
                (n, Ok(text))
            })
            .collect();
        assert_eq!(answers, expected);

        // The dictation is waited out before the first start; then each job starts (or finds)
        // the server, asks about the sound, then the frames, and marks it done, one after the
        // other.
        let events = fake.events.into_inner();
        assert_eq!(events[..2], ["dictating", "dictating"]);
        for (n, step) in events[2..].chunks(4).enumerate() {
            assert_eq!(step[0], "start", "job {n}");
            assert!(step[1].starts_with("request ") && step[1].contains(&format!("word{n}")));
            assert_eq!(step[2], "request Describe what is seen.", "job {n}");
            assert_eq!(step[3], "touch", "job {n}");
        }
        assert_eq!(events.len(), 2 + 10 * 4);
    }

    #[test]
    fn failed_start_fails_queued_items_without_retrying() {
        let fake = Fake {
            fail_first_start: true,
            sound_secs: 2,
            ..Fake::default()
        };
        let answers = run(&fake, (0..5).map(|n| job(n, "hola")).collect());
        let expected: Vec<(u64, Result<String, DescribeError>)> = (0..5)
            .map(|n| (n, Err(DescribeError::StartFailed)))
            .collect();
        assert_eq!(answers, expected);
        assert_eq!(*fake.starts.borrow(), 1, "one start attempt");
        assert!(
            !fake
                .events
                .borrow()
                .iter()
                .any(|e| e.starts_with("request")),
            "nothing was sent"
        );
    }

    #[test]
    fn a_job_after_the_failure_tries_again() {
        // The failure covers only what was queued at that moment: a later job starts afresh.
        let fake = Fake {
            fail_first_start: true,
            sound_secs: 2,
            ..Fake::default()
        };
        let (tx, rx) = mpsc::channel();
        tx.send(job(0, "uno")).unwrap();
        let mut answers = Vec::new();
        let mut tx = Some(tx);
        describe_loop(rx, &fake, |card_id, result| {
            answers.push((card_id, result.is_ok()));
            // The next job arrives once the first one failed.
            if let Some(tx) = tx.take() {
                tx.send(job(1, "dos")).unwrap();
            }
        });
        assert_eq!(answers, [(0, false), (1, true)]);
        assert_eq!(*fake.starts.borrow(), 2);
    }

    #[test]
    fn words_are_cut_to_the_first_thirty_seconds() {
        // Two minutes of sound: the words sent are the first quarter of the text.
        let fake = Fake {
            sound_secs: 120,
            ..Fake::default()
        };
        let words = "one two three four five six seven eight";
        let answers = run(&fake, vec![job(0, words)]);
        assert_eq!(
            answers[0].1,
            Ok(
                "Automatic speech transcript: \"one two\"\nDescribe this audio. Describe what is seen."
                    .into()
            )
        );
    }

    #[test]
    fn a_video_with_no_sound_is_described_from_its_frames() {
        let fake = Fake::default();
        let silent = Job {
            entry_id: None,
            wav: None,
            words: String::new(),
            ..job(3, "")
        };
        let answers = run(&fake, vec![silent]);
        // Silence is never asked about: its line is fixed, and only the frames are asked about.
        assert_eq!(
            answers[0].1,
            Ok("Nothing can be heard. Describe what is seen.".into())
        );
        let requests: Vec<String> = fake
            .events
            .borrow()
            .iter()
            .filter(|e| e.starts_with("request"))
            .cloned()
            .collect();
        assert_eq!(requests, ["request Describe what is seen."]);
    }

    #[test]
    fn the_tags_reach_the_question_about_the_sound() {
        let fake = Fake {
            sound_secs: 2,
            tags: vec![request::Tag {
                label: "Whip".into(),
                score: 0.66,
            }],
            ..Fake::default()
        };
        let answers = run(&fake, vec![job(0, "")]);
        assert_eq!(
            answers[0].1,
            Ok("Tags from a sound detector (with their probability; they can be wrong): Whip 0.66\nDescribe this audio. Describe what is seen.".into())
        );
    }

    #[test]
    fn a_failed_question_about_the_frames_keeps_what_is_heard() {
        struct FramesFail(Fake);
        impl Describer for FramesFail {
            fn dictating(&self) -> bool {
                false
            }
            fn sound(&self, wav: &Path) -> Option<Vec<f32>> {
                self.0.sound(wav)
            }
            fn lang(&self) -> Lang {
                Lang::En
            }
            fn tags(&self, samples: &[f32]) -> Vec<request::Tag> {
                self.0.tags(samples)
            }
            fn ensure_running(&self) -> Result<(String, String), DescribeError> {
                self.0.ensure_running()
            }
            fn request(&self, e: &(String, String), b: &Value) -> Result<String, DescribeError> {
                match self.0.request(e, b)? {
                    seen if seen == "Describe what is seen." => Err(DescribeError::Request),
                    heard => Ok(heard),
                }
            }
            fn touch(&self) {}
        }
        let fake = FramesFail(Fake {
            sound_secs: 2,
            ..Fake::default()
        });
        let (tx, rx) = mpsc::channel();
        tx.send(job(0, "")).unwrap();
        drop(tx);
        let mut answers = Vec::new();
        describe_loop(rx, &fake, |card_id, result| answers.push((card_id, result)));
        assert_eq!(answers, [(0, Ok("Describe this audio.".into()))]);
    }

    #[test]
    fn an_unreadable_recording_is_not_sent_as_silence() {
        struct Unreadable(Fake);
        impl Describer for Unreadable {
            fn dictating(&self) -> bool {
                false
            }
            fn sound(&self, _wav: &Path) -> Option<Vec<f32>> {
                None
            }
            fn lang(&self) -> Lang {
                Lang::En
            }
            fn tags(&self, samples: &[f32]) -> Vec<request::Tag> {
                self.0.tags(samples)
            }
            fn ensure_running(&self) -> Result<(String, String), DescribeError> {
                self.0.ensure_running()
            }
            fn request(&self, e: &(String, String), b: &Value) -> Result<String, DescribeError> {
                self.0.request(e, b)
            }
            fn touch(&self) {}
        }
        let fake = Unreadable(Fake::default());
        let (tx, rx) = mpsc::channel();
        tx.send(job(0, "hola")).unwrap();
        drop(tx);
        let mut answers = Vec::new();
        describe_loop(rx, &fake, |card_id, result| answers.push((card_id, result)));
        assert_eq!(answers, [(0, Err(DescribeError::Request))]);
        assert_eq!(*fake.0.starts.borrow(), 0, "no server for it");
    }
}
