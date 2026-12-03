//! Kokoro-82M text-to-speech.
//!
//! The ONNX model runs in ONNX Runtime, loaded at run time from a given
//! `onnxruntime.dll` with the WebGPU execution provider. It runs on the GPU
//! when one is usable and on the CPU otherwise. Its one `STFT` node, which
//! ONNX Runtime can only run on the CPU, is rewritten into a convolution in
//! memory at load ([`onnx_patch`]). Phonemes come from the espeak-ng
//! executable (a separate GPL-3.0 program, run as a child process).
//!
//! Voice names follow `{language_prefix}_{name}`: `af_heart` is American
//! English, `ef_dora` is Spanish (espeak-ng `es`). See
//! [`phonemizer::voice_lang`] for the other prefixes.

pub mod engine;
pub mod gpu;
pub mod model;
pub mod onnx_patch;
pub mod phonemizer;
pub mod vocab;
pub mod voices;

pub use engine::KokoroEngine;
pub use model::{Device, KokoroError, KokoroFiles, LoadOptions, SAMPLE_RATE};
