# Text-to-speech benchmark

Goal: choose the local TTS engine for read-aloud (Task 9) and know whether it can meet the spec target:
**hotkey to first audio at most 400 ms p50**, with selection capture and audio-device start inside that
budget (assumed about 100 ms together, so about 300 ms is left for phonemization plus synthesis of the
first chunk).

## Kokoro latency (Python onnxruntime pre-measurement)

**Result: on this machine Kokoro-82M on CPU needs about 0.8 to 1.0 s to synthesize a 12-word first
chunk (p50), so a 12-word first chunk cannot meet the target. DirectML is not usable at all: the
DirectML execution provider fails on the Kokoro graph on both the NVIDIA and the AMD adapter (every
onnxruntime-directml version tried). The only lever measured so far is a shorter first chunk: about
0.36 to 0.46 s for 5 words, so roughly 3 to 4 words to stay near 300 ms (extrapolated, not measured).**

This is a pre-measurement with Python onnxruntime, the same engine the Rust `ort` crate wraps. The Rust
toolchain was not usable when it was taken, so it says nothing about `ort` build or packaging issues, and
the Rust numbers may differ a little (different threading defaults, no Python overhead; the Python
overhead here is small because the time is inside the single `session.run` call).

### Method

- Script: [`scripts/bench_tts.py`](../../scripts/bench_tts.py) (setup in its docstring). `--all` runs
  every configuration in a fresh process, so each cold load is really cold for the process (the model
  file is in the OS file cache, as it would be on a second launch). Results are written as JSON to
  `.bench/tts-out/` (git-ignored, as are the models, venvs and WAVs).
- API: `kokoro-onnx` `Kokoro.from_session(...)` with an explicitly built `onnxruntime.InferenceSession`
  (to choose providers and thread counts). Phonemization is `Kokoro.tokenizer.phonemize` (espeak-ng via
  `phonemizer`, in-process) and is timed separately from synthesis
  (`Kokoro.create(phonemes, is_phonemes=True)`: tokenize, one model run, silence trim). A 12-word chunk is a
  single model run (under the 510-phoneme limit). Time-to-first-audio (TTFA) is the sum of the two.
- Voices: `af_heart` (EN, `en-us`) and `ef_dora` (ES, `es`), speed 1.0.
- Texts: EN `Here is the first sentence of the article you selected, read aloud.` and ES
  `Esta es la primera frase del texto elegido, leída en voz alta.` (12 words each), a 5-word prefix
  (`Here is the first sentence.` / `Esta es la primera frase.`), ten further 12-word sentences per language
  (each different shape, seen once after warm-up), and a 40-word paragraph per language (the script asserts
  the word counts).
- Per configuration: a cold session load, the first inference (uncounted warm-up), one more warm-up, then
  10 timed runs of each measurement; the table shows medians (and min-max for TTFA 12w).
- Machine: Windows 11 Pro, AMD Ryzen AI 7 350 (8 cores / 16 threads), 31 GB RAM, plugged in, Balanced power
  plan, RTX 5070 Laptop GPU (8 GB) and AMD Radeon 860M iGPU. Nothing else heavy was running; the whole
  `--all` run was executed twice and the TTFA 12w medians agree within about 3 % (the table shows the second run).

### Versions and files

| Item                                         | Version / digest                                                                                                                       |
| -------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| Python                                       | 3.13.17 (MSVC, x64)                                                                                                                    |
| onnxruntime (CPU runs)                       | 1.32.0                                                                                                                                 |
| onnxruntime-directml (DirectML runs)         | 1.24.4 (also 1.22.0 and 1.23.0 for the failure reproduction)                                                                           |
| kokoro-onnx                                  | 0.6.1                                                                                                                                  |
| phonemizer / espeakng-loader                 | 3.6.0 / 0.2.4                                                                                                                          |
| `kokoro-v1.0.onnx` (fp32, 325,532,387 bytes) | SHA-256 `7d5df8ecf7d4b1878015a32686053fd0eebe2bc377234608764cc0ef3636a6c5` (pinned in `make_fixtures.py`)                              |
| `kokoro-v1.0.int8.onnx` (92,361,271 bytes)   | SHA-256 `6e742170d309016e5891a994e1ce1559c702a2ccd0075e67ef7157974f6406cb` (pinned in `bench_tts.py`, trust on first use, as for fp32) |
| `kokoro-v1.0.fp16.onnx` (177,464,787 bytes)  | SHA-256 `c1610a859f3bdea01107e73e50100685af38fff88f5cd8e5c56df109ec880204` (pinned in `bench_tts.py`, trust on first use, as for fp32) |
| `voices-v1.0.bin`                            | SHA-256 `bca610b8308e8d99f32e6fe4197e7ec01679264efed0cac9140fe9c29f1fbf7d`                                                             |

