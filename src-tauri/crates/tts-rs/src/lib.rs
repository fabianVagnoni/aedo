//! # tts-rs
//!
//! Kokoro-82M text-to-speech for Local Voice, vendored from Parrot's
//! `tts-rs` (MIT) and adapted: GPU inference through ONNX Runtime's WebGPU
//! execution provider with a CPU fallback, an in-memory graph rewrite that
//! keeps the whole model on the GPU, and espeak-ng processes kept ready so
//! phonemization stays off the time-to-first-audio.
//!
//! ```rust,no_run
//! use tts_rs::engines::kokoro::{KokoroEngine, KokoroFiles, LoadOptions};
//! # fn files() -> KokoroFiles { unimplemented!() }
//!
//! let mut engine = KokoroEngine::load(&files(), &LoadOptions::default())?;
//! let samples = engine.synthesize("Hello, world!", "af_heart", 1.0)?;
//! # Ok::<(), tts_rs::engines::kokoro::KokoroError>(())
//! ```

pub mod engines;
