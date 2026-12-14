# Voice notes benchmark

Goal: know whether Parakeet TDT 0.6B v3 hears speech as well from a WhatsApp-style voice note (mono Ogg
Opus, about 20 kbit/s) as from the same speech as WAV, and how long a 2-minute note takes from file to
text. Gate (voice-notes plan, Task 9): **Opus WER at most 1.0 point above WAV WER, per language.**

**Result: the gate fails for Spanish and passes for English.** English: WAV 11.17%, Opus 11.24%
(+0.07). Spanish: WAV 11.91%, Opus 13.06% (**+1.15**, gate +1.0). The Spanish difference is 10 word
errors in 873 words. The gate is kept and the miss is recorded as it is. There is no decoder-side lever:
the loss is in the codec of WhatsApp's own file, and a higher bit rate in this bench would say nothing
about the app. A 2-minute note (123.6 s) costs, warm, about 0.2 s to decode (optimised build), 0.17 s
to cut at pauses with Silero and 1.1 to 2.1 s to transcribe on a quiet machine (see "Timings").

**In the app, the plan's timing gate is missed.** In a release build, the first long note after start
(123.6 s of audio) took about 4 s from landing in Downloads to text, against the gate of at most 2 s.
See "Release build and live tests".

## Method

- Test: [`src-tauri/src/voice_notes/bench.rs`](../../src-tauri/src/voice_notes/bench.rs),
  `voice_note_accuracy_on_device` (ignored; it needs the clips and the GPU), with the timing and Silero
  tests described below. It reuses the vocabulary
  bench's model loader, WAV reader, manifest and word normalisation
  ([`vocabulary/bench.rs`](../../src-tauri/src/vocabulary/bench.rs), made `pub(crate)`), so the model
  loads the way `bench_stt` does: `Backend::Auto` plus the NVIDIA GPU, no fallback to another device.
- Clips: the English and Spanish clips of the vocabulary fixtures
  ([`scripts/vocab_fixtures.json`](../../scripts/vocab_fixtures.json), Kokoro speech, 16 kHz mono WAV) of
  the halves `tune` and `gate` (which together are the vocabulary bench's `dev` set) and `holdout2`:
  309 clips, 2,252 reference words, 1,003 s of speech (188 English and 121 Spanish). The manifest
  has no half named `dev`, it is the two halves `tune` and `gate`; `holdout` is not used. The clips are
  synthetic speech, so absolute WER is not a claim about real voices: the point is the difference.
- Opus files: [`scripts/make_voice_note_fixtures.py`](../../scripts/make_voice_note_fixtures.py), in
  `.bench/voicenotes/` (git-ignored). 16 kHz to 48 kHz by band-limited upsampling (the spectrum zero-padded
  to 3 times the length and transformed back with numpy's FFT, which is exact for a 16 kHz signal and
  adds no aliasing), then libsndfile 1.2.2's libopus encoder through `soundfile` with
  `format='OGG', subtype='OPUS', compression_level=0.95`, mono. That level gives **20.6 kbit/s on
  average over the 309 files** (the script prints it and refuses a value outside 18 to 24 kbit/s; the
  file size counts the Ogg headers, which weigh on 3-second clips). Levels tried on 10 clips:
  0.90 gave 31.7, 0.94 gave 22.7, 0.96 gave 18.5 kbit/s.
- Decoding: upstream's `decode_audio_file` (symphonia's Ogg demuxer, libopus, rubato to 16 kHz), the
  decoder the voice-notes feature uses.
- Transcription: `Session::run` on the whole clip, no vocabulary, once from the WAV and once from the
  decoded Opus, in the same session, after one throwaway transcription. WER is the vocabulary bench's:
  word-level edit distance over the reference word count, after lowercasing and keeping letters,
  digits and apostrophes, summed over a language's clips (not averaged per clip).
- Gate: per language, Opus WER minus WAV WER at most 1.0 percentage point. The test prints everything,
  then asserts.