Model files come from the kokoro-onnx release `model-files-v1.0`. The venvs install only hash-verified
requirements ([`requirements-fixtures.txt`](../../scripts/requirements-fixtures.txt) for CPU,
[`requirements-bench-tts-dml.txt`](../../scripts/requirements-bench-tts-dml.txt) for DirectML, installed
with `--no-deps` because `kokoro-onnx` declares the CPU `onnxruntime` wheel, which has the same module name
and would replace the DirectML build).

### Results

CPU (all times in ms; p50 of 10 runs unless noted; phonemize and synth are the two parts of TTFA 12w):

| Config                                   | Model | Voice    | Session load | First inference | Phonemize (warm) | Synth 12w | TTFA 12w p50 (min-max) | TTFA 12w, 10 different sentences p50 (max) | TTFA 5w p50 | RTF, 40 words p50 |
| ---------------------------------------- | ----- | -------- | -----------: | --------------: | ---------------: | --------: | ---------------------- | ------------------------------------------ | ----------: | ----------------: |
| CPU, ORT default threads                 | fp32  | af_heart |          520 |             771 |              0.5 |       979 | 979 (963-1000)         | 1017 (1181)                                |         459 |             0.232 |
| CPU, ORT default threads                 | fp32  | ef_dora  |          520 |             771 |              0.3 |       834 | 834 (817-845)          | 905 (1105)                                 |         428 |             0.227 |
| CPU, 8 intra-op threads (physical cores) | fp32  | af_heart |          518 |             771 |              0.4 |       965 | 966 (957-984)          | 1015 (1206)                                |         452 |             0.230 |
| CPU, 8 intra-op threads (physical cores) | fp32  | ef_dora  |          518 |             771 |              0.3 |       807 | 808 (798-832)          | 911 (1094)                                 |         423 |             0.227 |
| CPU, 4 intra-op threads                  | fp32  | af_heart |          519 |             829 |              0.5 |      1361 | 1361 (1338-1438)       | 1535 (1772)                                |         685 |             0.327 |
| CPU, 4 intra-op threads                  | fp32  | ef_dora  |          519 |             829 |              0.3 |      1195 | 1195 (1171-1265)       | 1336 (1608)                                |         634 |             0.322 |
| CPU, ORT default threads                 | int8  | af_heart |          419 |             645 |              0.4 |       813 | 813 (665-835)          | 864 (1074)                                 |         381 |             0.218 |
| CPU, ORT default threads                 | int8  | ef_dora  |          419 |             645 |              0.3 |       691 | 692 (673-714)          | 765 (941)                                  |         359 |             0.210 |
| CPU, 8 intra-op threads                  | int8  | af_heart |          415 |             654 |              0.5 |       812 | 812 (674-819)          | 871 (1064)                                 |         379 |             0.218 |
| CPU, 8 intra-op threads                  | int8  | ef_dora  |          415 |             654 |              0.3 |       696 | 696 (686-701)          | 770 (944)                                  |         351 |             0.209 |

DirectML (`DmlExecutionProvider`, then CPU as fallback provider; `enable_mem_pattern=False`, sequential
execution as recommended for the DML EP):

| Adapter (DirectML `device_id`)              | Model      | Result                                                                               |
| ------------------------------------------- | ---------- | ------------------------------------------------------------------------------------ |
| 1: NVIDIA GeForce RTX 5070 Laptop GPU       | fp32, fp16 | session loads, **first inference fails** (see below)                                 |
| 0: AMD Radeon 860M Graphics                 | fp32, fp16 | session loads, **first inference fails** (see below)                                 |
| 2: Microsoft Basic Render Driver (software) | fp32       | session cannot be created (ORT silently falls back to CPU, so the script rejects it) |

Notes on the numbers:

- **Adapter ids.** Found by watching `\GPU Adapter Memory(*)\Dedicated Usage` while a session was created on
  each id and matching the adapter LUID to the one in `HKLM\SOFTWARE\Microsoft\DirectX`: id 0 is the AMD
  860M (LUID 0x157b6), id 1 is the NVIDIA RTX 5070 (LUID 0x180ba, +410 MB), id 2 is the Basic Render Driver.
  The order is not guaranteed across drivers or machines; the Rust code must pick the adapter by DXGI
  description or LUID, not by a hard-coded index.
- **CPU threads.** ORT's default already uses the 8 physical cores (default equals 8 threads within noise);
  4 threads is about 40 % slower. Logical-core counts (16) were not tried.
- **int8** is about 17 % faster than fp32 for both 12 and 5 words and 3.5 times smaller on disk, with a
  quicker load. Its audio length and loudness match fp32, but its quality was not
  assessed (no listening or round-trip WER yet).
