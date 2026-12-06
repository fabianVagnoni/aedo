# Decoder-side contextual biasing / hotword boosting for Parakeet (TDT/RNN-T/CTC) and Whisper — local feasibility

Research date: 2026-12-06. Scope: inference-time biasing toward a custom word list, applied locally. Stack assumed by the brief: Parakeet TDT 0.6B v2/v3 via ONNX + transcribe-rs on an RTX 5060 laptop GPU, push-to-talk utterances of 2-30 s, English and Spanish.

**Stack correction (confirmed by reading the local repo, 2026-12-06).** `C:\code\local-voice\src-tauri\Cargo.toml` does not depend on transcribe-rs or ONNX for ASR. It says "Every model runs through transcribe-cpp (GGUF/ggml, native backends)" and pins `transcribe-cpp = "0.5.0"`. The installed headers (`transcribe-cpp-sys-0.5.0/include/transcribe.h`, `include/transcribe/parakeet.h`, `whisper.h`, `extensions.h`) contain no beam, hotword, boost, bias or logits API. The Parakeet extension exposes only encoder context or lookahead selection (`att_context_right`). The Whisper extension exposes `initial_prompt`, `prompt_tokens`, `prompt_condition` (FIRST_SEGMENT / ALL_SEGMENTS) and `max_prev_context_tokens`. An `ort = 2.0.0-rc.15` crate exists only in `.bench/ort-spike`. The rest of these notes covers the stack as the brief described it (ONNX / transcribe-rs) and this real one (transcribe-cpp).

## Q1. What are the main techniques?

### Takeaway

There are three families. (1) Shallow fusion with a token-level prefix tree or Aho-Corasick graph adds a bonus during beam search; examples are NeMo GPU-PB, sherpa-onnx hotwords, icefall/k2 context graphs, and trie-biased Whisper beam search. (2) Post-hoc spotting plus rescoring, like NeMo CTC-WS, needs a CTC head. (3) Trained neural biasing (CLAS, TCPGen, deep biasing) needs fine-tuning. Prompting Whisper is a fourth, weak, model-specific option. Only (1) and Whisper prompting can be used without retraining Parakeet.

### Cited Findings

