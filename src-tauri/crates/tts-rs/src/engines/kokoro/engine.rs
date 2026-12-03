use super::model::{Device, KokoroError, KokoroFiles, KokoroModel, LoadOptions};
use super::phonemizer::{voice_lang, Espeak};

/// Kokoro text-to-speech engine: the ONNX session, the voices and the
/// espeak-ng phonemizer, loaded once and kept warm.
///
/// ```rust,no_run
/// use tts_rs::engines::kokoro::{KokoroEngine, KokoroFiles, LoadOptions};
/// # fn files() -> KokoroFiles { unimplemented!() }
///
/// let mut engine = KokoroEngine::load(&files(), &LoadOptions::default())?;
/// let samples = engine.synthesize("Hello, world!", "af_heart", 1.0)?; // mono, 24 kHz
/// # Ok::<(), tts_rs::engines::kokoro::KokoroError>(())
/// ```
pub struct KokoroEngine {
    model: KokoroModel,
    espeak: Espeak,
}

impl KokoroEngine {
    /// Loads the model and readies an espeak-ng process for American
    /// English and Spanish.
    pub fn load(files: &KokoroFiles, options: &LoadOptions) -> Result<Self, KokoroError> {
        let espeak = Espeak::new(files.espeak.clone(), files.espeak_data_root.clone());
        for lang in ["en-us", "es"] {
            espeak.prepare(lang);
        }
        let model = KokoroModel::load(files, options)?;
        Ok(Self { model, espeak })
    }

    /// Where the model runs.
    pub fn device(&self) -> Device {
        self.model.device()
    }

    /// Why the model runs on the CPU although the GPU was preferred.
    pub fn cpu_reason(&self) -> Option<&str> {
        self.model.cpu_reason()
    }

    /// Whether the graph's `STFT` was rewritten as a `Conv` (see
    /// [`super::onnx_patch`]); `false` means it runs on the CPU, slowly.
    pub fn graph_rewritten(&self) -> bool {
        self.model.graph_rewritten()
    }

    /// Synthesizes `text` with `voice` (e.g. `af_heart`, `ef_dora`) at
    /// `speed` (1.0 is normal). Returns mono samples at
    /// [`super::model::SAMPLE_RATE`].
    pub fn synthesize(
        &mut self,
        text: &str,
        voice: &str,
        speed: f32,
    ) -> Result<Vec<f32>, KokoroError> {
        self.model.synthesize_text(text, voice, speed, &self.espeak)
    }

    /// Runs one short synthesis per voice so the first real request does not
    /// pay for shader compilation (GPU) or the first-run setup (CPU), and
    /// keeps an espeak-ng process ready for each voice's language.
    pub fn warm_up(&mut self, voices: &[&str]) -> Result<(), KokoroError> {
        for voice in voices {
            self.espeak.prepare(voice_lang(voice));
            self.synthesize("Ready.", voice, 1.0)?;
        }
        Ok(())
    }

    /// List all available voice names.
    pub fn list_voices(&self) -> Vec<&str> {
        self.model.list_voices()
    }
}
