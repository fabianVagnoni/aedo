# Third-party notices

Local Voice is a fork of [Handy](https://github.com/cjpais/Handy) (MIT). Components that Local Voice
downloads or ships for the local text clean-up step are listed below. Pinned URLs, hashes and sizes
are in [docs/benchmarks/cleanup.md](docs/benchmarks/cleanup.md).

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