- **Phonemization** is negligible when warm (0.3 to 0.5 ms). The _first_ espeak call per language is not:
  176 to 182 ms for EN and 190 to 199 ms for ES (voice/data loading). Do it at startup and on language
  change, not on the hotkey path.
- **Cold start**: session load 0.42 to 0.52 s, then the first inference still costs 0.65 to 0.77 s, so the
  engine must be created and warmed up at app start, not on first use.
- **Back-to-back versus first runs.** The first two or three inferences of a fresh session take about 755 ms
  (fp32, EN 12 words) and later ones settle at 950 to 980 ms (seen in three separate sessions; the 12w
  median above is the settled value). Waiting 3 s between runs did not bring the fast timing back
  (fp32 p50 976 ms and 834 ms for EN and ES, int8 840 ms and 706 ms), and turning off the ORT CPU memory
  arena, memory pattern or thread spinning did not help (those variants were slower, with another
  benchmark possibly running at the time). The cause was not found (laptop CPU power or boost behaviour is
  the likely candidate); treat 0.75 s as the best case and 0.95 s as the typical one for fp32.
- **Shape changes** cost little on CPU: ten different 12-word sentences give a p50 5 % to 10 % above the
  repeated one (max up to about 1.2 s). On DirectML this could not be tested.
- **Real-time factor** is about 0.22 (fp32 0.23, int8 0.21) for a 40-word chunk, so once audio has started
  the next chunks are synthesized about 4 to 5 times faster than they play. Only the first chunk is the
  latency problem.
- **Audio sanity** (cannot be listened to here): the 40-word WAVs for the default CPU config are 13.70 s
  (RMS 0.077) for EN and 12.48 s (RMS 0.067) for ES, i.e. about 175 words per minute for EN and about 190 for ES, and not silent. The
  int8 WAVs are 13.72 s (RMS 0.076) and 12.44 s (RMS 0.064). Written to `.bench/tts-out/` (not committed).
  Intelligibility is checked by round-trip WER in Task 9 step 4.

### DirectML failure

Every attempt to run the model through DirectML raises, at the first `session.run`:

```text
ONNXRuntimeError : 6 : RUNTIME_EXCEPTION : Non-zero status code returned while running ConvTranspose node.
Name:'/encoder/F0.1/pool/ConvTranspose' Status Message: ...DmlExecutionProvider\src\MLOperatorAuthorImpl.cpp(2818)
... Exception(2) 80070057 (E_INVALIDARG, "El parámetro no es correcto")
```

It was reproduced on both real adapters, with onnxruntime-directml 1.22.0, 1.23.0 and 1.24.4 (fp32; ids 0
and 1; 1.24.4 only for the other variations), with graph optimization all/basic/none, with token lengths from
5 to 200 (id 1), and with the fp16 model (1.24.4). So it is the graph (a `ConvTranspose` in the F0
predictor's pooling that DirectML rejects with E_INVALIDARG), not a particular GPU, driver or input. Working
around it would need a modified ONNX graph, which is outside what a stock model download can offer.
(Side effect: the message is in the Windows UI language and not UTF-8, so the ORT Python binding turns it
into a `UnicodeDecodeError`; the script recovers the text with cp1252.) CUDA/TensorRT execution providers
were not tried: they would need shipping the CUDA runtime with the app and are not a good fit for the
distribution size goals.

### Recommendation

1. **CPU, not DirectML.** DirectML does not run this model; there is no GPU number to compare. Use the
   plain CPU provider with ORT's default thread count (equal to the 8 physical cores here).
2. **A 12-word first chunk cannot meet the spec.** Expected hotkey to first audio is roughly
   `100 ms + 0.8 to 1.0 s`, about 0.9 to 1.1 s (p50), against the 400 ms target.
3. **To get near the target, shrink the first chunk.** Synthesis time is roughly linear in the audio
   length (about 190 to 230 ms per second of audio plus 40 to 100 ms fixed). For about 300 ms of
   synthesis that is a first chunk of about 0.9 to 1.4 s of audio, about **3 words (fp32) to 4 words (int8)**
   (extrapolated from the 5-word and 12-word points; 5 words measured 0.36 to 0.46 s). The app would speak
   the first clause or first 3 to 4 words immediately and synthesize the rest while it plays (RTF 0.22
   keeps ahead of playback). Even then p50 is borderline (about 0.4 to 0.5 s with the assumed 100 ms), so
   the 400 ms target is only reachable with a very short first chunk and probably int8; otherwise the
   target should be relaxed to about 0.6 to 0.7 s for a 5-word first chunk. That is a product decision
   for the spec owner.
4. **Prefer the int8 model** if its quality passes the round-trip WER and a listening check: faster, under
   a third of the size (92 MB), lower memory. Keep fp32 as the fallback.
5. **Warm everything at startup** (session, first inference, and one phonemization per language: roughly
   0.4 to 0.5 s + 0.65 to 0.77 s + 0.2 s) and keep the engine resident.
6. Task 9 should also try the sherpa-onnx Kokoro path on CPU (same model, different runtime and possibly
   different threading) and check whether `ort` in Rust matches these numbers before choosing.

## Kokoro on the GPU (Task 9 spike)

**Result: Kokoro runs on the RTX 5070 through ONNX Runtime's WebGPU execution provider (Dawn over
Direct3D 12) once the graph's one `STFT` node is rewritten as a convolution: 5 words in about 245 ms
and 12 words in about 505 to 530 ms, using 50 to 80 ms of CPU time per sentence instead of 2.5 to 5.7
s. DirectML, TensorRT-RTX and the Vulkan backend of Dawn do not work for this graph.**

