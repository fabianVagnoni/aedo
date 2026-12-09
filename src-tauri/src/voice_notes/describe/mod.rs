//! Descriptions of stickers and videos (spec §5.4): the description server's assets and
//! lifecycle. Task 14 adds the request, Task 15 the setting and its downloads ([`download`]),
//! Task 16 the description itself.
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

pub(crate) mod download;
// Used by Task 16's description; until then only the warm-up reaches the prompt.
#[allow(dead_code)]
mod request;
mod server;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use log::{info, warn};
use tauri::{AppHandle, Manager};

use super::lock;
use crate::assets::{self, Asset, AssetState};
use crate::cleanup::server::{choose_vulkan_device, BadAsset, Running};
use crate::cleanup::{keep_unless_exiting, CleanupEngine, LLAMA_SERVER};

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

/// After a failed start, no new start for this long: a failure that persists (the GPU memory
/// full) would otherwise reload 5 GB for every item. Each item meanwhile keeps its words.
const START_RETRY_AFTER: Duration = Duration::from_secs(60);
/// How often the idle thread looks.
const IDLE_CHECK: Duration = Duration::from_secs(5);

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

#[cfg(test)]
mod tests {
    use super::*;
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
}
