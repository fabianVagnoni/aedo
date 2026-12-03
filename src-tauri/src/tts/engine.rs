//! [`TtsEngine`]: the app's handle to Kokoro, which runs in a supervised
//! worker process (see [`super::supervisor`]).

use super::supervisor::{Supervisor, GPU_CRASH_LIMIT};
use super::{espeak, ASSETS, ESPEAK, KOKORO_MODEL, KOKORO_VOICES, ONNX_RUNTIME};
use crate::assets::{self, AssetState};
use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::AppHandle;
use tts_rs::engines::kokoro::{Device, KokoroFiles, LoadOptions};

#[derive(Debug)]
pub enum TtsError {
    /// An asset is not downloaded and verified yet (its id).
    Missing(&'static str),
    /// The engine could not be set up from the files on disk.
    Load(String),
    /// Windows Installer was busy with another installation while espeak-ng
    /// was being unpacked: nothing is wrong, try loading again later.
    Busy(String),
    /// A synthesis failed (bad voice, espeak-ng or ONNX Runtime error).
    Synthesis(String),
    /// The worker process died or hung (a GPU driver fault, say). The next
    /// call starts a new one.
    WorkerCrashed(String),
}

impl fmt::Display for TtsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(id) => write!(f, "{id} is not downloaded yet"),
            Self::Load(e) => write!(f, "could not load the speech engine: {e}"),
            Self::Busy(e) => write!(f, "could not load the speech engine yet: {e}"),
            Self::Synthesis(e) => write!(f, "could not synthesize speech: {e}"),
            Self::WorkerCrashed(e) => write!(f, "the speech engine stopped unexpectedly: {e}"),
        }
    }
}

impl std::error::Error for TtsError {}

impl From<espeak::UnpackError> for TtsError {
    fn from(e: espeak::UnpackError) -> Self {
        match e {
            espeak::UnpackError::Busy(e) => Self::Busy(e),
            espeak::UnpackError::Failed(e) => Self::Load(e),
        }
    }
}

/// Kokoro, loaded once in a worker process and kept warm there. Loading
/// takes a few seconds (graph rewrite, GPU shader compilation, one warm-up
/// synthesis per voice), so do it off the async runtime and before the
/// first request. Dropping the engine stops the worker.
pub struct TtsEngine {
    supervisor: Mutex<Supervisor>,
    on_gpu: AtomicBool,
    graph_rewritten: AtomicBool,
}

// Shared between threads (managed Tauri state): fails to compile otherwise.
const _: () = {
    const fn shareable<T: Send + Sync>() {}
    shareable::<TtsEngine>()
};

impl TtsEngine {
    /// Loads the engine from the verified assets in the app data directory.
    /// Fails with [`TtsError::Missing`] if any is not downloaded yet
    /// (`assets::ensure` each of [`super::ASSETS`] first).
    pub fn load(app: &AppHandle) -> Result<Self, TtsError> {
        for asset in &ASSETS {
            if !matches!(assets::state(app, asset), AssetState::Ready(_)) {
                return Err(TtsError::Missing(asset.id));
            }
        }
        let base = crate::portable::app_data_dir(app).map_err(|e| TtsError::Load(e.to_string()))?;
        Self::load_from(&base)
    }

    /// Loads the engine from asset files laid out under `base` as the app
    /// data directory has them (no verification markers needed).
    pub fn load_from(base: &Path) -> Result<Self, TtsError> {
        Self::load_with(base, &LoadOptions::default())
    }

    /// [`Self::load_from`] with explicit options (GPU or CPU, CPU threads).
    /// Starts the worker and waits until it is warm. A worker that crashes
    /// while loading is replaced, on the CPU after the second GPU crash.
    pub fn load_with(base: &Path, options: &LoadOptions) -> Result<Self, TtsError> {
        let files = kokoro_files(base)?;
        let mut supervisor = Supervisor::new(files.into(), options.clone());
        let mut crashes = 0;
        let loaded = loop {
            match supervisor.ensure_worker() {
                Ok(loaded) => break loaded,
                Err(TtsError::WorkerCrashed(_)) if crashes < GPU_CRASH_LIMIT => crashes += 1,
                Err(e) => return Err(e),
            }
        };
        Ok(Self {
            supervisor: Mutex::new(supervisor),
            on_gpu: AtomicBool::new(loaded.on_gpu),
            graph_rewritten: AtomicBool::new(loaded.graph_rewritten),
        })
    }

    /// Where Kokoro runs: the GPU, or the CPU when no GPU was usable or the
    /// worker crashed on it twice within ten minutes.
    pub fn device(&self) -> Device {
        if self.on_gpu.load(Ordering::Relaxed) {
            Device::Gpu
        } else {
            Device::Cpu
        }
    }

    /// Whether the graph's `STFT` was rewritten as a `Conv`; `false` means
    /// the rewrite failed (logged as an error) and synthesis is slower.
    pub fn graph_rewritten(&self) -> bool {
        self.graph_rewritten.load(Ordering::Relaxed)
    }

