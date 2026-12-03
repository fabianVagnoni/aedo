//! [`TtsEngine`]: Kokoro loaded once, warmed up, and shared.

use super::{espeak, ASSETS, ESPEAK, KOKORO_MODEL, KOKORO_VOICES, ONNX_RUNTIME};
use crate::assets::{self, AssetState};
use std::fmt;
use std::path::Path;
use std::sync::Mutex;
use tauri::AppHandle;
use tts_rs::engines::kokoro::{Device, KokoroEngine, KokoroFiles, LoadOptions};

/// The voices warmed up at load: American English and Spanish.
const WARM_VOICES: [&str; 2] = ["af_heart", "ef_dora"];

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
}

impl fmt::Display for TtsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(id) => write!(f, "{id} is not downloaded yet"),
            Self::Load(e) => write!(f, "could not load the speech engine: {e}"),
            Self::Busy(e) => write!(f, "could not load the speech engine yet: {e}"),
            Self::Synthesis(e) => write!(f, "could not synthesize speech: {e}"),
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

/// Kokoro, loaded once and kept warm. Loading takes a few seconds (graph
/// optimization, GPU shader compilation, one warm-up synthesis per voice),
/// so do it off the async runtime and before the first request.
pub struct TtsEngine {
    inner: Mutex<KokoroEngine>,
    device: Device,
    graph_rewritten: bool,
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
    pub fn load_with(base: &Path, options: &LoadOptions) -> Result<Self, TtsError> {
        let espeak = espeak::unpack(&base.join(ESPEAK.dest), ESPEAK.sha256)?;
        let files = KokoroFiles {
            runtime: base
                .join(ONNX_RUNTIME.dest)
                .join("onnxruntime")
                .join("capi")
                .join("onnxruntime.dll"),
            model: base.join(KOKORO_MODEL.dest),
            voices: base.join(KOKORO_VOICES.dest),
            espeak: espeak.exe,
            espeak_data_root: espeak.data_root,
        };
        let load_err = |e: tts_rs::engines::kokoro::KokoroError| TtsError::Load(e.to_string());
        let mut engine = KokoroEngine::load(&files, options).map_err(load_err)?;
        engine.warm_up(&WARM_VOICES).map_err(load_err)?;
        Ok(Self {
            device: engine.device(),
            graph_rewritten: engine.graph_rewritten(),
            inner: Mutex::new(engine),
        })
    }

    /// Where Kokoro runs: the GPU, or the CPU when no GPU was usable.
    pub fn device(&self) -> Device {
        self.device
    }

    /// Whether the graph's `STFT` was rewritten as a `Conv`; `false` means
    /// the rewrite failed (logged as an error) and synthesis is slower.
    pub fn graph_rewritten(&self) -> bool {
        self.graph_rewritten
    }

    /// Speaks `text` with `voice` (`af_heart`, `ef_dora`, ...) at `speed`
    /// (1.0 is normal). Returns mono samples at [`super::SAMPLE_RATE`].
    /// Blocks for the synthesis; one request runs at a time.
    pub fn synthesize(&self, text: &str, voice: &str, speed: f32) -> Result<Vec<f32>, TtsError> {
        let mut engine = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        engine
            .synthesize(text, voice, speed)
            .map_err(|e| TtsError::Synthesis(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::OnceLock;

    /// Asset files laid out as in the app data directory: the directory in
    /// `LOCAL_VOICE_TTS_ASSETS`, else `.bench/tts-assets` in the repository
    /// (set-up in docs/benchmarks/tts.md).
    fn assets_dir() -> PathBuf {
        std::env::var_os("LOCAL_VOICE_TTS_ASSETS")
            .map(PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.bench/tts-assets"))
    }

    fn engine() -> &'static TtsEngine {
        static ENGINE: OnceLock<TtsEngine> = OnceLock::new();
        ENGINE.get_or_init(|| TtsEngine::load_from(&assets_dir()).expect("load the TTS engine"))
    }

    #[test]
    fn a_busy_installer_is_a_retryable_load_error() {
        let busy = TtsError::from(espeak::UnpackError::Busy("1618".into()));
        assert!(matches!(busy, TtsError::Busy(_)), "{busy:?}");
        let failed = TtsError::from(espeak::UnpackError::Failed("1603".into()));
        assert!(matches!(failed, TtsError::Load(_)), "{failed:?}");
    }

    #[test]
    #[ignore = "needs the TTS assets (docs/benchmarks/tts.md)"]
    fn the_engine_runs_the_rewritten_graph_on_the_gpu() {
        assert!(engine().graph_rewritten());
        assert_eq!(
            engine().device(),
            Device::Gpu,
            "this laptop has an RTX 5070"
        );
    }

    /// More than half a second of audio that is not silence.
    fn assert_speech(samples: &[f32]) {
        let seconds = samples.len() as f32 / super::super::SAMPLE_RATE as f32;
        assert!(seconds > 0.5, "only {seconds:.2} s of audio");
        let rms = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
        assert!(rms > 0.01, "silent audio (RMS {rms})");
    }

    #[test]
    #[ignore = "needs the TTS assets (docs/benchmarks/tts.md)"]
    fn speaks_english() {
        let samples = engine()
            .synthesize("Hello world.", "af_heart", 1.0)
            .unwrap();
        assert_speech(&samples);
    }

    #[test]
    #[ignore = "needs the TTS assets (docs/benchmarks/tts.md)"]
    fn speaks_spanish() {
        let samples = engine()
            .synthesize("Hola, ¿cómo estás?", "ef_dora", 1.0)
            .unwrap();
        assert_speech(&samples);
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
    #[ignore = "needs the TTS assets (docs/benchmarks/tts.md)"]
    fn an_unknown_voice_is_an_error() {
        assert!(engine().synthesize("Hello.", "xx_nobody", 1.0).is_err());
    }
}
