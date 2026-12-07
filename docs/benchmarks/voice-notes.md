# Voice notes benchmark

Goal: know whether Parakeet TDT 0.6B v3 hears speech as well from a WhatsApp-style voice note (mono Ogg
Opus, about 20 kbit/s) as from the same speech as WAV, and how long a 2-minute note takes from file to
text. Gate (voice-notes plan, Task 9): **Opus WER at most 1.0 point above WAV WER, per language.**

**Result: the gate fails for Spanish and passes for English.** English: WAV 11.17%, Opus 11.24%
(+0.07). Spanish: WAV 11.91%, Opus 13.06% (**+1.15**, gate +1.0). The Spanish difference is 10 word
errors in 873 words, and 8 clips got worse against 3 that got better, which a sign test does not call
significant (p about 0.23); it all sits in the `holdout2` half (+2.50, against -0.23 on the `dev`
halves). The gate is not loosened here. A 2-minute note (123.6 s) costs about 0.3 s to decode (an
optimised build), 0.16 s to cut at pauses and 1.4 to 5.5 s to transcribe warm, depending on how busy
the machine is; the first long note after a load took 10 to 16 s once (see "Timings").

## Method

- Test: [`src-tauri/src/voice_notes/bench.rs`](../../src-tauri/src/voice_notes/bench.rs),
  `voice_note_accuracy_on_device` (ignored; it needs the clips and the GPU). It reuses the vocabulary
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
- Timings. Model load: the first `load_model` in the process, cold in the sense that this process has
  not loaded a model before (backends, device and file included).
  Warm: after the throwaway transcription. The 2-minute note, `.bench/voicenotes/long_2min.ogg`, is
  built by the script from the clips in manifest order with 0.6 s of silence between them (123.6 s,
  17.4 kbit/s). Each run is decode, cut at pauses (`Chunker`, as the app's file jobs do for audio over
  40 s) and transcription of each chunk in turn; three runs, median reported. Silero is the app's
  detector, but it registers transcribe.cpp's CPU backends and the model's GPU registration already took
  this process's one go (the app keeps them in two processes), so the bench cuts with Earshot and times
  Silero on its own in `voice_note_silero_cuts_on_device` (no model loaded). The cuts differ a little,
  the chunk count (4, the longest 36.9 s) does not.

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
- **The test ran as a debug test build**, as `cargo test` builds it, with the default profile. That
  makes upstream's Rust decoder (`decode.rs`, symphonia, rubato) slow, so the decode time was measured
  again with those crates and `handy` at `opt-level=3` through `cargo --config
profile.dev.package.<crate>.opt-level=3`. The native parts (ggml, the transcription itself) are
  optimised in both. The optimised figures are the closer ones to the shipped app, which builds with
  `lto = true`; no release build was run.

Command:

```text
cargo test --lib -j 6 -- --ignored --exact --nocapture voice_notes::bench::voice_note_accuracy_on_device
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
- Spanish is 104 errors from WAV and 114 from Opus. All of the excess is in `holdout2` (54 to 65
  errors); on the `dev` halves (`tune` and `gate`) Opus has one error fewer than WAV (50 against 49).
  `holdout2` Spanish is 64 clips, so a few clips decide it. The sign test over Spanish clips (8 worse,
  3 better) gives p of about 0.23, so this run cannot tell a real cost of Opus on Spanish from noise,
  and it does not clear the gate either. The next step is more Spanish clips, or a rerun at a few kbit/s
  more, not a looser gate.
- 59 of 309 transcripts changed in at least one word, in both directions, which is what a small
  perturbation of the audio does to a model with a 10 to 12 percent baseline error on these clips.
- Per clip, warm, GPU: transcription 52 to 60 ms median from either source (p95 up to 180 ms when the
  machine was busy). Decoding one Opus clip: 100 ms median in the debug build, 6.9 ms optimised.

## Timings

Model load, cold: 0.9 to 1.2 s in the five runs (`load_model`'s own line says 0.73 to 0.79 s; the rest
is backend and device setup). First transcription after the load (throwaway): 69 to 94 ms.

The 2-minute note (123.6 s, 4 chunks), per run in ms:

| Build                                | Decode (3 runs) | Transcribe (3 runs) | Median total |
| ------------------------------------ | --------------- | ------------------- | -----------: |
| debug                                | 3927 3890 3798  | 2116 1392 1351      |         5282 |
| debug, busier machine                | 4218 4710 4800  | 1868 1876 2216      |         6586 |
| decoder crates optimised             | 3248 3749 3451  | 12096 1703 1382     |         5154 |
| decoder crates and `handy` optimised | 219 293 648     | 16021 5510 5487     |         5804 |

- **Decode** is 0.2 to 0.6 s when optimised (about 0.3 s median), 3.4 to 4.8 s in the debug build. The
  first row's 3.9 s is the debug build's Rust decoder, not what the app pays. With only the dependencies
  optimised it stays at 3.4 s; with `handy` optimised too it drops to 0.3 s, so the time is in `decode.rs`'s own
  loops, which a release build compiles properly.
- **Cutting at pauses with Silero**: 158 to 182 ms for the note (median 162 ms, three runs, each
  loading the detector as every note does). Included in none of the totals above, which exclude cuts.
- **Transcribe** is the 4 chunks one after the other: 1.35 to 2.2 s in the quiet runs, 5.5 s and more
  while the machine was busy (the WAV median per clip also went from 53 to 71 ms then). **The first
  long note after the warm-up took 10 to 16 s** in three of the five runs (12.1 and 16.0 s above, and 10.4 s
  in an earlier run that decoded the whole note in one piece, 1.05 s afterwards): the same one-off cost
  per new input size as [stt.md](stt.md) found ("First-run cost"). The throwaway transcription on a
  3-second clip does not cover it.
- So a 2-minute note takes about **2 to 6 s from file to text when warm** (about 0.3 s decode, 0.16 s
  cuts, 1.4 to 5.5 s transcription), and the first one after a model load can take up to about 16 s.
  The same note without cutting it (one 123 s run, an early run when the Silero cut had failed) took
  1.0 s warm.

## Gate

**Fails, for Spanish: Opus WER 13.06% against WAV 11.91%, +1.15 points, gate +1.0.** English passes. The
test's assertion fails, as it should. Nothing was changed to make it pass: the encoder level (20.6
kbit/s on average, inside WhatsApp's range) and the clip halves were fixed before the run, and the
clips were not filtered.

What this does and does not show:

- It was synthetic, clean, speech, resampled and encoded by a library encoder at one bit rate. Real
  voice notes carry room noise, which Opus at 16 to 24 kbit/s hurts more than it hurts clean TTS.
- The Spanish miss is 10 words, concentrated in one half, with a p of about 0.23: it is neither a
  clear failure of Opus nor a pass.
- Open: decide whether to accept the gate result as it is or to grow the Spanish clip set before
  deciding; add a run on a few real voice notes with a typed reference.

## Reproducing

1. `scripts/make_vocab_fixtures.py` (the WAV clips, `.bench/vocab/clips/`).
2. `.bench\venv-audio\Scripts\python.exe -I scripts\make_voice_note_fixtures.py` (the Opus files and
   `long_2min.ogg`, `.bench/voicenotes/`; prints the average bit rate).
3. The two `cargo test` commands above, with `LOCAL_VOICE_MODEL` set.