The owner's rule for this task: use the NVIDIA GPU rather than the Radeon or the CPU wherever possible,
without shipping the CUDA runtime or cuDNN. The spike tried, in order, ONNX Runtime's WebGPU provider,
the NVIDIA TensorRT-RTX provider (also what Windows ML uses on NVIDIA), and DirectML on a modified graph.
Pass criterion: beat CPU int8 time-to-first-audio, with a 5-word first chunk at or under about 300 ms.

### Method

- Same sentences, voices and token ids as the pre-measurement (tokens from kokoro-onnx's phonemizer),
  timing the model run alone (`session.run`; warm phonemization adds under 1 ms in Python, about 5 to
  10 ms with the espeak-ng program used in Rust, see below). Median of 5 to 10 runs after 2 warm-ups,
  each configuration in a fresh Python process at below-normal priority. "CPU time" is the process CPU
  time per run (all threads), the measure of the owner's "the CPU is running at very high capacity".
- Packages (Python 3.13, each in its own venv under `.bench/`): `onnxruntime-webgpu` 1.27.0,
  `onnxruntime-directml` 1.24.4, `onnxruntime-trt-rtx` 1.23.2, `onnxruntime` 1.32.0 (CPU).
- The adapter used was read from the `\GPU Engine(pid_*)\Utilization Percentage` and
  `\GPU Process Memory(pid_*)\Dedicated Usage` counters of the Python process during a 40 s loop:
  WebGPU picked the NVIDIA adapter (LUID 0x180ba, 3D engine 75 % busy, 660 MB dedicated memory), not the
  Radeon (0x157b6), with no option set (Dawn asks for the high-performance adapter by default).
- Graph rewrites were made with the `onnx` package on the pinned fp32 model and checked against the
  original on the CPU provider (identical output for rewrites that change nothing numerically).
- Machine and load as in the pre-measurement, except that the owner was using the laptop (timings
  of the same configuration varied by up to about 10 % between runs).

### Results

Model run only, ms (p50). EN / ES. Synthesis on the GPU leaves little for the CPU, so CPU time is the
column to compare with the CPU rows.

| Path                                                                                 | Model           | Result                                                                                             |       5 words |      12 words | CPU time per 12-word run | Why it fails, or what limits it                                                                                                                                                                                                                                                                     |
| ------------------------------------------------------------------------------------ | --------------- | -------------------------------------------------------------------------------------------------- | ------------: | ------------: | -----------------------: | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| CPU provider, 8 threads (pre-measurement)                                            | int8            | works                                                                                              |     381 / 359 |     813 / 692 |              about 5,000 | the baseline to beat                                                                                                                                                                                                                                                                                |
| WebGPU, D3D12, stock graph                                                           | fp32            | works, on the NVIDIA GPU                                                                           |     329 / 320 |     696 / 649 |                166 / 197 | 178 shape nodes and the `STFT` stay on the CPU; `STFT` alone takes about 117 ms per run plus a GPU-to-CPU-to-GPU round trip                                                                                                                                                                         |
| WebGPU, stock graph                                                                  | fp16            | works                                                                                              |     371 / 354 |     744 / 705 |                    2,200 | slower, and many nodes fall back to the CPU                                                                                                                                                                                                                                                         |
| WebGPU, stock graph                                                                  | int8            | works                                                                                              | 1,727 / 2,057 | 3,701 / 3,727 |                   22,000 | the quantized operators run on the CPU                                                                                                                                                                                                                                                              |
| **WebGPU, `STFT` rewritten as `Conv`**                                               | fp32            | **works, on the NVIDIA GPU**                                                                       | **243 / 243** | **530 / 508** |             **62 to 78** | everything but shape bookkeeping on the GPU                                                                                                                                                                                                                                                         |
| WebGPU, Dawn's Vulkan backend                                                        | fp32, rewritten | Python: same times (the option seemed ignored); Rust `ort`: the process crashes (access violation) |               |               |                          |                                                                                                                                                                                                                                                                                                     |
| DirectML, stock graph (pre-measurement)                                              | fp32, fp16      | first run fails                                                                                    |               |               |                          | `ConvTranspose` `/encoder/F0.1/pool/ConvTranspose` E_INVALIDARG, ORT-DirectML 1.22 to 1.24.4                                                                                                                                                                                                        |
| DirectML, depthwise `ConvTranspose` made dense (group 1)                             | fp32            | first run fails                                                                                    |               |               |                          | the same node still fails with E_INVALIDARG                                                                                                                                                                                                                                                         |
| DirectML, `ConvTranspose` as zero-interleave plus depthwise `Conv`, `STFT` as `Conv` | fp32            | runs                                                                                               |     289 / 294 |     564 / 535 | 300 to 580 (= wall time) | only the first input shape a session sees is fast (73 to 95 ms for 12 words); every other shape rebuilds DirectML operators on the CPU on every run (`ep.dml.disable_graph_fusion` does not change it). Kokoro's internal shapes change with every sentence, so this is a CPU path with extra steps |
| TensorRT-RTX (`NvTensorRTRTXExecutionProvider`)                                      | fp32, rewritten | session creation fails                                                                             |               |               |                          | `/decoder/decoder/generator/istft/stft/NonZero has no runners`; would also need the 153 MB `tensorrt_rtx_1_2.dll` plus `cudart` shipped with the app                                                                                                                                                |
| Windows ML                                                                           |                 | not tried separately                                                                               |               |               |                          | on NVIDIA it uses the same TensorRT-RTX provider (fails above), and its execution-provider catalog downloads providers from Microsoft at run time, which the privacy rule (fixed URL, SHA-256) does not allow                                                                                       |
| ggml / Vulkan Kokoro                                                                 |                 | not tried                                                                                          |               |               |                          | no ggml Kokoro implementation with a Vulkan backend that builds on MSVC was found within the time box                                                                                                                                                                                               |
| CPU provider, `STFT` rewritten, default threads                                      | fp32            | works                                                                                              |     320 / 305 |     722 / 655 |            5,723 / 4,961 | for comparison: the rewrite also helps the CPU (fp32 was 459 / 428 and 979 / 834)                                                                                                                                                                                                                   |
| CPU provider, `STFT` rewritten, 4 threads                                            | fp32            | works                                                                                              |     361 / 320 |     751 / 636 |            2,986 / 2,525 | same speed as 8 threads within noise, half the CPU time                                                                                                                                                                                                                                             |

What the rewrite does: Kokoro's iSTFTNet generator takes an STFT of its harmonic source (`n_fft` 20,
hop 5, periodic Hann window, one-sided). That STFT is exactly a stride-5 1-D convolution with 22 fixed
filters (11 cosine and 11 sine rows times the window), followed by a reshape and a transpose. ONNX
Runtime has no GPU kernel for `STFT` on WebGPU (or a fast one on the CPU); `Conv` runs everywhere. The
spectrum matches ONNX Runtime's `STFT` to 8e-7. One detail matters: the graph computes the phase as
`atan(im / re)` plus `Where` branches, which gives -pi where `im` is exactly 0 and `re` is negative,
while `torch.angle`, used in training, gives +pi. ONNX Runtime's `STFT` (a Bluestein FFT for `n_fft` 20)
leaves rounding noise of either sign in the DC and Nyquist bins, so the original graph gets a random
+-pi there; an exact convolution gets -pi everywhere, and the output then correlates only 0.94 with the
original graph's. A bias of 1e-20 on the imaginary part of those two bins gives +pi, as in training; the
output then correlates 0.98 with the original graph's (the rest is that sign noise), and its loudness
moves from 18 % below the original's to 3 % above. Both transcribe perfectly (below).

