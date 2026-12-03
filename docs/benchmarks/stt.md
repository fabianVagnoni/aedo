# Speech-to-text benchmark

Goal: know how fast Parakeet TDT 0.6B v3 decodes on this laptop, which device Auto picks, and what that
means for Task 3 (prefer the discrete GPU) and Task 5 (live preview tail decode). Spec targets: preview
refresh at most about 600 ms, and release to text at most 250 ms p50 for 5 to 10 s utterances.

**Result: Auto picks the NVIDIA RTX 5070 Laptop GPU (`Vulkan1`), not the Radeon 860M. An 8 s utterance
(`en_med`, 7.51 s) decodes in about 100 to 200 ms on the RTX when the machine is quiet (median 193 ms and
minimum 92 ms over 30 runs, 90th percentile about 700 ms because the machine was under other load while
measuring). WER is 0.000 on all five fixtures on the RTX. The Radeon and the CPU were measured once per
file and are slower or no better; they are fallbacks only.**

## Method

- Tool: [`src-tauri/examples/bench_stt.rs`](../../src-tauri/examples/bench_stt.rs). It loads the model with
  `transcribe_cpp` directly, the way the engine worker does (`engine_supervisor/worker.rs`:
  `init_backends_default`, `Model::load_with(ModelOptions { backend, device })`, `Session::run` with
  `RunOptions::default()`). Device choices match the app: `auto` is `Backend::Auto` with no device,
  `cpu` is `Backend::Cpu`, a GPU key is `Backend::Auto` plus that exact device (what the app does for a
  saved GPU choice). It prints the bound device and backend after loading.
- Timed region: `Session::run` only (the same call the worker makes), on the whole clip. The app also
  runs the whole clip in one call for these lengths (its chunking only cuts audio over 40 s). Audio is
  already 16 kHz mono f32, so resampling, VAD and paste are not in the numbers.
- Runs: one untimed warm-up on the first file, then each file is decoded `--runs` times (5 unless noted)
  and the **median** is reported. Each file's first timed run also pays for a new input shape on the GPU
  (about 0.2 to 0.9 s for `en_med` and over 20 s for `en_long` once), which the median hides.
- WER: word-level edit distance over reference word count, after lowercasing and replacing everything
  except letters, digits and apostrophes with spaces. The reference `.txt` is trimmed first (CRLF).
- Fixtures: [`scripts/make_fixtures.ps1`](../../scripts/make_fixtures.ps1) (Kokoro synthesis, git-ignored
  WAVs). `en_short` 3.25 s, `en_med` 7.51 s, `en_long` 24.63 s, `es_short` 3.48 s, `es_med` 8.58 s.
  Synthetic speech is clean, so WER here is a sanity check, not an accuracy claim.
- Model: Parakeet TDT 0.6B v3 Q8_0, `handy-computer/parakeet-tdt-0.6b-v3-gguf` at the catalog's pinned
  revision `85ac09ea12fc4b1112fa76810059364bc6adc9de`, 739508576 bytes, SHA-256
  `5859f77944efcd8eafa23a6350731960b2b55b2203df51f319665c807d802cc7`. Downloaded once from
  `https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf/resolve/85ac09ea12fc4b1112fa76810059364bc6adc9de/parakeet-tdt-0.6b-v3-Q8_0.gguf`
  into the git-ignored `.bench/models/`, size and hash verified (the example re-checks with `--sha256`).
- Commands (from `src-tauri/`, after `cargo build --release --example bench_stt`):

```text
bench_stt --list-devices
bench_stt --model <gguf> --sha256 <hex> --device auto <5 wavs>
bench_stt --model <gguf> --device "<key>" [--runs N] <wavs>
bench_stt --model <gguf> --device cpu --runs 1 en_med.wav es_med.wav
```

## Environment

- Windows 11 Pro, AMD Ryzen AI 7 350 (8 cores, 16 threads), 31 GB RAM, on AC power.
- Windows power plan: Balanced (`powercfg /getactivescheme`: 381b4222-f694-41f0-9685-ff5bb260df2e).
- GPUs: NVIDIA GeForce RTX 5070 Laptop GPU (8 GB, driver 610.91) and AMD Radeon 860M iGPU (shared
  memory, driver 32.0.22042.47005).
- Build: release profile (`lto = true`, `codegen-units = 1`), transcribe-cpp 0.5.0 with the Vulkan
  backend and dynamic CPU variants, as the app ships it.
- **The machine was not idle.** The owner was using it and other processes (a Python job among them) were
  loading the CPU while these runs were taken. That is why individual runs vary from about 60 to over
  1400 ms for the same file. Read medians as "typical under moderate load", minimums as "quiet machine".

### Devices (`--list-devices`)

| Index | Kind | Type | Name | Memory | Key |
|---:|---|---|---|---:|---|
| 0 | vulkan | iGPU | AMD Radeon (TM) 860M Graphics | 16394 MB (shared) | `["vulkan","name","Vulkan0"]` |
| 1 | vulkan | GPU | NVIDIA GeForce RTX 5070 Laptop GPU | 7891 MB | `["vulkan","id","0000:04:00.0"]` |
| 2 | cpu | CPU | AMD Ryzen AI 7 350 w/ Radeon 860M | 31764 MB | `["cpu","name","CPU"]` |

