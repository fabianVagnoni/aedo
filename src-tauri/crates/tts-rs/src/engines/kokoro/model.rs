use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use ort::environment::Environment;
use ort::ep;
use ort::session::builder::{GraphOptimizationLevel, SessionBuilder};
use ort::session::Session;
use ort::value::TensorRef;

use super::phonemizer::{phonemize, voice_lang, Espeak};
use super::voices::VoiceStore;
use super::{gpu, onnx_patch};

/// Maximum number of phoneme tokens per chunk (before padding).
pub const MAX_PHONEME_LEN: usize = 510;

/// Style vector dimension for Kokoro.
pub const STYLE_DIM: usize = 256;

/// Output sample rate from the Kokoro model.
pub const SAMPLE_RATE: u32 = 24000;

/// Crossfade (in samples) used when concatenating chunk audio.
const CHUNK_CROSSFADE_SAMPLES: usize = 240; // 10ms @ 24kHz

#[derive(thiserror::Error, Debug)]
pub enum KokoroError {
    #[error("ONNX runtime error: {0}")]
    Ort(#[from] ort::Error),
    #[error("could not load ONNX Runtime: {0}")]
    Runtime(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("espeak-ng was not found")]
    EspeakNotFound,
    #[error("Phonemization failed: {0}")]
    PhonemizerFailed(String),
    #[error("Voice '{0}' not found. Call list_voices() to see available voices.")]
    VoiceNotFound(String),
    #[error("Model not loaded. Call load_model() first.")]
    ModelNotLoaded,
    #[error("Failed to parse voice file: {0}")]
    VoiceParse(String),
}

impl From<ort::Error<SessionBuilder>> for KokoroError {
    fn from(e: ort::Error<SessionBuilder>) -> Self {
        Self::Ort(e.into())
    }
}

/// Where the model runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    /// ONNX Runtime's WebGPU execution provider (Direct3D 12 on Windows), on
    /// the adapter Dawn picks as high-performance, used only when that is a
    /// discrete GPU and the shader compiler DLLs are present ([`gpu`]).
    Gpu,
    /// ONNX Runtime's CPU execution provider.
    Cpu,
}

/// The files a Kokoro engine needs.
#[derive(Debug, Clone)]
pub struct KokoroFiles {
    /// `onnxruntime.dll` of an ONNX Runtime build with the WebGPU execution
    /// provider, with `dxcompiler.dll` and `dxil.dll` beside it.
    pub runtime: PathBuf,
    /// `kokoro-v1.0.onnx` (the graph is rewritten in memory at load).
    pub model: PathBuf,
    /// `voices-v1.0.bin`, the voices as a numpy `.npz`.
    pub voices: PathBuf,
    /// `espeak-ng.exe`.
    pub espeak: PathBuf,
    /// The directory that holds `espeak-ng-data`.
    pub espeak_data_root: PathBuf,
}

/// How to load the model.
#[derive(Debug, Clone)]
pub struct LoadOptions {
    /// Try the GPU first, and fall back to the CPU if it can't be used.
    pub prefer_gpu: bool,
    /// Intra-op threads for the CPU execution provider; 0 is ONNX Runtime's
    /// default (one per physical core).
    pub cpu_threads: usize,
}

impl Default for LoadOptions {
    fn default() -> Self {
        Self {
            prefer_gpu: true,
            cpu_threads: 4,
        }
    }
}

/// ONNX Runtime is loaded once per process; later calls reuse it whatever
/// path they pass. A failure is not kept: the next call tries again (the
/// runtime may have been downloaded or repaired since).
pub(crate) fn environment(runtime: &Path) -> Result<&'static Environment, KokoroError> {
    static ENV: OnceLock<Environment> = OnceLock::new();
    static INIT: Mutex<()> = Mutex::new(());
    if let Some(env) = ENV.get() {
        return Ok(env);
    }
    let _init = INIT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(env) = ENV.get() {
        return Ok(env);
    }
    let env = ort::init_from(runtime)
        .map_err(|e| KokoroError::Runtime(format!("{}: {e}", runtime.display())))?
        .with_name("local-voice-tts")
        // ort turns ONNX Runtime's telemetry (Windows ETW events, which the diagnostics
        // service can upload) on by default; nothing of ours may leave the machine.
        .with_telemetry(false)
        .build()
        .map_err(|e| KokoroError::Runtime(e.to_string()))?;
    Ok(ENV.get_or_init(|| env))
}

/// Internal Kokoro ONNX model state.
pub struct KokoroModel {
    session: Session,
    device: Device,
    cpu_reason: Option<String>,
    graph_rewritten: bool,
    voice_store: VoiceStore,
    vocab: HashMap<char, i64>,
}