Round trip through speech-to-text (Parakeet TDT 0.6B v3 Q8_0 with `bench_stt`, 24 kHz resampled to
16 kHz): the 12-word EN and ES sentences from the original graph on the CPU and from the rewritten graph
on WebGPU all give WER 0.

### Decision

- **Device: the GPU through ONNX Runtime's WebGPU provider**, on the adapter Dawn chooses as
  high-performance (the RTX 5070 here). It passes: 5 words in about 245 ms (criterion about 300 ms)
  and 12 words in about 510 to 530 ms, against 360 to 380 ms and 690 to 810 ms for CPU int8, at about 2
  % of the CPU time.
- **Model: fp32** (`kokoro-v1.0.onnx`, already pinned): on WebGPU int8 is five times slower and fp16 is
  slower too.
- **Fallback: the CPU provider with 4 intra-op threads**, same rewritten fp32 graph, when no WebGPU
  adapter works: as fast as 8 threads, half the CPU time.
- **No DirectML, no TensorRT-RTX, no CUDA.** Only ONNX Runtime with WebGPU is needed: Microsoft's
  `onnxruntime-webgpu` 1.27.0 build (`onnxruntime.dll` 24 MB, plus the DirectX Shader Compiler
  `dxcompiler.dll` 18 MB and `dxil.dll` 1.5 MB that Dawn needs on D3D12; without them the process
  crashes). It is downloaded on demand as one pinned asset (below), not shipped in the installer.
