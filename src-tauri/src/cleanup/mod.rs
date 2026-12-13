//! Transcript cleanup: a local llama.cpp `llama-server` on the GPU that
//! removes fillers and false starts before the text is pasted. This module
//! owns the server's lifecycle; [`dictation`] asks
//! [`CleanupEngine::ensure_running`] for a [`CleanupSession`], sends the
//! request through `llm_client` with the `local_builtin` provider, and drops
//! the session when the request is done.
//!
//! Choices are measured in `docs/benchmarks/cleanup.md`; the design is in
//! `docs/architecture.md` ("Cleanup engine", "Cleanup in dictation").

pub mod dictation;
pub mod download;
pub mod guard;
pub mod local_only;
pub mod prompt;
pub mod repair;
pub mod server;

use crate::assets::{self, ensure_with_retry, Asset, AssetState};
use crate::engine_supervisor::DeviceInfo;
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use server::{BadAsset, Running, StartFailure};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// llama.cpp b12927, Windows x64 Vulkan build: `llama-server.exe` and its
/// DLLs, unpacked into one directory.
pub const LLAMA_SERVER: Asset = Asset {
    id: "llama-server-b12927",
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b12927/llama-b12927-bin-win-vulkan-x64.zip",
    sha256: "c46118e5519f1b5f3718f6326cf3fb68bfc1b7e0dfd103ee70ace4a95f086ad8",
    size: 38_095_546,
    dest: "cleanup/llama-b12927",
    unzip: true,
};

/// Qwen3-4B-Instruct-2507, Q4_K_M (Apache-2.0).
pub const CLEANUP_MODEL: Asset = Asset {
    id: "qwen3-4b-instruct-2507-q4_k_m",
    url: "https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF/resolve/main/Qwen3-4B-Instruct-2507-Q4_K_M.gguf",
    sha256: "3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597",
    size: 2_497_281_120,
    dest: "cleanup/Qwen3-4B-Instruct-2507-Q4_K_M.gguf",
    unzip: false,
};

/// Retries after a failed `ensure`. A download resumes from its `.part`, so
/// a retry costs little.
const ENSURE_RETRIES: u32 = 2;
const ENSURE_BACKOFF: Duration = Duration::from_secs(2);
const IDLE_CHECK: Duration = Duration::from_secs(5);
/// The shortest idle time before the server stops, whatever
/// `model_unload_timeout` says ("Immediately" included): reloading 2.5 GB
/// for every dictation would throw away the warm-up.
const MIN_IDLE: Duration = Duration::from_secs(60);
/// After the server fails to start, dictations don't try again for this
/// long. A failure that persists (out of GPU memory, a hung driver) would
/// otherwise reload the 2.5 GB model on every key press and hold each paste
/// for the full deadline. The `CleanupStartFailed` notice stays up meanwhile;
/// turning cleanup off and on, or a fresh download, ends the wait. Ten
/// minutes, like the download's retry: long enough that a broken setup costs
/// a few tries an hour, short enough that a passing one (a game holding the
/// GPU memory) heals on its own.
const START_RETRY_AFTER: Duration = Duration::from_secs(10 * 60);

/// Whether a dictation may start the server, `since_failure` after its last
/// failed start (`None`: none since the last success).
fn may_start(since_failure: Option<Duration>) -> bool {
    since_failure.is_none_or(|since| since >= START_RETRY_AFTER)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CleanupError {
    /// An asset could not be downloaded and verified.
    Download(String),
    /// The server would not start or become healthy.
    Start(String),
    /// llama.cpp lists no Vulkan device cleanup may use (the transcription
    /// GPU or an NVIDIA one); cleanup never runs on the CPU.
    NoGpu,
    /// The app is exiting; no server starts or stays.
    ShuttingDown,
}

impl std::fmt::Display for CleanupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Download(e) => write!(f, "cleanup download failed: {e}"),
            Self::Start(e) => write!(f, "cleanup server failed to start: {e}"),
            Self::NoGpu => write!(f, "no NVIDIA or transcription GPU for the cleanup server"),
            Self::ShuttingDown => write!(f, "the app is exiting"),
        }
    }
}

