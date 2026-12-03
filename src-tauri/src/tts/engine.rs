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

#[derive(Debug, Clone, PartialEq, Eq)]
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
    /// The app is exiting: no worker starts any more.
    ShuttingDown,
    /// The caller cancelled the call
    /// ([`TtsEngine::synthesize_cancellable`]). Not a failure.
    Cancelled,
}

impl fmt::Display for TtsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(id) => write!(f, "{id} is not downloaded yet"),
            Self::Load(e) => write!(f, "could not load the speech engine: {e}"),
            Self::Busy(e) => write!(f, "could not load the speech engine yet: {e}"),
            Self::Synthesis(e) => write!(f, "could not synthesize speech: {e}"),
            Self::WorkerCrashed(e) => write!(f, "the speech engine stopped unexpectedly: {e}"),
            Self::Cancelled => write!(f, "the speech was cancelled"),
            Self::ShuttingDown => write!(f, "the app is exiting"),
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
    cpu_fallback: CpuFallback,
    /// Why the first worker ran on the CPU although the GPU was wanted.
    cpu_reason: Option<String>,
}

/// Whether the worker was moved to the CPU after crashing on the GPU, for
/// the read-aloud action to tell the user once.
#[derive(Default)]
struct CpuFallback {
    happened: AtomicBool,
    reported: AtomicBool,
}

impl CpuFallback {
    /// Notes the supervisor's `gpu_disabled`.
    fn observe(&self, gpu_disabled: bool) {
        if gpu_disabled {
            self.happened.store(true, Ordering::Relaxed);
        }
    }

    /// True the first time it is asked after the move, false otherwise.
    fn take(&self) -> bool {
        self.happened.load(Ordering::Relaxed) && !self.reported.swap(true, Ordering::Relaxed)
    }
}

// Shared between threads (managed Tauri state): fails to compile otherwise.
const _: () = {
    const fn shareable<T: Send + Sync>() {}
    shareable::<TtsEngine>()
};

impl TtsEngine {
    /// Loads the engine from the verified assets in the app data directory,
    /// on the GPU if `prefer_gpu` and one is usable, and at below-normal
    /// priority if `background` (a preload nobody waits for). Fails with
    /// [`TtsError::Missing`] if any is not downloaded yet (`assets::ensure`
    /// each of [`super::ASSETS`] first).
    pub fn load(app: &AppHandle, prefer_gpu: bool, background: bool) -> Result<Self, TtsError> {
        for asset in &ASSETS {
            if !matches!(assets::state(app, asset), AssetState::Ready(_)) {
                return Err(TtsError::Missing(asset.id));
            }
        }
        let base = crate::portable::app_data_dir(app).map_err(|e| TtsError::Load(e.to_string()))?;
        let options = LoadOptions {
            prefer_gpu,
            ..LoadOptions::default()
        };
        Self::load_with_priority(&base, &options, background)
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
        Self::load_with_priority(base, options, false)
    }

