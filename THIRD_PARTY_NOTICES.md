# Third-party notices

Local Voice is a fork of [Handy](https://github.com/cjpais/Handy) by CJ Pais and is released under the
same MIT license ([LICENSE](LICENSE)). This file lists what Local Voice ships in its installer and what it
downloads on first use, with each component's license. Pinned URLs, SHA-256 hashes and sizes are in the
code (`src-tauri/src/tts/mod.rs`, `src-tauri/src/cleanup/mod.rs`, `src-tauri/src/catalog/catalog.json`)
and in [docs/benchmarks/](docs/benchmarks/).

| Component                   | License               | How Local Voice uses it                                                         |
| --------------------------- | --------------------- | ------------------------------------------------------------------------------- |
| Handy                       | MIT                   | the code this app is built from, in the installer                               |
| tts-rs (from Parrot)        | MIT                   | vendored source, compiled into the app                                          |
| transcribe.cpp, ggml, miniz | MIT                   | speech recognition: `transcribe.dll` and the `ggml*.dll` files in the installer |
| Silero VAD v6.2             | MIT                   | model file in the installer (speech detection)                                  |
| wordfreq word lists         | CC-BY-SA-4.0          | word lists compiled into the app (common and known English and Spanish words)   |
| Parakeet TDT 0.6B v3        | CC-BY-4.0             | speech model, downloaded on first use                                           |
| Qwen3-4B-Instruct-2507      | Apache-2.0            | clean-up model, downloaded after the first dictation                            |
| llama.cpp `llama-server`    | MIT                   | runs the clean-up and description models, downloaded, run as a separate program |
| Gemma 4 E4B-it              | Apache-2.0            | description model for stickers and videos, downloaded only if you turn it on    |
| CED-mini                    | Apache-2.0            | sound tagger for descriptions, downloaded only if you turn them on              |
| Kokoro-82M                  | Apache-2.0            | read-aloud model, downloaded on first use                                       |
| kokoro-onnx model files     | MIT                   | Kokoro's ONNX export and voice pack, downloaded on first use                    |
| ONNX Runtime (WebGPU)       | MIT                   | runs Kokoro and the sound tagger, downloaded on first use                       |
| DirectX Shader Compiler     | NCSA; Microsoft terms | comes with ONNX Runtime's download                                              |
| espeak-ng 1.52.0            | GPL-3.0-or-later      | pronunciation for read aloud, downloaded, run as a separate program, not linked |

Other Rust crates and npm packages that the app is built from are listed in `src-tauri/Cargo.lock` and
`bun.lock`, each under its own license.

## Shipped in the installer

### Handy

- Source: <https://github.com/cjpais/Handy>
- License: MIT, Copyright (c) 2025 CJ Pais (text below)

### tts-rs (vendored Rust crate, `src-tauri/crates/tts-rs/`)

- Source: Parrot (<https://github.com/rishiskhare/parrot>), directory `src-tauri/crates/tts-rs`, commit
  `c972eb5fcfea7a135cea396d37e1898f6f9a82ce`; itself derived from transcribe-rs by CJ Pais
- License: MIT, Copyright (c) 2025 Ilya Stupakov, Copyright (c) 2026 Rishi Khare (text in
  `src-tauri/crates/tts-rs/LICENSE`)
- Vendored as-is in one commit; our changes are in the commits after it.

### transcribe.cpp, with ggml and miniz

- Source: <https://github.com/handy-computer/transcribe.cpp> (crates `transcribe-cpp` and
  `transcribe-cpp-sys` 0.5.0), which vendors ggml (<https://github.com/ggml-org/ggml>) and miniz
- License: MIT. Copyright (c) 2026 The transcribe.cpp authors; Copyright (c) 2023-2026 The ggml authors;
  miniz Copyright 2013-2014 RAD Game Tools and Valve Software, Copyright 2010-2014 Rich Geldreich and
  Tenacious Software LLC. The crate's `THIRD-PARTY-LICENSES.md` has each text.

### Silero VAD v6.2

- Model: Silero VAD by the Silero Team (<https://github.com/snakers4/silero-vad>), as the GGUF file
  `silero-vad-v6.2-F32.gguf` from <https://huggingface.co/handy-computer/silero-vad-v6.2-gguf>
- License: MIT, Copyright (c) 2020-present Silero Team (recorded in the file's own metadata)

### wordfreq word lists (common and known English and Spanish words)

- Data: the 30,000 most frequent English and Spanish words from wordfreq 3.1.1 by Robyn Speer and
  contributors (<https://github.com/rspeer/wordfreq>), lowercased and accent-folded, one list per
  language, in `common_words_en.txt` and `common_words_es.txt`; and the rarer English and Spanish
  words (Zipf frequency 2.0 or more, 5 letters or more, not in those lists), lowercased and
  accent-folded and grouped by frequency, in `known_words.txt`. All three are compiled into the app's
  executable; the installer also copies them, unused, to its `resources` folder
- License: Creative Commons Attribution-ShareAlike 4.0 International (CC-BY-SA-4.0,
  <https://creativecommons.org/licenses/by-sa/4.0/>). wordfreq's own code is Apache License 2.0 and is
  not shipped.
- wordfreq builds its frequencies from Google Books Ngrams (<http://books.google.com/ngrams>), the
  Leeds Internet Corpus, Wikipedia, ParaCrawl, OPUS OpenSubtitles 2018 (from the OpenSubtitles project,
  <http://www.opensubtitles.org/>), the SUBTLEX word lists by Marc Brysbaert et al. (freely available
  data, <http://crr.ugent.be/programs-data/subtitle-frequencies>) and Twitter word counts. Only the
  words themselves, in rank order, are in the lists.
- Local Voice uses the lists to tell common words from names and rare words when it spells a user's own
  words right. `scripts/make_common_words.py` and `scripts/make_known_words.py` build them; they are plain text, so anyone can read or
  replace them. The lists are a derived work under the same license.

## Downloaded on first use

None of these are in the installer. Local Voice downloads each from its publisher's fixed address, checks
its pinned SHA-256 and keeps it in the user's app data folder (`%APPDATA%\com.localvoice.app`).

### Parakeet TDT 0.6B v3 (speech recognition)

- Model: Parakeet TDT 0.6B v3 by NVIDIA (<https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3>)
- License: Creative Commons Attribution 4.0 International (CC-BY-4.0,
  <https://creativecommons.org/licenses/by/4.0/>)
- Local Voice downloads the Q8_0 GGUF conversion `parakeet-tdt-0.6b-v3-Q8_0.gguf` from
  <https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf>. The conversion changes the file
  format and quantizes the weights to 8 bits; it is not NVIDIA's original file.
- Other speech models the app offers in its model list are downloaded only if the user picks them; each
  shows its license in the catalog (`src-tauri/src/catalog/catalog.json`).

### Qwen3-4B-Instruct-2507 (clean-up language model, Q4_K_M GGUF)

- Model: Qwen3-4B-Instruct-2507 by the Qwen team, Alibaba Cloud
  (<https://huggingface.co/Qwen/Qwen3-4B-Instruct-2507>)
- License: Apache License 2.0 (<https://www.apache.org/licenses/LICENSE-2.0>)
- Quantized GGUF by Unsloth (same license): `Qwen3-4B-Instruct-2507-Q4_K_M.gguf` from
  <https://huggingface.co/unsloth/Qwen3-4B-Instruct-2507-GGUF>

### Gemma 4 E4B-it (description model for stickers and videos, Q4_0 GGUF with its Q8_0 projector)

- Model: Gemma 4 E4B-it by Google, released under the Apache License 2.0
  (<https://www.apache.org/licenses/LICENSE-2.0>), as stated on its model card
- GGUF conversion by ggml-org (same license): `gemma-4-E4B-it-Q4_0.gguf` and the audio and vision projector
  `mmproj-gemma-4-E4B-it-Q8_0.gguf` from <https://huggingface.co/ggml-org/gemma-4-E4B-it-GGUF>
- Downloaded only when you turn on "Describe stickers and videos" (about 5.2 GB), then run by the
  `llama-server` below on this computer.

### CED-mini (sound tagger for descriptions, ONNX)

- Model: CED-mini, from "CED: Consistent ensemble distillation for audio tagging"
  (<https://arxiv.org/abs/2308.11957>, code at <https://github.com/RicherMans/CED>), trained on
  AudioSet, released under the Apache License 2.0 (<https://www.apache.org/licenses/LICENSE-2.0>), as
  stated on its model card
- Files: `model.onnx` and `config.json` (its labels) from <https://huggingface.co/mispeech/ced-mini>,
  revision `26c3ebcae85d4330f4fc26763f029539a3afcda0`
- Downloaded only when you turn on "Describe stickers and videos" (about 11 MB), then run on this
  computer's CPU by the ONNX Runtime below.

### llama.cpp (`llama-server`, Windows x64 Vulkan build)

- Version: release `b12927` (commit `765002119`)
- Source: <https://github.com/ggml-org/llama.cpp>
- Binary: <https://github.com/ggml-org/llama.cpp/releases/download/b12927/llama-b12927-bin-win-vulkan-x64.zip>
- License: MIT, Copyright (c) 2023-2026 The ggml authors
- The release zip also bundles `libomp.dll` (LLVM OpenMP runtime, Apache License 2.0 with LLVM
  Exceptions; its license text ships in the zip as `LICENSE-LLVM-OpenMP`).

### Kokoro-82M (read-aloud speech model and voices)

- Model: Kokoro-82M v1.0 by hexgrad (<https://huggingface.co/hexgrad/Kokoro-82M>), Apache License 2.0
  (<https://www.apache.org/licenses/LICENSE-2.0>)
- ONNX export and voice pack by kokoro-onnx (<https://github.com/thewh1teagle/kokoro-onnx>), release
  `model-files-v1.0`: `kokoro-v1.0.onnx` (fp32) and `voices-v1.0.bin`. kokoro-onnx is MIT, Copyright (c)
  2025 github.com/thewh1teagle.

### ONNX Runtime with the WebGPU execution provider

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

### espeak-ng (phonemes for read aloud)

- Version: 1.52.0, the official Windows x64 installer
  (<https://github.com/espeak-ng/espeak-ng/releases/download/1.52.0/espeak-ng.msi>)
- License: GNU General Public License, version 3 or (at your option) any later version
  (<https://www.gnu.org/licenses/gpl-3.0.html>; the MSI's own license page carries the full text)
- Source code: <https://github.com/espeak-ng/espeak-ng>, tag `1.52.0`
  (<https://github.com/espeak-ng/espeak-ng/tree/1.52.0>)
- Local Voice does not link espeak-ng and does not ship it. It downloads the official installer, checks
  its pinned SHA-256, unpacks it into the user's app data folder without installing it (`msiexec /a`),
  and runs `espeak-ng.exe` as a separate program that reads text on standard input and writes phonemes
  on standard output. Local Voice's own code is not a derivative of espeak-ng and stays under the MIT
  license.

## MIT License

The MIT-licensed components above (Handy, tts-rs, transcribe.cpp, ggml, miniz, Silero VAD, llama.cpp,
kokoro-onnx and ONNX Runtime) are each distributed under this text, with the copyright lines given in
their sections:

```text
Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
