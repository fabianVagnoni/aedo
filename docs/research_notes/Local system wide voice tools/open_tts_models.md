# Open-Weight TTS Models for Local Use on RTX 5070 (12 GB desktop / 8 GB laptop), Windows, as of 2026-12-02

Scope note: research was capped at about 20 tool calls. Many claims come from vendor model cards and READMEs. Third-party "best TTS 2026" blogs were used only where nothing better was available, and they are flagged. Models from the assignment list with no sourced data this round are listed under Gaps, not left out silently.

## 1. Which models lead as of late 2026, and how do they rank on TTS Arena / Artificial Analysis?

### Takeaway

Among open weights, the Artificial Analysis Speech Arena ranks Fish Audio S2 Pro highest, but its weights are non-commercial and it needs about 24 GB of VRAM. Next come OpenAudio S1 / S1-Mini, Kokoro-82M (Elo 1060, a remarkable result for 82M parameters), Higgs Audio, and Chatterbox. Every open model sits far below the top proprietary systems (about 1280 to 1350 Elo). For a 12 GB or 8 GB RTX 5070, the practical shortlist is:

- Kokoro-82M: fast, Apache-2.0, has Spanish, no voice cloning.
- Qwen3-TTS 0.6B / 1.7B: released Jan 2026, Apache-2.0, 10 languages including Spanish, streaming at about 97 ms first packet, 3-second voice cloning.
- Chatterbox Multilingual / Turbo: MIT, 23 languages including Spanish, about 2.3 to 3.5 GB VRAM. The repo is now archived (retired Aug 2026).
- VibeVoice-Realtime-0.5B: MIT, streaming at about 200 to 300 ms first audio.

### Cited Findings

**Artificial Analysis Speech Arena (blind-vote Elo; Zonos-v0.1 is pinned at 1000 as the reference)**