impl KokoroModel {
    pub fn load(files: &KokoroFiles, options: &LoadOptions) -> Result<Self, KokoroError> {
        let env = environment(&files.runtime)?;
        log::info!("Loading Kokoro model from {}", files.model.display());
        let original = std::fs::read(&files.model)?;
        let (graph, graph_rewritten) = match onnx_patch::patch_stft(&original) {
            Ok(patched) => (patched, true),
            Err(e) => {
                // Still correct, but the STFT then runs on the CPU (slow).
                log::error!("{e}; keeping the original graph");
                (original, false)
            }
        };

        // The GPU session, or why there is none (when the GPU was wanted).
        let gpu = if options.prefer_gpu {
            match gpu::webgpu_adapter(&files.runtime) {
                Ok(adapter) => match build_session(env, &graph, Device::Gpu, options.cpu_threads) {
                    Ok(session) => {
                        log::info!("Kokoro uses WebGPU on {}", adapter.name);
                        Ok(session)
                    }
                    Err(e) => {
                        log::warn!("Kokoro on the GPU failed ({e}); using the CPU");
                        Err(Some(format!(
                            "the GPU session failed on {}: {e}",
                            adapter.name
                        )))
                    }
                },
                Err(refusal @ gpu::Refusal::MissingDlls(_)) => {
                    log::error!("Kokoro cannot use the GPU: {refusal}; using the CPU");
                    Err(Some(refusal.to_string()))
                }
                Err(refusal) => {
                    log::warn!("Kokoro does not use the GPU: {refusal}; using the CPU");
                    Err(Some(refusal.to_string()))
                }
            }
        } else {
            Err(None)
        };
        let (session, device, cpu_reason) = match gpu {
            Ok(session) => (session, Device::Gpu, None),
            Err(reason) => (
                build_session(env, &graph, Device::Cpu, options.cpu_threads)?,
                Device::Cpu,
                reason,
            ),
        };
        log::info!("Kokoro runs on {device:?}");

        Ok(Self {
            session,
            device,
            cpu_reason,
            graph_rewritten,
            voice_store: VoiceStore::load(&files.voices)?,
            vocab: super::vocab::hardcoded_vocab(),
        })
    }

    pub fn device(&self) -> Device {
        self.device
    }

    /// Why the model runs on the CPU although the GPU was preferred: the
    /// shader compiler DLLs are missing, the adapter was refused, or the
    /// GPU session failed. `None` on the GPU, or when the CPU was asked for.
    pub fn cpu_reason(&self) -> Option<&str> {
        self.cpu_reason.as_deref()
    }

    /// Whether the session runs the rewritten graph (`STFT` as `Conv`); if
    /// not, the rewrite failed and the `STFT` runs on the CPU.
    pub fn graph_rewritten(&self) -> bool {
        self.graph_rewritten
    }

    /// Synthesize audio from text using the given voice and speed.
    pub fn synthesize_text(
        &mut self,
        text: &str,
        voice_name: &str,
        speed: f32,
        espeak: &Espeak,
    ) -> Result<Vec<f32>, KokoroError> {
        // Check the voice before spending time on phonemes.
        self.voice_store.get_style(voice_name, 0)?;
        let ids = phonemize(text, voice_lang(voice_name), &self.vocab, espeak)?;

        if ids.is_empty() {
            log::warn!("{}", no_tokens_message(text));
            return Ok(vec![]);
        }

        // Kokoro's style vector depends on the phoneme count; the reference
        // pipeline uses row `len - 1`. Keep it stable across the chunks of
        // one long text.
        let style_idx = ids.len() - 1;
        let estimated_samples = ids.len() * 300;
        let chunks = if ids.len() > MAX_PHONEME_LEN {
            log::debug!(
                "Kokoro phoneme sequence exceeded limit ({} > {}), chunking",
                ids.len(),
                MAX_PHONEME_LEN
            );
            split_chunks(&ids)
        } else {
            vec![ids]
        };

        let mut combined = Vec::with_capacity(estimated_samples);
        let style = self.voice_store.get_style(voice_name, style_idx)?;
        for chunk_ids in chunks.iter() {
            let audio = self.synthesize_chunk(chunk_ids, &style, speed)?;
            if audio.is_empty() {
                continue;
            }

            if combined.is_empty() {
                combined.extend_from_slice(&audio);
            } else {
                append_with_crossfade(&mut combined, &audio, CHUNK_CROSSFADE_SAMPLES);
            }
        }

        Ok(combined)
    }

    /// Run ONNX inference on a single chunk of phoneme token IDs.
    fn synthesize_chunk(
        &mut self,
        tokens: &[i64],
        style: &[f32; STYLE_DIM],
        speed: f32,
    ) -> Result<Vec<f32>, KokoroError> {
        // [[0, t1..tN, 0]]
        let mut padded = Vec::with_capacity(tokens.len() + 2);
        padded.push(0i64);
        padded.extend_from_slice(tokens);
        padded.push(0);

        let output = self.session.run(ort::inputs![
            "tokens" => TensorRef::from_array_view(([1usize, padded.len()], &padded[..]))?,
            "style" => TensorRef::from_array_view(([1usize, STYLE_DIM], &style[..]))?,
            "speed" => TensorRef::from_array_view(([1usize], &[speed][..]))?,
        ])?;
        let (_, waveform) = output[0].try_extract_tensor::<f32>()?;
        Ok(waveform.to_vec())
    }