- Timings, in their own test (`voice_note_timing_on_device`). Model load: the first `load_model` in
  the process, cold in the sense that this process has not loaded a model before (backends, device and
  file included). Warm: after one throwaway transcription of a short clip, and after one throwaway run of
  the whole note. The 2-minute note, `.bench/voicenotes/long_2min.ogg`, is built by the script from the
  clips in manifest order with 0.6 s of silence between them (123.6 s, 17.4 kbit/s). Each run is decode,
  cut at pauses (`Chunker`, as the app's file jobs do for audio over 40 s) and transcription of each
  chunk in turn; the throwaway run is printed apart and three runs follow. The figure is the median of
  each stage over those three, and the "total" is the **sum of the per-stage medians**, not the median
  of the run totals. Silero is the app's detector, but it registers transcribe.cpp's CPU backends and the
  model's GPU registration already took this process's one go (the app keeps them in two processes), so
  the timing test cuts with Earshot (not counted) and Silero is timed on its own in
  `voice_note_silero_cuts_on_device` (no model loaded). Both tests assert that the note was cut into
  more than one chunk: `Chunker` falls back to one uncut chunk, silently, when its detector fails, and
  that would time the wrong thing. The cuts differ a little between detectors; the chunk count (4) does
  not.

## Environment

- Windows 11 Pro, AMD Ryzen AI 7 350, 31 GB RAM. GPU: NVIDIA GeForce RTX 5070 Laptop GPU (8 GB, driver
  610.91), Vulkan (`Vulkan1`, key `["vulkan","id","0000:04:00.0"]`), the device the test bound.
- Model: Parakeet TDT 0.6B v3 Q8_0, `handy-computer/parakeet-tdt-0.6b-v3-gguf`, 739508576 bytes,
  SHA-256 `5859f77944efcd8eafa23a6350731960b2b55b2203df51f319665c807d802cc7` (the catalog's pinned file;
  hash checked by hand). transcribe-cpp 0.5.0.
- Python: 3.13, `soundfile` 0.14.0 (libsndfile 1.2.2), `numpy` 2.5.5, pinned with hashes in
  [`scripts/requirements-voice-notes.txt`](../../scripts/requirements-voice-notes.txt).
- **The machine was not idle** (the owner's session, a dev app and other builds were running), at
  below-normal priority for the test. WER does not depend on that; times do.
- **The tests ran as debug test builds**, as `cargo test` builds them, with the default profile. That
  makes upstream's Rust decoder (`decode.rs`, symphonia, rubato) slow, so the timing test was run again
  with those crates and `handy` at `opt-level=3` through `cargo --config
profile.dev.package.<crate>.opt-level=3`. The native parts (ggml, the transcription itself) are
  optimised in both. The optimised figures are the closer ones to the shipped app, which builds with
  `lto = true`; no release build was run.
- **What the accuracy delta measures.** The WAV path is the clip as synthesised. The Opus path is that
  clip through the 16 kHz to 48 kHz FFT upsampling, the libopus encoder at 20.6 kbit/s, libopus decoding
  and rubato's 48 kHz to 16 kHz resampling. The delta is the cost of that whole round trip, not of Opus
  alone; the resampling steps were not measured apart (a WAV-only 16 to 48 to 16 kHz control was not
  run).

Command:

```text
cargo test --lib -j 6 -- --ignored --exact --nocapture voice_notes::bench::voice_note_accuracy_on_device
cargo test --lib -j 6 -- --ignored --exact --nocapture voice_notes::bench::voice_note_timing_on_device
cargo test --lib -j 6 -- --ignored --exact --nocapture voice_notes::bench::voice_note_silero_cuts_on_device
```

with `LOCAL_VOICE_MODEL` set to the GGUF. The Silero test needs its own process.

## Accuracy

WER in percent. "Changed" is clips whose Opus transcript differs from the WAV one by at least one word;
"worse" and "better" are clips with more, or fewer, word errors from Opus than from WAV.

| Language | Half     | Clips | Words | WAV WER | Opus WER | Delta | Changed | Worse | Better |
| -------- | -------- | ----: | ----: | ------: | -------: | ----: | ------: | ----: | -----: |
| en       | gate     |    52 |   385 |   10.65 |     9.87 | -0.78 |       8 |     1 |      3 |
| en       | holdout2 |    85 |   592 |   12.16 |    12.33 | +0.17 |      14 |     3 |      3 |
| en       | tune     |    51 |   402 |   10.20 |    10.95 | +0.75 |       5 |     2 |      0 |
| es       | gate     |    29 |   225 |   10.22 |     9.78 | -0.44 |       5 |     0 |      1 |
| es       | holdout2 |    64 |   440 |   12.27 |    14.77 | +2.50 |      19 |     7 |      1 |
| es       | tune     |    28 |   208 |   12.98 |    12.98 | +0.00 |       8 |     1 |      1 |
| **en**   | all      |   188 |  1379 |   11.17 |    11.24 | +0.07 |      27 |     6 |      6 |
| **es**   | all      |   121 |   873 |   11.91 |    13.06 | +1.15 |      32 |     8 |      3 |
| both     | all      |   309 |  2252 |   11.46 |    11.94 | +0.49 |      59 |    14 |      9 |

Gate (at most +1.0 point per language): **English PASS (+0.07), Spanish FAIL (+1.15).** The WER
was identical in every run of the session (decoding is deterministic).

Reading it:

- English is flat: 154 word errors from WAV, 155 from Opus, and as many clips better as worse.
- Spanish is 104 errors from WAV and 114 from Opus. The excess is in `holdout2` (54 to 65 errors); on
  the `dev` halves (`tune` and `gate`) Opus has one error fewer than WAV (50 against 49). That split
  is descriptive, not a finding: it was looked at after the result, `holdout2` Spanish is 64 clips,
  and a few clips decide it. The sign test over Spanish clips (8 worse, 3 better) is two-sided and
  counts clips, while the gate counts words, so its p of about 0.23 says only that the clip counts
  alone would not rule out chance; it does not turn the gate result into a pass.
- 59 of 309 transcripts changed in at least one word, in both directions, which is what a small
  perturbation of the audio does to a model with a 10 to 12 percent baseline error on these clips.
- Per clip, warm, GPU: transcription 52 to 60 ms median from either source (p95 up to 180 ms when the
  machine was busy). Decoding one Opus clip: 100 ms median in the debug build, 6.9 ms optimised.

## Timings

Model load, cold: 1.0 to 1.2 s (`load_model`'s own line says 0.8 to 0.9 s; the rest is backend and
device setup). First transcription after the load (throwaway, a short clip): 98 and 123 ms.

The 2-minute note (123.6 s, 4 chunks, longest 36.9 s), after one throwaway run of the whole note, in
ms. "Sum" is the sum of the two per-stage medians, cuts not included:

| Build                                | Decode, 3 runs | Transcribe, 3 runs | Median decode | Median transcribe |  Sum |
| ------------------------------------ | -------------- | ------------------ | ------------: | ----------------: | ---: |
| debug test build                     | 4219 4882 4972 | 1464 1485 1432     |          4882 |              1464 | 6346 |
| decoder crates and `handy` optimised | 341 223 192    | 2106 1519 1100     |           223 |              1519 | 1742 |

The throwaway run took 4289 ms to decode and 1320 ms to transcribe in the debug build, and 222 and
2601 ms in the optimised one.

- **Decode** is about 0.2 s when optimised and about 4.9 s in the debug build, which is the debug
  build's Rust decoder (`decode.rs`), not what the app pays. Optimising only the dependencies (symphonia,
  rubato, libopus) left it at 3.4 s in an earlier run; optimising `handy` too brought it to 0.2 to 0.3 s.
  Per clip: 100 ms median in debug, 6.9 ms optimised.
- **Cutting at pauses with Silero**: 166 ms for the note (median of three runs, 170 166 166; the
  throwaway 189), each run loading the detector as every note does. Not in the sums above.
- **Transcribe** is the 4 chunks one after the other: 1.1 to 2.1 s in the optimised run, 1.4 to 1.5 s in
  the debug one (the transcription itself is native and optimised in both; the spread is the machine's
  load, on a laptop in use).
- So a 2-minute note takes about **2 s from file to text, warm, on a quiet machine** (0.2 s decode,
  0.17 s cuts, 1.5 s transcription), with an optimised decoder. This is an order of magnitude from the
  bench, not the app: the release build measured in the app took about 4 s (next section).
- Earlier runs, on a busier machine and before the whole-note throwaway run existed (5 runs of earlier
  versions of the test), showed 1.4 to 5.5 s of transcription and three first-run outliers of 10 to
  16 s. They are anecdotal: with the whole-note throwaway the first run took 1.3 and 2.6 s, so the
  outliers are not shown to be a first-input cost, and they coincided with other builds running. Their
  logs were not kept in the repo and the committed tests do not reproduce them.

## Release build and live tests

Measured in the running app, from its log, on the same laptop, not by the bench tests. The plan's
gates (Task 10): press to Download invoked at most 500 ms; file landing to text at most 2 s for a
2-minute note; 400 idle ticks of the watcher over 5,000 files in under 100 ms.

- **Release build, the first long note after start** (123.6 s of audio, saved into Downloads): about
  4 s from landing to text. That is about 0.5 s for the file to count as complete (two looks 250 ms
  apart), 0.6 s to copy and decode it, and 2.8 s of transcription. **The ≤ 2 s gate is missed.**
- **Warm runs** of a long note in the same release build: 2.7 s and 5.6 s of transcription.
- **The engine's occasional slow decoding.** Now and then the speech model's decoding steps take 80 to
  320 ms each instead of about 1 ms. It was seen in a debug build and once in the release build, where a
  15 s clip took 13 s and then 6 s. It was not reproduced on demand, and the app's priority (normal or
  below normal) made no difference on a quiet machine. It is in the shared transcription engine, not in
  this feature. Found later (2026-12-11): the engine gave each session every core as CPU threads,
  which wait for each other at every step, so a busy CPU stalled each step; a session on a GPU now gets
  2 (see [stt.md](stt.md), "CPU threads").
