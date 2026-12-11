# Speech-to-text benchmark

Goal: know how fast Parakeet TDT 0.6B v3 decodes on this laptop, which device Auto picks, and what that
means for Task 3 (prefer the discrete GPU) and Task 5 (live preview tail decode). Spec targets: preview
refresh at most about 600 ms, and release to text at most 250 ms p50 for 5 to 10 s utterances.

**Result: Auto picks the NVIDIA RTX 5070 Laptop GPU (`Vulkan1`), not the Radeon 860M. An 8 s utterance
(`en_med`, 7.51 s) decodes in about 100 to 200 ms on the RTX in the least-loaded runs (pooled over all 30
runs of the three passes: median 193 ms, minimum 92 ms, 90th percentile about 700 ms; the machine was under other load throughout
and no idle-machine run exists). WER is 0.000 on all five fixtures on every device. The Radeon and the CPU were measured once
per file on the same loaded machine; those single runs are in the same range as the noisy RTX passes (the
Radeon was faster than one of the two RTX passes on `en_short`, `en_long` and `es_med` in the table below), so this data does not
show the RTX to be faster than the Radeon. The choice of the RTX rests on the owner's preference for the
NVIDIA dGPU and on the 8 GB dedicated memory, not on this table. The cost of a decode is about 10 ms per
second of audio plus a one-off first decode per process (see "First-run cost").**

## Method

- Tool: [`src-tauri/examples/bench_stt.rs`](../../src-tauri/examples/bench_stt.rs). It loads the model with
  `transcribe_cpp` directly, the way the engine worker does (`engine_supervisor/worker.rs`:
  `init_backends_default`, `Model::load_with(ModelOptions { backend, device })`, `Session::run` with
  `RunOptions::default()`; see the caveat in the next bullet). Device choices match the app: `auto` is `Backend::Auto` with no device,
  `cpu` is `Backend::Cpu`, a GPU key is `Backend::Auto` plus that exact device (what the app does for a
  saved GPU choice). It prints the bound device and backend after loading.
- Timed region: `Session::run` only, on the whole clip. **Caveat:** the bench calls batch `session.run`
  with `RunOptions::default()`. The app passes its own run options (language, task, custom-word vocabulary;
  `transcription.rs` around lines 1194-1219 and 1376), so its numbers can differ, and live preview may use
  the stream path (`start_stream`) instead of batch runs, which this bench does not exercise. The app
  runs the whole clip in one batch call for these lengths (its chunking only cuts audio over 40 s).
  Audio is already 16 kHz mono f32, so resampling, VAD and paste are not in the numbers.
- Runs: one untimed warm-up on the first file, then each file is decoded `--runs` times (5 unless noted)
  and the **median** is reported. Some first timed runs were very slow (917 ms for `en_med`, 22010 ms for
  `en_long`) and the median hides them; they were first thought to be a cost per new input length, which
  the `--vary` measurement below did not reproduce (see "First-run cost").
- WER: word-level edit distance over reference word count, after lowercasing and replacing everything
  except letters, digits and apostrophes with spaces. The reference `.txt` is trimmed first (CRLF).
- Fixtures: [`scripts/make_fixtures.ps1`](../../scripts/make_fixtures.ps1) (Kokoro synthesis, git-ignored
  WAVs). `en_short` 3.25 s, `en_med` 7.51 s, `en_long` 24.63 s, `es_short` 3.48 s, `es_med` 8.58 s.
  Synthetic speech is clean, so WER here is a sanity check, not an accuracy claim.
- Model: Parakeet TDT 0.6B v3 Q8_0, `handy-computer/parakeet-tdt-0.6b-v3-gguf` at the catalog's pinned
  revision `85ac09ea12fc4b1112fa76810059364bc6adc9de`, 739508576 bytes, SHA-256
  `5859f77944efcd8eafa23a6350731960b2b55b2203df51f319665c807d802cc7`. Downloaded once from
  `https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf/resolve/85ac09ea12fc4b1112fa76810059364bc6adc9de/parakeet-tdt-0.6b-v3-Q8_0.gguf`
  into the git-ignored `.bench/models/`. Size and hash were verified by hand with `sha256sum` after the
  download. `--sha256` is opt-in, and only the first Auto pass used it; the other passes loaded the
  same file without re-checking.