    /// Speaks `text` with `voice` (`af_heart`, `ef_dora`, ...) at `speed`
    /// (1.0 is normal). Returns mono samples at [`super::SAMPLE_RATE`].
    /// Blocks for the synthesis; one request runs at a time. If the worker
    /// died, this returns [`TtsError::WorkerCrashed`] and the next call
    /// starts a new one (and waits for it to load).
    pub fn synthesize(&self, text: &str, voice: &str, speed: f32) -> Result<Vec<f32>, TtsError> {
        let mut supervisor = self.supervisor.lock().unwrap_or_else(|e| e.into_inner());
        let result = supervisor.synthesize(text, voice, speed);
        if let Some(loaded) = supervisor.loaded() {
            self.on_gpu.store(loaded.on_gpu, Ordering::Relaxed);
            self.graph_rewritten
                .store(loaded.graph_rewritten, Ordering::Relaxed);
        }
        result
    }

    /// The worker process, if one is running.
    #[cfg(test)]
    pub(crate) fn worker_pid(&self) -> Option<u32> {
        self.supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .worker_pid()
    }
}

/// The files Kokoro needs, laid out under `base` as in the app data
/// directory. Unpacks espeak-ng on first use (in this process: msiexec,
/// no GPU code), so the worker only ever gets paths.
pub fn kokoro_files(base: &Path) -> Result<KokoroFiles, TtsError> {
    let espeak = espeak::unpack(&base.join(ESPEAK.dest), ESPEAK.sha256)?;
    Ok(KokoroFiles {
        runtime: base
            .join(ONNX_RUNTIME.dest)
            .join("onnxruntime")
            .join("capi")
            .join("onnxruntime.dll"),
        model: base.join(KOKORO_MODEL.dest),
        voices: base.join(KOKORO_VOICES.dest),
        espeak: espeak.exe,
        espeak_data_root: espeak.data_root,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    /// Asset files laid out as in the app data directory: the directory in
    /// `LOCAL_VOICE_TTS_ASSETS`, else `.bench/tts-assets` in the repository
    /// (set-up in docs/benchmarks/tts.md).
    fn assets_dir() -> PathBuf {
        std::env::var_os("LOCAL_VOICE_TTS_ASSETS")
            .map(PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.bench/tts-assets"))
    }

    /// Each test starts its own worker: one test kills every worker
    /// ([`super::super::stop_on_exit`]), so run these with `--test-threads=1`.
    fn engine() -> TtsEngine {
        TtsEngine::load_from(&assets_dir()).expect("load the TTS engine")
    }

    #[test]
    fn a_busy_installer_is_a_retryable_load_error() {
        let busy = TtsError::from(espeak::UnpackError::Busy("1618".into()));
        assert!(matches!(busy, TtsError::Busy(_)), "{busy:?}");
        let failed = TtsError::from(espeak::UnpackError::Failed("1603".into()));
        assert!(matches!(failed, TtsError::Load(_)), "{failed:?}");
    }

    #[test]
    #[ignore = "needs the TTS assets and the built app (docs/benchmarks/tts.md)"]
    fn the_engine_runs_the_rewritten_graph_on_the_gpu() {
        let engine = engine();
        assert!(engine.graph_rewritten());
        assert_eq!(engine.device(), Device::Gpu, "this laptop has an RTX 5070");
    }

    /// More than half a second of audio that is not silence.
    fn assert_speech(samples: &[f32]) {
        let seconds = samples.len() as f32 / super::super::SAMPLE_RATE as f32;
        assert!(seconds > 0.5, "only {seconds:.2} s of audio");
        let rms = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
        assert!(rms > 0.01, "silent audio (RMS {rms})");
    }

    #[test]
    #[ignore = "needs the TTS assets and the built app (docs/benchmarks/tts.md)"]
    fn speaks_english_through_the_worker() {
        let engine = engine();
        let samples = engine.synthesize("Hello world.", "af_heart", 1.0).unwrap();
        assert_speech(&samples);
        assert!(engine.worker_pid().is_some(), "no worker process");
    }

    #[test]
    #[ignore = "needs the TTS assets and the built app (docs/benchmarks/tts.md)"]
    fn speaks_spanish_through_the_worker() {
        let engine = engine();
        let samples = engine
            .synthesize("Hola, ¿cómo estás?", "ef_dora", 1.0)
            .unwrap();
        assert_speech(&samples);
        assert!(engine.worker_pid().is_some(), "no worker process");
    }

    /// The DLLs `tasklist` shows loaded in process `pid`, lowercased.
    fn modules_of(pid: u32) -> String {
        let out = std::process::Command::new("tasklist")
            .args(["/M", "/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .output()
            .expect("run tasklist");
        String::from_utf8_lossy(&out.stdout).to_lowercase()
    }

    /// The point of the worker: ONNX Runtime and Dawn (inside
    /// `onnxruntime.dll`) and the shader compiler never load into the app.
    #[test]
    #[ignore = "needs the TTS assets and the built app (docs/benchmarks/tts.md)"]
    fn the_app_process_never_loads_onnx_runtime() {
        let engine = engine();
        assert_speech(&engine.synthesize("Hello world.", "af_heart", 1.0).unwrap());
        let app = modules_of(std::process::id());
        assert!(
            app.contains("kernel32.dll"),
            "tasklist listed no modules: {app}"
        );
        for dll in ["onnxruntime.dll", "dxcompiler.dll", "dxil.dll"] {
            assert!(!app.contains(dll), "{dll} is loaded in the app process");
        }
        let worker = modules_of(engine.worker_pid().expect("a worker"));
        assert!(
            worker.contains("onnxruntime.dll"),
            "the worker has no ONNX Runtime: {worker}"
        );
    }

    /// Kills process `pid` from outside, as a driver fault would end it.
    fn kill_externally(pid: u32) {
        let status = std::process::Command::new("taskkill")
            .args(["/F", "/PID", &pid.to_string()])
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "taskkill {pid}: {status}");
        let deadline = Instant::now() + Duration::from_secs(5);
        while modules_of(pid).contains("ntdll.dll") {
            assert!(Instant::now() < deadline, "worker {pid} survived taskkill");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    #[ignore = "needs the TTS assets and the built app (docs/benchmarks/tts.md)"]
    fn a_killed_worker_fails_one_call_and_the_next_respawns_it() {
        let engine = engine();
        let pid = engine.worker_pid().expect("a worker");
        kill_externally(pid);

        let crashed = engine.synthesize("Hello world.", "af_heart", 1.0);
        assert!(
            matches!(crashed, Err(TtsError::WorkerCrashed(_))),
            "{crashed:?}"
        );

        let samples = engine.synthesize("Hello world.", "af_heart", 1.0).unwrap();
        assert_speech(&samples);
        let respawned = engine.worker_pid().expect("a new worker");
        assert_ne!(respawned, pid);
        assert_eq!(engine.device(), Device::Gpu, "one crash keeps the GPU");
    }

    #[test]
    #[ignore = "needs the TTS assets and the built app (docs/benchmarks/tts.md)"]
    fn two_gpu_crashes_move_the_worker_to_the_cpu() {
        let engine = engine();
        assert_eq!(engine.device(), Device::Gpu);
        for _ in 0..2 {
            kill_externally(engine.worker_pid().expect("a worker"));
            let crashed = engine.synthesize("Hola.", "ef_dora", 1.0);
            assert!(
                matches!(crashed, Err(TtsError::WorkerCrashed(_))),
                "{crashed:?}"
            );
            // Respawns (the second one on the CPU).
            assert_speech(
                &engine
                    .synthesize("Hola, ¿cómo estás?", "ef_dora", 1.0)
                    .unwrap(),
            );
        }
        assert_eq!(engine.device(), Device::Cpu);
    }

    #[test]
    #[ignore = "needs the TTS assets and the built app (docs/benchmarks/tts.md)"]
    fn app_exit_and_drop_end_the_worker() {
        let first = engine();
        let pid = first.worker_pid().expect("a worker");
        super::super::stop_on_exit();
        assert!(
            !modules_of(pid).contains("ntdll.dll"),
            "worker {pid} outlived the app's exit"
        );
        let stopped = first.synthesize("Hello.", "af_heart", 1.0);
        assert!(
            matches!(stopped, Err(TtsError::WorkerCrashed(_))),
            "{stopped:?}"
        );
        drop(first);

        let second = engine();
        let pid = second.worker_pid().expect("a worker");
        drop(second);
        assert!(
            !modules_of(pid).contains("ntdll.dll"),
            "worker {pid} outlived its engine"
        );
    }

    /// The engine falls back to the original graph (and the slow `STFT`)
    /// if the rewrite fails, so check the rewrite on the real model.
    #[test]
    #[ignore = "needs the TTS assets (docs/benchmarks/tts.md)"]
    fn the_pinned_model_gets_its_stft_rewritten() {
        let model = std::fs::read(assets_dir().join(KOKORO_MODEL.dest)).unwrap();
        tts_rs::engines::kokoro::onnx_patch::patch_stft(&model).unwrap();
    }

    #[test]
    #[ignore = "needs the TTS assets and the built app (docs/benchmarks/tts.md)"]
    fn an_unknown_voice_is_an_error_not_a_crash() {
        let engine = engine();
        let pid = engine.worker_pid();
        let result = engine.synthesize("Hello.", "xx_nobody", 1.0);
        assert!(matches!(result, Err(TtsError::Synthesis(_))), "{result:?}");
        assert_eq!(engine.worker_pid(), pid, "the worker survives a bad voice");
    }
}
