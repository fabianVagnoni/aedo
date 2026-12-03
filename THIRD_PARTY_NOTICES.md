# Third-party notices

Local Voice is a fork of [Handy](https://github.com/cjpais/Handy) (MIT). Components that Local Voice
downloads or ships for the local text clean-up and read-aloud steps are listed below. Pinned URLs,
hashes and sizes are in [docs/benchmarks/cleanup.md](docs/benchmarks/cleanup.md) and
[docs/benchmarks/tts.md](docs/benchmarks/tts.md).

## llama.cpp (`llama-server`, Windows x64 Vulkan build)

- Version: release `b12927` (commit `765002119`)
- License: MIT, Copyright (c) 2023-2026 The ggml authors
- Source: <https://github.com/ggml-org/llama.cpp>
- Binary: <https://github.com/ggml-org/llama.cpp/releases/download/b12927/llama-b12927-bin-win-vulkan-x64.zip>
- The release zip also bundles `libomp.dll` (LLVM OpenMP runtime, Apache License 2.0 with LLVM
  Exceptions; its license text ships in the zip as `LICENSE-LLVM-OpenMP`).

## Qwen3-4B-Instruct-2507 (clean-up language model, Q4_K_M GGUF)

- Model: Qwen3-4B-Instruct-2507 by the Qwen team, Alibaba Cloud
- License: Apache License 2.0 (<https://huggingface.co/Qwen/Qwen3-4B-Instruct-2507>)
- Quantized GGUF by Unsloth (same license): <https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF>
- File: `Qwen3-4B-Instruct-2507-Q4_K_M.gguf`
  (<https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF/resolve/main/Qwen3-4B-Instruct-2507-Q4_K_M.gguf>)
- The model is downloaded on demand to the user's app data folder and is not redistributed in the installer.

## tts-rs (vendored Rust crate, `src-tauri/crates/tts-rs/`)

- Source: Parrot (<https://github.com/rishiskhare/parrot>), directory `src-tauri/crates/tts-rs`, commit
  `c972eb5fcfea7a135cea396d37e1898f6f9a82ce`; itself derived from transcribe-rs by CJ Pais
- License: MIT, Copyright (c) 2025 Ilya Stupakov, Copyright (c) 2026 Rishi Khare (text in
  `src-tauri/crates/tts-rs/LICENSE`)
- Vendored as-is in one commit; our changes are in the commits after it.

## Kokoro-82M (read-aloud speech model and voices)

- Model: Kokoro-82M v1.0 by hexgrad (<https://huggingface.co/hexgrad/Kokoro-82M>), Apache License 2.0
- ONNX export and voice pack by kokoro-onnx (<https://github.com/thewh1teagle/kokoro-onnx>, MIT), release
  `model-files-v1.0`: `kokoro-v1.0.onnx` (fp32) and `voices-v1.0.bin`
- Downloaded on demand to the user's app data folder; not redistributed in the installer. Pinned URLs,
  hashes and sizes are in `src-tauri/src/tts/mod.rs` and [docs/benchmarks/tts.md](docs/benchmarks/tts.md).

## ONNX Runtime with the WebGPU execution provider

- Microsoft's `onnxruntime-webgpu` 1.27.0 wheel from PyPI
  (<https://pypi.org/project/onnxruntime-webgpu/1.27.0/>), used only for its DLLs; nothing runs Python
- License: MIT, Copyright (c) Microsoft Corporation (`onnxruntime/LICENSE` in the wheel); bundled
  components, including Dawn (BSD 3-Clause, The Dawn & Tint Authors), are listed in the wheel's
  `onnxruntime/ThirdPartyNotices.txt`
- The wheel also carries Microsoft's DirectX Shader Compiler, which Dawn loads on Direct3D 12
  (<https://github.com/microsoft/DirectXShaderCompiler>):
  - `dxcompiler.dll`: University of Illinois/NCSA Open Source License (LLVM-derived)
  - `dxil.dll`: Microsoft proprietary (the DXIL signing library), under Microsoft's own license
    terms; downloaded from PyPI with the wheel, not redistributed by Local Voice
- Downloaded on demand to the user's app data folder; not redistributed in the installer.

## espeak-ng (phonemes for read-aloud)

- Version: 1.52.0, the official Windows x64 installer
  (<https://github.com/espeak-ng/espeak-ng/releases/download/1.52.0/espeak-ng.msi>)
- License: GNU General Public License v3.0 or later (<https://github.com/espeak-ng/espeak-ng>)
- Local Voice does not link espeak-ng and does not ship it. The installer is downloaded on demand
  to the user's app data folder, verified against its pinned SHA-256, unpacked there without
  installing (`msiexec /a`), and `espeak-ng.exe` is run as a separate program that reads text on
  standard input and writes phonemes on standard output. Its source is available at the link above.