- The rewrite is done in memory at load by the engine (`tts-rs` `onnx_patch`), so the asset stays the
  pinned upstream file.

## Rust engine (Task 9)

**Result: `src-tauri/src/tts/` on the vendored `tts-rs` crate, Kokoro fp32 on the RTX 5070 through
WebGPU: 5 words in 250 ms and 12 words in 475 to 660 ms from text to audio, at 70 to 110 ms of CPU
time; round-trip WER 0 % in English and Spanish.**

### Engine choice

- **`tts-rs` (Parrot's, vendored) over sherpa-onnx.** Both run the same Kokoro ONNX graph through ONNX
  Runtime, so speed and quality depend on the runtime and device, not the wrapper. `tts-rs` is small
  Rust on the `ort` crate, which takes an execution provider and a dynamically loaded
  `onnxruntime.dll`: that is what puts Kokoro on WebGPU (above). sherpa-onnx ships its own ONNX
  Runtime build and links its own espeak-ng fork into the process (GPL-3.0), and offers no WebGPU
  provider, so here it would have been a CPU engine. It was not built.
- **What changed in the crate** (in the commits after the vendoring commit): the WebGPU session with a
  CPU fallback; `ort` 2.0.0-rc.15 with `load-dynamic` (the statically linked build fails to link with
  MSVC 14.44: Microsoft's prebuilt `onnxruntime.lib` needs a newer STL); the in-memory `STFT`
  rewrite (`onnx_patch.rs`, protobuf edited directly, no `onnx` dependency); a new phonemizer driver
  for espeak-ng (below); the style row for `n` phoneme tokens is row `n - 1`, as in hexgrad's
  reference pipeline (Parrot used row `n`); removed what is not used (`ndarray`,
  `serde_json`, `hound`, its voice-directory loader).
- **espeak-ng as a separate program.** espeak-ng is GPL-3.0, so it is not linked: the official 1.52.0
  MSI is downloaded (pinned SHA-256), unpacked with `msiexec /a` (no install, no elevation) and run as
  `espeak-ng --ipa -q --stdin -v <lang>`. It prints nothing until its input ends, so the engine keeps one process per language started and waiting, and starts
  the next one while a request uses the current one: phonemization costs about 5 to 10 ms per
  request. Punctuation is put back between segments as kokoro-onnx's phonemizer does (`¿`, `¡` and
  quotes kept, language-switch markers such as `(en)` removed); the token ids of the 12-word English
  sentence match kokoro-onnx's exactly (unit test).
- **ONNX Runtime** is Microsoft's `onnxruntime-webgpu` 1.27.0 wheel from PyPI, downloaded as a pinned
  zip asset and unpacked; `onnxruntime.dll`, `dxcompiler.dll` and `dxil.dll` come from its
  `onnxruntime/capi/`.

### Measurements

`cargo run --release --example bench_tts` (`src-tauri/examples/bench_tts.rs`): `TtsEngine` loaded as the
app loads it (rewrite, session, warm-up), then each sentence 10 times (5 on the CPU) after one
untimed run; the time is `synthesize`, phonemization included, which is the time to first audio of
that sentence. Below-normal priority, laptop in use. Set-up for the bench and for
`cargo test --lib tts -- --ignored`: `.bench/tts-assets/tts/` holds the four assets of
`src-tauri/src/tts/mod.rs` at their `dest` (the ONNX Runtime wheel unzipped into
`onnxruntime-webgpu-1.27.0/`); the engine unpacks the espeak-ng MSI itself. Load takes 2.8 s on the GPU (1.4 s on the CPU),
warm-up included.

| Device                     | 5 words EN / ES | 12 words EN / ES | 10 varied EN, 12 words each |   10 varied ES | CPU time per 12-word sentence |
| -------------------------- | --------------: | ---------------: | --------------------------: | -------------: | ----------------------------: |
| **GPU (WebGPU, RTX 5070)** |   **250 / 250** |    **533 / 513** |                  473 to 660 |     478 to 640 |              **73 to 111 ms** |
| CPU, 4 threads (fallback)  |       355 / 662 |    1,472 / 1,273 |              1,318 to 1,793 | 1,216 to 1,691 |                  4.0 to 5.8 s |
| CPU, default threads       |       292 / 426 |        939 / 799 |                830 to 1,188 |   748 to 1,060 |                  4.4 to 6.8 s |

- The GPU adapter is the NVIDIA one: the bench process's `GPU Engine` counter shows the 3D engine of
  LUID 0x180ba (RTX 5070) at 90 % while it runs, and nothing on the Radeon. The engine checks this
  before using WebGPU: DXGI's high-performance order here is RTX 5070 (7.7 GiB dedicated), Radeon
  860M (512 MiB), Microsoft Basic Render Driver; WebGPU is used only when the first hardware adapter is
  NVIDIA, or AMD or Intel with at least 2 GiB dedicated, and only when the shader compiler DLLs are
  present. Otherwise Kokoro runs on the CPU fallback.
- The first Rust run showed 320 ms for 5 words: the rewrite had failed on an INT32 constant and the
  engine had fallen back to the original graph, as designed, but with only a warning. Fixed, with an
  on-device test that the pinned model is rewritten (`the_pinned_model_gets_its_stft_rewritten`); the
  fallback is now logged as an error and reported by `TtsEngine::graph_rewritten()`. The rewritten
  graph from Rust runs as fast as the Python-rewritten one (244 ms, 5 words).
- Session options do not matter on WebGPU: 1 or default intra-op threads, spinning on or off, all
  give 244 ms for 5 words.
- **CPU fallback threads: 4.** Unlike Python (where 4 threads matched 8), in Rust 4 threads are about
  1.5 times slower than the default, for about 10 % less CPU time. Kept at 4 because the fallback
  exists for machines without a usable GPU, and it leaves half the cores to the user while it reads;
  the default uses all physical cores for each sentence. Worth revisiting if the fallback is ever the
  main path.
- **Unexplained: Spanish 5 words on the CPU fallback** take 662 ms against 355 ms for English, though
  the Spanish sentence is shorter (1.98 s of audio against 2.15 s). It reproduces (663 ms in a
  second run), costs CPU time rather than waiting (2.1 s against 1.5 s of CPU time), shows also with
  default threads (426 against 292 ms) and with kokoro-onnx's own token ids in a bare `ort` run (590
  against 455 ms), but not on the GPU (250 ms each) nor in Python's ONNX Runtime 1.32 CPU package
  (320 against 361 ms). So it is something in the CPU kernels of the 1.27 WebGPU build for that input
  size, not in our phonemizer; not investigated further, since the CPU is only the fallback.
