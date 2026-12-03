//! Read aloud: local text-to-speech with Kokoro-82M.
//!
//! [`TtsEngine`] wraps the vendored `tts-rs` crate: Kokoro on the GPU
//! through ONNX Runtime's WebGPU execution provider (the CPU when no GPU is
//! usable), with espeak-ng run as a separate program for phonemes. All of it
//! is downloaded on demand as the assets below, so the installer carries
//! none of it. The choice of engine, device and model is measured in
//! `docs/benchmarks/tts.md`; the design is in `docs/architecture.md`
//! ("Read aloud").

#![allow(dead_code)] // Consumers land with the read-aloud action (tasks 10-13).

mod engine;
mod espeak;

pub use engine::{TtsEngine, TtsError};
pub use tts_rs::engines::kokoro::{Device, LoadOptions};

use crate::assets::Asset;

/// Kokoro's output: mono, 24 kHz.
pub const SAMPLE_RATE: u32 = 24_000;

/// Kokoro-82M v1.0, fp32 ONNX export (Apache-2.0), from kokoro-onnx's
/// `model-files-v1.0` release. fp32 because the int8 export is 5 times
/// slower on the GPU and fp16 no faster.
pub const KOKORO_MODEL: Asset = Asset {
    id: "kokoro-v1.0-fp32",
    url: "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/kokoro-v1.0.onnx",
    sha256: "7d5df8ecf7d4b1878015a32686053fd0eebe2bc377234608764cc0ef3636a6c5",
    size: 325_532_387,
    dest: "tts/kokoro-v1.0.onnx",
    unzip: false,
};

/// Kokoro's 54 voices as one numpy archive, same release.
pub const KOKORO_VOICES: Asset = Asset {
    id: "kokoro-v1.0-voices",
    url: "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/voices-v1.0.bin",
    sha256: "bca610b8308e8d99f32e6fe4197e7ec01679264efed0cac9140fe9c29f1fbf7d",
    size: 28_214_398,
    dest: "tts/voices-v1.0.bin",
    unzip: false,
};

/// espeak-ng 1.52.0 for Windows x64 (GPL-3.0), the official installer. It
/// is unpacked without installing (`msiexec /a`, no elevation) and run as
/// a separate program, never linked; see [`espeak`].
pub const ESPEAK: Asset = Asset {
    id: "espeak-ng-1.52.0",
    url: "https://github.com/espeak-ng/espeak-ng/releases/download/1.52.0/espeak-ng.msi",
    sha256: "7f673c709ea5dd579d3b5ebb98688cc575328a6ab7438d2bc405b88cedaeafb9",
    size: 12_765_862,
    dest: "tts/espeak-ng-1.52.0.msi",
    unzip: false,
};

/// Microsoft's ONNX Runtime 1.27.0 with the WebGPU execution provider
/// (MIT): the `onnxruntime-webgpu` wheel from PyPI, a zip that holds
/// `onnxruntime.dll` and the DirectX shader compiler (`dxcompiler.dll`,
/// `dxil.dll`) it needs. Only those DLLs are used; nothing runs Python.
pub const ONNX_RUNTIME: Asset = Asset {
    id: "onnxruntime-webgpu-1.27.0",
    url: "https://files.pythonhosted.org/packages/dd/f3/6294f9617e97035771593d604729a420a848150054cc1c422a47a4915412/onnxruntime_webgpu-1.27.0-cp313-cp313-win_amd64.whl",
    sha256: "c45377099fcf23ae87427eb52e2b1d35415cabb4e3419dc645f9ee08f730e9aa",
    size: 27_228_326,
    dest: "tts/onnxruntime-webgpu-1.27.0",
    unzip: true,
};

/// Everything [`TtsEngine::load`] needs on disk.
pub const ASSETS: [Asset; 4] = [ONNX_RUNTIME, KOKORO_MODEL, KOKORO_VOICES, ESPEAK];