impl std::error::Error for CleanupError {}

/// A running server, for one request. Hold it until the request is done:
/// while any session is alive the idle stop waits, and dropping it counts as
/// the server's last use.
pub struct CleanupSession {
    /// OpenAI-compatible base URL (`http://127.0.0.1:<port>/v1`).
    pub base_url: String,
    /// Send as the bearer token; the server refuses requests without it.
    pub api_key: String,
    _lease: Lease,
}

/// One in-flight request. Created under the `running` lock, so the idle stop
/// never sees a count of zero for a session it is about to hand out.
struct Lease {
    shared: Arc<Shared>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        // Touch first: an idle check that sees no request in flight must
        // also see this one's end as the last use, not an older one.
        self.shared.touch();
        self.shared.in_flight.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The cleanup server, started on demand and stopped when idle for the
/// `model_unload_timeout` setting (at least [`MIN_IDLE`]) or when the app
/// exits. Cheap to clone.
#[derive(Clone, Default)]
pub struct CleanupEngine {
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    /// Serializes starts, so two callers never spawn two servers.
    starting: tokio::sync::Mutex<()>,
    running: Mutex<Option<Running>>,
    last_used: Mutex<Option<Instant>>,
    /// Sessions handed out and not yet dropped.
    in_flight: AtomicUsize,
    watcher: AtomicBool,
    /// `llama-server --list-devices` output, once it listed something: the
    /// Vulkan devices don't change while the app runs.
    devices: Mutex<Option<String>>,
    /// The start a recording kicked off, for its stop to await
    /// ([`dictation`]).
    pending: Mutex<Option<tauri::async_runtime::JoinHandle<dictation::Prepared>>>,
    /// A background download ([`download`]) is running.
    downloading: AtomicBool,
    /// When the last background download failed.
    download_failed_at: Mutex<Option<Instant>>,
    /// When the server last failed to start, if it hasn't started since.
    start_failed_at: Mutex<Option<Instant>>,
    /// Set on the app's exit: no server is kept from then on.
    exiting: AtomicBool,
}

impl Shared {
    fn touch(&self) {
        *lock(&self.last_used) = Some(Instant::now());
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Puts a server that just started into `slot`, unless the app is exiting:
/// then it is handed back, to be dropped (killed).
pub(crate) fn keep_unless_exiting<T>(
    slot: &mut Option<T>,
    exiting: &AtomicBool,
    started: T,
) -> Result<(), T> {
    if exiting.load(Ordering::SeqCst) {
        return Err(started);
    }
    *slot = Some(started);
    Ok(())
}

impl CleanupEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Downloads the assets if needed, starts the server if it isn't running
    /// and returns a session for one request. Failures raise a `Cleanup`
    /// notice; a start failure that points at a file drops that file's marker
    /// so the next call fetches it again.
    pub async fn ensure_running(&self, app: &AppHandle) -> Result<CleanupSession, CleanupError> {
        if self.exiting() {
            return Err(CleanupError::ShuttingDown);
        }
        if let Some(session) = self.running_session() {
            return Ok(session);
        }
        let _turn = self.shared.starting.lock().await;
        if let Some(session) = self.running_session() {
            return Ok(session);
        }

        let (server_dir, model) = match self.ensure_assets(app).await {
            Ok(paths) => paths,
            Err(e) => {
                raise(app, NoticeCode::CleanupDownloadFailed, &e);
                return Err(CleanupError::Download(e));
            }
        };

        let gpu = transcription_gpu_name(app).await;
        match self
            .start_with(&server_dir, &model, gpu.as_deref(), &log_path(app))
            .await
        {
            Ok(session) => {
                *lock(&self.shared.start_failed_at) = None;
                self.start_idle_watcher(app);
                notices::clear(app, NoticeSource::Cleanup);
                Ok(session)
            }
            // The app quit during the start: nothing to report.
            Err(None) if self.exiting() => Err(CleanupError::ShuttingDown),
            // By design, not a failure to report: should_clean stops asking.
            Err(None) => Err(CleanupError::NoGpu),
            Err(Some(failure)) => {
                log::error!("{}", failure.message);
                let asset = failure.bad_asset.and_then(|bad| match bad {
                    BadAsset::Server => Some(&LLAMA_SERVER),
                    BadAsset::Model => Some(&CLEANUP_MODEL),
                    // Cleanup's server has no projector.
                    BadAsset::Projector => None,
                });
                if let Some(asset) = asset {
                    log::warn!(
                        "dropping the verified marker of {} to fetch it again",
                        asset.id
                    );
                    if let Err(e) = assets::invalidate(app, asset) {
                        log::warn!("{e}");
                    }
                }
                *lock(&self.shared.start_failed_at) = Some(Instant::now());
                raise(app, NoticeCode::CleanupStartFailed, &failure.message);
                Err(CleanupError::Start(failure.message))
            }
        }
    }

    /// Starts the server from verified assets on the device cleanup may use
    /// and returns a session on it. `Err(None)` when there is no such device.
    /// Needs no app, so the on-device test drives it directly.
    pub(crate) async fn start_with(
        &self,
        server_dir: &Path,
        model: &Path,
        gpu: Option<&str>,
        log_path: &Path,
    ) -> Result<CleanupSession, Option<StartFailure>> {
        let listed = self.device_listing(server_dir).await;
        let Some(device) = server::choose_vulkan_device(&listed, gpu) else {
            log::warn!(
                "no Vulkan device named {gpu:?} and no NVIDIA GPU, so no cleanup. Devices: {}",
                listed.trim()
            );
            return Err(None);
        };
        log::info!(
            "cleanup server will use Vulkan{device} ({}); transcription GPU: {gpu:?}",
            server::device_name(&listed, device)
        );
        let running = server::start(server_dir, model, device, log_path)
            .await
            .map_err(Some)?;
        let (base_url, api_key) = (running.base_url(), running.api_key().to_string());
        let lease = {
            let mut slot = lock(&self.shared.running);
            if let Err(late) = keep_unless_exiting(&mut slot, &self.shared.exiting, running) {
                drop(slot);
                log::info!("the app is exiting; stopping the cleanup server that just started");
                drop(late);
                return Err(None);
            }
            self.lease()
        };
        Ok(CleanupSession {
            base_url,
            api_key,
            _lease: lease,
        })
    }

    /// The device listing, run once per app session (it is the slow part of
    /// a first start). An empty listing (it failed or timed out) is not kept.
    pub(crate) async fn device_listing(&self, server_dir: &Path) -> String {
        if let Some(listed) = lock(&self.shared.devices).clone() {
            return listed;
        }
        let listed = server::list_devices(&server::exe_path(server_dir)).await;
        if !listed.trim().is_empty() {
            *lock(&self.shared.devices) = Some(listed.clone());
        }
        listed
    }

    /// Whether the server would get a GPU: the transcription GPU (`gpu`) or
    /// an NVIDIA one, once the device listing has run; before that, judged
    /// from transcription's `devices` ([`discrete_gpu_for_cleanup`]).
    pub(crate) fn would_use_gpu(&self, gpu: Option<&str>, devices: &[DeviceInfo]) -> bool {
        match lock(&self.shared.devices).as_deref() {
            Some(listed) => server::choose_vulkan_device(listed, gpu).is_some(),
            None => discrete_gpu_for_cleanup(devices, gpu),
        }
    }

    /// Both assets are downloaded and verified (the server may not be running).
    pub fn is_ready(&self, app: &AppHandle) -> bool {
        [&LLAMA_SERVER, &CLEANUP_MODEL]
            .iter()
            .all(|a| matches!(assets::state(app, a), AssetState::Ready(_)))
    }

    /// Whether the server would get a GPU now (see [`Self::would_use_gpu`]).
    async fn on_gpu(&self, app: &AppHandle) -> bool {
        let listed = lock(&self.shared.devices).is_some();
        let gpu = transcription_gpu_name(app).await;
        let devices = if listed {
            Vec::new()
        } else {
            transcription_devices(app).await
        };
        self.would_use_gpu(gpu.as_deref(), &devices)
    }

    /// Whether a dictation may try to start the server ([`START_RETRY_AFTER`]).
    pub(crate) fn start_allowed(&self) -> bool {
        may_start(lock(&self.shared.start_failed_at).map(|at| at.elapsed()))
    }

    /// Lets the next dictation try to start the server again.
    pub(crate) fn forget_start_failure(&self) {
        *lock(&self.shared.start_failed_at) = None;
    }

    /// Kills the server unless a request is using it.
    pub fn stop_if_idle(&self) {
        let running = {
            let mut slot = lock(&self.shared.running);
            if self.shared.in_flight.load(Ordering::SeqCst) == 0 {
                slot.take()
            } else {
                None
            }
        };
        drop(running);
    }

    /// Whether the app is exiting ([`Self::stop_for_exit`]).
    fn exiting(&self) -> bool {
        self.shared.exiting.load(Ordering::SeqCst)
    }

    /// Kills the server and keeps any start still in flight from keeping
    /// one: called on `RunEvent::Exit`. The latch is set under the `running`
    /// lock, where a start stores its server, so a cold start that finishes
    /// after this kills its own server instead (as `tts::stop_on_exit` keeps
    /// read-aloud workers from starting).
    pub fn stop_for_exit(&self) {
        let running = {
            let mut slot = lock(&self.shared.running);
            self.shared.exiting.store(true, Ordering::SeqCst);
            slot.take()
        };
        // Taken under the lock, dropped (killed and reaped) after it.
        drop(running);
    }

    /// A session on the live server, if there is one; forgets one that died.
    pub(crate) fn running_session(&self) -> Option<CleanupSession> {
        let mut running = lock(&self.shared.running);
        if let Some(status) = running.as_mut().and_then(Running::exited) {
            log::warn!("llama-server exited on its own ({status}); it will be started again");
            *running = None;
        }
        let live = running.as_ref()?;
        Some(CleanupSession {
            base_url: live.base_url(),
            api_key: live.api_key().to_string(),
            _lease: self.lease(),
        })
    }

    /// Counts one more request in flight. Call with `running` locked.
    fn lease(&self) -> Lease {
        self.shared.in_flight.fetch_add(1, Ordering::SeqCst);
        self.shared.touch();
        Lease {
            shared: self.shared.clone(),
        }
    }

    async fn ensure_assets(&self, app: &AppHandle) -> Result<(PathBuf, PathBuf), String> {
        let server = ensure_with_retry(
            || assets::ensure(app, &LLAMA_SERVER, |_, _| {}),
            ENSURE_RETRIES,
            ENSURE_BACKOFF,
        )
        .await?;
        let model = ensure_with_retry(
            || assets::ensure(app, &CLEANUP_MODEL, |_, _| {}),
            ENSURE_RETRIES,
            ENSURE_BACKOFF,
        )
        .await?;
        Ok((server, model))
    }

    /// One background task per engine that stops the server once no request
    /// is in flight and it has been idle for `model_unload_timeout` (at least
    /// [`MIN_IDLE`]).
    fn start_idle_watcher(&self, app: &AppHandle) {
        if self.shared.watcher.swap(true, Ordering::SeqCst) {
            return;
        }
        let (engine, app) = (self.clone(), app.clone());
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(IDLE_CHECK).await;
                let timeout = crate::settings::get_settings(&app)
                    .model_unload_timeout
                    .to_seconds();
                // Decided and taken under the `running` lock, which is also
                // where sessions are handed out; dropped (killed) after it.
                let stopped = {
                    let mut slot = lock(&engine.shared.running);
                    let idle = lock(&engine.shared.last_used).map(|t| t.elapsed());
                    let in_flight = engine.shared.in_flight.load(Ordering::SeqCst);
                    let stop = slot.is_some()
                        && idle.is_some_and(|idle| should_stop(idle, in_flight, timeout));
                    if stop {
                        slot.take()
                    } else {
                        None
                    }
                };
                if let Some(running) = stopped {
                    log::info!("cleanup server idle (unload timeout {timeout:?} s); stopping it");
                    drop(running);
                }
            }
        });
    }
}