- Commands. The exe was built with `cargo build --release --example bench_stt` in `src-tauri/` and run from
  the repo root as `src-tauri/target/release/examples/bench_stt.exe`, with the model at
  `.bench/models/parakeet-tdt-0.6b-v3-Q8_0.gguf` and the WAVs in `src-tauri/tests/fixtures/speech/`:

```text
bench_stt --list-devices
bench_stt --model <gguf> --sha256 <hex> --device auto <5 wavs>
bench_stt --model <gguf> --device "<key>" [--runs N] <wavs>
bench_stt --model <gguf> --device cpu --runs 1 en_med.wav es_med.wav
bench_stt --model <gguf> --device "<rtx key>" --vary en_long.wav
```

Raw outputs of every pass, including each run's `runs_ms`, are committed in
[`stt-results/`](stt-results/): `devices.txt`, `auto-rtx-5runs.txt`, `rtx-key-5runs.txt`,
`auto-rtx-20runs.txt`, `radeon-1run.txt`, `cpu-1run.txt`, `vary-rtx-process1.txt` and
`vary-rtx-process2.txt`.

## Environment

- Windows 11 Pro, AMD Ryzen AI 7 350 (8 cores, 16 threads), 31 GB RAM, on AC power.
- Windows power plan: Balanced (`powercfg /getactivescheme`: 381b4222-f694-41f0-9685-ff5bb260df2e).
- GPUs: NVIDIA GeForce RTX 5070 Laptop GPU (8 GB, driver 610.91) and AMD Radeon 860M iGPU (shared
  memory, driver 32.0.22042.47005).
- Build: release profile (`lto = true`, `codegen-units = 1`), transcribe-cpp 0.5.0 with the Vulkan
  backend and dynamic CPU variants, as the app ships it.
- **The machine was not idle.** The owner was using it and other processes (a Python job among them) were
  loading the CPU while these runs were taken. That is why individual runs vary from about 60 to over
  1400 ms for the same file. Read medians as "typical under this load" and minimums as "the least-loaded runs we got"; no run was
  taken on an idle machine.
- **"Auto" in this document means the library's Auto** (`Backend::Auto` with no device), measured before
  commit 0374309. It is not the app's new explicit discrete-GPU pick, which was not benchmarked
  separately (it binds the same RTX, `Vulkan1`).

### Devices (`--list-devices`)

| Index | Kind   | Type | Name                               |            Memory | Key                              |
| ----: | ------ | ---- | ---------------------------------- | ----------------: | -------------------------------- |
|     0 | vulkan | iGPU | AMD Radeon (TM) 860M Graphics      | 16394 MB (shared) | `["vulkan","name","Vulkan0"]`    |
|     1 | vulkan | GPU  | NVIDIA GeForce RTX 5070 Laptop GPU |           7891 MB | `["vulkan","id","0000:04:00.0"]` |
|     2 | cpu    | CPU  | AMD Ryzen AI 7 350 w/ Radeon 860M  |          31764 MB | `["cpu","name","CPU"]`           |

**Does Auto pick the RTX 5070 or the Radeon 860M? Auto picks the RTX 5070.** The load line for
`--device auto` reads `bound NVIDIA GeForce RTX 5070 Laptop GPU [Vulkan1]`. This was observed on every
Auto run in this session on AC power with the Balanced plan. It is one machine, one power state and
one driver set, so it is not proof that Auto always picks the dGPU (see Decision).

## Results

Median decode time in ms. Each run's time is in [`stt-results/`](stt-results/) (the `runs_ms` lines),
and the per-run times of the 5-run passes are repeated here. Audio length in seconds.

| Fixture  | Audio (s) | Auto = RTX 5070, 5 runs | RTX 5070 by key, 5 runs | Radeon 860M, 1 run | CPU, 1 run |
| -------- | --------: | ----------------------: | ----------------------: | -----------------: | ---------: |
| en_short |      3.25 |                      71 |                     488 |                125 |    not run |
| en_med   |      7.51 |                     122 |                     695 |               1032 |        850 |
| en_long  |     24.63 |                    2501 |                     828 |                754 |    not run |
| es_short |      3.48 |                     147 |                      70 |                120 |    not run |
| es_med   |      8.58 |                     151 |                     363 |                294 |        566 |