- A 12-word first chunk is still about 0.5 s on the GPU, so the read-aloud action should start with a
  short first chunk (5 words: 250 ms) and synthesize the rest while it plays.

### Round trip

The 24 sentences above (2 short and 10 varied per language, `af_heart` and `ef_dora`), written by
`bench_tts --wav-dir` as 16 kHz WAVs and transcribed by `bench_stt` with Parakeet TDT 0.6B v3 Q8_0 on
the RTX 5070: **WER 0.000 on every sentence, English and Spanish, from both the GPU and the CPU
path** (targets: 10 % EN, 15 % ES).

### Size

Nothing is added to the installer. Downloaded on first use: 393.7 MB (model 325.5, voices 28.2, ONNX
Runtime wheel 27.2, espeak-ng MSI 12.8); on disk after unpacking about 459 MB (ONNX Runtime 69 MB
unpacked, espeak-ng 23 MB unpacked, the MSI kept for its verification marker). The Rust code adds
`ort`'s bindings and the crate, about 0.4 MB to an executable that uses them.

## Worker process (Task 9b)

**Result: running Kokoro in the read-aloud worker process adds 0.6 to 4.2 ms (p50) per synthesis;
5 words take 250 ms (EN) and 251 ms (ES) from the app's call to the samples back, 12 words 536 and
514 ms. The app process spends 0 to 2 ms of CPU time per sentence and never loads ONNX Runtime.**

Since Task 9b, `TtsEngine` is a handle to a worker process (`docs/architecture.md`, "Read aloud"):
each `synthesize` sends the text over the worker's stdin and gets the samples back on its stdout as
raw f32 (about 96 KB per second of audio).

### Method

`cargo run --release --example bench_tts -- --mode compare --runs 20` loads both the worker (as the
app does) and an in-process engine, both on the RTX 5070, then for each sentence runs one untimed
synthesis on each and 20 timed pairs, in-process then worker, so drift hits both alike. "Added" is
the median of the 20 paired differences. `--mode worker --runs 10` is the app's path alone; its CPU
column is the calling process's CPU time per sentence (the worker's is not counted: it is the 70 to
110 ms above). Below-normal priority, laptop in use.