- **Live picks** (the owner, WhatsApp Web in Spanish, in Chrome and Edge, Win+Alt+V): each pick saved
  the note in 0.2 to 0.6 s (the first one measured, in a debug build, in 219 ms). The slowest presses
  are over the 500 ms gate. For short notes the text was on the card about 1 to 2 s after the press.
  One press, the first after 25 minutes idle, got no answer from the browser in time and saved nothing;
  the next press worked, and a cold probe later answered in 90 ms. The pick now says "WhatsApp was
  slow. Press again." for that case and logs each stage's time.
- **The watcher's idle cost over 5,000 files was not measured.** The ignored test
  `voice_notes::watch::tests::watcher_idle_cost_with_5000_files` holds the gate, but no result of it is
  recorded.

- **Videos from Downloads** (2026-12-10, release build, test videos made with ffmpeg from the gate's clips
  and frames, copied into Downloads as `WhatsApp Video … .mp4`; landing to words timed on the card over
  the webview's debugging port):

  | video                                  | result                                                                            |
  | -------------------------------------- | --------------------------------------------------------------------------------- |
  | 4.5 s, speech                          | words 0.54 s after landing, description 1.8 s                                     |
  | 60 s, speech, a key frame every 10 s   | words 1.08 and 1.26 s, description about 4 s; frames 1.37 s, read after queueing  |
  | 60 s, speech, a key frame every second | words 1.21 s; frames 0.33 s                                                       |
  | no sound track                         | "This video has no sound", described from its frames, no History entry            |
  | silent sound track                     | the same; its entry is deleted                                                    |
  | 20 min, 12 MB                          | queued in 0.46 s, words 14 s later, frames 2.0 s meanwhile, described             |
  | 147 MB                                 | the too-big card, nothing decoded                                                 |
  | ten 5 s videos at once                 | all ten queued, transcribed and described within 15 s; 9 of 10 descriptions right |

  Before the frames were read after queueing, they held a 60 s video's words back by 1.2 to 2.5 s in a
  debug build, most of it Media Foundation decoding from the key frame before each wanted time, which a
  release build doesn't speed up. The wrong description of the ten called the siren clip's siren also
  a fire alarm, as the tagger does (Fire alarm 0.45, Siren 0.31).

## Gate

**Fails, for Spanish: Opus WER 13.06% against WAV 11.91%, +1.15 points, gate +1.0.** English passes. The
test's assertion fails, as it should. Nothing was changed to make it pass: the encoder level (20.6
kbit/s on average, inside WhatsApp's range) and the clip halves were fixed before the run, and the
clips were not filtered.

Ruling: the gate is kept and the miss is recorded as it is. There is no decoder-side lever to pull:
the loss is in the codec of WhatsApp's own file, and a higher bit rate in this bench would say nothing
about what the app receives. The live tests transcribed real voice notes in a release build (see
"Release build and live tests"), but did not measure their WER.

What this does and does not show:

- The audio is synthetic, clean speech, resampled and encoded by a library encoder at one bit rate, and
  the delta includes the resampling round trip as well as Opus (see Environment). Real voice notes
  probably carry room noise that Opus at 16 to 24 kbit/s hurts more than it hurts clean TTS; that is
  untested here.
- The Spanish miss is 10 words. The clip-level sign test (two-sided, 8 worse against 3 better, p about
  0.23) and the `holdout2` / `dev` split are descriptions of where the words fell, not findings; the
  gate is on words and is not met.

## Reproducing

1. `scripts/make_vocab_fixtures.py` (the WAV clips, `.bench/vocab/clips/`).
2. `.bench\venv-audio\Scripts\python.exe -I scripts\make_voice_note_fixtures.py` (the Opus files and
   `long_2min.ogg`, `.bench/voicenotes/`; prints the average bit rate).
3. The three `cargo test` commands above, with `LOCAL_VOICE_MODEL` set.

## Playback speed (2026-12-11)

Question: an Instagram voice message is heard in real time, so a 5-minute message keeps the user
waiting 5 minutes. If the browser played it faster, would Parakeet still hear it?

- Method: `scripts/make_speed_fixtures.py` plays the same 309 clips faster the way Chrome does (WSOLA:
  same pitch, shorter; 20 ms window, 30 ms search, as `media/filters/audio_renderer_algorithm.cc`),
  into `.bench/speed/<speed>/`. `x2.0-back` is played at 2x and then stretched back to its own length
  with the same algorithm before transcription. `voice_note_speed_on_device` transcribes each and
  scores against the manifest, as in Accuracy. "Worse" counts clips with more word errors than at 1x.
- Run: 2026-12-11, `voice_note_speed_on_device`, the environment above, with the app also running.

| Speed    | English WER | worse clips | Spanish WER | worse clips |
| -------- | ----------: | ----------: | ----------: | ----------: |
| 1x       |      11.17% |           – |      11.91% |           – |
| 1.25x    |      11.17% |          13 |      13.06% |          12 |
| 1.5x     |      12.04% |          18 |      13.75% |          15 |
| 1.75x    |      12.33% |          23 |      15.12% |          22 |
| 2x       |      14.00% |          37 |      18.44% |          39 |
| 2x, back |      12.18% |          16 |      13.17% |          13 |
| 2x, app  |      12.33% |          16 |      13.17% |          13 |

- **2x as heard costs a lot in Spanish:** 18.44% against 11.91%, 55% more word errors (English 25%
  more). Stretching it back to its length before transcribing recovers most of it: +1.0 point English,
  +1.3 Spanish, about what 1.25x costs Spanish as heard.
- The clips are synthetic speech at a calm pace. Real voice messages are often faster, so these are
  the best case: a fast speaker at 2x will lose more.
- **2x, app** (2026-12-14) is the same 2x clips stretched back by the app's own code
  (`listen/stretch.rs`, 20 ms Hann windows, 30 ms search) instead of the script: Spanish identical,
  English two words more of 1379. It takes 114 ms per clip in a debug build; five minutes heard at
  2x come back in 0.69 s in a release build (`five_minutes_take_well_under_a_second`). Telegram Web
  now plays at 2x through its speed menu and uses this (architecture, Telegram Web).
- **Not usable on Instagram today.** Instagram's web player for received voice messages has no speed
  control: its code (read 2026-12-11) has 0.5x/1x/1.5x/2x only in the Messenger player that previews
  your own recording. The received message's player has play/pause and a slider only. The app never
  injects code into a page, so this result waits for a player that offers a speed.

Reproduce: `.bench\venv\Scripts\python.exe -I scripts\make_speed_fixtures.py` (numpy and scipy), then
`cargo test --lib -j 6 -- --ignored --exact --nocapture voice_notes::bench::voice_note_speed_on_device`
with `LOCAL_VOICE_MODEL` set.

## Descriptions

What the description model gets right and how long it takes (spec section 7 gates). Two parts: the
spike that chose the model (Task 0), and the gate run through the app's own request code and a real
server (Task 18).

### The spike (2026-12-08)

Same `llama-server` as the app (b12927, Vulkan), `-ngl 99 -c 4096`, RTX 5070 Laptop with 8 GB, about
4.4 GB of it already used by the running app. Eleven clips (voice, sounds, music, silence), each
scored 0 to 2 by hand against what was in the clip (22 points), with Parakeet's words as a hint.

| Model                       | Quantisation         | Added VRAM    | 5 s clip with 3 frames | Score, sound and 3 frames | Score, sound only | Notes                                                                                               |
| --------------------------- | -------------------- | ------------- | ---------------------- | ------------------------- | ----------------- | --------------------------------------------------------------------------------------------------- |
| **Gemma 4 E4B-it** (chosen) | Q4_0, projector Q8_0 | 3.1 to 3.3 GB | 0.8 to 1.0 s           | **20/22**                 | 16/22             | Quotes the hint, never invented speech with the final prompt, always answered in the asked language |
| Gemma 4 E2B-it              | Q4_0, projector Q8_0 | 2.3 GB        | 0.45 to 0.6 s          | not scored                | 10/22             | Invents quoted speech                                                                               |
| Qwen2.5-Omni-3B             |                      |               | about 9 s              | rejected                  |                   | Pads the sound to 30 s, breaks with any system prompt                                               |
| Voxtral-Mini-3B             |                      |               |                        | rejected                  |                   | Speech only, refuses sounds                                                                         |

Findings that became rules of the request: thinking off is required (otherwise the answer is empty);
WAV in, Ogg/Opus refused; order sound, frames, text; the hint only when Parakeet produced words; the
sound-only request needs its own system prompt (otherwise the picture is invented); silence is
decided by the app (RMS below -50 dBFS), not by the model. With frames, "what is heard" leans on the
picture (a laugh with door frames became a knock); a two-step description would be more faithful to
the sound at about twice the time. The first use of the architecture compiles Vulkan pipelines for
84 to 130 s once (hence the warm-up), and when about 0.7 GB spills into shared memory the image
encode is 7 to 10 times slower (about 2.7 s instead of 0.8 to 1.0 s).

### The gate (Task 18)

This section measured revision 2's single request (the sound, the frames and one prompt); the
next section, "Two requests and sound tags", replaces its scores and timings.

`voice_notes::describe::bench::description_gate_on_device`, run once. Method: Parakeet
(`parakeet-tdt-0.6b-v3-Q8_0`) transcribes each of the twelve clips (the eleven of the spike and the
60 s limits clip), is dropped, then the real description server starts (`server::start`: health and
warm-up) and each clip goes through `request::cut_words`, `request::body` and `request::parse` as the
app does: its sound, its three JPG frames re-encoded as PNG (`frames::to_png`, 512 px), the words,
`Lang::En` and then `Lang::Es`; then once more each way without frames. The answers are written to
git-ignored files next to the clips (`.bench/describe/answers-<lang>[-noframes].txt`) for scoring.
A request's time runs from the words being ready to the parsed answer: the body (WAV, base64), the
request and the answer. Same machine and conditions as the spike (the owner's app and its cleanup
server running, so the GPU was shared).

Server start (health and warm-up): 7.9 s (Vulkan pipelines already cached by the driver).

Cold, the first request after the start and its warm-up (the 4.5 s clip with 3 frames, English):
**1,059 ms** (gate: 15 s).

Warm, milliseconds per clip, sound and 3 frames (`c12` is the 60 s limits clip, not a sticker, and
is left out of the maximum):

| Clip                  |    en |    es | en, sound only | es, sound only |
| --------------------- | ----: | ----: | -------------: | -------------: |
| c01                   | 1,040 | 1,004 |            494 |            488 |
| c02                   |   884 |   932 |            495 |            491 |
| c03                   | 1,246 | 1,352 |            593 |            556 |
| c04                   |   968 |   870 |            260 |            433 |
| c05                   |   765 |   952 |            364 |            468 |
| c06                   |   906 |   839 |            311 |            336 |
| c07                   |   737 |   869 |            390 |            483 |
| c08                   |   795 |   971 |            258 |            292 |
| c09                   |   782 |   822 |            368 |            349 |
| c10                   |   659 |   844 |            172 |            193 |
| c11                   | 1,006 |   918 |            427 |            493 |
| c12 (60 s)            | 1,102 | 1,118 |          2,163 |          2,226 |
| **Median**            |   906 |   932 |            390 |            483 |
| **Maximum, stickers** | 1,246 | 1,352 |            593 |            556 |

Gate: 3 s warm, met: every sticker with frames took at most 1.4 s, the median is about 0.9 s, and
about 0.4 s for the sound alone. The 60 s clip with frames is as fast as a short one because only its
first 30 s are sent; its sound-only request takes over 2 s. An earlier run of the same test (before
the frames were decoded with the decoder the test now uses) had one outlier, English `c02` at 4,279
ms, with every other request under 1.4 s as here; the cause was not established (the GPU shared with
the app spilling into shared memory, as in the spike, is the likely one but was not measured). It did
not repeat. At temperature 0 the two runs gave the same answers except English `c08` (applause), so
the answers are reproducible only up to the pixels of the frames.

Parakeet's words (not part of the gate): 60 to 110 ms per clip of 4 to 7 s (one 870 ms); 11 s for the
60 s clip (decoded whole here; the app's long-form path chunks it).

Scores, 0 to 2 per clip as in the spike (11 clips, 22 points; gate at least 18 of 22 with frames,
no invented quote, Spanish answers in Spanish), scored by the controller from the final run's answers:

| Clip               | en, frames | es, frames | Remark                                                                                                     |
| ------------------ | ---------: | ---------: | ---------------------------------------------------------------------------------------------------------- |
| c01                |          2 |          2 |                                                                                                            |
| c02                |          2 |          1 | es says "cantando"; it is spoken                                                                           |
| c03                |          1 |          1 | en translates the Spanish quote without marking it as speech; both miss the dance beat                     |
| c04                |          2 |          2 |                                                                                                            |
| c05                |          1 |          0 | en describes only the picture, no laughter; es quotes Parakeet's hallucinated words as speech, no laughter |
| c06                |          2 |          2 |                                                                                                            |
| c07                |          2 |          2 |                                                                                                            |
| c08                |          2 |          2 |                                                                                                            |
| c09                |          2 |          2 |                                                                                                            |
| c10                |          2 |          2 |                                                                                                            |
| c11                |          2 |          2 |                                                                                                            |
| **Total**          |  **20/22** |  **18/22** | spike (Spanish prompts): 20/22                                                                             |
| c12 (60 s, limits) |          2 |          1 | en: speech and piano; es: piano only, the speech missed                                                    |

Gates:

- Accuracy at least 18/22 with frames: met in both languages (Spanish exactly at the line).
- No invented quote: met. The model quotes only Parakeet's words. On the laugh clip (c05) Parakeet
  produced words ("Who would like to come potentially?") and the hint line presents them as speech;
  the Spanish answer quotes them. A known limit, not a model invention: Parakeet sometimes
  transcribes laughter.
- Spanish answers in Spanish: met.
- Time after the words: at most 3 s warm, met (median about 0.9 s, maximum 1.35 s; the single 4.3 s
  outlier of the first run did not repeat); at most 15 s cold, met (1.06 s, after a 7.9 s start with
  warm-up).

Answers vary slightly between runs even at temperature 0 (English c08 said "The audio is silent"
in the first run and "Applause is heard" in the second), so scores are good to a point or two per
language.

Also found by this run: with long words the model quotes them and reaches `max_tokens` 120, so the
sound-only answer for c12 ended mid-sentence (`...El tiempo hoy`). `request::parse` now cuts such
an answer (`finish_reason` "length") back to its last whole sentence. The answers scored above
predate that fix.

### Two requests and sound tags (2026-12-10)

Why: the owner's live test. A sticker of a cat cracking a whip at the viewer, with a whip's crack
for its sound, was described as a cat making cat sounds. The single request lets the picture decide
what is heard. The spec's revision 3 splits the sound and the frames into two requests and adds the
CED-mini sound tagger (spec §5.4).

Method. Two sets, both through the app's own code
(`voice_notes::describe::bench::description_gate_on_device`, which now tags each clip with the real
tagger as the app does, and writes the tags beside each answer):

- The gate's twelve clips, as before.
- An evaluation set of 15 clips (`LOCAL_VOICE_DESCRIBE_CLIPS`): the six sound clips of the spike and
  the owner's whip sticker (its sound recorded by a listen, three frames of its square), each with its
  own frames, and eight with a sound that doesn't match the picture (a bark over the police car, a
  siren over the dog, applause over the door, a knock over the laughing emoji, laughter over the
  door, music over the applause picture, a bark over the whip cat, applause over the music staff).
  The mismatches show whether the answer's sound comes from the sound or from the picture.

Answers were read and scored by hand, not by keyword: a regex scorer undercounted (it missed
"applause" and "chuckle") and once counted the picture's own music staff as a leak.

What is heard, on the 15-clip set (the real sound named; a leak is a sound the picture suggests,
named in what is heard, out of the 8 mismatched clips):

| Request                         | Sound named, es | Sound named, en | Leaks |
| ------------------------------- | --------------: | --------------: | ----: |
| One request (revision 2)        |            6/15 |               - |     8 |
| Two requests, no tags           |           12/15 |               - |     1 |
| Two requests and tags (shipped) |           13/15 |           13/15 |     0 |

(The first two rows are from the spike's scripts, Spanish only, scored by keyword; the keyword
scorer's one false leak, the music staff, may be the second row's one. The last row is the app's
code, scored by hand.) The two misses
are the siren, in both languages and both pictures: the tagger itself puts Fire alarm (0.45) above
Siren (0.31) on that synthetic siren, and the answer says "alarm" ("similar to a fire alarm or
siren" in English). The whip is now "a whip" in both languages (tags: Whip 0.66).

What is seen: every frame set is described from its own frames, and every caption in them (WOOF!,
KNOCK, POLICE, BRAVO!, piano, Jajaja) is quoted, in both languages, after the frames' prompt began
asking for written text (without it, "BRAVO!" was dropped). The whip itself is not seen: "a cat
holding a black collar" / "a black leash". In the sticker's frames the whip is a thin,
motion-blurred strip cut off at the left edge. Three vision setups gave the same reading (Gemma's
projector at Q8 and BF16, Qwen3-VL-4B), and so did handing the frames' question the sound's tags as
a hint (which leaked nothing on the mismatched clips, but didn't help either, so it was left out).

The gate's eleven clips, scored 0 to 2 as before (22 points):

| Clip               |        en |        es | Remark                                                                                                        |
| ------------------ | --------: | --------: | ------------------------------------------------------------------------------------------------------------- |
| c01                |         2 |         2 |                                                                                                               |
| c02                |         2 |         1 | es says the voice sings; it speaks                                                                            |
| c03                |         2 |         2 | the background music is now heard in both                                                                     |
| c04                |         2 |         2 |                                                                                                               |
| c05                |         1 |         2 | en quotes Parakeet's words from the laughter; es: "a short laugh and a laughing sound" (was "…and a whisper") |
| c06                |         2 |         2 |                                                                                                               |
| c07                |         1 |         1 | the siren is an alarm (see above)                                                                             |
| c08                |         2 |         2 |                                                                                                               |
| c09                |         2 |         2 |                                                                                                               |
| c10                |         2 |         2 |                                                                                                               |
| c11                |         2 |         2 | the glass breaking is now heard in both                                                                       |
| **Total**          | **20/22** | **20/22** | revision 2: 20/22 and 18/22                                                                                   |
| c12 (60 s, limits) |         2 |         2 | speech summed up, not copied; the piano is heard since the other-sounds line (was 1 and 1)                    |

Two things this run found and fixed:

- CED-mini's graph takes at most about 10 s; a longer sound failed, so a video went untagged. The
  tagger now cuts the first 30 s into equal windows of at most 10 s.
- Told to quote whatever is said, the model copied the 60 s clip's whole 30 s transcript into the
  description (about 500 characters, the words the card already shows below it). The sound's
  prompt now quotes one short sentence and sums up longer speech: "a voice speaking in Spanish
  about a long dictation test and the weather forecast".

A third fix came from the app's own videos (2026-12-11): the gate's keys clip, cut to the 5 s of
a test video, has the glass breaking in its last second and a half, and the model left it out every
time (temperature 0) though the tags line said Breaking 0.61. With words, the code now adds a line
naming the kept tags of 0.30 or more that aren't the voice ("Besides the voice, the detector hears:
Breaking. Say what that sound is too."). It fixed that video in both languages and the 60 s clip's
piano. Where the line doesn't fire, every sound answer of the gate and the 15-clip set stayed word
for word the same; where it does, the music clip and the gate's keys clip say the same in other
words, and the laugh in Spanish became "a short laugh and a laughing sound" (redundant, where it
had invented a whisper). It fires on no clip without words, so the mismatched set's leaks can't
change.

Timings (warm, ms after the words, sound and frames: two requests now, and the tagging):

| Set         | en median | en max (stickers) | es median | es max (stickers) | cold |
| ----------- | --------: | ----------------: | --------: | ----------------: | ---: |
| Gate clips  |     1,051 |             1,259 |       990 |             1,449 |  966 |
| 15-clip set |       960 |             1,184 |       884 |             1,151 |  948 |

Gates still met: at most 3 s warm (max 1.45 s) and 15 s cold (under 1 s after a 4.5 to 7.3 s start
with warm-up). The second request costs about 0.1 s over revision 2's single one. Tagging: 15 to
30 ms per clip on the CPU (136 ms for the 60 s clip's three windows), the first load 145 ms.

Live, on the owner's whip sticker through the shortcut: "Se oye un sonido de látigo o algo similar,
con un sonido agudo y rápido. Se ve un gato atigrado mirando directamente a la cámara." (before:
the cat's own sounds).

### Reproducing

`LOCAL_VOICE_DATA=<app data dir> LOCAL_VOICE_DESCRIBE_DIR=<folder with the two GGUFs, clips/ beside it>
LOCAL_VOICE_MODEL=<Parakeet GGUF> cargo test --lib -j 6
voice_notes::describe::bench::description_gate_on_device -- --ignored --exact --nocapture`. The
tagger and ONNX Runtime come from the app data dir (without them the clips go untagged). Set
`LOCAL_VOICE_DESCRIBE_CLIPS=<folder>` to run another set, such as the 15-clip evaluation; its
answers go beside that folder. The tagger alone on a recording:
`LOCAL_VOICE_DATA=<app data dir> LOCAL_VOICE_WHIP_WAV=<wav> cargo test --lib tagger_names_the_whip
-- --ignored`. The
frames are read from JPG files, decoded with `zune-jpeg` 0.4 (a dev-dependency only, already in the tree
through `image`'s TIFF decoder; the app encodes PNG).