The Radeon and CPU columns are **single runs** (no median), so they are indicative only; a single
run on a loaded machine can be off by several times (the same fixture on the RTX ranged from 60 to
1415 ms). WER is 0.000 on every fixture and every device. The 1-run columns cannot rank the devices, and
on these numbers the Radeon is not clearly slower than the RTX.

Per-run times (ms) of the 5-run passes:

| Fixture  | Auto = RTX 5070          | RTX 5070 by key       |
| -------- | ------------------------ | --------------------- |
| en_short | 69 68 71 113 157         | 841 487 593 302 488   |
| en_med   | 917 205 98 92 122        | 687 695 1415 1166 283 |
| en_long  | 22010 1236 998 5287 2501 | 2591 3268 647 828 309 |
| es_short | 210 147 75 171 121       | 73 73 62 70 60        |
| es_med   | 156 133 151 138 196      | 165 186 363 391 661   |

The two RTX columns are separate passes of the same device, minutes apart, and they disagree by up to
5x on the same file (`en_med` 122 vs 695 ms). That spread is the machine load described above, not a
difference between Auto and the key. For a steadier read of the 8 s case, `en_med` was run 20 more times on
Auto (RTX):

| `en_med` on the RTX 5070    | Runs | Median (ms) | Min (ms) | 90th percentile (ms) |
| --------------------------- | ---: | ----------: | -------: | -------------------: |
| 20-run pass                 |   20 |         175 |      101 |                  502 |
| all three RTX passes pooled |   30 |         193 |       92 |                  695 |

Raw 20-run times for `en_med` (ms): 116 110 155 168 181 460 143 166 592 277 364 322 181 297 113 335 109
502 140 101. For `en_short` on the same pass: median 99 ms, min 60 ms.

### First-run cost (`--vary`)

Some first runs were very slow (`en_med` 917 ms, `en_long` 22010 ms), and the `en_med` and `en_long`
medians above are also much higher than the same lengths in the table below. To find out whether
that is a cost per new input length, per longer-than-seen length, or a one-off per process, `--vary` was
run on the RTX (by key) in two separate processes. After one warm-up on the first 2 s of `en_long`, it
decodes prefixes of `en_long.wav` once each: 2, 5, 8, 11, 14, 17, 20 and 24.0 s in increasing order, the
same eight lengths again in a fixed shuffled order (exact repeats of the identical prefixes), and eight
lengths with a different exact size (the same lengths plus 37 ms, shuffled). The increasing pass is the
first sight of each length except 2 s, which repeats the warm-up audio; the shuffled pass repeats the
identical prefixes of the increasing pass; the offset pass uses different exact lengths (37 ms away
from the earlier ones). Decode time in ms (full output in `stt-results/vary-rtx-process1.txt` and
`vary-rtx-process2.txt`):