- The page lists 107 models, 20 of them open weights, and has "Open Weights" and "Open Weights Commercial" filters. It shows no snapshot date (only "© 2026") — [Artificial Analysis TTS leaderboard](https://artificialanalysis.ai/text-to-speech/leaderboard)
- Overall leader is Qwen-Audio-3.1-TTS-Plus at Elo 1349, not marked open-weights. Fish Audio Drama 3 (Oct 2026) scores 1282 at #9 — [Artificial Analysis](https://artificialanalysis.ai/text-to-speech/leaderboard)
- Fish / OpenAudio and Higgs entries (the page shows these as API-priced; open-weight status is per model):

  | Model                         | Rank | Elo  | Released |
  | ----------------------------- | ---- | ---- | -------- |
  | Fish Audio S2 Pro             | #49  | 1106 | Mar 2026 |
  | OpenAudio S1                  | #53  | 1093 | Jun 2025 |
  | OpenAudio S1 Mini             | #78  | 1044 | Jun 2025 |
  | Higgs Audio V3 TTS (Boson AI) | #83  | 1034 | Jun 2026 |

  — [Artificial Analysis](https://artificialanalysis.ai/text-to-speech/leaderboard)

- Chatterbox HD (Resemble) is #45 at Elo 1113, and Chatterbox is #88 at Elo 1023 (both May 2025). The HD entry is probably Resemble's hosted variant — [Artificial Analysis](https://artificialanalysis.ai/text-to-speech/leaderboard)
- Kokoro 82M v1.0 is #71 at Elo 1060 (Jan 2025), priced at $0.65 per 1M characters — [Artificial Analysis](https://artificialanalysis.ai/text-to-speech/leaderboard)
- VibeVoice 1.5B (Microsoft) is #92 to #94 at Elo 956 (Aug 2025). Qwen3 TTS Flash is #94 at 943 (Sep 2025), and Qwen3 TTS (Alibaba) is #97 at 932 (Jan 2026). These Qwen entries may be the API versions rather than the 0.6B/1.7B open weights — [Artificial Analysis](https://artificialanalysis.ai/text-to-speech/leaderboard)
- Orpheus, CosyVoice and IndexTTS did not appear in the captured leaderboard content — [Artificial Analysis](https://artificialanalysis.ai/text-to-speech/leaderboard)

**HF TTS Arena V2**

- The Space exists (TTS-AGI/TTS-Arena-V2, about 995 likes), but its leaderboard is rendered by JavaScript and could not be fetched — [HF TTS Arena V2](https://huggingface.co/spaces/TTS-AGI/TTS-Arena-V2)

**Notable releases, 2025-2026**

- **Qwen3-TTS** (released 2026-01-22):
  - Variants: 12Hz 0.6B and 1.7B, in Base (cloning), CustomVoice (preset speakers) and VoiceDesign (1.7B only) versions. 25Hz variants are promised later.
  - Licensed Apache-2.0 — [Qwen3-TTS README](https://raw.githubusercontent.com/QwenLM/Qwen3-TTS/HEAD/README.md); [HF card](https://huggingface.co/Qwen/Qwen3-TTS-12Hz-1.7B-CustomVoice/blob/main/README.md); [arXiv 2601.15621](https://arxiv.org/html/2601.15621)
- **VibeVoice-Realtime-0.5B** (Microsoft): open-sourced 2025-12-03, MIT, streams from text input — [GitHub README](https://raw.githubusercontent.com/microsoft/VibeVoice/HEAD/README.md); [HF card](https://huggingface.co/microsoft/VibeVoice-Realtime-0.5B); [MarkTechPost](https://www.marktechpost.com/2025/12/06/microsoft-ai-releases-vibevoice-realtime-a-lightweight-real%E2%80%91time-text-to-speech-model-supporting-streaming-text-input-and-robust-long-form-speech-generation/)
- **Chatterbox family** (Resemble AI):
  - Variants: Original (500M, English), Multilingual V3 (500M, 23+ languages), Turbo (350M, English, one-step decoder, paralinguistic tags such as [laugh] and [cough]), and Nano (110M, English, CPU-oriented).
  - The README says the project was retired in August 2026. Code stays public under MIT as an archive, with no support or updates — [Chatterbox README](https://cdn.jsdelivr.net/gh/resemble-ai/chatterbox@master/README.md)
  - A Resemble page says the models "remain open and free to build on under Voice AI Research, but are no longer offered as commercial paid products" — [Resemble AI](https://www.resemble.ai/chatterbox/?id=ChatterboxTTS)
  - Resemble claims Turbo beats ElevenLabs in blind evaluations run by Podonos. This is a vendor claim — [Resemble Chatterbox page](https://www.resemble.ai/learn/models/chatterbox)
- **Fish Audio S2 Pro**: the Mar 2026 entry is the open model with the highest Elo above. Weights are under the Fish Audio Research License, which requires a separate commercial license — [fish-speech GitHub](https://github.com/fishaudio/fish-speech); [fish.audio/s2](https://fish.audio/s2/)
- **New entries from a third-party guide (low confidence):**
  - LocalClaw's guide (updated 2026-08-20) lists Dots TTS MF 2B (Apache-2.0, flow-matching, 48 kHz), MisoTTS 8B, WavTTS, and Higgs Audio v2 for expressive long-form speech — [LocalClaw guide](https://localclaw.io/blog/local-tts-guide-2026)
  - Other 2026 roundups mention CosyVoice 3, MOSS-TTS / MOSS-TTS-Nano and VoxCPM2 — [ocdevel](https://ocdevel.com/blog/20250720-tts); [search summary of theaibench / vdf.ai roundups](https://vdf.ai/blog/best-local-tts-models/)

### Inferences

- No open model is near the proprietary frontier, which is about 200 to 300 Elo higher. Kokoro still beats several much larger open models on Elo per unit of compute, so it remains the default "reader" voice.
- Arena Elo for Qwen3-TTS may reflect the API product, not the open 0.6B/1.7B weights. Its published Spanish WER and speaker-similarity numbers (section 2) are a better quality signal for the open weights.
- Chatterbox is archived, so pin versions and expect no fixes for RTX 50 or newer PyTorch. Forks and NVIDIA's ACE integration (section 4) may outlive upstream.

### Gaps

- I could not get TTS Arena V2 Elo values or the Artificial Analysis open-weights-only ordering in full.
- I found no 2026 sourced data on these assigned models:
  - F5-TTS (one roundup says MIT code but CC-BY-NC weights; not verified against the card)
  - Dia / Dia2 (Nari Labs)
  - Sesame CSM-1B (listed as Apache-2.0 by one roundup only)
  - Kyutai TTS / DSM (license conflicting, see section 5)
  - Zonos (only the Elo 1000 anchor)
  - Spark-TTS, Llasa, MaskGCT, StyleTTS2
  - IndexTTS 2 (license only)
  - MeloTTS (blog only)
  - NeuTTS Air (license only)
  - Kitten TTS (unverified)
  - Piper successor efforts
- Unverified background from training knowledge, to check before relying on it:
  - Piper development moved to OHF-Voice/piper1-gpl, which is GPL.
  - Dia and Dia2 are English-only dialogue models.
  - Higgs Audio v2 is a roughly 5.8B-parameter LLM-based model that needs more than 12 GB without quantization.
  - Kyutai TTS 1.6B streams text-in.

## 2. Long-form reading vs short conversational responses, and Spanish quality

### Takeaway

For Spanish, the best-documented open option is Qwen3-TTS. Its published Spanish WER of 1.13 (1.7B) is near ElevenLabs (1.08) and MiniMax (1.03), and its speaker similarity (0.81) is higher than both. Chatterbox Multilingual V3 and XTTS-v2 also cover Spanish, but XTTS-v2 is non-commercial. Kokoro has only three Spanish voices, and its own docs warn that non-English support may be thin. For long-form reading, the candidates are VibeVoice (built for long-form) and Higgs Audio v2. Kokoro is the pragmatic choice for chunked article reading in English.

### Cited Findings

**Qwen3-TTS**

- Languages: Chinese, English, Japanese, Korean, German, French, Russian, Portuguese, Spanish and Italian — [Qwen3-TTS README](https://raw.githubusercontent.com/QwenLM/Qwen3-TTS/HEAD/README.md); [Alibaba Cloud blog](https://www.alibabacloud.com/blog/602826)
- Spanish results from the vendor README:

  | Metric (Spanish)                | 1.7B  | 0.6B  | MiniMax | ElevenLabs | GPT-4o-Audio Preview |
  | ------------------------------- | ----- | ----- | ------- | ---------- | -------------------- |
  | Multilingual WER, Base model    | 1.126 | 1.491 | 1.029   | 1.084      | —                    |
  | Speaker similarity, Base model  | 0.814 | 0.812 | 0.762   | 0.615      | —                    |
  | Target-speaker WER, CustomVoice | 1.330 | 1.154 | —       | —          | 4.000                |

  — [Qwen3-TTS README](https://raw.githubusercontent.com/QwenLM/Qwen3-TTS/HEAD/README.md)

- Base models clone from about 3 seconds of reference audio. Supplying the reference transcript (`ref_text`) is recommended — [Qwen3-TTS README](https://raw.githubusercontent.com/QwenLM/Qwen3-TTS/HEAD/README.md)
- The 0.6B CustomVoice model may lack instruction control — [arXiv 2601.15621](https://arxiv.org/html/2601.15621)

**Kokoro-82M**

- v1.0 has 54 voices across 9 languages: American English, British English, Japanese, Mandarin, Spanish, French, Hindi, Italian and Brazilian Portuguese — [Kokoro VOICES.md](https://huggingface.co/hexgrad/Kokoro-82M/blob/main/VOICES.md)
- Spanish voices are ef_dora, em_alex and em_santa. They have no quality grades and no training-hours figure. Spanish uses lang_code 'e' with espeak-ng `es` as a fallback. The page warns that "Support for non-English languages may be absent or thin due to weak G2P and/or lack of training data" — [Kokoro VOICES.md](https://huggingface.co/hexgrad/Kokoro-82M/blob/main/VOICES.md)
- Best English voices: af_heart grade A, af_bella A-. The top British voice is bf_emma at B- — [Kokoro VOICES.md](https://huggingface.co/hexgrad/Kokoro-82M/blob/main/VOICES.md)
- Kokoro does not offer voice cloning — [Kokoro HF card](https://huggingface.co/hexgrad/Kokoro-82M)
- A third-party integration doc says long Spanish responses are "not yet validated" — [Osdy Kokoro doc](https://cdn.jsdelivr.net/npm/osdy-pi@1.11.18/docs/kokoro.md)

**Chatterbox**

- Multilingual V3 supports Spanish. A Single Language Pack adds dedicated Latin American Spanish and Spain Spanish finetunes. Turbo and Nano are English-only — [Chatterbox README](https://cdn.jsdelivr.net/gh/resemble-ai/chatterbox@master/README.md)
- Every Chatterbox output carries an imperceptible PerTh watermark — [Chatterbox README](https://cdn.jsdelivr.net/gh/resemble-ai/chatterbox@master/README.md)

**Other models (third-party blog data, lower confidence)**

- XTTS-v2: 14+ languages, cloning from 6-second samples, about 6 GB RAM, RTX 3060+ — [LocalClaw](https://localclaw.io/blog/local-tts-guide-2026)
- MeloTTS: under 200 MB, runs on CPU. Languages EN, ZH, ES, FR, JA, KO — [LocalClaw](https://localclaw.io/blog/local-tts-guide-2026)
- Parler-TTS lists Spanish among six European languages — [LocalClaw](https://localclaw.io/blog/local-tts-guide-2026)
- LocalClaw's use-case picks: long-form/audiobooks → Orpheus 3B, XTTS v2, Higgs Audio v2; conversational → ChatTTS, MisoTTS 8B; lightweight CPU → Piper, Kokoro, MeloTTS — [LocalClaw](https://localclaw.io/blog/local-tts-guide-2026)
- Orpheus: the GGUF card found lists English only, and I found no Spanish data — [Orpheus Q4_K_M GGUF](https://huggingface.co/isaiahbjork/orpheus-3b-0.1-ft-Q4_K_M-GGUF)
- VibeVoice-Realtime is marketed for "robust long-form speech generation" — [MarkTechPost](https://www.marktechpost.com/2025/12/06/microsoft-ai-releases-vibevoice-realtime-a-lightweight-real%E2%80%91time-text-to-speech-model-supporting-streaming-text-input-and-robust-long-form-speech-generation/)

### Inferences

- For an English + Spanish "read this aloud" tool on 8 to 12 GB, a sensible stack is:
  - Kokoro for English, because it is fastest and has the best Elo per compute.
  - Qwen3-TTS 0.6B or 1.7B for Spanish, or for anything that needs cloning.
  - Chatterbox Multilingual as an alternative Spanish voice with an MIT license.
- Kokoro's Spanish should be test-listened before you commit to it, because the docs and integrators both flag it as thin.
- For long documents, any of these models can be fed sentence or paragraph chunks. LLM-based models (Orpheus, Higgs, Qwen3-TTS) are more prone to drift or hallucination on long single passes than Kokoro or Piper. This is general knowledge, not sourced here.

### Gaps

- I found no independent Spanish MOS or arena data for any open model.
- I found no sourced Spanish evaluation of Chatterbox Multilingual, XTTS-v2 or CosyVoice 3.
- I could not confirm VibeVoice-Realtime's language list. My background knowledge says it is English-focused, with experimental other languages; this is unverified.

## 3. Streaming support, time-to-first-audio and real-time factor (GPU and CPU)

### Takeaway

Vendor-claimed first-audio latencies:

| Model                   | First-audio latency (vendor claim)                        |
| ----------------------- | --------------------------------------------------------- |
| Qwen3-TTS               | 97 ms (0.6B) / 101 ms (1.7B) first packet                 |
| Orpheus                 | about 200 ms streaming, about 100 ms with input streaming |
| VibeVoice-Realtime-0.5B | about 200 to 300 ms                                       |
| Chatterbox Turbo        | "sub-200 ms" (design target)                              |

Kokoro is fast enough on CPU (roughly 7 to 8x real time on an Apple M4 Pro in one benchmark). Piper runs in real time on any CPU. I found no independent RTX 5070 measurements.

### Cited Findings

- **Qwen3-TTS:**
  - All released models support streaming. The README claims the first packet can come out after a single input character, with end-to-end latency "as low as 97ms" — [Qwen3-TTS README](https://raw.githubusercontent.com/QwenLM/Qwen3-TTS/HEAD/README.md)
  - The paper reports 97 ms first-packet latency for 0.6B and 101 ms for 1.7B. The hardware is not stated in the captured text — [arXiv 2601.15621](https://arxiv.org/pdf/2601.15621v1)
- **VibeVoice-Realtime-0.5B:**
  - The HF card says about 300 ms first audible latency. The current GitHub docs say about 200 ms ("hardware dependent"). An older copy of the same docs said about 300 ms — [HF card](https://huggingface.co/microsoft/VibeVoice-Realtime-0.5B); [GitHub docs](https://raw.githubusercontent.com/microsoft/VibeVoice/refs/heads/main/docs/vibevoice-realtime-0.5b.md)
  - It accepts streaming text input, so it can start speaking while an LLM is still generating — [MarkTechPost](https://www.marktechpost.com/2025/12/06/microsoft-ai-releases-vibevoice-realtime-a-lightweight-real%E2%80%91time-text-to-speech-model-supporting-streaming-text-input-and-robust-long-form-speech-generation/)
- **Orpheus TTS (3B):**
  - Official claim: about 200 ms streaming latency, reducible to about 100 ms with input streaming. Streaming runs through the vLLM-based `orpheus-speech` package. A CPU backend, `orpheus-cpp`, uses llama-cpp-python — [Orpheus README](https://raw.githubusercontent.com/canopyai/Orpheus-TTS/main/README.md)
  - Community VRAM figures:

    | Build                       | VRAM               |
    | --------------------------- | ------------------ |
    | Q8_0 GGUF (about 4 GB file) | fits in about 8 GB |
    | Q4_K_M                      | about 6 to 7 GB    |
    | vLLM FP16 (lowest latency)  | 16 GB or more      |

    — [localaimaster Orpheus guide](https://localaimaster.com/blog/orpheus-tts-setup-guide)

  - Unsloth publishes GGUF builds that can be served with llama-server — [Unsloth Orpheus GGUF](https://hf-cn0.pages.dev/unsloth/orpheus-3b-0.1-ft-GGUF)

- **Chatterbox Turbo:**
  - Described as "Faster-than-realtime" and "Designed for sub-200ms production inference," which is a design target, not a benchmark. Turbo is about 2x faster than Multilingual on the same backend — [NVIDIA ACE Chatterbox model card](https://docs.nvidia.com/ace-for-games/chatterbox-tts/nvigi-chatterbox-model-card.html)
  - The Hugging Face card claims "sub 200ms" — [HF chatterbox-turbo](https://huggingface.co/ResembleAI/chatterbox-turbo)
  - The upstream README does not mention streaming — [Chatterbox README](https://cdn.jsdelivr.net/gh/resemble-ai/chatterbox@master/README.md)
- **Kokoro:**
  - The official usage example is a generator that yields audio segments as they are produced (sentence-level chunks). The card does not call this streaming — [Kokoro HF card](https://huggingface.co/hexgrad/Kokoro-82M)
  - CPU benchmark: about 6.9x to 8.3x real time on an Apple M4 Pro, CPU only, using the nobodywho runtime. This is not kokoro-onnx or sherpa-onnx — [NobodyWho Kokoro card](https://huggingface.co/NobodyWho/Kokoro-82M)
  - sherpa-onnx ships Kokoro, with an RTF test on a Raspberry Pi 4 (English kokoro-en-v0_19) — [sherpa-onnx Kokoro docs](https://k2-fsa.github.io/sherpa/onnx/tts/pretrained_models/kokoro.html)
- **Piper:** real time on CPU, model files of 5 to 100 MB, needs about 2 GB RAM — [LocalClaw](https://localclaw.io/blog/local-tts-guide-2026)
- **Baseline:** local latency in general is quoted as 10 to 500 ms, against about 200 to 1000 ms plus network for cloud — [LocalClaw](https://localclaw.io/blog/local-tts-guide-2026)

### Inferences

- For the lowest time-to-first-audio on a "read selected text" hotkey:
  - Kokoro, chunked by sentence, is the safest: the model is tiny, it can run on GPU or CPU, and the first sentence is ready almost immediately.
  - Qwen3-TTS streaming is the best option when you need quality, Spanish or cloning.
- Input-streaming models (VibeVoice-Realtime, Qwen3-TTS, Orpheus) matter mainly when the text arrives from an LLM token by token. They matter less when reading text that already exists.

### Gaps

- I found no measured RTF or TTFA numbers on an RTX 4090, RTX 5070 or 8 GB laptop GPU for any model. All latency figures above are vendor claims or come from other hardware.
- I found no kokoro-onnx x86 CPU RTF, and no Spanish-specific speed data.

## 4. Runtimes (PyTorch, ONNX, llama.cpp/GGUF, TensorRT, vLLM): Windows-native viability and RTX 50 / sm_120 issues

### Takeaway

On Windows with an RTX 5070, PyTorch needs version 2.7 or later with the cu128 build for sm_120. Most failures come from stale torch pins, xformers or old Triton, not from the TTS models themselves. ONNX (kokoro-onnx, sherpa-onnx) and GGML/llama.cpp paths avoid most PyTorch dependency pain. NVIDIA itself ships Chatterbox on Windows through a GGML/llama.cpp backend with CUDA, Vulkan and D3D12. vLLM, the preferred Orpheus and Qwen3-TTS serving path, is Linux/WSL-centric.

### Cited Findings

**PyTorch on RTX 50 (sm_120)**

- PyTorch supports Blackwell on Linux and Windows from release 2.7.0, via its CUDA 12.8 builds — [PyTorch forums](https://discuss.pytorch.org/t/nvidia-geforce-rtx-5070-ti-with-cuda-capability-sm-120/221509)
- Typical error: "sm_120 is not compatible with the current PyTorch installation," caused by an older CUDA build of torch. The fix is to reinstall from the cu128 index. A Windows RTX 5070 Ti user reported success with Python 3.12 and a cu128 build — [PyTorch forums: CUDA support for RTX 50x on Windows](https://discuss.pytorch.org/t/cuda-support-for-rtx-50x-on-windows/221309); [RTX 5070 CUDA 12.8 Windows 11 error](https://discuss.pytorch.org/t/nvidia-rtx-5070-with-cuda-12-8-sm-120-window-11-error/217832)
- Remaining failure modes:
  - "no kernel image is available" when a specific op or library lacks sm_120 kernels.
  - xformers not recognizing compute capability 12.0.
  - Triton's bundled ptxas failing with "Value 'sm_120' is not defined for option 'gpu-name'."

  — [PyTorch forums: Triton sm_120 error](https://discuss.pytorch.org/t/rtx-5070-ti-blackwell-pytorch-nightly-triton-still-getting-sm-120-is-not-defined-for-option-gpu-name-error/220460); [NVIDIA forums: RTX 5070 not detected](https://forums.developer.nvidia.com/t/rtx-5070-not-detected-by-cuda-pytorch-no-kernel-image-available-gpu-not-usable-for-ai-frameworks/359209)

**Chatterbox via NVIDIA ACE (NVIGI)**

- Backend is GGML/llama.cpp with CUDA, Vulkan or D3D12. Windows 10/11 64-bit, driver r580 or later (580.61+ for D3D12), compute capability 7.0 or higher ("RTX 20x0 or newer"). The plugin is NVIDIA-proprietary; the Turbo base model is MIT — [NVIDIA ACE Chatterbox model card](https://docs.nvidia.com/ace-for-games/chatterbox-tts/nvigi-chatterbox-model-card.html)

**Upstream Chatterbox**

- Installs with `pip install chatterbox-tts`, tested on Python 3.11 / Debian 11 with dependency pins in pyproject.toml. Devices: cuda, cpu, mps — [Chatterbox README](https://cdn.jsdelivr.net/gh/resemble-ai/chatterbox@master/README.md)

**Kokoro**

- The official package is PyTorch-based and needs espeak-ng (misaki G2P) — [Kokoro HF card](https://huggingface.co/hexgrad/Kokoro-82M)
- ONNX options:
  - sherpa-onnx Kokoro models — [sherpa-onnx docs](https://k2-fsa.github.io/sherpa/onnx/tts/pretrained_models/kokoro.html)
  - NeuML kokoro-base-onnx — [HF](https://huggingface.co/NeuML/kokoro-base-onnx)
  - fastkokoro, an OpenAI-compatible ONNX Runtime server — [PyPI](https://pypi.org/project/fastkokoro/0.6.2/)
  - pykokoro — [GitHub](https://github.com/holgern/pykokoro)

**Other runtimes**

- Orpheus: vLLM (orpheus-speech) for GPU streaming, llama-cpp-python (orpheus-cpp) for CPU, and GGUF via llama-server or LM Studio fronted by Orpheus-FastAPI — [Orpheus README](https://raw.githubusercontent.com/canopyai/Orpheus-TTS/main/README.md); [Unsloth GGUF](https://hf-cn0.pages.dev/unsloth/orpheus-3b-0.1-ft-GGUF)
- Qwen3-TTS:
  - FlashAttention is recommended but not required, and only works with fp16 or bf16 — [Qwen3-TTS README](https://raw.githubusercontent.com/QwenLM/Qwen3-TTS/HEAD/README.md)
  - vLLM-Omni has day-0 support, but only offline inference; online serving is planned — [Qwen3-TTS README](https://raw.githubusercontent.com/QwenLM/Qwen3-TTS/HEAD/README.md)
- VibeVoice-Realtime-0.5B has a community ONNX export — [Prince-1/VibeVoice-Realtime-0.5B-Onnx](https://huggingface.co/Prince-1/VibeVoice-Realtime-0.5B-Onnx)
- A GGUF collection for audio models exists (audio.cpp) — [audio-cpp/audio.cpp-gguf](https://huggingface.co/audio-cpp/audio.cpp-gguf)

### Inferences

- The most Windows-friendly route is to use ONNX Runtime (DirectML or CUDA EP) or llama.cpp/GGML builds where they exist (Kokoro, Chatterbox via NVIGI, Orpheus GGUF). This avoids FlashAttention, Triton and xformers, which are the usual sm_120 pain points on Windows.
- Use PyTorch 2.7+ cu128 (or newer CUDA 12.9/13 builds) natively for Qwen3-TTS, VibeVoice and Chatterbox. Skip FlashAttention on Windows: building it there is hard, and the README says it is optional.
- If you choose vLLM-based serving (Orpheus FP16, Qwen3-TTS via vLLM-Omni), plan for WSL2.

### Gaps

- I found no sourced reports specific to Kokoro, Qwen3-TTS or VibeVoice on an RTX 50 under Windows.
- I found no TensorRT / TensorRT-LLM TTS pipelines for consumer Windows.
- I could not confirm whether onnxruntime-gpu releases ship sm_120 kernels.

## 5. Licensing caveats

### Takeaway

These are commercially clean (permissive):

- Kokoro (Apache-2.0)
- Qwen3-TTS (Apache-2.0)
- Chatterbox, all variants (MIT, with a watermark)
- VibeVoice-Realtime (MIT)
- CosyVoice 3 (Apache-2.0, per secondary sources)

These carry restrictions:

- Fish Audio S2 Pro / OpenAudio: research license, commercial use needs a separate deal.
- XTTS-v2: Coqui CPML, non-commercial.
- F5-TTS weights: reportedly CC-BY-NC.
- IndexTTS2: bilibili model license, likely.
- NeuTTS: a newer license that caps commercial use by revenue.
- Kyutai: weights CC-BY-4.0 with use terms; reports conflict.

### Cited Findings

- **Kokoro-82M:** Apache-2.0 weights — [Kokoro HF card](https://huggingface.co/hexgrad/Kokoro-82M)
- **Qwen3-TTS:** models and tokenizers under Apache-2.0 — [arXiv 2601.15621](https://arxiv.org/html/2601.15621); [HF card](https://huggingface.co/Qwen/Qwen3-TTS-12Hz-1.7B-CustomVoice/blob/main/README.md)
- **Chatterbox (Original, Multilingual, Turbo):** MIT. Outputs carry the PerTh watermark. The repo has been archived since Aug 2026 — [Chatterbox README](https://cdn.jsdelivr.net/gh/resemble-ai/chatterbox@master/README.md); [Resemble](https://resemble.ai/chatterbox)
- **VibeVoice-Realtime-0.5B:** MIT — [HF mirror card listing license: mit](https://huggingface.co/Translsis/vibevoice-realtime-0.5b-model/blob/main/README.md). Only a mirror was seen; confirm on the official card.
- **Fish Audio S2 Pro:**
  - Weights are under the Fish Audio Research License: free for research and non-commercial use, with a separate license required for commercial use — [fish-speech GitHub](https://github.com/fishaudio/fish-speech); [fish.audio/s2](https://fish.audio/s2/)
  - VRAM: about 24 GB recommended; one deployment observed about 20 GB — [nexgpu](https://nexgpu.net/en/models/fish-speech/); [Radiant](https://radiant.co/blog/how-to-run-fish-audio-text-to-speech)
- **XTTS-v2:** Coqui Public Model License, non-commercial — [ocdevel roundup](https://ocdevel.com/blog/20250720-tts) (secondary)
- **F5-TTS:** code MIT, weights CC-BY-NC — [ocdevel roundup](https://ocdevel.com/blog/20250720-tts) (secondary)
- **IndexTTS2:** sources conflict between Apache-2.0 and a bilibili Model Use License. The latter is reported to require a separate license above 100M MAU or RMB 1B revenue — [awesome-ai-voice](https://github.com/wildminder/awesome-ai-voice); [audio.cpp-gguf](https://huggingface.co/audio-cpp/audio.cpp-gguf)
- **CosyVoice 3 (Fun-CosyVoice3-0.5B):** Apache-2.0 — [aivoicebase](https://www.aivoicebase.com/blog/best-open-source-text-to-speech-models) (secondary)
- **NeuTTS Air:** weights reportedly Apache-2.0, but the repo LICENSE is the NeuTTS Open License 1.0. That license covers the newer Nano models and limits commercial use to organizations under $5M annual revenue — [omes issue #334](https://github.com/ahliweb/omes/issues/334); [micdrop](https://micdrop.dev/blog/top-open-source-text-to-speech-models) (secondary)
- **Kyutai:** Pocket TTS / Kyutai TTS reportedly use MIT code with CC-BY-4.0 weights, and Kyutai's HF terms ban cloning a voice without consent. Another source says Kyutai TTS is restricted to pre-made voices — [awesome-ai-voice](https://github.com/wildminder/awesome-ai-voice); [getstream](https://getstream.io/blog/best-on-device-tts-models/) (secondary, conflicting)
- **Orpheus:** I found no license in the sources fetched (see Gaps).

### Inferences

- For a personal "read aloud" tool, the non-commercial licenses don't matter. For anything distributed or commercial, stick to Kokoro, Qwen3-TTS, Chatterbox or VibeVoice-Realtime, and check each license file at the version you pin.

### Gaps

- I could not verify the license for Kitten TTS, Orpheus (believed Apache-2.0, unverified), Higgs Audio v2 (believed to be a Boson community license, unverified), Dia/Dia2, Zonos, Spark-TTS, Llasa, MaskGCT, MeloTTS or StyleTTS2 this round.

## 6. VRAM budgets when co-resident with an STT model on 8-12 GB

### Takeaway

Kokoro (tiny) plus a Whisper-class STT model fits easily in 8 GB. Chatterbox Turbo (about 2.3 GB) or Multilingual (about 3.5 GB) also fits on 8 GB with a mid-size STT. Qwen3-TTS 0.6B should fit on 8 GB, and 1.7B on 12 GB, but I found no measured figures. Orpheus Q4/Q8 (about 6 to 8 GB) is tight on 12 GB alongside STT and impractical on 8 GB. Fish S2 Pro (about 24 GB) does not fit at all.

### Cited Findings

- Chatterbox VRAM (NVIGI backend): Turbo about 2.3 GB, Multilingual about 3.5 GB. A full ASR + LLM + TTS pipeline needs 8.5 GB or more, plus 16 GB system RAM — [NVIDIA ACE Chatterbox model card](https://docs.nvidia.com/ace-for-games/chatterbox-tts/nvigi-chatterbox-model-card.html)
- Kokoro is reported at about 2 to 3 GB VRAM and also runs on CPU — [search summary of 2026 roundups, e.g. localaimaster](https://localaimaster.com/blog/best-local-tts-models) (secondary)
- Qwen3-TTS is reported at about 4 to 8 GB — [ocdevel](https://ocdevel.com/blog/20250720-tts) (secondary). The official README states no VRAM figure — [Qwen3-TTS README](https://raw.githubusercontent.com/QwenLM/Qwen3-TTS/HEAD/README.md)
- Orpheus: Q4_K_M about 6 to 7 GB; Q8_0 about 8 GB; FP16 vLLM 16 GB or more — [localaimaster Orpheus guide](https://localaimaster.com/blog/orpheus-tts-setup-guide) (secondary)
- XTTS-v2: about 6 GB, RTX 3060+ — [LocalClaw](https://localclaw.io/blog/local-tts-guide-2026)
- Fish S2 Pro: about 24 GB recommended — [nexgpu](https://nexgpu.net/en/models/fish-speech/)
- General rule from roundups: 4 to 8 GB covers most cloning models; 8 to 16 GB is safer for larger ones — [search summary of vdf.ai / promptquorum roundups](https://www.promptquorum.com/power-local-llm/best-local-tts-nvidia-gpu) (secondary)

### Inferences

Suggested budgets:

| GPU           | Suggested setup                                                                                                                   | Rough total     |
| ------------- | --------------------------------------------------------------------------------------------------------------------------------- | --------------- |
| 8 GB laptop   | Kokoro (GPU or even CPU) + faster-whisper small/medium or distil-large (int8); add Chatterbox Turbo (about 2.3 GB) only if needed | about 3 to 5 GB |
| 12 GB desktop | Qwen3-TTS 1.7B or Chatterbox Multilingual + Whisper large-v3-turbo, with headroom                                                 | —               |

- Load the heavy TTS model on demand, or keep Kokoro on CPU, to leave GPU memory for STT.
- Windows desktop compositing and the browser typically hold 0.5 to 1.5 GB of VRAM. This is general knowledge, not sourced here.

### Gaps

- I found no measured VRAM numbers for Qwen3-TTS 0.6B/1.7B, VibeVoice-Realtime-0.5B, Kokoro on GPU (official) or Higgs Audio v2, and no measured co-residency tests with specific STT models.