### Results

| Sentence               |       Audio | In process p50 | Through the worker p50 |       Added p50 | Worker min-max |
| ---------------------- | ----------: | -------------: | ---------------------: | --------------: | -------------: |
| EN 5 words             |      2.15 s |         250 ms |                 252 ms |         +1.2 ms |     248-255 ms |
| ES 5 words             |      1.98 s |         249 ms |                 251 ms |         +1.6 ms |     248-255 ms |
| EN 12 words            |      4.47 s |         532 ms |                 536 ms |         +4.1 ms |     533-544 ms |
| ES 12 words            |      3.80 s |         512 ms |                 514 ms |         +0.9 ms |     510-518 ms |
| 10 varied EN, 12 words | 3.98-5.53 s |     473-662 ms |             476-665 ms | +1.2 to +4.2 ms |                |
| 10 varied ES, 12 words | 3.65-5.03 s |     480-642 ms |             480-644 ms | +0.6 to +3.4 ms |                |

Worker only (`--mode worker`, p50 of 10): EN / ES 5 words 250 / 251 ms, 12 words 536 / 514 ms, the
20 varied sentences 476 to 667 ms; the app process's CPU time is 0 to 2 ms per sentence (the
clock's resolution). Worker start to warm (spawn, load, shader compile, two warm-up syntheses):
2.7 s, as in-process.

- The added time grows with the audio returned (the 12-word sentences with more than 4.4 s of audio
  add about 3 to 4 ms), which is copying and decoding the samples through the pipe. Both targets
  hold: at most 10 ms added, at most 300 ms to the first audio of a 5-word chunk on the GPU.
- In compare mode the in-process engine loaded in 7.2 s while the worker's loaded in 2.7 s; the
  second WebGPU session compiling its shaders beside the first is the likely cause. The app has only
  the worker.

## GPU idle (read-aloud start time)

**Result: a laptop's discrete GPU powers itself off once no app has used it for a while, and the
next first chunk then takes about 1.5 to 1.6 s instead of 0.27 s. Keeping it awake while the
engine is loaded, with a tiny synthesis every 5 s, brings the first chunk back to 0.27 s.**

In the app the first audio of a read came 0.3 to 0.4 s after the shortcut's release on some taps and
0.75 to 1.37 s on others. A 5-word first chunk (`Here is the first sentence.`, `af_heart`) on a warm
engine, after a gap with no GPU work (`read_aloud::tests::first_chunk_after_idle`, RTX 5070 Laptop,
plugged in, Balanced plan):

| Gap                                                                       |                                                         First chunk |
| ------------------------------------------------------------------------- | ------------------------------------------------------------------: |
| none (warm)                                                               |                                                       250 to 265 ms |
| 2 to 30 s                                                                 | 263 to 307 ms in one run; 1,478 to 1,584 ms from 20 s on in another |
| 60 s                                                                      |                                                       265 to 342 ms |
| 120 s                                                                     |                             1,580 to 1,679 ms (7 takes over 3 runs) |
| 120 s and 240 s, kept awake (a `Hi.` synthesis once 5 s pass without one) |                      271 to 274 ms; the 92 pings took 137 to 280 ms |

- **The cause is the GPU's power state.** The NVIDIA adapter's device power state
  (`DEVPKEY_Device_PowerData`, read without waking it) goes from D0 to D3 between 10 s and 65 s
  after the last work, and back to D0 with the next one, which is the slow one. How soon depends on
  other apps: while an editor drew on the GPU (Cursor, 4 % of the 3D engine) it stayed in D0 and
  every gap was fast. Not the CPU: 300 ms of a busy core before the synthesis changes nothing.
- **The ping is a synthesis, since that is all the worker does.** `Hi.` takes 120 to 260 ms on an
  awake GPU (5 words take 260 ms); on a sleeping one it pays the same wake, so a ping every 40 s
  did not keep it awake (every ping took 1.5 s). Every 5 s it did: no D3 for the whole 8 minutes.
- **Rejected: the first chunk on the CPU while the GPU wakes.** On the CPU (all physical cores) the
  5-word chunk takes 424 to 465 ms, and the GPU then has the second chunk ready about 0.6 s later,
  well before the first ends, so it works, but it needs a second Kokoro session in the worker (about
  0.5 GB more while loaded), a burst on every core per read, and is still about 0.2 s slower than an
  awake GPU.
- Not measured: the power the awake GPU draws (reading it wakes the GPU). It is kept awake only
  while the engine is loaded and for at most 5 minutes after a read.