**Does Auto pick the RTX 5070 or the Radeon 860M? Auto picks the RTX 5070.** The load line for
`--device auto` reads `bound NVIDIA GeForce RTX 5070 Laptop GPU [Vulkan1]`. This was observed on every
Auto run in this session on AC power with the Balanced plan. It is one machine, one power state and
one driver set, so it is not proof that Auto always picks the dGPU (see Decision).

## Results

Median decode time in ms (`runs_ms` of each run are in the raw outputs). Audio length in seconds.

| Fixture | Audio (s) | Auto = RTX 5070, 5 runs | RTX 5070 by key, 5 runs | Radeon 860M, 1 run | CPU, 1 run |
|---|---:|---:|---:|---:|---:|
| en_short | 3.25 | 71 | 488 | 125 | not run |
| en_med | 7.51 | 122 | 695 | 1032 | 850 |
| en_long | 24.63 | 2501 | 828 | 754 | not run |
| es_short | 3.48 | 147 | 70 | 120 | not run |
| es_med | 8.58 | 151 | 363 | 294 | 566 |

The Radeon and CPU columns are **single runs** (no median), so they are indicative only. A single
run also pays the new-shape cost described under Method, which inflates `en_med` on the Radeon (1032 ms).
WER is 0.000 on every fixture and every device.

The two RTX columns are separate passes of the same device, minutes apart, and they disagree by up to
5x on the same file (`en_med` 122 vs 695 ms). That spread is the machine load described above, not a
difference between Auto and the key. For a steadier read of the 8 s case, `en_med` was run 20 more times on
Auto (RTX):

| `en_med` on the RTX 5070 | Runs | Median (ms) | Min (ms) | 90th percentile (ms) |
|---|---:|---:|---:|---:|
| 20-run pass | 20 | 175 | 101 | 502 |
| all three RTX passes pooled | 30 | 193 | 92 | 695 |

Raw 20-run times for `en_med` (ms): 116 110 155 168 181 460 143 166 592 277 364 322 181 297 113 335 109
502 140 101. For `en_short` on the same pass: median 99 ms, min 60 ms.

## Decision

**Task 3 (prefer the discrete GPU under Auto): needed.** Auto did pick the RTX 5070 here, but by the
owner's preference the NVIDIA dGPU is the required device whenever it is present, and the Auto choice
is made inside transcribe.cpp where we cannot see why it picked it. This run shows one machine in one
power state. Task 3 should make the choice explicit: when a discrete NVIDIA GPU is listed, use its key
as the default, and leave Auto as the fallback. It costs little, and it protects the case where
Windows or the driver reorders devices, a hybrid-graphics setup lists the Radeon first, or the app
runs on battery and a different device wins. Record in the Task 3 work what Auto does on a battery run,
which this task did not test.

**Task 5 tail-decode budget.** Decoding an 8 s tail (`en_med`, 7.51 s) on the RTX takes about 100 to
200 ms typically (median 122 to 193 ms, min 92 ms) and up to about 700 ms (90th percentile) under
the heavy load seen here. Against the 600 ms preview refresh target that leaves roughly 400 ms
of slack on a typical run and none on a bad one. Budget the tail decode at **at most 200 ms typical,
and skip or coalesce a preview tick when the previous one is still running** so a slow decode
(under load, or a GPU shared with a game) never queues. A 25 s window (`en_long`) is not safe for a
preview refresh: medians of 828 to 2501 ms, with a one-time first run of over 20 s. Keep the
preview tail at about 8 s or less.

**Release to text at most 250 ms p50 for 5 to 10 s utterances: looks achievable on a quiet machine, not
shown under load.** Decode alone is about 100 to 200 ms for 7.5 to 8.6 s of audio on the RTX
(`es_med` 8.58 s: 151 ms and 363 ms in two passes). That leaves only about 50 to 150 ms for
everything after the key release (final audio flush, VAD, cleanup, paste), so the target holds
only if the preview has already decoded most of the utterance and the final pass is a short tail.
A full decode at release is marginal. Under the load measured here the p50 across passes
(193 ms for 7.5 s) is inside 250 ms on its own but leaves no margin for the rest of the pipeline.
This needs re-measuring end to end in Task 5 on a quiet machine.

## Limitations

- The machine was loaded by other work during every measurement, so absolute numbers are noisy.
  Re-run on an idle machine before quoting a latency to users.
- Radeon and CPU rows are single runs on two or fewer fixtures, as agreed, to spare the machine.
- Only AC power and the Balanced plan were tested. Battery and other plans were not.
- Fixtures are synthetic Kokoro speech, so WER is not representative of a real microphone. English is
  the optimization target; the two Spanish fixtures are a sanity check.
- Decode only: audio capture, resampling, VAD, post-processing and paste are not measured.