- **NeMo GPU-PB (GPU-accelerated Phrase-Boosting, 2025).** It is applied only at decoding in shallow-fusion mode, so the model needs no retraining. It is "supported for CTC, RNN-T/TDT, and AED (Canary) models" and is built on the NGPU-LM infrastructure. Supported strategies: CTC greedy_batch/beam_batch, RNN-T/TDT greedy_batch/malsd_batch, Canary beam. CUDA-graphs mode is included. — [NeMo Word Boosting docs (updated Apr 13 2026)](https://docs.nvidia.com/nemo-framework/user-guide/latest/nemotoolkit/asr/asr_customization/word_boosting.html)
- **GPU-PB parameters.** `key_phrases_file` (one phrase per line) or `key_phrases_list`. `context_score` 1.0 is recommended. `depth_scaling` 2.0 is recommended for CTC/RNN-T/TDT and 1.0 for Canary. `boosting_tree_alpha` must be tuned. "For models that capitalize by default (e.g., Canary or parakeet-tdt-0.6b-v2), key phrases must be capitalized in advance." — [NeMo docs](https://docs.nvidia.com/nemo-framework/user-guide/latest/nemotoolkit/asr/asr_customization/word_boosting.html)
- **GPU-PB algorithm (TurboBias paper, arXiv 2508.07014, ASRU 2025, Andrusenko, Bataev, Grigoryan, Lavrukhin, Ginsburg, NVIDIA).** Depth-1 arcs get score c0 and deeper arcs get c0·β + ln(depth), with β the depth scaling, to approximate n-gram LM weights. Backoff arcs cancel the accumulated bonus when a partial match fails. An optional unknown-token self-loop at the root is recommended near c0. In **greedy** mode the decoder first picks the argmax without boosting. If it is blank, it moves on; otherwise the non-blank tokens are reweighted by the tree and picked again. For AED, EOS is boosted so that partial matches do not end the output early. The paper does not discuss TDT durations. — [arXiv 2508.07014v2](https://arxiv.org/html/2508.07014v2). Code is in NeMo PRs 14108 and 14277. — [search summary of paper](https://arxiv.org/abs/2508.07014v1)
- **TurboBias 2.0 (arXiv 2608.21343).** It extends the approach to streaming Transducer decoding and adds a case-insensitive boosting graph. This was seen only in a search abstract and is unverified. — [arXiv 2608.21343](https://arxiv.org/pdf/2608.21343)
- **NeMo CTC-WS (CTC-based Word Spotter, arXiv 2406.07096, Interspeech 2024).** It composes a prefix tree of context phrases with the CTC topology and runs it over CTC log-probs, using blank/non-blank thresholds to skip frames. Spotted candidates replace overlapping words in the greedy output when they score higher. For Transducers it needs a **Hybrid Transducer-CTC** model and filters candidates with the CTC alignment. It works only offline, since it needs the full audio. — [arXiv 2406.07096](https://arxiv.org/html/2406.07096v1); [NeMo docs](https://docs.nvidia.com/nemo-framework/user-guide/latest/nemotoolkit/asr/asr_customization/word_boosting.html)
- **NeMo Flashlight word boosting.** CTC only, lexicon mode only. Takes a KenLM plus a tab-separated word/score boost file, with recommended scores of +/-20 to 100. Negative scores suppress words (example: `badword -100`). — [NeMo docs](https://docs.nvidia.com/nemo-framework/user-guide/latest/nemotoolkit/asr/asr_customization/word_boosting.html)
- **sherpa-onnx hotwords (k2-fsa).** Hotwords are tokenized and compiled into an Aho-Corasick automaton. The boost is spread evenly over the arcs and cancelled if the full phrase never matches. A `finalize` step returns to the root at the end. Hotwords work **only for transducer models and only with `modified_beam_search`**; greedy ignores them. Global `hotwords-score` defaults to 1.5 per token in the log examples. A per-phrase score can be given as `PHRASE :3.5`. `modeling-unit` is bpe, cjkchar or cjkchar+bpe, and bpe needs a `bpe-vocab` export. — [sherpa-onnx hotwords docs](https://csukuangfj.github.io/sherpa/onnx/hotwords/index.html)
- **Neural biasing (TCPGen, deep biasing, CLAS-family).** These need training. TCPGen reports about 40% relative reductions in biasing-word errors. Le et al. (2021) introduced trie-based deep biasing plus shallow fusion and the LibriSpeech biasing-list protocol: the rare words in each utterance plus N distractors, with N ∈ {100, 500, 1000, 2000}, reporting WER, U-WER and B-WER. — [TCPGen arXiv 2109.00627](https://arxiv.org/pdf/2109.00627); [Le et al. arXiv 2104.02194](https://arxiv.org/pdf/2104.02194)
- **Whisper trie biasing without fine-tuning.** Liu, Peng and Chng (arXiv 2508.17796, APSIPA ASC 2025) put a prefix trie into Whisper beam search. It adds uniform per-token rewards to beam scores, and the trie includes TTS-derived pronunciation variants that map back to the canonical spelling. — [arXiv 2508.17796](https://arxiv.org/abs/2508.17796)
- **Whisper with TCPGen.** Two papers attach TCPGen to a frozen Whisper. arXiv 2306.01942 reports a considerable reduction in errors on biasing words with a 1000-word list. arXiv 2410.18363 also uses TCPGen. Both still train the TCPGen module. — [arXiv 2306.01942](https://arxiv.org/pdf/2306.01942); [arXiv 2410.18363](https://arxiv.org/pdf/2410.18363)
- **Whisper `initial_prompt`.** The prompt is capped at 224 tokens and only the last 224 are used, with no warning. — [OpenAI Whisper prompting guide](https://developers.openai.com/cookbook/examples/whisper_prompting_guide). In reference `openai/whisper`, the prompt applies only to the first 30-s window. — [openai/whisper PR 2070](https://github.com/openai/whisper/pull/2070)

### Inferences

- For Parakeet TDT, the practical no-retraining options are GPU-PB-style tree boosting, inside NeMo or reimplemented, and sherpa-onnx hotwords. CTC-WS does not apply to the released parakeet-tdt-0.6b-v2/v3 checkpoints, because they are pure TDT with no CTC head. This is an inference: the model cards were not re-checked in this pass.
- GPU-PB's greedy variant only reranks tokens at frames where greedy already emits a non-blank. It cannot insert a phrase where the model predicted blank, which explains its smaller gains than beam (see Q2).

### Gaps

- NeMo's word-boosting docs do not explain how TDT durations interact with the boosting tree. The paper evaluates RNN-T, not TDT, even though the docs list TDT as supported.
- No public k2/icefall list-size or accuracy numbers were collected in this pass, beyond the sherpa-onnx docs.

## Q2. Accuracy evidence (biased-word recall/F-score, overall WER, false alarms, list-size scaling)

### Takeaway

Tree shallow fusion with beam search roughly doubles phrase recall: about 21-30% to 55-77% on NVIDIA's benchmarks, at 200-1000 phrases. Overall WER improves by about 0.1-3 absolute points, and precision falls from about 95% to about 88-90%. Greedy-only boosting gives about half the gain. Going from 200 to 20,000 phrases costs about 3 F-score points and 1.6 WER points, with about 5% slowdown. Whisper prompting is unreliable and often hurts WER.

### Cited Findings

- **GPU-PB (TurboBias, 2025).** Small FastConformer models (114M hybrid RNN-T, 179M AED), beam 8 (AED 3). Context lists: CSTalks 200 phrases, Earnings21 893, MultiMed 991. — [arXiv 2508.07014v2](https://arxiv.org/html/2508.07014v2)
  - RNN-T greedy → +GPU-PB. CSTalks F 42.5 (P96/R27) → 70.4 (92/57), WER 12.8 → 10.7. Earnings21 F 56.0 → 63.3, WER 15.1 → 15.0. MultiMed F 60.4 → 66.3, WER 13.9 → 13.7.
  - RNN-T beam → +GPU-PB. CSTalks F 44.2 (97/29) → 82.9 (90/76), WER 12.8 → 9.6. Earnings21 F 55.8 (93/40) → 74.0 (88/64), WER 14.3 → 14.2. MultiMed F 62.5 → 75.8, WER 13.6 → 12.9.
  - CTC beam → +GPU-PB. CSTalks F 35.0 → 83.2, WER 13.8 → 10.2.
  - Summary: greedy boosting gains 8-10% absolute F-score on average and beam boosting gains 17-23%. Precision drops about 3-7 points, which is the over-biasing or false-alarm cost.
  - **List-size scaling.** On CSTalks, RNN-T beam, the base list of 200 was expanded to 20K LLM-generated 1-3-word phrases, with the boost weight lowered from 1.0 to 0.7. F-score went 81.1 → 78.4 and WER 9.86 → 11.42, against an unboosted baseline of 44.2 F and 12.83 WER. Runtime slowed about 5%. The authors call it "relatively robust to variations in the context list size."
  - **Comparison on CSTalks.** CTC-WS on RNN-T greedy gave F 80.0 (90/72), WER 10.1, RTFx 639, against GPU-PB greedy at 70.4 / 10.7 / 1753 and GPU-PB beam at 82.9 / 9.6 / 1430. pyctcdecode (CTC beam) gave F 74.0 at RTFx 29.
  - **Complementarity.** On MultiMed, CTC beam, the baseline was 15.09% WER. GPU-PB and NGPU-LM separately gave 14.47% and 14.00% (the paper does not say which is which), and together 13.55%.
- **CTC-WS (2024).** NVIDIA GTC keynote set, 100-phrase list. — [arXiv 2406.07096](https://arxiv.org/html/2406.07096v1)
  - CTC greedy: F 0.32 (P0.97/R0.19), WER 14.02. CTC-WS: F 0.87 (0.89/0.85), WER 10.48.
  - Transducer greedy: F 0.44 (0.98/0.28), WER 13.06. Transducer beam with biasing: F 0.75, WER 12.09. MAES with biasing: F 0.80, WER 11.39. CTC-WS (Transducer): F 0.87, WER 9.90.
  - **List size 100 → 1000:** F 0.870 → 0.845, WER 10.48 → 10.73.
  - Adding manual alternative spellings raised F from 0.848 to 0.904.
- **LibriSpeech biasing protocol (Le et al. 2021)** is the standard: N distractors ∈ {100, 500, 1000, 2000}, reported as U-WER and B-WER. — [arXiv 2104.02194](https://arxiv.org/pdf/2104.02194)
  - Large deep-biasing on a streaming transducer (arXiv 2311.08966) gives the U-WER cost: baseline 3.28 / 7.88 on test-clean / test-other, against 3.66 / 7.63 at N=100 and 3.88 / 8.28 at N=1000. The best combined system (deep biasing + USTR + FST) reports relative B-WER reductions of 75.81% and 71.85% at N=2000. — [arXiv 2311.08966](https://arxiv.org/pdf/2311.08966)
  - TCPGen: at N=5000, distractors hurt unbiased words enough to cancel the gains on biasing words, leaving WER similar to N=1000. — [TCPGen arXiv 2109.00627](https://arxiv.org/pdf/2109.00627) (via search summary)
- **Whisper trie biasing (2025).** B-WER fell 43% on LibriSpeech test-clean and 44% on test-other, with U-WER essentially unchanged. Absolute numbers were not in the abstract. — [arXiv 2508.17796](https://arxiv.org/abs/2508.17796)
- **Whisper prompting is unreliable.** "Do Prompts Really Prompt?" (arXiv 2406.05806, Jul 2024): matched-topic prompts gave **higher** WER than no prompt (GigaSpeech 5.50 vs 4.28; ASCEND-en 23.55 vs 22.58; ASCEND-zh 15.63 vs 12.21). Mismatched topics often did better than matched ones, and the topic-following rate was only 17.5-30%. English prompts beat Mandarin prompts even on Mandarin audio. — [arXiv 2406.05806v2](https://arxiv.org/html/2406.05806v2)
  - Anecdotally, prompting with one word ("Artem") caused a similar-sounding word ("startup") to be misrecognized. — [HF forum thread](https://discuss.huggingface.co/t/adding-custom-vocabularies-on-whisper/29311)
  - B-Whisper (arXiv 2502.11572) gets its gains only from fine-tuning plus prompting with the list. Without the prompt it matches stock Whisper. — [arXiv 2502.11572](https://arxiv.org/pdf/2502.11572)
- **sherpa-onnx** gives only qualitative examples ("QUARTER" → "QUARTERS", "FOR EVER" → "FOREVER") and no WER or recall numbers. — [sherpa-onnx hotwords](https://csukuangfj.github.io/sherpa/onnx/hotwords/index.html)

### Inferences

- For a personal dictation list of tens to a few hundred terms, tree boosting with beam search should be expected to lift recall of listed terms from roughly 20-40% to 60-80%. Overall WER changes little, because listed terms are rare in the audio. The precision loss of about 5-7 points means some common words will occasionally be replaced by listed terms. A per-term weight and a global alpha are the levers for this.
- None of these numbers were measured on Parakeet-TDT-0.6B. A 0.6B model trained on far more data probably has a stronger baseline, so absolute gains will likely be smaller than on the 114M models in the papers. This is untested.

### Gaps

- No published GPU-PB or hotword results specifically on parakeet-tdt-0.6b-v2/v3, on Spanish, or on short push-to-talk clips.
- No ContextASR-Bench numbers were collected for these methods.
- False-alarm rates on audio that contains none of the listed words were not reported separately. Precision is the only proxy.

## Q3. Parakeet TDT boosting in NeMo today; doing it outside NeMo (ONNX/Rust); sherpa-onnx; transcribe-rs

### Takeaway

NeMo supports GPU-PB for TDT in greedy_batch and malsd_batch today (PyTorch only). The ready-made local, non-Python route is **sherpa-onnx**. Its NeMo transducer recognizer handles TDT models in `modified_beam_search` with hotwords, including per-stream hotwords, and it has an official Rust crate. Neither transcribe-rs nor the transcribe-cpp the project actually uses exposes any biasing. A custom route needs access to the decoder and joint network per step, which the split ONNX exports provide but GGUF transcribe-cpp does not.

### Cited Findings

- **NeMo:** GPU-PB is supported for "RNN-T/TDT" with `greedy_batch` and `malsd_batch`, plus CUDA graphs. parakeet-tdt-0.6b-v2 needs capitalized key phrases. — [NeMo docs](https://docs.nvidia.com/nemo-framework/user-guide/latest/nemotoolkit/asr/asr_customization/word_boosting.html)
- **sherpa-onnx NeMo transducer recognizer** (`offline-recognizer-transducer-nemo-impl.h`, master):
  - It supports `greedy_search` and `modified_beam_search`; any other value exits with "Unsupported decoding method".
  - It passes `model_->IsTDT()` to both decoders.
  - Hotwords are loaded only in the modified*beam_search path, as `hotwords_graph* = std::make*shared<ContextGraph>(hotwords*, config*.hotwords_score, boost_scores*)`.
  - `CreateStream(const std::string &hotwords)` builds a per-request context graph.
  - Source: [sherpa-onnx source](https://raw.githubusercontent.com/k2-fsa/sherpa-onnx/master/sherpa-onnx/csrc/offline-recognizer-transducer-nemo-impl.h)
- **sherpa-onnx TDT beam decoder** (`offline-transducer-modified-beam-search-nemo-decoder.cc`):
  - It infers the number of duration bins from the joiner output size and takes the top-k durations rather than a single argmax. Each (token, duration) pair is scored as token logit + duration logit, and hypotheses advance by `frame_offset + d`.
  - Blank never uses duration 0. `max_symbols_per_frame = 10`.
  - Hypotheses are bucketed by frame and merged or pruned only within a bucket. This handles TDT hypotheses that jump ahead.
  - The hotword bonus is added to selection logits for tokens that continue the context state. `ForwardOneStep` adds the real score when a token is emitted, and `Finalize` runs at the end.
  - It decodes **one utterance at a time** (batch 1 calls to the decoder and joiner), which is fine for push-to-talk.
  - It also has `blank_penalty` and `length_reward` options.
  - Source: [sherpa-onnx source](https://raw.githubusercontent.com/k2-fsa/sherpa-onnx/master/sherpa-onnx/csrc/offline-transducer-modified-beam-search-nemo-decoder.cc)
- **sherpa-onnx release notes** list "Support TDT transducer decoding (#2495)" and later "Support per-stream hotwords in the JavaScript (node-addon) API (#3723)". — [sherpa-onnx releases](https://github.com/k2-fsa/sherpa-onnx/releases) (via search summary)
- **Rust bindings exist.**
  - The official `sherpa-onnx` crate wraps the C API with safe types, including OfflineRecognizer and OfflineRecognizerConfig; v1.13.1 was seen. — [docs.rs sherpa-onnx](https://docs.rs/sherpa-onnx)
  - The C API has a function that creates an offline stream with specified hotwords. — [docs.rs sherpa-rs-sys](https://docs.rs/sherpa-rs-sys)
  - The third-party crate `sherpa-rs` also exists. — [sherpa-rs](https://github.com/BenLocal/sherpa-rs)
  - The exact Rust method name for per-stream hotwords was not confirmed.
- **transcribe-rs** (v0.3.0): Parakeet, Canary and others run via the `onnx` feature on ONNX Runtime (CUDA, ROCm, DirectML, CoreML, WebGPU), and Whisper runs via whisper.cpp. Whisper takes an `initial_prompt`. The README mentions **no hotword, boosting or logits API** and does not say whether Parakeet decoding is greedy or beam. — [transcribe-rs GitHub](https://github.com/cjpais/transcribe-rs)
- **transcribe-cpp 0.5.0** (the project's actual dependency, confirmed locally): no beam, hotword, bias or logits symbols in any public header. For Whisper it has `initial_prompt` / `prompt_tokens` and a `prompt_condition` of FIRST_SEGMENT or ALL_SEGMENTS, the latter re-applying the prompt on every 30-s chunk. (Local file: `C:\Users\Usuario\.cargo\registry\src\index.crates.io-1949cf8c6b5b557f\transcribe-cpp-sys-0.5.0\include\transcribe\whisper.h`.)
- **ONNX exports for onnx-asr** (istupakov/parakeet-tdt-0.6b-v3-onnx) are tagged for 25 languages and ship a `vocab.txt` with `<blk>` appended last. The model card did not list the encoder/decoder-joint split or the output tensors. — [HF istupakov/parakeet-tdt-0.6b-v3-onnx](https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx)

### Inferences

- **Feasibility on the stack as briefed (ONNX).**
  - Most onnx-asr / transcribe-rs style Parakeet exports split the encoder and a "decoder_joint" graph that returns the joint logits (vocab + blank + duration bins) and the LSTM state per step. This is from prior knowledge of those exports, not confirmed in this pass.
  - If that holds, a host-side Rust beam search is straightforward: about 300-600 lines for a frame-bucketed modified beam search like sherpa's, plus an Aho-Corasick or prefix-tree context graph and SentencePiece tokenization of phrases.
  - The cheaper path is greedy + tree reranking, the GPU-PB "greedy" recipe: take the argmax; if it is non-blank, add bonuses for tokens that continue a context state and re-pick, with backoff cancellation. It is about 100-200 lines on top of an existing greedy loop and costs almost nothing, but gives only about half the recall gain.
- **Feasibility on transcribe-cpp (actual).** Biasing would need upstream changes, such as exposing a per-step joint-logits callback or a hotword list in `parakeet.h`, or a fork. Otherwise, use a parallel sherpa-onnx engine for Parakeet when a vocabulary list is active. sherpa-onnx's TDT beam + hotwords is the most reusable C++ reference: Apache-2.0, already handles TDT durations, and has Rust bindings.
- sherpa-onnx's own hotword path requires its NeMo-transducer ONNX export format (encoder / decoder / joiner + tokens.txt). These differ from the onnx-asr exports, so switching means downloading sherpa's Parakeet TDT ONNX packages.

### Gaps

- No test confirmed sherpa-onnx hotwords on a Parakeet-TDT-0.6B-v3 package in practice; the evidence is the code path only.
- Exact Rust API calls for per-stream hotwords in the `sherpa-onnx` crate are unconfirmed.
- No Rust-native implementation of tree boosting for transducers was found, other than the sherpa bindings.

## Q4. Latency / compute cost of beam search + biasing vs greedy

### Takeaway

On GPU with batched, CUDA-graph decoders, transducer beam search costs about 10-20% more decoding throughput than greedy, under 10% for TDT. Tree boosting adds about 2-5%. For a single 2-30 s push-to-talk clip the encoder dominates, so beam + boosting should add tens of milliseconds at most. The exception is the old unbatched Python beam search, which was 50-100x slower.

### Cited Findings

- **"Pushing the Limits of Beam Search Decoding for Transducer-based ASR models"** (arXiv 2506.00185, NVIDIA, Jun 2025). Single A5000 GPU, batch 32, beam 6, about 115M models. — [arXiv 2506.00185](https://arxiv.org/html/2506.00185v1)
  - RTFx, greedy CG vs ALSD++ CG: TDT on SPGI 2605 vs 2495; RNN-T on SPGI 2250 vs 1917.
  - The speed gap is "less than 20% for traditional Transducer models and under 10% for TDT models".
  - Beam without an LM gains little WER: SPGI 14.65 → 14.57.
- **TurboBias.** Beam is 11-20% slower than greedy, and boosting reduces RTFx by 2-5% on average. Example (RNN-T, average over sets): greedy 1822 → 1751 with PB, beam 1466 → 1420. CTC-WS is about 2x slower than GPU-PB because its spotter runs on CPU. pyctcdecode is very slow (RTFx 29) and degrades as the list grows. Going to 20K phrases slowed runtime about 5%. — [arXiv 2508.07014v2](https://arxiv.org/html/2508.07014v2)
- **Older unbatched decoding** (CTC-WS paper, GTC test set, decoding time excluding the encoder): Transducer greedy 9 s, beam with biasing 986 s, MAES with biasing 453 s, CTC-WS 21 s. 100 → 1000 phrases raised CTC-WS time from 15 s to 26 s. — [arXiv 2406.07096](https://arxiv.org/html/2406.07096v1)
- **sherpa-onnx** RTF with and without hotwords was about the same (C++ bpe offline 0.076 vs 0.065). — [sherpa-onnx hotwords](https://csukuangfj.github.io/sherpa/onnx/hotwords/index.html)

### Inferences

- With batch 1 and host-side beam search, as in sherpa-onnx and a likely custom Rust loop, cost scales with frames × beam × (decoder+joint call). Parakeet's 8x subsampling gives 12.5 frames/s, so a 30-s clip has about 375 encoder frames, and TDT skips frames.
  - At beam 4, that is about 1,500 decoder/joint calls in the worst case. At about 0.1-0.3 ms per small GPU or CPU call, that is about 0.15-0.5 s worst case.
  - Batching the beam into one joint call per step brings it near about 375 calls.
  - These are back-of-envelope estimates, not measurements. Benchmark on the RTX 5060 before committing.
- Batch-32 RTFx figures overstate how cheap beam is for single short utterances, where launch overhead dominates. The "<10% for TDT" figure may not carry over to batch-1 ONNX.

### Gaps

- No measured batch-1 latency for Parakeet-TDT-0.6B beam + hotwords on a consumer laptop GPU was found.

## Q5. Spanish / multilingual considerations

### Takeaway

Tree boosting is token-level, so phrases must be tokenized with the model's own SentencePiece model, and casing and accents must match the model's output conventions exactly. Whisper prompting in non-English is weaker still.

### Cited Findings

- GPU-PB key phrases must match the model's capitalization. parakeet-tdt-0.6b-v2 capitalizes, so phrases must be capitalized in advance. — [NeMo docs](https://docs.nvidia.com/nemo-framework/user-guide/latest/nemotoolkit/asr/asr_customization/word_boosting.html)
- TurboBias 2.0 (arXiv 2608.21343) adds a case-insensitive boosting graph, which implies this was a practical problem. Only the abstract was seen. — [arXiv 2608.21343](https://arxiv.org/pdf/2608.21343)
- sherpa-onnx hotwords must be written in the model's modeling units (bpe / cjkchar), via a `bpe-vocab` or `text2token` step. Hotwords that fail to encode are skipped with a log warning. — [sherpa-onnx docs](https://csukuangfj.github.io/sherpa/onnx/hotwords/index.html); [source](https://raw.githubusercontent.com/k2-fsa/sherpa-onnx/master/sherpa-onnx/csrc/offline-recognizer-transducer-nemo-impl.h)
- CTC-WS gained F-score from adding alternative spellings (0.848 → 0.904), and Whisper trie biasing gained from adding pronunciation variants. Both support adding variants per term. — [arXiv 2406.07096](https://arxiv.org/html/2406.07096v1); [arXiv 2508.17796](https://arxiv.org/abs/2508.17796)
- Whisper: English prompts beat Mandarin prompts even on Mandarin audio (13.24 vs 15.63 PERF). — [arXiv 2406.05806v2](https://arxiv.org/html/2406.05806v2)

### Inferences

- For Spanish on Parakeet v3, add each term in its accented and unaccented spelling, and in its capitalized form if the model capitalizes. Example: "Martínez" and "Martinez". Otherwise the token sequence will not match. Map all variants back to one canonical output.
- English proper nouns spoken inside Spanish dictation, which is common, may be tokenized or pronounced very differently from what the acoustic model emits. Spelled or phonetic variants such as "Yira" for "Jira" can help, mapped back to the canonical form.
- One context graph can hold English and Spanish phrases together, since v3 uses one multilingual vocabulary. This is an inference; the v3 tokenizer details were not verified in this pass.

### Gaps

- No published biasing results on Spanish for any of these methods.
- Parakeet v3 tokenizer size and casing/punctuation conventions for Spanish were not verified from the model card.

## Overall feasibility judgment (inference, based on the above)

1. **Best accuracy for the effort: sherpa-onnx as a Parakeet engine when hotwords are on.** Its TDT modified beam search + Aho-Corasick hotwords, with per-stream lists, already exists in C++ with Rust bindings. Expect recall of listed terms to roughly double, with a few points of precision loss and negligible-to-moderate latency for 2-30 s clips. The cost is a second inference stack and different ONNX packages.
2. **Cheapest change to a custom greedy loop: GPU-PB-style greedy reranking with a prefix tree.** It is about 100-200 lines of Rust if the per-step joint logits are reachable, which works with split ONNX exports and **not** with transcribe-cpp 0.5.0 as shipped. It gives about half the recall gain at almost no latency.
3. **Full custom beam + tree in Rust.** Best control, port sherpa's frame-bucketed TDT beam. Moderate effort.
4. **Whisper.** `initial_prompt` (or transcribe-cpp `prompt_tokens`) is free but unreliable. It may raise WER, causes look-alike substitutions, and is capped at 224 tokens. Trie-biased beam search for Whisper (B-WER -43%) would require beam-search hooks that transcribe-cpp does not expose.
5. **Post-hoc text correction** (fuzzy or phonetic matching of the transcript against the list, possibly with an LLM) needs no decoder access. It is the fallback if decoder access stays closed. It was not researched here.
