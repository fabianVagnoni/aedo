//! Transcript cleanup: a local llama.cpp `llama-server` on the GPU that
//! removes fillers and false starts before the text is pasted. This module
//! owns the server's lifecycle; the dictation path (Task 8) asks
//! [`CleanupEngine::ensure_running`] for a [`CleanupSession`], sends the
//! request through `llm_client` with the `local_builtin` provider, and drops
//! the session when the request is done.
//!
//! Choices are measured in `docs/benchmarks/cleanup.md`; the design is in
//! `docs/architecture.md` ("Cleanup engine").

#![allow(dead_code)] // Task 8 wires ensure_running into dictation.

pub mod server;

use crate::assets::{self, Asset, AssetState};
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use server::{BadAsset, Running};
use std::future::Future;
use std::path::PathBuf;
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

/// The cleanup system prompt the benchmark measured. The warm-up sends it
/// so the server caches its tokens; the dictation request must send the
/// same text, trimmed, to hit that cache.
pub const SYSTEM_PROMPT: &str = include_str!("../../../scripts/cleanup_prompt.txt");

/// Retries after a failed `ensure`. A download resumes from its `.part`, so
/// a retry costs little.
const ENSURE_RETRIES: u32 = 2;
const ENSURE_BACKOFF: Duration = Duration::from_secs(2);
const IDLE_CHECK: Duration = Duration::from_secs(5);
/// The shortest idle time before the server stops, whatever
/// `model_unload_timeout` says ("Immediately" included): reloading 2.5 GB
/// for every dictation would throw away the warm-up.
const MIN_IDLE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CleanupError {
    /// An asset could not be downloaded and verified.
    Download(String),
    /// The server would not start or become healthy.
    Start(String),
}

impl std::fmt::Display for CleanupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Download(e) => write!(f, "cleanup download failed: {e}"),
            Self::Start(e) => write!(f, "cleanup server failed to start: {e}"),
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
}

impl Shared {
    fn touch(&self) {
        *lock(&self.last_used) = Some(Instant::now());
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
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
        let log_path = log_path(app);
        match server::start(&server_dir, &model, gpu.as_deref(), &log_path).await {
            Ok(running) => {
                let (base_url, api_key) = (running.base_url(), running.api_key().to_string());
                let lease = {
                    let mut slot = lock(&self.shared.running);
                    *slot = Some(running);
                    self.lease()
                };
                self.start_idle_watcher(app);
                notices::clear(app, NoticeSource::Cleanup);
                Ok(CleanupSession {
                    base_url,
                    api_key,
                    _lease: lease,
                })
            }
            Err(failure) => {
                log::error!("{}", failure.message);
                if let Some(bad) = failure.bad_asset {
                    let asset = match bad {
                        BadAsset::Server => &LLAMA_SERVER,
                        BadAsset::Model => &CLEANUP_MODEL,
                    };
                    log::warn!(
                        "dropping the verified marker of {} to fetch it again",
                        asset.id
                    );
                    if let Err(e) = assets::invalidate(app, asset) {
                        log::warn!("{e}");
                    }
                }
                raise(app, NoticeCode::CleanupStartFailed, &failure.message);
                Err(CleanupError::Start(failure.message))
            }
        }
    }

    /// Both assets are downloaded and verified (the server may not be running).
    pub fn is_ready(&self, app: &AppHandle) -> bool {
        [&LLAMA_SERVER, &CLEANUP_MODEL]
            .iter()
            .all(|a| matches!(assets::state(app, a), AssetState::Ready(_)))
    }

    /// Kills the server if it is running.
    pub fn stop(&self) {
        // Taken under the lock, dropped (killed and reaped) after it.
        let running = lock(&self.shared.running).take();
        drop(running);
    }

    /// A session on the live server, if there is one; forgets one that died.
    fn running_session(&self) -> Option<CleanupSession> {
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

/// Stops the server when the app exits. The Windows job object covers a
/// crash; this covers a normal quit on every platform.
pub fn stop_on_exit(app: &AppHandle) {
    if let Some(engine) = app.try_state::<CleanupEngine>() {
        engine.stop();
    }
}

/// Whether the idle stop should take the server down: never while a request
/// is in flight, never for a `model_unload_timeout` of `None` ("never"), and
/// otherwise after that many seconds, but no sooner than [`MIN_IDLE`].
fn should_stop(idle: Duration, in_flight: usize, timeout_secs: Option<u64>) -> bool {
    in_flight == 0
        && timeout_secs.is_some_and(|secs| idle >= Duration::from_secs(secs).max(MIN_IDLE))
}

/// Runs `attempt` once, then up to `retries` more times after a growing pause.
async fn ensure_with_retry<F, Fut>(
    mut attempt: F,
    retries: u32,
    backoff: Duration,
) -> Result<PathBuf, String>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<PathBuf, String>>,
{
    let mut tries = 0;
    loop {
        match attempt().await {
            Ok(path) => return Ok(path),
            Err(e) if tries < retries => {
                tries += 1;
                log::warn!("cleanup asset failed ({e}); retry {tries} of {retries}");
                tokio::time::sleep(backoff * tries).await;
            }
            Err(e) => return Err(e),
        }
    }
}

fn raise(app: &AppHandle, code: NoticeCode, detail: &str) {
    notices::raise(
        app,
        Notice::new(code, NoticeSource::Cleanup).with_detail(detail.to_string()),
    );
}

/// The name of the GPU transcription loads on, so cleanup uses the same one.
async fn transcription_gpu_name(app: &AppHandle) -> Option<String> {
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

fn log_path(app: &AppHandle) -> PathBuf {
    let dir = crate::portable::app_log_dir(app).unwrap_or_else(|_| std::env::temp_dir());
    let _ = std::fs::create_dir_all(&dir);
    dir.join("llama-server.log")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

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