    /// [`Self::load_with`], at below-normal priority if `background`.
    pub fn load_with_priority(
        base: &Path,
        options: &LoadOptions,
        background: bool,
    ) -> Result<Self, TtsError> {
        let files = kokoro_files(base)?;
        let mut supervisor = Supervisor::new(files.into(), options.clone());
        if background {
            supervisor.load_in_background();
        }
        let mut crashes = 0;
        let loaded = loop {
            match supervisor.ensure_worker() {
                Ok(loaded) => break loaded,
                Err(TtsError::WorkerCrashed(_)) if crashes < GPU_CRASH_LIMIT => crashes += 1,
                Err(e) => return Err(e),
            }
        };
        let cpu_fallback = CpuFallback::default();
        cpu_fallback.observe(supervisor.gpu_disabled());
        Ok(Self {
            supervisor: Mutex::new(supervisor),
            on_gpu: AtomicBool::new(loaded.on_gpu),
            graph_rewritten: AtomicBool::new(loaded.graph_rewritten),
            cpu_fallback,
            cpu_reason: loaded.cpu_reason,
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

    /// True once, the first time it is called after the worker was moved
    /// to the CPU for crashing on the GPU ([`GPU_CRASH_LIMIT`] times within
    /// ten minutes, while loading or reading); false otherwise, also when no
    /// GPU was usable from the start.
    pub fn take_cpu_fallback(&self) -> bool {
        self.cpu_fallback.take()
    }

    /// Whether the GPU is off for this engine after crashing on it, so a
    /// reload can start on the CPU straight away.
    pub fn gpu_disabled(&self) -> bool {
        self.cpu_fallback.happened.load(Ordering::Relaxed)
    }

    /// Why the engine started on the CPU although the GPU was wanted: the
    /// shader compiler DLLs are missing, the adapter was refused, or the
    /// GPU session failed. `None` on the GPU.
    pub fn cpu_reason(&self) -> Option<&str> {
        self.cpu_reason.as_deref()
    }

    /// Whether the graph's `STFT` was rewritten as a `Conv`; `false` means
    /// the rewrite failed (logged as an error) and synthesis is slower.
    pub fn graph_rewritten(&self) -> bool {
        self.graph_rewritten.load(Ordering::Relaxed)
    }

    /// Speaks `text` with `voice` (`af_heart`, `ef_dora`, ...) at `speed`
    /// (1.0 is normal). Returns mono samples at [`super::SAMPLE_RATE`].
    /// Blocks for the synthesis; one request runs at a time. If the worker
    /// died while working, this returns [`TtsError::WorkerCrashed`] and the
    /// next call starts a new one (and waits for it to load); one that died
    /// while idle is replaced within the call.
    pub fn synthesize(&self, text: &str, voice: &str, speed: f32) -> Result<Vec<f32>, TtsError> {
        self.synthesize_cancellable(text, voice, speed, &|| false)
    }

    /// [`Self::synthesize`], ended early with [`TtsError::Cancelled`] once
    /// `cancelled` returns `true`: polled while the worker works on this
    /// call, the call ends when the worker finishes the chunk (its audio is
    /// dropped), or within [`super::supervisor::CANCEL_GRACE`] by killing
    /// the worker, which is then replaced without counting as a crash. A
    /// call queued behind another one is not polled while it waits for its
    /// turn; it checks `cancelled` when its turn comes, before it sends
    /// anything. Only this call is affected.
    pub fn synthesize_cancellable(
        &self,
        text: &str,
        voice: &str,
        speed: f32,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<f32>, TtsError> {
        let mut supervisor = self.supervisor.lock().unwrap_or_else(|e| e.into_inner());
        let result = supervisor.synthesize(text, voice, speed, cancelled);
        self.cpu_fallback.observe(supervisor.gpu_disabled());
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

    #[cfg(test)]
    pub(crate) fn worker_exited(&self) -> bool {
        self.supervisor
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .worker_exited()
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
pub(super) mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    /// Asset files laid out as in the app data directory: the directory in
    /// `LOCAL_VOICE_TTS_ASSETS`, else `.bench/tts-assets` in the repository
    /// (set-up in docs/benchmarks/tts.md).
    pub(in crate::tts) fn assets_dir() -> PathBuf {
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
    fn the_move_to_the_cpu_is_reported_once() {
        let fallback = CpuFallback::default();
        fallback.observe(false);
        assert!(!fallback.take(), "still on the GPU");
        fallback.observe(true);
        assert!(fallback.take());
        assert!(!fallback.take(), "reported twice");
        fallback.observe(true);
        assert!(!fallback.take(), "reported again on the next call");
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

    /// Kills the idle worker from outside and waits until its process has
    /// ended (`taskkill` returns before that).
    fn kill_while_idle(engine: &TtsEngine) {
        kill_externally(engine.worker_pid().expect("a worker"));
        let deadline = Instant::now() + Duration::from_secs(5);
        while !engine.worker_exited() {
            assert!(Instant::now() < deadline, "the killed worker never exited");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    #[ignore = "needs the TTS assets and the built app (docs/benchmarks/tts.md)"]
    fn a_worker_killed_while_idle_is_replaced_within_the_call() {
        let engine = engine();
        let pid = engine.worker_pid().expect("a worker");
        kill_while_idle(&engine);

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
            kill_while_idle(&engine);
            // Respawns within the call (the second one on the CPU).
            assert_speech(
                &engine
                    .synthesize("Hola, ¿cómo estás?", "ef_dora", 1.0)
                    .unwrap(),
            );
        }
        assert_eq!(engine.device(), Device::Cpu);
    }

    /// About 120 words: several seconds on the GPU, longer than the grace.
    const LONG: &str = "The read aloud feature speaks the selected text with a local voice model. \
        It splits the text into short chunks so that the first words play almost at once, \
        and it synthesizes the next chunk while the current one plays. When the reader presses \
        the shortcut again, the audio stops at once and the pending synthesis is cancelled. \
        A chunk that is nearly done is allowed to finish and its audio is dropped, because \
        killing the worker would make the next read wait for a new one to load. A chunk that \
        runs on for longer than the grace period is ended by killing the worker, and that is \
        not counted as a crash of the graphics card, so the voice keeps running on the GPU.";

    /// Runs `text` on another thread, cancels it after `after`, and returns
    /// the call's result and how long it took to return after the cancel.
    fn cancel_after(
        engine: &TtsEngine,
        text: &str,
        after: Duration,
    ) -> (Result<Vec<f32>, TtsError>, Duration) {
        let flag = AtomicBool::new(false);
        std::thread::scope(|s| {
            let call = s.spawn(|| {
                engine
                    .synthesize_cancellable(text, "af_heart", 1.0, &|| flag.load(Ordering::SeqCst))
            });
            std::thread::sleep(after);
            let cancelled = Instant::now();
            flag.store(true, Ordering::SeqCst);
            let result = call.join().unwrap();
            (result, cancelled.elapsed())
        })
    }

    #[test]
    #[ignore = "needs the TTS assets and the built app (docs/benchmarks/tts.md)"]
    fn cancelling_long_syntheses_ends_them_and_keeps_the_gpu() {
        let engine = engine();
        assert_eq!(engine.device(), Device::Gpu);
        for _ in 0..GPU_CRASH_LIMIT {
            let pid = engine.worker_pid();
            let (result, returned_after) = cancel_after(&engine, LONG, Duration::from_millis(300));
            assert!(matches!(result, Err(TtsError::Cancelled)), "{result:?}");
            assert!(
                returned_after
                    < super::super::supervisor::CANCEL_GRACE + Duration::from_millis(300),
                "returned {returned_after:?} after the cancel"
            );
            // Too long for the grace: that worker was killed.
            let _ = engine.synthesize("Hello.", "af_heart", 1.0).unwrap();
            assert_ne!(engine.worker_pid(), pid, "the worker was not killed");
        }
        assert_eq!(
            engine.device(),
            Device::Gpu,
            "two cancels moved it to the CPU"
        );
    }

    #[test]
    #[ignore = "needs the TTS assets and the built app (docs/benchmarks/tts.md)"]
    fn a_cancelled_short_synthesis_finishes_and_keeps_its_worker() {
        let engine = engine();
        let pid = engine.worker_pid();
        let (result, returned_after) = cancel_after(
            &engine,
            "This sentence has about twelve words and takes half a second.",
            Duration::from_millis(100),
        );
        assert!(matches!(result, Err(TtsError::Cancelled)), "{result:?}");
        assert!(
            returned_after < Duration::from_secs(1),
            "{returned_after:?}"
        );
        assert_eq!(engine.worker_pid(), pid, "a short chunk was killed");
    }

    /// Two reads share the engine: stopping one must not end the other's
    /// call, which waits for the worker meanwhile.
    #[test]
    #[ignore = "needs the TTS assets and the built app (docs/benchmarks/tts.md)"]
    fn a_cancel_ends_only_its_own_call() {
        let engine = engine();
        let stopped = AtomicBool::new(false);
        std::thread::scope(|s| {
            let first = s.spawn(|| {
                engine.synthesize_cancellable(LONG, "af_heart", 1.0, &|| {
                    stopped.load(Ordering::SeqCst)
                })
            });
            std::thread::sleep(Duration::from_millis(100));
            let second = s.spawn(|| {
                engine.synthesize_cancellable("Hello world.", "af_heart", 1.0, &|| false)
            });
            std::thread::sleep(Duration::from_millis(200));
            stopped.store(true, Ordering::SeqCst);
            let first = first.join().unwrap();
            assert!(matches!(first, Err(TtsError::Cancelled)), "{first:?}");
            assert_speech(&second.join().unwrap().expect("the other call"));
        });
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
        let after_exit = first.synthesize("Hello.", "af_heart", 1.0);
        assert!(
            matches!(after_exit, Err(TtsError::ShuttingDown)),
            "{after_exit:?}"
        );
        assert_eq!(first.worker_pid(), Some(pid), "a worker started after exit");
        drop(first);
        super::super::supervisor::allow_after_exit();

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