/// Turns the cleanup pass on the main shortcut on or off. Turning it off also
/// stops the server, unless a request is using it, to free the GPU memory.
#[tauri::command]
#[specta::specta]
pub fn change_cleanup_enabled_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = crate::settings::get_settings(&app);
    settings.cleanup_enabled = enabled;
    crate::settings::write_settings(&app, settings);
    if let Some(engine) = app.try_state::<CleanupEngine>() {
        if enabled {
            // Turning it back on is the user's way to retry a failed start.
            engine.forget_start_failure();
        } else {
            engine.stop_if_idle();
        }
    }
    Ok(())
}

/// Stops the server when the app exits. The Windows job object covers a
/// crash; this covers a normal quit on every platform.
pub fn stop_on_exit(app: &AppHandle) {
    if let Some(engine) = app.try_state::<CleanupEngine>() {
        engine.stop_for_exit();
    }
}

/// Whether the idle stop should take the server down: never while a request
/// is in flight, never for a `model_unload_timeout` of `None` ("never"), and
/// otherwise after that many seconds, but no sooner than [`MIN_IDLE`].
pub(crate) fn should_stop(idle: Duration, in_flight: usize, timeout_secs: Option<u64>) -> bool {
    in_flight == 0
        && timeout_secs.is_some_and(|secs| idle >= Duration::from_secs(secs).max(MIN_IDLE))
}

