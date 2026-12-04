# Open-weight speech-to-text (ASR) models and runtimes for local real-time dictation on RTX 5070 (Blackwell, 8-12 GB), as of late 2026

Research date: 2026-12-02. Scope: open-weight ASR models plus inference runtimes for push-to-talk dictation on Windows with an RTX 5070 (12 GB desktop / 8 GB laptop). Both English and Spanish matter.

Important caveat on leaderboard numbers: the Hugging Face Open ASR Leaderboard has been re-versioned (v1.17.0 as of 26 Nov 2026). Scores from different versions are not comparable. For example, Parakeet TDT 0.6B v3 shows 6.34% avg WER on its 2025 model card but 7.04% in the Nov 2026 snapshot, and Cohere Transcribe launched at 5.42% (#1, Mar 2026) but shows 6.72% in the Nov 2026 snapshot. Always quote the snapshot date.

## Q1. Which models lead the Open ASR Leaderboard and other benchmarks (late 2026)?

### Takeaway

At the top of the late-2026 English leaderboard (~5-6% avg WER), the entries are mostly large or derivative models: multi-model ensembles, Qwen3-ASR fine-tunes, and MoE server models like NVIDIA Nemotron 3.5 Transcribe (34B total) and Salesforce SOV-Transcribe-1. These are impractical on 8-12 GB. Among models that fit a consumer GPU, the realistic frontier is:

- Qwen3-ASR 1.7B (6.15% WER, Apache 2.0, 52 languages)
- Cohere Transcribe 2B (6.72%, 14 languages)
- IBM Granite Speech 5.0 2B (6.68%, 6 languages including Spanish, keyword bias)
- Canary-Qwen 2.5B (6.92%, English)
- Parakeet TDT 0.6B v2/v3 (6.93% / 7.04%, about 6,000+ RTFx, by far the fastest)
- Whisper large-v3 / turbo (8.24% / 8.75%, 99 languages, MIT), which now sits mid-table.

### Cited Findings

**Nov 2026 leaderboard snapshot (English avg WER %, RTFx).** Source: ThinkScribe, Hugging Face Open ASR Leaderboard v1.17.0 read 26-29 Nov 2026 ([ThinkScribe](https://thinkscribe.ai/en/blog/open-speech-recognition-models-2026)). ThinkScribe is a vendor of an on-device transcription app, but its numbers are leaderboard transcriptions.

| Model                                | WER % | RTFx   | Size                     | License     | Languages              | Notes                                                                                        |
| ------------------------------------ | ----- | ------ | ------------------------ | ----------- | ---------------------- | -------------------------------------------------------------------------------------------- |
| Ishiki-ASR-1.0                       | 5.02  | 281    | 13.3B (7-model ensemble) | CC-BY-4.0   | —                      | about 25 GB                                                                                  |
| oruk-fourier-2b                      | 5.52  | —      | —                        | NC license  | English only           | Qwen3-ASR fine-tune                                                                          |
| TheStage "TheWhisper" large-v3-turbo | 5.65  | 1,211  | 0.8B                     | CC-BY-4.0   | —                      | Multilingual-track WER 4.31                                                                  |
| Musci-ASR-qwen-1019                  | 5.70  | 775    | 2B                       | Apache 2.0  | —                      | Qwen3-ASR fine-tune                                                                          |
| Salesforce SOV-Transcribe-1          | 5.96  | 601    | 26.6B (4.6B active)      | Apache 2.0  | 7                      | Released 12 Nov 2026                                                                         |
| FluidVoice "Fluid Speech Pro"        | 6.06  | 3,690  | 0.6B                     | CC-BY-4.0   | 25                     | Parakeet v3 derivative                                                                       |
| NVIDIA Nemotron 3.5 Transcribe       | 6.13  | 473    | 34B (4.3B active)        | OpenMDW 1.1 | 40 locales             | 28 Oct 2026; offline only; quick start targets an 80 GB GPU, runtime default 32 GB           |
| Qwen3-ASR 1.7B                       | 6.15  | 836    | 1.7B                     | Apache 2.0  | 52                     | Jan 2026                                                                                     |
| moondream Parakeet Ultra             | 6.56  | 1,198  | 0.6B                     | CC-BY-4.0   | —                      | v3 derivative                                                                                |
| Reson8 Rumble-2-Flash                | 6.60  | 6,338  | 0.5B                     | Apache 2.0  | 45                     | Open weights 18 Nov 2026                                                                     |
| IBM Granite Speech 5.0 2B            | 6.68  | 548    | 2B                       | Apache 2.0  | EN, FR, DE, ES, PT, JA | 20 Oct 2026; keyword bias up to 2,000 terms; ~2-min segments; llama.cpp and mlx-audio builds |
| Cohere Transcribe 03-2026            | 6.72  | 924    | 2B                       | Apache 2.0  | 14                     | —                                                                                            |
| MOSS-Transcribe-Diarize              | 6.91  | 387    | 0.9B                     | Apache 2.0  | 50+                    | —                                                                                            |
| NVIDIA Canary-Qwen 2.5B              | 6.92  | 882    | 2.5B                     | CC-BY-4.0   | —                      | —                                                                                            |
| NVIDIA Parakeet TDT 0.6B v2          | 6.93  | 6,148  | 0.6B                     | CC-BY-4.0   | English                | —                                                                                            |
| IBM Granite Speech 4.1 2B            | 7.03  | 547    | 2B                       | Apache 2.0  | 6                      | —                                                                                            |
| NVIDIA Parakeet TDT 0.6B v3          | 7.04  | 6,322  | 0.6B                     | CC-BY-4.0   | 25 European            | —                                                                                            |
| Qwen3-ASR 0.6B                       | 7.07  | 750    | 0.6B                     | Apache 2.0  | 52                     | —                                                                                            |
| IBM Granite Speech 5.0 TurboCTC      | 7.41  | 21,435 | 0.47B                    | Apache 2.0  | English only           | Aug 2026                                                                                     |
| Mistral Voxtral Small                | 7.44  | 101    | 24B                      | Apache 2.0  | —                      | —                                                                                            |
| Whisper large-v3                     | 8.24  | 471    | 1.55B                    | MIT         | ~99                    | —                                                                                            |
| Whisper large-v3-turbo               | 8.75  | 809    | 0.8B                     | MIT         | ~99                    | —                                                                                            |
| Microsoft VibeVoice-ASR              | 9.54  | 218    | ~9B                      | MIT         | —                      | Jan 2026                                                                                     |

All rows: [ThinkScribe](https://thinkscribe.ai/en/blog/open-speech-recognition-models-2026).

**Other open models listed in the same article (not in the main table)** ([ThinkScribe](https://thinkscribe.ai/en/blog/open-speech-recognition-models-2026)):

- Kroko-ASR-XL: 6.59% WER, gated, community license.
- Phonon-2.5: 25 languages, about 156 MB, roughly 2-bit weights.
- Nemotron 3.5 ASR Streaming 0.6B: streaming, 40 locales, June 2026.
- Voxtral Transcribe 2 Realtime 4B: streaming, delay settable from 80 ms to 2.4 s.
- Kyutai STT 1B: streaming, English and French, 0.5 s delay. 2025 model, not on the current board.
- Meta Omnilingual ASR 7B: 1,600+ languages, Nov 2025.
- Cactus Whistle: 16.9 MB, CPU only, includes Spanish, Sep 2026.

**Closed reference points in the same snapshot:** ElevenLabs Scribe v2 5.93%, OpenAI gpt-transcribe 6.80% (read 9 Nov), Azure 5.50% ([ThinkScribe](https://thinkscribe.ai/en/blog/open-speech-recognition-models-2026)). Several open models of 2B or less are therefore at or near parity with commercial APIs on English.

**Conflicting claims about the leader.** These come from different snapshots and filters:

- Cohere Transcribe was #1 at 5.42% at its March 2026 launch ([Cohere HF blog](https://huggingface.co/blog/CohereLabs/cohere-transcribe-03-2026-release)).
- Benchmarklist claims Granite Speech 4.1 2B led at 5.33%. Pinggy (Oct 2026) reported Qwen3-ASR-1.7B at 5.40% ([search summary of Pinggy / Benchmarklist](https://pinggy.io/blog/best_open_source_self_hosted_speech_to_text_models/)). These are third-party re-reports and were not verified.

**Cohere Transcribe 03-2026** ([Cohere HF blog](https://huggingface.co/blog/CohereLabs/cohere-transcribe-03-2026-release)):

- 2B encoder-decoder with a Fast-Conformer encoder that holds more than 90% of the parameters. Apache 2.0, released 26 Mar 2026.
- 14 languages, including Spanish. Offline only; streaming is not mentioned. Has vLLM serving support.
- Expects a language tag and monolingual audio.
- "Eager to transcribe, even non-speech sounds," so a VAD is recommended.
- TechCrunch reported it lagged rivals on Portuguese, German and Spanish ([search summary citing TechCrunch](https://techcrunch.com/?p=3106435)).

**Qwen3-ASR** ([QwenLM GitHub](https://github.com/QwenLM/Qwen3-ASR)):

- Released 29 Jan 2026, Apache 2.0. Native Transformers support added 26 Jun 2026.
- English WER, 1.7B / 0.6B / Whisper-large-v3:
  - LibriSpeech clean: 1.63 / 2.11 / 1.51
  - LibriSpeech other: 3.38 / 4.55 / 3.97
  - Tedlium: 4.50 / 3.85 / 6.84
  - VoxPopuli: 9.15 / 9.96 / 12.05

**Mistral Voxtral Mini 4B Realtime 2602** ([Mistral](https://mistral.ai/news/voxtral-transcribe-2); [HF model card](https://huggingface.co/mistralai/voxtral-mini-4b-realtime-2602); [arXiv 2602.11298](https://arxiv.org/abs/2602.11298)):

- Released 4 Feb 2026 as part of "Voxtral Transcribe 2", Apache 2.0.
- About 3.4B LM plus about 970M causal audio encoder. 8.87 GB BF16 download.
- 13 languages. Delay configurable from 240 ms to 2.4 s.
- At 480 ms delay it is competitive with Whisper and ElevenLabs Scribe v2 Realtime; at 960 ms it surpasses both.
- The card states it needs a GPU with at least 16 GB. vLLM is the production path.

### Inferences

- The real top of the board is not runnable on an RTX 5070:
  - Ishiki needs about 25 GB.
  - Nemotron 3.5 Transcribe targets 32-80 GB.
  - SOV-Transcribe is 26.6B.
- The practical shortlist for 8-12 GB is Parakeet v2/v3 (and its derivatives), Qwen3-ASR 0.6B/1.7B, Granite Speech 5.0 2B, Cohere Transcribe 2B, Canary-Qwen 2.5B, and Whisper large-v3-turbo.
- The WER spread across that shortlist is only about 1.5-2 points on English. Speed and streaming matter more for dictation than leaderboard rank.
- Voxtral Realtime 4B in BF16 (8.87 GB of weights plus activations and KV cache) is over budget on an 8 GB laptop. It is tight to infeasible on 12 GB without quantization.

### Gaps

- I could not fetch the live HF leaderboard directly. The Nov 2026 numbers come via ThinkScribe's transcription.
- No current leaderboard figures found for these (2025-era, mostly not on the current board):
  - Kyutai STT 1B/2.6B
  - Moonshine
  - Canary-1B / 1B-flash
  - Phi-4-multimodal
  - Voxtral Mini 3B
  - Qwen3-Omni
  - Distil-Whisper
- I did not verify claims about Granite Speech 5.0, Rumble-2-Flash, Fluid Speech Pro, Phonon, or Cactus Whistle on their primary model cards.

## Q2. Multilingual / Spanish quality

### Takeaway

For English plus Spanish on a consumer GPU:

- **Parakeet TDT 0.6B v3** (offline) is excellent on Spanish: FLEURS 3.45%, MLS 4.39%, CoVoST 3.41%.
- **Nemotron 3.5 ASR Streaming 0.6B** (true streaming) does Spanish FLEURS 4.1-4.9% depending on latency.
- **Qwen3-ASR 1.7B** and **Whisper large-v3/turbo** are the broad-coverage alternatives.
- **Cohere Transcribe** and **Granite Speech** cover Spanish, but Cohere reportedly lags on Spanish.
- **Moonshine v2** and **Kyutai STT** are not suitable: Moonshine is English only, Kyutai is English and French.

### Cited Findings

- **Parakeet TDT 0.6B v3** ([HF model card](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3)):
  - 25 European languages including Spanish, with automatic language detection. CC-BY-4.0.
  - Spanish WER (greedy, no LM, punctuation and capitalization stripped): FLEURS 3.45, MLS 4.39, CoVoST 3.41.
  - English: FLEURS 4.85, CoVoST 6.80.
- **Nemotron 3.5 ASR Streaming 0.6B** ([HF model card](https://huggingface.co/nvidia/nemotron-3.5-asr-streaming-0.6b)):
  - Spanish (es-US, es-ES) is in the "transcription-ready" tier of 40 locales.
  - Spanish FLEURS WER with LangID given: 4.87 / 4.64 / 4.39 / 4.26 / 4.11 at 80 / 160 / 320 / 560 / 1120 ms chunks.
  - With auto language detection: 5.04 / 4.82 / 4.48 / 4.34 / 4.13.
- **Qwen3-ASR** ([QwenLM GitHub](https://github.com/QwenLM/Qwen3-ASR)):
  - 52 languages and dialects including Spanish. The forced aligner covers 11 languages including Spanish.
  - Multilingual aggregates, 1.7B / 0.6B / Whisper-large-v3: FLEURS-12 4.90 / 7.57 / 5.27; MLS-8 8.55 / 13.19 / 8.62; CommonVoice-13 9.18 / 12.75 / 10.77.
  - Qwen3-ASR 0.6B is notably weaker than 1.7B outside English.
  - No Spanish-only row is published.
- **Cohere Transcribe** supports Spanish, but TechCrunch reported it "fell behind its rivals" on Portuguese, German and Spanish ([search summary of TechCrunch](https://techcrunch.com/?p=3106435); [Cohere blog](https://huggingface.co/blog/CohereLabs/cohere-transcribe-03-2026-release)). It is not trained for code-switching, though it has handled (English, X) mixed audio.
- **IBM Granite Speech 5.0 2B** explicitly lists Spanish among 6 languages ([ThinkScribe](https://thinkscribe.ai/en/blog/open-speech-recognition-models-2026)).
- **Moonshine v2** (Tiny 34M / Small 123M / Medium 245M, Feb 2026) is described as English only and "not robustly evaluated" outside English ASR ([arXiv 2602.12241](https://arxiv.org/abs/2602.12241); [HF moonshine-streaming-tiny](https://huggingface.co/UsefulSensors/moonshine-streaming-tiny)).
- **Kyutai STT** covers English and French only ([ThinkScribe](https://thinkscribe.ai/en/blog/open-speech-recognition-models-2026)).
- **Voxtral Realtime** supports 13 languages ([arXiv 2602.11298](https://arxiv.org/abs/2602.11298)).
- **Whisper large-v3** covers ~99 languages ([OpenWhispr](https://openwhispr.com/blog/parakeet-vs-whisper-vs-nemotron)).

### Inferences

- Spanish WER from Parakeet v3 (about 3.4-4.4%) is in the same range as its English numbers, so Spanish is a first-class language for it.
- For a bilingual user who switches languages between utterances, the best fit is a model with per-utterance auto language ID: Parakeet v3, Nemotron 3.5 ASR, or Whisper.
- Intra-sentence code-switching (Spanglish) is weakly supported by all of them. NVIDIA has a separate Parakeet CTC 0.6B es-en code-switch model ([NVIDIA build](https://build.nvidia.com/nvidia/parakeet-ctc-0_6b-es/modelcard)), but I found no WER for it.

### Gaps

- No Spanish-only WER found for Whisper large-v3-turbo, Cohere Transcribe, Granite Speech 5.0, or Qwen3-ASR in this session.
- No independent Spanish dictation-style (conversational, microphone) benchmarks found.

## Q3. Streaming vs batch

### Takeaway

True native streaming (cache-aware or causal encoders):

- Nemotron 3.5 ASR Streaming 0.6B (multilingual; 80 ms to 1.12 s chunks)
- Nemotron Speech Streaming EN 0.6B
- Voxtral Mini 4B Realtime (240 ms to 2.4 s)
- Moonshine v2 (English, sliding-window)
- Kyutai STT (English and French, about 0.5 s)
- Qwen3-ASR, but only through its vLLM backend

Parakeet TDT supports only chunked or buffered streaming through NeMo scripts. Whisper is batch-only; "live" Whisper re-runs a 30 s-window model on overlapping chunks.

For push-to-talk, true streaming is optional. A fast batch model on the full utterance (Parakeet in tens of milliseconds) gives comparable perceived latency.

### Cited Findings

- **Nemotron 3.5 ASR Streaming 0.6B** ([HF card](https://huggingface.co/nvidia/nemotron-3.5-asr-streaming-0.6b)):
  - Cache-Aware FastConformer-RNNT. Chunk sizes 80 / 160 / 320 / 560 / 1120 ms, set with `att_context_size`.
  - Built-in punctuation and capitalization. OpenMDW-1.1, commercial use allowed. Released 4 Jun 2026.
  - About 240 concurrent streams at 80 ms on an H100, versus 14 for Parakeet RNNT 1.1B.
- **Parakeet TDT v3** streams through NeMo's chunked RNNT script, for example `chunk_secs=2`, `right_context_secs=2.0`, `left_context_secs=10.0` ([HF card](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3)).
- **Qwen3-ASR**: streaming is "available only with the vLLM backend," with no batch inference or timestamps in streaming mode ([QwenLM GitHub](https://github.com/QwenLM/Qwen3-ASR)). Its dynamic attention window is 1-8 s, and the 0.6B model reports about 92 ms average time-to-first-token ([arXiv 2601.21337](https://arxiv.org/pdf/2601.21337)).
- **Voxtral Realtime** has a causal encoder trained from scratch and configurable 240 ms to 2.4 s delay ([HF card](https://huggingface.co/mistralai/voxtral-mini-4b-realtime-2602); [arXiv](https://arxiv.org/abs/2602.11298)).
- **Moonshine v2** uses sliding-window attention for low-latency streaming. Its Transformers implementation "does not yet perform fully efficient streaming" ([arXiv 2602.12241](https://arxiv.org/abs/2602.12241)).
- **Whisper** is an encoder-decoder over fixed 30 s windows. "Live" Whisper is the same batch model re-run over overlapping audio ([OpenWhispr](https://openwhispr.com/blog/parakeet-vs-whisper-vs-nemotron); [search summary of TowardsAI / Spokenly](https://pub.towardsai.net/parakeet-vs-whisper-for-local-dictation-speed-accuracy-and-vocabulary-in-2026-f809fcc4271c)).
- **Hallucination**: Whisper can invent text during silence, while transducer models are "structurally resistant" ([OpenWhispr](https://openwhispr.com/blog/parakeet-vs-whisper-vs-nemotron)). Cohere Transcribe also tends to transcribe non-speech ([Cohere blog](https://huggingface.co/blog/CohereLabs/cohere-transcribe-03-2026-release)).
- **Cohere Transcribe** and **Nemotron 3.5 Transcribe** are offline only ([Cohere blog](https://huggingface.co/blog/CohereLabs/cohere-transcribe-03-2026-release); [ThinkScribe](https://thinkscribe.ai/en/blog/open-speech-recognition-models-2026)).

### Inferences

- For push-to-talk, record until key-up, then run a batch model on the whole clip. This gives the best accuracy because the model sees full context.
- Streaming models help mainly with live partial text while speaking, or with hands-free VAD-endpointed dictation.
- Nemotron 3.5 ASR Streaming is the strongest single model if live partials in English and Spanish are wanted on 8-12 GB.

### Gaps

- No measured end-to-end Windows latency for Nemotron streaming found.

## Q4. Inference runtimes and Windows + NVIDIA support

### Takeaway

The most Windows-friendly native stacks are:

- **whisper.cpp** (CUDA or Vulkan, no Python) for Whisper.
- **sherpa-onnx** (ONNX Runtime, native binaries) for Parakeet, Nemotron and other NeMo transducers.
- **parakeet.cpp** and **NeMo-Speech.cpp** (GGUF) are newer C++ options.

NeMo (the official path for Parakeet, Canary and Nemotron) lists Linux as its supported OS, and vLLM (needed for Qwen3-ASR streaming, Voxtral Realtime and Cohere serving) is also Linux-first. On Windows these generally mean WSL2. faster-whisper/CTranslate2 works on Windows with CUDA 12 and cuDNN 9.

### Cited Findings

- **Linux-only support for NVIDIA models.** The Parakeet TDT v3 and Nemotron 3.5 ASR model cards list OS support as Linux (and Linux4Tegra) only. GPU architectures include Blackwell, Ampere and Hopper (Nemotron also lists Lovelace and Turing) ([Parakeet v3 card](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3); [Nemotron card](https://huggingface.co/nvidia/nemotron-3.5-asr-streaming-0.6b)).
- **Nemotron 3.5 ASR runtimes:**
  - NeMo (26.06)
  - NeMo-Speech.cpp, a native C++ runtime using GGUF (q8_0)
  - Hugging Face Transformers 5.13.0 or later
  - Community conversions: ONNX INT4, GGUF, CoreML, MLX ([Nemotron card](https://huggingface.co/nvidia/nemotron-3.5-asr-streaming-0.6b); [onnx-community int4](https://huggingface.co/onnx-community/nemotron-3.5-asr-streaming-0.6b-onnx-int4); [GGUF](https://huggingface.co/cstr/nemotron-3.5-asr-streaming-GGUF))
- **OpenWhispr's cross-platform stack** ([OpenWhispr](https://openwhispr.com/blog/parakeet-vs-whisper-vs-nemotron)):
  - sherpa-onnx runs Parakeet and Nemotron as a native binary with no Python or PyTorch, using INT8 ONNX at about 631-680 MB.
  - whisper.cpp runs Whisper.
  - GPU options are one-click CUDA (NVIDIA) and Vulkan (AMD/Intel), with automatic CPU fallback, on Windows, macOS and Linux.
- **faster-whisper**: recent CTranslate2 versions require cuBLAS for CUDA 12 and cuDNN 9 ([faster-whisper PyPI](https://pypi.org/project/faster-whisper)). The latest CTranslate2 is 4.9.1, but its PyPI classifier lists only CUDA 12.4 ([CERN PyPI mirror](https://simple-repository.app.cern.ch/project/ctranslate2)).
- **Qwen3-ASR**: the vLLM backend is fastest. The docs give Linux and Docker instructions only and recommend FlashAttention 2 ([QwenLM GitHub](https://github.com/QwenLM/Qwen3-ASR)).
- **Cohere Transcribe** is served through vLLM (PR #38120) ([Cohere blog](https://huggingface.co/blog/CohereLabs/cohere-transcribe-03-2026-release)).
- **Voxtral Realtime** uses vLLM for production and ExecuTorch for local laptop builds ([search summary of HF card](https://huggingface.co/mistralai/voxtral-mini-4b-realtime-2602)).
- **A dictation developer's report**: whisper.cpp was "too slow on an average laptop," while native Parakeet made offline dictation practical. Anecdotal ([search summary of TowardsAI](https://pub.towardsai.net/parakeet-vs-whisper-for-local-dictation-speed-accuracy-and-vocabulary-in-2026-f809fcc4271c)).

### Inferences

Recommended Windows-native paths:

- Parakeet v3 or Nemotron 3.5 ASR on sherpa-onnx (ONNX Runtime CUDA EP or CPU).
- Whisper large-v3-turbo on whisper.cpp (CUDA) or faster-whisper.

Python NeMo or vLLM stacks are best run in WSL2 or treated as Linux-only. WhisperX and insanely-fast-whisper add Python and PyTorch dependencies with little latency benefit for short push-to-talk clips; they are batch and throughput tools.

### Gaps

- No primary-source confirmation found of:
  - sherpa-onnx CUDA provider behavior on Windows with sm_120.
  - TensorRT-LLM Whisper on Windows.
  - Native Windows support for NeMo, vLLM or Transformers ASR in late 2026.
- No Windows benchmark for insanely-fast-whisper or WhisperX on RTX 50.

## Q5. RTX 50-series / Blackwell (sm_120) compatibility

### Takeaway

CUDA 12.8 is the minimum toolkit for Blackwell, with a 570-series or later driver. PyTorch needs version 2.7 or later with cu128 wheels; older versions ship no sm_120 kernels. CTranslate2 4.5.0 or later with CUDA 12.8 is reported working through WhisperX. whisper.cpp and llama.cpp must be built with arch 120 (or use PTX), and there are some build pitfalls. Typical failures on old stacks are "no kernel image" or `CUBLAS_STATUS_NOT_SUPPORTED`.

### Cited Findings

- **CUDA 12.8 is the first version with native Blackwell support** (CC 10.0 and 12.0). Older binaries work only if they include PTX ([NVIDIA Blackwell migration guide](https://forums.developer.nvidia.com/t/software-migration-guide-for-nvidia-blackwell-rtx-gpus-a-guide-to-cuda-12-8-pytorch-tensorrt-and-llama-cpp/321330)).
- **PyTorch**: version 2.7.0 added Blackwell support in cu128 wheels ([PyTorch forum](https://discuss.pytorch.org/t/nvidia-geforce-rtx-5090/218954)). "Torch pins below 2.7 ship no sm_120 kernels; use torch ≥2.7 + cu128" ([sm120 field guide](https://huggingface.co/datasets/witcheer/sm120-field-guide)).
- **WhisperX / CTranslate2**: the October 2025 update (PyTorch 2.7.1, CUDA 12.8, CTranslate2 4.5.0+) is "confirmed working with sm_120." A Whishper user on an RTX 5070 Ti with a CUDA 11.8 image hit `RuntimeError: cuBLAS failed with status CUBLAS_STATUS_NOT_SUPPORTED` ([Whishper issue #172](https://github.com/pluja/whishper/issues/172); [WhisperX #1211](https://github.com/m-bain/whisperX/issues/1211)). This is a secondhand report.
- **ggml build pitfalls**:
  - On DGX Spark (GB10, SM 12.1), building with only `120` compiled for `sm_120a`, which was incompatible; the user targeted "120;121" ([NVIDIA forum](https://forums.developer.nvidia.com/t/running-whisper-cpp-stt-server-on-dgx-spark-gb10-arm64-cuda-13-via-docker/371803)).
  - A llama.cpp Windows build for an RTX 5060 Ti failed with "unsupported gpu architecture 'compute_sm_120'" under CUDA 13.1 ([llama.cpp #20195](https://github.com/ggml-org/llama.cpp/issues/20195)).
  - Search summaries only, not fully read.
- **Measured RTX 5090 (sm_120)**: whisper.cpp and parakeet.cpp both ran successfully (see Q6) ([sovereign-asr-bench](https://huggingface.co/datasets/witcheer/sovereign-asr-bench)).
- **NVIDIA model cards** list Blackwell as a supported architecture for Parakeet v3 and Nemotron 3.5 ASR ([Parakeet v3 card](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3); [Nemotron card](https://huggingface.co/nvidia/nemotron-3.5-asr-streaming-0.6b)).
- **FlashAttention on sm_120** has open issues ([flash-attention #2361](https://github.com/Dao-AILab/flash-attention/issues/2361), title only). This is relevant because Qwen3-ASR recommends FA2.

### Inferences

- By late 2026, Blackwell support is mainstream in PyTorch, ONNX Runtime and ggml when you use current builds with CUDA 12.8 or 13.
- The remaining risk is stale prebuilt binaries: old CTranslate2 wheels, old Docker images based on CUDA 11.8 or 12.4, and old whisper.cpp releases.
- The RTX 5070 is sm_120 (consumer GB205), the same as the 5090, so the 5090 results apply.

### Gaps

- No official CTranslate2 changelog entry confirming sm_120 in the PyPI Windows wheels.
- No ONNX Runtime GPU sm_120 release note retrieved.

## Q6. Practical numbers: latency, VRAM, CPU fallback

### Takeaway

On an RTX 5090 (LibriSpeech, 200 utterances per split, model loaded once):

| Model                                | RTFx | VRAM   | WER clean / other |
| ------------------------------------ | ---- | ------ | ----------------- |
| Parakeet TDT 0.6B v2 (parakeet.cpp)  | 451× | 2.0 GB | 1.49 / 4.73       |
| Whisper large-v3-turbo (whisper.cpp) | 117× | 2.5 GB | 1.42 / 6.26       |
| Whisper large-v3 (whisper.cpp)       | 53×  | 4.6 GB | 1.47 / 5.96       |

Every 0.6B-2B model fits in 8 GB. The Nemotron and Parakeet transducers are fast enough on CPU for dictation.

### Cited Findings

- **RTX 5090 benchmark** ([sovereign-asr-bench](https://huggingface.co/datasets/witcheer/sovereign-asr-bench)):
  - Parakeet TDT 0.6B v2 on parakeet.cpp: RTFx 451×, peak VRAM 2.0 GB, WER 1.49 / 4.73.
  - Whisper large-v3-turbo on whisper.cpp: 117×, 2.5 GB, 1.42 / 6.26.
  - Whisper large-v3 on whisper.cpp: 53×, 4.6 GB, 1.47 / 5.96.
  - Directional only; English; undated.
- **Leaderboard RTFx** (data-center GPU, batched; [ThinkScribe](https://thinkscribe.ai/en/blog/open-speech-recognition-models-2026)): Parakeet v3 6,322; Parakeet v2 6,148; Qwen3-ASR 1.7B 836; Cohere 924; Canary-Qwen 882; Granite 5.0 2B 548; Whisper large-v3 471; turbo 809.
- **Model sizes** ([OpenWhispr](https://openwhispr.com/blog/parakeet-vs-whisper-vs-nemotron)):
  - Whisper large-v3 is about 3 GB on disk and uses about 10 GB of RAM on CPU. Turbo is about 1.6 GB.
  - Parakeet and Nemotron INT8 ONNX are about 631-680 MB.
- **CPU performance** ([OpenWhispr](https://openwhispr.com/blog/parakeet-vs-whisper-vs-nemotron)):
  - The NVIDIA transducers run "comfortably" on recent CPUs, and GPU acceleration is "beside the point" for dictation.
  - A dictated paragraph takes "several seconds" with Whisper large on a laptop CPU, versus "near-instant" with Parakeet.
  - No measured milliseconds are given; vendor framing.
- **Parakeet v3** needs "at least 2GB RAM" to load. It handles up to 24 min of audio with full attention (on an A100 80 GB) or 3 h with local attention ([HF card](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3)).
- **Voxtral Realtime 4B** needs a GPU with at least 16 GB in BF16 ([search summary of HF card](https://huggingface.co/mistralai/voxtral-mini-4b-realtime-2602)).
- **Nemotron 3.5 Transcribe** quick start targets 80 GB, and its runtime defaults to 32 GB ([ThinkScribe](https://thinkscribe.ai/en/blog/open-speech-recognition-models-2026)).
- **Energy**: NVIDIA transducers use about 8-10× less energy per audio hour than Whisper at similar quality. This is a secondary citation ([OpenWhispr](https://openwhispr.com/blog/parakeet-vs-whisper-vs-nemotron)).

### Inferences

Arithmetic from the RTX 5090 RTFx figures, excluding model load, VAD and I/O:

| Model            | 5 s utterance | 30 s utterance |
| ---------------- | ------------- | -------------- |
| Parakeet v2      | about 11 ms   | about 67 ms    |
| Whisper turbo    | about 43 ms   | about 260 ms   |
| Whisper large-v3 | about 94 ms   | about 570 ms   |

- On an RTX 5070 (roughly a third to half of the 5090's compute and bandwidth), expect about 2-3× those times. Parakeet would still be under about 200 ms for 30 s, and turbo under about 0.8 s. This is an estimate, not measured.
- Keep the model resident in VRAM. A cold load would dominate latency.
- VRAM budget on 8 GB is ample for Parakeet, Nemotron streaming, Whisper turbo, Qwen3-ASR 0.6B/1.7B and Granite 2B. Leftover space can host a small post-processing LLM (see Q7).

### Gaps

- No measured RTX 5070 or 4070-class per-utterance latency found.
- No measured VRAM for Qwen3-ASR, Cohere Transcribe, Granite Speech or Canary-Qwen on consumer GPUs.
- No measured CPU latency numbers.

## Q7. Supporting components: VAD, punctuation, hotwords, LLM post-processing

### Takeaway

- **VAD**: Silero VAD (ONNX) is the default and fast. TEN VAD claims faster speech-end detection, but only in vendor claims.
- **Punctuation and capitalization**: built in for Parakeet v2/v3, Nemotron 3.5 ASR, Whisper, Cohere and Qwen3-ASR. Some ultra-low-latency English streaming variants lack it, such as "Parakeet Unified".
- **Custom vocabulary**: Granite Speech 5.0 offers explicit keyword bias of up to 2,000 terms. Whisper uses `initial_prompt`; NeMo uses context-biasing.
- **LLM post-processing**: I found no primary sources in this session.

### Cited Findings

- **Silero VAD**: ONNX processed a 60 s clip about 110× faster than real time (JIT about 84×), with a worst-case ONNX call of 4.50 ms ([Cekura](https://www.cekura.ai/blogs/what-is-silero-vad)).
- **TEN VAD**: Agora claims TEN detects speech-to-silence transitions rapidly while "Silero VAD suffers from a delay of several hundred milliseconds." TEN claims lower complexity and memory than Silero and publishes PR curves for accuracy ([Agora blog](https://www.agora.io/en/blog/making-voice-ai-agents-more-human-with-ten-vad-and-turn-detection); [TEN VAD GitHub](https://github.com/TEN-framework/ten-vad)). These are vendor claims. An independent arXiv paper (Oct 2026) benchmarks VADs in noise, but its figures were not retrieved ([arXiv 2610.14607](https://arxiv.org/pdf/2610.14607)).
- **Hallucination risk**: Cohere recommends a noise gate or VAD because the model transcribes non-speech ([Cohere blog](https://huggingface.co/blog/CohereLabs/cohere-transcribe-03-2026-release)). Whisper hallucinates on silence ([OpenWhispr](https://openwhispr.com/blog/parakeet-vs-whisper-vs-nemotron)).
- **Punctuation and capitalization**:
  - Nemotron 3.5 ASR has built-in punctuation and capitalization ([HF card](https://huggingface.co/nvidia/nemotron-3.5-asr-streaming-0.6b)).
  - Cohere's punctuation is on by default and controlled by prompt ([Cohere blog](https://huggingface.co/blog/CohereLabs/cohere-transcribe-03-2026-release)).
  - "Parakeet Unified 0.6B" streams with 80-160 ms latency and end-of-utterance marking but no punctuation or capitalization ([search summary](https://localaimaster.com/blog/parakeet-vs-whisper)). Its English WER is 5.91% ([OpenWhispr](https://openwhispr.com/blog/parakeet-vs-whisper-vs-nemotron)).
- **Keyword bias**: Granite Speech 5.0 2B supports keyword bias of up to 2,000 terms ([ThinkScribe](https://thinkscribe.ai/en/blog/open-speech-recognition-models-2026)). Qwen3-ASR's README does not mention hotwords ([QwenLM GitHub](https://github.com/QwenLM/Qwen3-ASR)).

### Inferences

- **For push-to-talk, VAD is mainly needed to trim leading and trailing silence** and to avoid feeding silence to Whisper or Cohere, where it causes hallucinations. Silero's per-chunk cost is negligible.
- **TEN VAD's endpointing advantage matters more for hands-free mode** than for push-to-talk.
- **A 1-4B local LLM for cleanup is likely to fit alongside the ASR model on 8-12 GB.** Its jobs would be filler removal, formatting and fixing Spanish/English terms. A 0.6B ASR model uses about 2 GB. This estimate is not sourced.

### Gaps

- No primary sources gathered on WebRTC VAD vs Silero, NeMo context-biasing / word boosting, Whisper prompt-biasing efficacy, or measured latency and quality of LLM post-processing.
- I exceeded the tool-call budget before covering these.
- 2025-era details not re-verified this session, so treat any memory of them as unverified:
  - Kyutai STT (1B en/fr with 0.5 s delay; 2.6B English)
  - Canary-1B-flash / Canary-1B-v2
  - Phi-4-multimodal
  - Voxtral Mini 3B
  - Qwen2-Audio / Qwen3-Omni
  - Distil-Whisper
