//! Transcript cleanup: a local llama.cpp `llama-server` on the GPU that
//! removes fillers and false starts before the text is pasted. This module
//! owns the server's lifecycle; the dictation path (Task 8) asks
//! [`CleanupEngine::ensure_running`] for a base URL and sends the request
//! through `llm_client` with the `local_builtin` provider.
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
use std::sync::atomic::{AtomicBool, Ordering};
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

/// The cleanup server, started on demand and stopped when idle for the
/// `model_unload_timeout` setting or when the app exits. Cheap to clone.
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
    watcher: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl CleanupEngine {
    pub fn new() -> Self {
        Self::default()
    }

    /// Downloads the assets if needed, starts the server if it isn't running
    /// and returns its OpenAI-compatible base URL. Failures raise a
    /// `Cleanup` notice; a start failure that points at a file drops that
    /// file's marker so the next call fetches it again.
    pub async fn ensure_running(&self, app: &AppHandle) -> Result<String, CleanupError> {
        if let Some(url) = self.running_url() {
            return Ok(url);
        }
        let _turn = self.shared.starting.lock().await;
        if let Some(url) = self.running_url() {
            return Ok(url);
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
                let url = running.base_url();
                *lock(&self.shared.running) = Some(running);
                self.touch();
                self.start_idle_watcher(app);
                notices::clear(app, NoticeSource::Cleanup);
                Ok(url)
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
        // Dropping `Running` kills and reaps the process.
        drop(lock(&self.shared.running).take());
    }

    /// The base URL if a live server is there; forgets one that died.
    fn running_url(&self) -> Option<String> {
        let mut running = lock(&self.shared.running);
        if let Some(status) = running.as_mut().and_then(Running::exited) {
            log::warn!("llama-server exited on its own ({status}); it will be started again");
            *running = None;
        }
        let url = running.as_ref().map(Running::base_url);
        drop(running);
        if url.is_some() {
            self.touch();
        }
        url
    }

    fn touch(&self) {
        *lock(&self.shared.last_used) = Some(Instant::now());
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

    /// One background task per engine that stops the server once it has
    /// been idle for `model_unload_timeout`.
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
                let idle = lock(&engine.shared.last_used).map(|t| t.elapsed());
                let running = lock(&engine.shared.running).is_some();
                if running && idle.is_some_and(|idle| idle_expired(idle, timeout)) {
                    log::info!("cleanup server idle for {timeout:?} s; stopping it");
                    engine.stop();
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

/// Whether a server idle for `idle` should stop, given the
/// `model_unload_timeout` in seconds (`None` is "never").
fn idle_expired(idle: Duration, timeout_secs: Option<u64>) -> bool {
    timeout_secs.is_some_and(|secs| idle >= Duration::from_secs(secs))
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
    fn idle_timeout_follows_the_unload_setting() {
        let minute = Duration::from_secs(60);
        assert!(!idle_expired(minute, None), "never");
        assert!(idle_expired(Duration::ZERO, Some(0)), "immediately");
        assert!(!idle_expired(minute * 4, Some(300)));
        assert!(idle_expired(minute * 5, Some(300)));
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