fn raise(app: &AppHandle, code: NoticeCode, detail: &str) {
    notices::raise(
        app,
        Notice::new(code, NoticeSource::Cleanup).with_detail(detail.to_string()),
    );
}

/// The name of the GPU transcription loads on, so cleanup uses the same one.
pub(crate) async fn transcription_gpu_name(app: &AppHandle) -> Option<String> {
    use crate::managers::transcription::TranscriptionManager;
    let app = app.clone();
    tokio::task::spawn_blocking(move || {
        let tm = app.try_state::<Arc<TranscriptionManager>>()?;
        crate::managers::transcription::transcription_gpu_name(&tm)
    })
    .await
    .ok()
    .flatten()
}

/// Before llama-server's own device listing (which needs the 38 MB server,
/// downloaded with the model): whether the server would get a discrete GPU,
/// from transcription's device list. That is the transcription GPU
/// (`transcription_gpu`, a device label) if it is discrete, or any discrete
/// NVIDIA GPU, the server's fallback. An integrated GPU alone never counts,
/// so a machine that can't run cleanup doesn't download its 2.5 GB.
fn discrete_gpu_for_cleanup(devices: &[DeviceInfo], transcription_gpu: Option<&str>) -> bool {
    devices
        .iter()
        .filter(|d| d.device_type == transcribe_cpp::DeviceType::Gpu)
        .any(|d| {
            Some(d.label()) == transcription_gpu
                || d.label().to_ascii_lowercase().contains("nvidia")
        })
}

