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

| Item | Version / digest |
|---|---|
| Python | 3.13.17 (MSVC, x64) |
| onnxruntime (CPU runs) | 1.32.0 |
| onnxruntime-directml (DirectML runs) | 1.24.4 (also 1.22.0 and 1.23.0 for the failure reproduction) |
| kokoro-onnx | 0.6.1 |
| phonemizer / espeakng-loader | 3.6.0 / 0.2.4 |
| `kokoro-v1.0.onnx` (fp32, 325,532,387 bytes) | SHA-256 `7d5df8ecf7d4b1878015a32686053fd0eebe2bc377234608764cc0ef3636a6c5` (pinned in `make_fixtures.py`) |
| `kokoro-v1.0.int8.onnx` (92,361,271 bytes) | SHA-256 `6e742170d309016e5891a994e1ce1559c702a2ccd0075e67ef7157974f6406cb` (pinned in `bench_tts.py`, trust on first use, as for fp32) |
| `kokoro-v1.0.fp16.onnx` (177,464,787 bytes) | SHA-256 `c1610a859f3bdea01107e73e50100685af38fff88f5cd8e5c56df109ec880204` (pinned in `bench_tts.py`, trust on first use, as for fp32) |
| `voices-v1.0.bin` | SHA-256 `bca610b8308e8d99f32e6fe4197e7ec01679264efed0cac9140fe9c29f1fbf7d` |

Model files come from the kokoro-onnx release `model-files-v1.0`. The venvs install only hash-verified
requirements ([`requirements-fixtures.txt`](../../scripts/requirements-fixtures.txt) for CPU,
[`requirements-bench-tts-dml.txt`](../../scripts/requirements-bench-tts-dml.txt) for DirectML, installed
with `--no-deps` because `kokoro-onnx` declares the CPU `onnxruntime` wheel, which has the same module name
and would replace the DirectML build).

### Results

CPU (all times in ms; p50 of 10 runs unless noted; phonemize and synth are the two parts of TTFA 12w):

| Config | Model | Voice | Session load | First inference | Phonemize (warm) | Synth 12w | TTFA 12w p50 (min-max) | TTFA 12w, 10 different sentences p50 (max) | TTFA 5w p50 | RTF, 40 words p50 |
|---|---|---|---:|---:|---:|---:|---|---|---:|---:|
| CPU, ORT default threads | fp32 | af_heart | 520 | 771 | 0.5 | 979 | 979 (963-1000) | 1017 (1181) | 459 | 0.232 |
| CPU, ORT default threads | fp32 | ef_dora | 520 | 771 | 0.3 | 834 | 834 (817-845) | 905 (1105) | 428 | 0.227 |
| CPU, 8 intra-op threads (physical cores) | fp32 | af_heart | 518 | 771 | 0.4 | 965 | 966 (957-984) | 1015 (1206) | 452 | 0.230 |
| CPU, 8 intra-op threads (physical cores) | fp32 | ef_dora | 518 | 771 | 0.3 | 807 | 808 (798-832) | 911 (1094) | 423 | 0.227 |
| CPU, 4 intra-op threads | fp32 | af_heart | 519 | 829 | 0.5 | 1361 | 1361 (1338-1438) | 1535 (1772) | 685 | 0.327 |
| CPU, 4 intra-op threads | fp32 | ef_dora | 519 | 829 | 0.3 | 1195 | 1195 (1171-1265) | 1336 (1608) | 634 | 0.322 |
| CPU, ORT default threads | int8 | af_heart | 419 | 645 | 0.4 | 813 | 813 (665-835) | 864 (1074) | 381 | 0.218 |
| CPU, ORT default threads | int8 | ef_dora | 419 | 645 | 0.3 | 691 | 692 (673-714) | 765 (941) | 359 | 0.210 |
| CPU, 8 intra-op threads | int8 | af_heart | 415 | 654 | 0.5 | 812 | 812 (674-819) | 871 (1064) | 379 | 0.218 |
| CPU, 8 intra-op threads | int8 | ef_dora | 415 | 654 | 0.3 | 696 | 696 (686-701) | 770 (944) | 351 | 0.209 |

DirectML (`DmlExecutionProvider`, then CPU as fallback provider; `enable_mem_pattern=False`, sequential
execution as recommended for the DML EP):

| Adapter (DirectML `device_id`) | Model | Result |
|---|---|---|
| 1: NVIDIA GeForce RTX 5070 Laptop GPU | fp32, fp16 | session loads, **first inference fails** (see below) |
| 0: AMD Radeon 860M Graphics | fp32, fp16 | session loads, **first inference fails** (see below) |
| 2: Microsoft Basic Render Driver (software) | fp32 | session cannot be created (ORT silently falls back to CPU, so the script rejects it) |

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
- **Phonemization** is negligible when warm (0.3 to 0.5 ms). The *first* espeak call per language is not:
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

## Rust engine choice (Task 9)

_Placeholder. To be filled in by Task 9 step 1 and the later steps: the `tts-rs` versus sherpa-onnx
comparison (builds on Windows MSVC, EN and ES intelligibility, TTFA for a 12-word sentence on CPU, install
size), the chosen engine, the first-chunk size and model variant (fp32 or int8) decision, and the
round-trip WER results (target at most 10 % EN and 15 % ES)._