    /// List all available voice names.
    pub fn list_voices(&self) -> Vec<&str> {
        self.voice_store.list_voices()
    }
}

fn build_session(
    env: &Environment,
    graph: &[u8],
    device: Device,
    cpu_threads: usize,
) -> Result<Session, KokoroError> {
    let builder = Session::builder(env)?
        .with_optimization_level(GraphOptimizationLevel::Level3)?
        // Threads that spin between operators burn CPU for little gain here.
        .with_intra_op_spinning(false)?;
    let mut builder = match device {
        // Only shape bookkeeping is left on the CPU.
        Device::Gpu => builder
            .with_intra_threads(1)?
            .with_execution_providers([ep::WebGPU::default().build().error_on_failure()])?,
        Device::Cpu if cpu_threads == 0 => builder,
        Device::Cpu => builder.with_intra_threads(cpu_threads)?,
    };
    Ok(builder.commit_from_memory(graph)?)
}

/// The log line for text that gave no phoneme tokens: its length only,
/// never the text, which is the user's selection.
fn no_tokens_message(text: &str) -> String {
    format!(
        "No phoneme tokens produced for {} characters of text",
        text.chars().count()
    )
}

/// Split phoneme IDs into chunks of at most `MAX_PHONEME_LEN`, preferring punctuation.
fn split_chunks(ids: &[i64]) -> Vec<Vec<i64>> {
    let mut chunks = Vec::new();
    let mut start = 0;

    while start < ids.len() {
        let end = (start + MAX_PHONEME_LEN).min(ids.len());
        if end == ids.len() {
            chunks.push(ids[start..end].to_vec());
            break;
        }

        // Try to find a good split point (last punctuation before `end`).
        // Punctuation IDs (hardcoded vocab): ';':1 ':':2 ',':3 '.':4 '!':5 '?':6
        const PUNCT_IDS: &[i64] = &[1, 2, 3, 4, 5, 6];
        let split = ids[start..end]
            .iter()
            .enumerate()
            .rev()
            .find(|(_, &id)| PUNCT_IDS.contains(&id))
            .map(|(i, _)| start + i + 1)
            .unwrap_or(end);

        chunks.push(ids[start..split].to_vec());
        start = split;
    }

    chunks
}

fn append_with_crossfade(dst: &mut Vec<f32>, src: &[f32], crossfade_samples: usize) {
    let overlap = crossfade_samples.min(dst.len()).min(src.len());
    if overlap == 0 {
        dst.extend_from_slice(src);
        return;
    }

    let dst_start = dst.len() - overlap;
    for i in 0..overlap {
        let t = (i + 1) as f32 / (overlap as f32 + 1.0);
        let left = dst[dst_start + i] * (1.0 - t);
        let right = src[i] * t;
        dst[dst_start + i] = left + right;
    }

    dst.extend_from_slice(&src[overlap..]);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Review fix (I2): the text being read is the user's selection; the
    /// log gets only its length.
    #[test]
    fn the_no_tokens_log_line_never_holds_the_text() {
        let message = no_tokens_message("my private selection");
        assert!(!message.contains("private"), "{message}");
        assert!(message.contains("20 characters"), "{message}");
    }

    /// The app's test assets (docs/benchmarks/tts.md).
    fn assets() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.bench/tts-assets/tts")
    }

    /// Without the shader compiler DLLs, WebGPU would abort the process;
    /// the engine must take the CPU instead.
    #[test]
    #[ignore = "needs the TTS assets (docs/benchmarks/tts.md)"]
    fn without_the_shader_compiler_dlls_the_model_runs_on_the_cpu() {
        let capi = assets().join("onnxruntime-webgpu-1.27.0/onnxruntime/capi");
        // Reused between runs: the copied DLL stays loaded until the test
        // process ends, so it can't be removed here.
        let bare = std::env::temp_dir().join("tts-rs-no-dxc");
        std::fs::create_dir_all(&bare).unwrap();
        for dll in ["onnxruntime.dll", "onnxruntime_providers_shared.dll"] {
            if !bare.join(dll).is_file() {
                std::fs::copy(capi.join(dll), bare.join(dll)).unwrap();
            }
        }
        let files = KokoroFiles {
            runtime: bare.join("onnxruntime.dll"),
            model: assets().join("kokoro-v1.0.onnx"),
            voices: assets().join("voices-v1.0.bin"),
            espeak: PathBuf::new(),
            espeak_data_root: PathBuf::new(),
        };

        let model = KokoroModel::load(&files, &LoadOptions::default()).unwrap();

        assert_eq!(model.device(), Device::Cpu);
        assert!(model.graph_rewritten());
    }
}