/// The devices transcription's engine listed (none before its first list).
async fn transcription_devices(app: &AppHandle) -> Vec<DeviceInfo> {
    use crate::managers::transcription::TranscriptionManager;
    let app = app.clone();
    tokio::task::spawn_blocking(move || {
        app.try_state::<Arc<TranscriptionManager>>()
            .and_then(|tm| crate::managers::transcription::transcription_devices(&tm))
    })
    .await
    .ok()
    .flatten()
    .unwrap_or_default()
}

fn log_path(app: &AppHandle) -> PathBuf {
    let dir = crate::portable::app_log_dir(app).unwrap_or_else(|_| std::env::temp_dir());
    let _ = std::fs::create_dir_all(&dir);
    dir.join("llama-server.log")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine_supervisor::DeviceInfo;
    use std::sync::atomic::AtomicU32;
    use transcribe_cpp::DeviceType;

    #[test]
    fn idle_stop_follows_the_unload_setting() {
        let minute = Duration::from_secs(60);
        assert!(!should_stop(minute * 600, 0, None), "never");
        assert!(!should_stop(minute * 4, 0, Some(300)));
        assert!(should_stop(minute * 5, 0, Some(300)));
    }

    #[test]
    fn idle_stop_waits_at_least_a_minute() {
        let second = Duration::from_secs(1);
        for short in [Some(0), Some(15)] {
            // "Immediately" and the 15 s debug option.
            assert!(!should_stop(second * 59, 0, short), "{short:?}");
            assert!(should_stop(second * 60, 0, short), "{short:?}");
        }
    }

    #[test]
    fn idle_stop_never_kills_a_request_in_flight() {
        let hour = Duration::from_secs(3600);
        for timeout in [Some(0), Some(300)] {
            assert!(!should_stop(hour, 1, timeout));
            assert!(!should_stop(hour, 3, timeout));
        }
    }

    const LAPTOP_DEVICES: &str = "Available devices:\n  \
        Vulkan0: AMD Radeon (TM) 860M Graphics (16394 MiB, 15574 MiB free)\n  \
        Vulkan1: NVIDIA GeForce RTX 5070 Laptop GPU (7891 MiB, 7123 MiB free)\n";

    fn device(name: &str, device_type: DeviceType) -> DeviceInfo {
        DeviceInfo {
            name: name.to_string(),
            description: name.to_string(),
            kind: "vulkan".to_string(),
            device_type,
            device_id: Some(format!("0000:{name}")),
            memory_total: 8 << 30,
            index: None,
            key: format!("vulkan:{name}"),
        }
    }

    const RADEON: &str = "AMD Radeon (TM) 860M Graphics";
    const RTX: &str = "NVIDIA GeForce RTX 5070 Laptop GPU";

    /// Review fix (I1): before the device listing, an integrated GPU alone
    /// no longer counts, so a machine that can never run cleanup doesn't
    /// download its 2.5 GB.
    #[test]
    fn before_the_device_listing_only_a_discrete_gpu_counts() {
        let engine = CleanupEngine::new();
        let cpu = device("CPU", DeviceType::Cpu);
        let igpu = device(RADEON, DeviceType::Igpu);
        let rtx = device(RTX, DeviceType::Gpu);
        let amd = device("AMD Radeon RX 7600", DeviceType::Gpu);

        // Integrated only, whether or not transcription uses it.
        let integrated = [cpu.clone(), igpu.clone()];
        assert!(!engine.would_use_gpu(None, &integrated));
        assert!(!engine.would_use_gpu(Some(RADEON), &integrated));
        assert!(!engine.would_use_gpu(None, &[]));

        // A discrete NVIDIA GPU is llama.cpp's fallback: it counts even with
        // transcription on the CPU or the integrated GPU.
        let laptop = [cpu.clone(), igpu.clone(), rtx.clone()];
        assert!(engine.would_use_gpu(None, &laptop));
        assert!(engine.would_use_gpu(Some(RADEON), &laptop));
        assert!(engine.would_use_gpu(Some(RTX), &laptop));

        // Another discrete GPU counts only as transcription's GPU, which
        // the server is matched to by name.
        let amd_desktop = [cpu, amd];
        assert!(engine.would_use_gpu(Some("AMD Radeon RX 7600"), &amd_desktop));
        assert!(!engine.would_use_gpu(None, &amd_desktop));
    }

    #[test]
    fn after_the_device_listing_only_a_usable_vulkan_device_counts() {
        let engine = CleanupEngine::new();
        *lock(&engine.shared.devices) = Some(LAPTOP_DEVICES.to_string());
        // CPU transcription still gets the NVIDIA GPU for cleanup.
        assert!(engine.would_use_gpu(None, &[]));

        let amd_only = "Available devices:\n  \
                        Vulkan0: AMD Radeon (TM) 860M Graphics (16394 MiB, 15574 MiB free)\n";
        *lock(&engine.shared.devices) = Some(amd_only.to_string());
        let rtx = [device(RTX, DeviceType::Gpu)];
        assert!(!engine.would_use_gpu(None, &rtx), "no NVIDIA, no match");
        // Picked for transcription, the integrated GPU gets cleanup too.
        assert!(engine.would_use_gpu(Some("AMD Radeon (TM) 860M Graphics"), &[]));
    }

    /// Review fix (M3): a cold start still in flight when the app quits
    /// must not leave a server behind `stop_on_exit`.
    #[test]
    fn a_start_that_finishes_after_the_exit_is_not_kept() {
        let exiting = AtomicBool::new(false);
        let mut slot = None;
        assert_eq!(keep_unless_exiting(&mut slot, &exiting, "server"), Ok(()));
        assert_eq!(slot, Some("server"));

        let mut slot = None;
        exiting.store(true, Ordering::SeqCst);
        assert_eq!(
            keep_unless_exiting(&mut slot, &exiting, "late server"),
            Err("late server"),
            "handed back to be dropped, which kills it"
        );
        assert_eq!(slot, None);
    }

    #[test]
    fn stopping_for_the_exit_latches() {
        let engine = CleanupEngine::new();
        assert!(!engine.exiting());
        engine.stop_for_exit();
        assert!(engine.exiting());
    }

    #[test]
    fn a_failed_start_waits_ten_minutes_before_the_next_try() {
        let minute = Duration::from_secs(60);
        assert!(may_start(None), "no failure since the last start");
        assert!(!may_start(Some(Duration::ZERO)));
        assert!(!may_start(Some(minute * 9)));
        assert!(may_start(Some(minute * 10)));

        let engine = CleanupEngine::new();
        assert!(engine.start_allowed());
        *lock(&engine.shared.start_failed_at) = Some(Instant::now());
        assert!(!engine.start_allowed());
        engine.forget_start_failure();
        assert!(engine.start_allowed());
    }

    #[test]
    fn stopping_when_idle_spares_a_request_in_flight() {
        let engine = CleanupEngine::new();
        let lease = engine.lease();
        engine.stop_if_idle();
        assert_eq!(engine.shared.in_flight.load(Ordering::SeqCst), 1);
        drop(lease);
    }

    #[test]
    fn a_session_lease_counts_in_flight_and_touches_on_drop() {
        let engine = CleanupEngine::new();
        let first = engine.lease();
        let second = engine.lease();
        assert_eq!(engine.shared.in_flight.load(Ordering::SeqCst), 2);

        *lock(&engine.shared.last_used) = None;
        drop(first);
        assert_eq!(engine.shared.in_flight.load(Ordering::SeqCst), 1);
        assert!(lock(&engine.shared.last_used).is_some(), "drop is a use");
        drop(second);
        assert_eq!(engine.shared.in_flight.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn ensure_is_retried_twice_then_gives_up() {
        let calls = AtomicU32::new(0);
        let result = ensure_with_retry(
            || async {
                calls.fetch_add(1, Ordering::SeqCst);
                Err::<PathBuf, _>("offline".to_string())
            },
            ENSURE_RETRIES,
            Duration::ZERO,
        )
        .await;
        assert_eq!(result, Err("offline".to_string()));
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn a_retry_that_succeeds_returns_the_path() {
        let calls = AtomicU32::new(0);
        let result = ensure_with_retry(
            || async {
                match calls.fetch_add(1, Ordering::SeqCst) {
                    0 | 1 => Err("dropped".to_string()),
                    _ => Ok(PathBuf::from("model.gguf")),
                }
            },
            ENSURE_RETRIES,
            Duration::ZERO,
        )
        .await;
        assert_eq!(result, Ok(PathBuf::from("model.gguf")));
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn asset_pins_match_the_benchmark() {
        let doc = include_str!("../../../docs/benchmarks/cleanup.md");
        for asset in [&LLAMA_SERVER, &CLEANUP_MODEL] {
            assert!(doc.contains(asset.url), "{} url", asset.id);
            assert!(doc.contains(asset.sha256), "{} sha256", asset.id);
            assert!(doc.contains(&asset.size.to_string()), "{} size", asset.id);
        }
        const { assert!(LLAMA_SERVER.unzip && !CLEANUP_MODEL.unzip) };
    }
}