| Audio (s; the last row is 24.0 s, not the clip's full 24.63 s) | Increasing, process 1 | Increasing, process 2 | Shuffled (repeat), 1 / 2 | Unseen length, 1 / 2 |
| -------------------------------------------------------------: | --------------------: | --------------------: | -----------------------: | -------------------: |
|                                                              2 |                    55 |                    51 |                  66 / 69 |             127 / 71 |
|                                                              5 |                   106 |                   101 |                  84 / 80 |              91 / 79 |
|                                                              8 |                   178 |                   113 |                121 / 119 |            111 / 113 |
|                                                             11 |                   260 |                   134 |                139 / 140 |            162 / 144 |
|                                                             14 |                   164 |                   146 |                157 / 161 |            167 / 159 |
|                                                             17 |                   189 |                   186 |                183 / 185 |            199 / 209 |
|                                                             20 |                   216 |                   240 |                229 / 213 |            218 / 210 |
|                                                             24 |                   278 |                   252 |                263 / 249 |            254 / 235 |

The warm-up decode (2 s) took 2458 ms in process 1 and 107 ms in process 2.

**Answer (n = 2 processes): the result that is consistent in both processes is a one-off cost on the first decode of a process, about
2.5 s in process 1 and 0.1 s in process 2. There is no consistent per-shape cost.** Process 2 shows none:
its increasing pass (each length decoded for the first time) is within a few tens of ms of the repeat and
the offset-length passes. Process 1 shows an unexplained bump of about 50 to 120 ms at 8 and 11 s on first
sight (178 and 260 ms, against 121 and 139 ms for the repeats and 111 and 162 ms at the offset lengths);
two processes cannot tell whether that is a small per-shape effect or noise. Decode time is otherwise
smooth and roughly linear at about 9 to 10 ms per second of audio (about 50 ms at 2 s, about 110 to 180
ms at 8 s, about 250 to 280 ms at 24 s).

The one-off explanation does **not** account for the slow 5-run results. The `en_long` runs in the 5-run
passes (medians 828 to 2501 ms; individual runs from 309 to 22010 ms) and the slow first runs of `en_med`
were, in many cases, much slower than anything `--vary` produced for the same lengths, and a one-off per process cannot
produce slow runs in the middle of a pass. Their cause stays unexplained; load from the busy machine is
suspected but was not measured during either set of runs. The first-decode cost itself looks like GPU
pipeline setup or the driver's shader cache (2458 ms once, 107 ms the next process) and was not
investigated further.

Consequence for the app, with only 2 processes measured: warm the model up once after load (decode a
short silent or speech clip when the model finishes loading), so the user's first dictation or the first
preview tick does not pay up to about 2.5 s; that conclusion is consistent in both processes. Length bucketing or padding looks
unnecessary, because process 2 shows no per-length cost and process 1's bump is at most about 120 ms, but
that is a weaker conclusion: if Task 5 sees unexplained latency on the first tail of a new length,
check it with more processes before adding bucketing.

Done in the engine worker (`engine_supervisor/warm_up.rs`): after answering a load, the worker decodes
1 s of very quiet noise once with default run options and logs `stt warm-up: <ms> ms on <device>`. The
`Loaded` reply is not delayed, and a request that arrives during the warm-up waits in the worker's input
queue. It runs on every backend, CPU included (not measured there, cheap). One on-device check, debug
build, loaded machine, RTX 5070: warm-up 3330 ms, then the first real decode of `en_med` (7.5 s of
audio) 209 ms, after waiting 8 s so the warm-up had finished. A request sent immediately after the load
still waits for the rest of the warm-up. The warm-up covers batch `session.run`; the stream path
(`start_stream`) was not checked.

## Decision

**Task 3 (prefer the discrete GPU under Auto): needed.** Auto did pick the RTX 5070 here, but by the
owner's preference the NVIDIA dGPU is the required device whenever it is present, and the Auto choice
is made inside transcribe.cpp where we cannot see why it picked it. This run shows one machine in one
power state. Task 3 should make the choice explicit: when a discrete NVIDIA GPU is listed, use its key
as the default, and leave Auto as the fallback. It costs little, and it protects the case where
Windows or the driver reorders devices, a hybrid-graphics setup lists the Radeon first, or the app
runs on battery and a different device wins. Record in the Task 3 work what Auto does on a battery run,
which this task did not test.

Since commit 0374309, Auto no longer relies on the library's pick. With the setting on Auto, the app
loads on the discrete GPU with the most memory (here the RTX 5070, `Vulkan1`) and logs `preferring
discrete GPU <name> [<key>]`. With no discrete GPU, or on a GPU-disabled host, upstream Auto behaviour
stands. An explicit CPU or GPU choice always wins.

**Task 5 tail-decode budget.** Decoding an 8 s tail (`en_med`, 7.51 s) on the RTX takes about 100 to
200 ms typically (median 122 to 193 ms in the 5-run passes and the 30-run pool, min 92 ms; 113 to 178
ms in the `--vary` passes) and up to about 700 ms (90th percentile) under the heavy load seen here. Against the 600 ms preview refresh target that leaves roughly 400 ms
of slack on a typical run and none on a bad one. Budget the tail decode at **at most 200 ms typical,
and skip or coalesce a preview tick when the previous one is still running** so a slow decode
(under load, or a GPU shared with a game) never queues. Decode time grows with audio length at about 10
ms per second, so a 24 s window (`en_long` prefix) costs about 250 to 280 ms in the `--vary` passes, but its
5-run medians in the table were 828 to 2501 ms under load; that leaves little room in a 600 ms
refresh, so keep the preview tail at about 8 s or less. Warm the model up once after load (see
"First-run cost"), because the first decode in a process took up to about 2.5 s. This bench decodes
with batch `session.run`; if live preview uses the stream path, re-measure it there.

**Release to text at most 250 ms p50 for 5 to 10 s utterances: looks plausible when the machine is
lightly loaded, not shown under load, and not measured on an idle machine.** Decode alone is about 100 to 200 ms for 7.5 to 8.6 s of audio on the RTX
(`es_med` 8.58 s: 151 ms and 363 ms in two passes). That leaves only about 50 to 150 ms for
everything after the key release (final audio flush, VAD, cleanup, paste), so the target holds
only if the preview has already decoded most of the utterance and the final pass is a short tail.
A full decode at release is marginal. Under the load present during the runs (not measured) the p50 across passes
(193 ms for 7.5 s) is inside 250 ms on its own but leaves no margin for the rest of the pipeline.
These numbers come from back-to-back decodes on a GPU with no other work from this app. The 5-run and
20-run passes decode identical input repeatedly, and so does the shuffled `--vary` pass (it repeats the
identical prefixes of the increasing pass); only the increasing pass (first sight of each length except
2 s) and the offset-length pass use lengths not decoded before in the process. They use the default run
options, so treat this verdict as a plausibility check. It needs re-measuring end to end in Task 5 on an idle
machine, through the app's real run options and its stream path.

## Limitations

- The machine was loaded by other work during every measurement, so absolute numbers are noisy.
  Re-run on an idle machine before quoting a latency to users.
- Radeon and CPU rows are single runs on two or fewer fixtures, as agreed, to spare the machine.
- The cause of the slow runs in the 5-run passes (including the `en_long` medians of 828 to 2501 ms) was
  not isolated. `--vary` ran in only 2 processes, shows no consistent per-length cost, and its one-off
  warm-up does not explain those slow runs.
- Only AC power and the Balanced plan were tested. Battery and other plans were not.
- Fixtures are synthetic Kokoro speech, so WER is not representative of a real microphone. English is
  the optimization target; the two Spanish fixtures are a sanity check.
- Decode only: audio capture, resampling, VAD, post-processing and paste are not measured.

## CPU threads (the occasional slow decodes)

Now and then a decode in the app took 10 to 60 times its usual time (a 15 s clip once took 13 s, then 6
s; see [voice-notes.md](voice-notes.md)), and the 5-run passes above had slow runs nobody explained.
On 2026-12-11 the causes that fit were measured one at a time with `bench_stt --each` (every run
printed as it ends, with its time) on the RTX 5070, `en_long.wav` (24.6 s) and `es_med.wav` (8.6 s),
while the app ran as usual beside it:

| Tried                                                                                                    | Decode of `en_long`, median (worst)                  | Cause?  |
| -------------------------------------------------------------------------------------------------------- | ---------------------------------------------------- | ------- |
| Idle                                                                                                     | 205 to 225 ms (about 300)                            | -       |
| GPU memory filled: the description model, then a 4B model, loaded beside the app's (7.6 of 8 GB at most) | 224 and 229 ms (about 2 s once, while a model loads) | no      |
| The description model on the same GPU reading 3,400-token prompts back to back, then generating          | 262 and 278 ms (540)                                 | no      |
| A 100-term vocabulary (`--vocab`, the boost's cap in the app)                                            | 213 to 230 ms, against 220 to 287 without            | no      |
| Windows power throttling (EcoQoS) switched on for the process                                            | 204 ms (255)                                         | no      |
| A build at below-normal priority, 6 jobs                                                                 | 223 ms (317)                                         | barely  |
| Every core busy with a normal-priority loop (16)                                                         | 634 ms (3351)                                        | **yes** |

transcribe.cpp gives a session every logical core as CPU threads unless told otherwise (16 here). On a
GPU only a few small operations of each decoding step run on the CPU, and the threads that share them
wait for each other at every step, so one thread the system doesn't schedule holds up the whole step.
`--threads N` (`SessionOptions::n_threads`), 20 runs each, idle and with every core busy:

| CPU threads     | Idle, `en_long` / `es_med` | Every core busy, median (worst), `en_long` | `es_med`     |
| --------------- | -------------------------- | ------------------------------------------ | ------------ |
| every core (16) | 200 / 94 ms                | 819 (1127) ms                              | 384 (826) ms |
| 8               | 199 / 94 ms                | 704 (1273) ms                              | 358 (775) ms |
| 4               | 188 / 91 ms                | 373 (521) ms                               | 188 (290) ms |
| 2               | 189 / 93 ms                | 282 (329) ms                               | 149 (153) ms |
| 1               | 206 / 100 ms               | 300 (324) ms                               | 145 (150) ms |

**Decision:** a session whose model is on a GPU gets 2 CPU threads
(`engine_supervisor/threads.rs`); on the CPU it keeps the library's default, since there the threads
do the decoding. Two threads cost nothing idle and keep a busy machine's decodes within about 1.5
times their idle time, where every core gave 4 times with long tails. The app's own extremes (13 s)
were not reproduced on demand; they happened while builds and other models kept the CPU busy, and
this is the one cause the measurements found. Raising the worker's priority was not tried.
Raw outputs: `.bench/vram/` on the measuring machine (not committed; they are run timings only).

## Live preview

Task 5's preview for Parakeet v3 (`src-tauri/src/managers/transcription/preview.rs`), measured end to end
on the RTX 5070 (`Vulkan1`, picked as the app's Auto picks it). Spec targets: preview refresh at most
about 600 ms, release to text at most 250 ms p50 for 5 to 10 s utterances.

**Result: refresh p50 500 to 544 ms (max 603 to 700 ms) at 8, 25 and 40 s. Release to final text, before
paste: 128 ms p50 for an 8 s utterance (max 218 ms), 339 ms at 25 s, 545 ms at 40 s. Tail decodes stay
at 87 to 126 ms p50 (max 288 ms) whatever the length, because the preview tail is capped. At release the
remaining cost is the decode of the whole recording, which the final text needs.**

### How the preview works

Below 45 s nothing is cut into chunks. Without a cap, every tick would decode the whole utterance so far,
and the decode would grow past the ~8 s budget in the Decision section. The preview therefore keeps its
own cut, used for display only (LocalAgreement-2). Once the tail after the cut passes 8 s, it is cut at
a pause of at least 200 ms between two words that two decodes in a row agree on. The text before the cut
is shown as settled (solid). Later decodes start at the cut, and their text is shown as tentative
(dimmed). With no pause by 12 s, the tail keeps only its last 8 s. The next decode starts 400 ms after
the last one finished, and audio frames queued behind a decode are fed as one. No decode starts once the
recording is released: the release closes the stream route before it queues the finalize, and the tick
checks the route. The final text is always
the decode of the whole recording at release (upstream's `ChunkedDecode::finish`).

### Method

The ignored test `live_preview_on_device` in `preview.rs`:

- loads the model in the real engine worker and warms it up with one 1 s decode, as the app does;
- for each run, feeds the audio at real-time pace in 30 ms frames, from a feeder thread over the stream
  worker's command channel, through the worker's own frame merging (`coalesce_feeds`);
- runs the real `Chunker` and the same `ChunkPreview::step` that the app's tick runs;
- releases with the same `Finalize` command, then decodes the last chunk as `ChunkedDecode::finish` does.

"Release" is the moment the last frame is sent. Paste and post-processing are not included, and the
decodes use default run options. Every emit is printed with its time (raw logs are not kept in the
repo). Run `n` starts with `(n - 1) * 50` ms of silence, so the release lands at a different point of
the preview cycle each run. The 40 s input is `en_long` + `en_med` + `en_med` (40.26 s), joined with
0.3 s of silence.

```text
HANDY_TRANSCRIBE_WORKER_EXE=target/debug/handy HANDY_TEST_MODEL=.bench/models/parakeet-tdt-0.6b-v3-Q8_0.gguf
HANDY_TEST_WAV="tests/fixtures/speech/en_long.wav;tests/fixtures/speech/en_med.wav;tests/fixtures/speech/en_med.wav"
HANDY_PREVIEW_RUNS=10 cargo test --lib live_preview_on_device -- --ignored --nocapture
```

Debug test build and debug worker exe (the GGML libraries are the same prebuilt DLLs either way), AC
power, BelowNormal priority. The laptop was idle, and no power events were logged during the passes.

### Results

Times in ms, 10 runs per input. "Release wait" is how long the release waited for a running tail decode;
"final decode" is the decode of the recording at release.

| Input   | Audio (s) | Refresh p50 / p90 / max | Tail decode p50 / max | Longest tail (s) | Release wait p50 / max | Final decode p50 / max | Release to final text p50 / max |
| ------- | --------: | ----------------------: | --------------------: | ---------------: | ---------------------: | ---------------------: | ------------------------------: |
| en_med  |      7.51 |         500 / 565 / 603 |              83 / 192 |              7.6 |                  0 / 0 |              128 / 218 |                   **128** / 218 |
| en_long |     24.63 |         541 / 606 / 686 |             121 / 277 |             12.6 |               11 / 176 |              238 / 438 |                   **339** / 533 |
| 40 s    |     40.26 |         544 / 607 / 700 |             126 / 288 |             12.6 |                 0 / 64 |              545 / 652 |                   **545** / 652 |

Release to final text per run:

- `en_med`: 101 97 94 128 146 103 148 218 106 153
- `en_long`: 249 229 298 533 339 225 438 235 417 359
- 40 s: 631 551 540 601 545 390 455 391 389 652

### What it shows

- **Refresh.** Each refresh is the 400 ms interval plus a tail decode, about 510 ms at 8 s and about
  540 ms at 25 and 40 s. The max stays at 700 ms or below, and there were no multi-second stalls on the
  idle machine. The cap holds the tail between 8 and 12.6 s, and every decode still starts from all the
  audio received so far.
- **Release wait.** A release that lands during a tail decode waits for it. That decode is now at most
  one capped tail, up to 176 ms here (`en_long`). A release that lands between ticks no longer starts
  one. The `en_med` row was re-measured after that change: no run waited, against one run waiting 24 ms
  in the pass before it (release to text then p50 116 ms, max 172 ms). The rest of that row's spread is
  the final decode itself (94 to 218 ms).
- **Release to text.** Within the 250 ms target for an 8 s utterance (128 ms p50). For longer
  dictations it is the final decode of the whole recording: about 240 ms at 25 s and 545 ms at 40 s
  (roughly 13 ms per second of audio). The preview does not shorten that decode, because the final text
  never uses it.
- **Stream path.** Not used: Parakeet v3 doesn't stream, so every preview decode is a batch run
  (`Request::Run`, `session.run`), the path the warm-up covers. The first preview text appeared
  540 to 590 ms after the start in every run.

### Before the fixes

The first measurement, before the fixes:

- timed the interval from the start of each decode;
- ran a tick after every frame;
- had no cap on the tail.

Results:

- `en_med`: refresh p50 518 ms, release to text p50 178 ms.
- `en_long` (24.6 s): refresh p50 520 ms; tail decodes grew to 400 to 500 ms; release to text p50 597 ms,
  max 2304 ms.

In two `en_long` runs a slow decode left a backlog. Once a decode took longer than the interval, the next
queued frame started another at once, so the worker took in about one frame of audio per decode. The
release then waited behind the queue (1924 ms in one run). That machine was in use, and one pass was
lost to Modern Standby.

## On-device results (session 1)

2026-12-03, debug build at f27f075, RTX 5070 laptop. The workstation was locked for the whole session, and the built-in mic array's Realtek APO cancels the laptop's own speaker output. So the hotkey and paste checks and the acoustic loopback could not run: T4-7 and T5-2 are **not measured** (details in `.superpowers/sdd/2026-12-02-local-voice-v1/ondevice-1-report.md`). What the logs did give, with dictation driven by `--toggle-transcription`:

- **T4-7 (first-word clipping): not measured.** The risk is visible: opening the mic (`Recording request accepted in`) took 748 / 143 / 640 / 198 / 629 / 630 ms over 6 starts (p50 about 630 ms). The rest of the start path takes about 1 to 2 ms. Speech in the first ~0.6 s after the key press is likely lost on this mic.
- **T5-2 (release to paste): not measured.** Partial stop path: stop to samples 48 to 53 ms, final decode 146 to 147 ms for 1.9 to 3.6 s of audio. The live log has no per-emit lines and only 1 s timestamps, so preview refresh intervals need the overlay recorder in `scripts/ondevice/cdp.ps1`.
- Warm-up after load: 49 ms on the RTX 5070. Model load during the first take: 1182 ms.
