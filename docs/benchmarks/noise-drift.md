# Noise and the drift into English

Problem: long voice messages (Instagram, WhatsApp) in Spanish came out of Parakeet TDT 0.6B v3 partly
translated into fluent English. Parakeet picks the language itself and has no way to be told one, so
the app can't force Spanish.

**Result: the drift comes from background noise on speech that mixes in English words. It isn't the
8-bit build; shorter chunks reduce it.** A plain spectral noise filter on file jobs, before the audio is
cut into chunks (`src-tauri/src/denoise.rs`), roughly halves the drift and gives about the same
transcripts on clean audio. On the real message that showed it, the English stretches go from 7 of 70
to 2 of 77. Heavy noise (12 dB) still drifts.

## Method

- Model: `parakeet-tdt-0.6b-v3-Q8_0.gguf` (the app's), and `F16` for the quantization check, through
  `bench_stt` on the RTX 5070 (Vulkan), one run each.
- Cuts: the app's `Chunker` with Silero (`audio_toolkit/chunking.rs`, 30 s target, 40 s at most),
  then each chunk decoded on its own, as a file job does.
- Language: a chunk, or a 40-word window of a message, counts as English when English function words
  ("the", "and", "you"…) outnumber Spanish ones ("de", "que", "pero"…) by more than 1.5 to 1.
- WER: word edit distance over the reference words, after lowercasing and keeping letters and digits.
- Audio:
  - **Real messages**: ten file transcriptions from the owner's History, kept out of the repo. Three
    are copies of one 4-minute voice message that drifts. Its noise floor is about 29 dB below the
    speech (10th against 90th percentile of 20 ms frame energy); the others are 48 to 54 dB below.
  - **Mixed speech**: 60 informal Spanish sentences with English work words ("la [review] del
    proyecto", "tengo un [one on one] con mi [manager]"), spoken by Kokoro (`ef_dora`, `em_alex`), the
    English words either in a Spanish accent or switched to English pronunciation. Joined into 12
    tracks of about 95 s (20 sentences, pauses of 0.2 to 0.9 s).
  - **Pure speech**: the vocabulary fixtures' clips (`scripts/vocab_fixtures.json`) joined into 8
    Spanish and 12 English tracks of about 90 s.
  - **Noise**: white or brown-like (leaky-integrated white) noise at a set signal-to-noise ratio, phone band
    (300 to 3400 Hz), or 12 dB lower volume, each added on its own.

## Results

### What makes it drift

Mixed speech, 30 s cuts. The rows of 24 chunks use 8 of the 12 tracks, those of 37 all 12:

| Change to the audio       | Chunks in English | WER   |
| ------------------------- | ----------------- | ----- |
| none                      | 0 of 37           | 3.5%  |
| phone band only           | 0 of 24           | 3.3%  |
| 12 dB quieter             | 0 of 24           | 3.2%  |
| white noise, 30 dB        | 10 of 24          | 31.9% |
| white noise, 20 dB        | 20 of 24          | 76.6% |
| brown noise, 20 dB        | 21 of 24          | 79.2% |
| brown noise, 12 dB        | 24 of 24          | 91.7% |
| phone band + brown, 12 dB | 37 of 37          | 90.6% |

Pure Spanish with the same noise at 25 and 30 dB: 0 of 48 chunks in English. The drift needs both noise
and English words in the speech. What comes out is a translation, not noise: "The person had a team
building in the Sierra and was very diverse" for "la empresa hizo un team building en la sierra y fue
muy divertido".

### Ruled out

- **Quantization.** F16 drifts as Q8_0 does: the real message 7 of 69 windows (Q8_0 7 of 70), white
  noise at 30 dB 10 of 24 chunks (10), mixed speech at 25 dB 47.5% WER (47.1%).
- **Vocabulary boost.** Ten Spanish function words as a boost list change no output at all.

### Fixes

Same audio, four set-ups. WER, and for the real message the 40-word windows in English:

| Set-up                     | Real message | Mixed 25 dB | Mixed 30 dB | Pure Spanish 25 dB | Clean Spanish | Clean English | Clean mixed |
| -------------------------- | ------------ | ----------- | ----------- | ------------------ | ------------- | ------------- | ----------- |
| 30 s chunks (before)       | 7/70         | 47.1%       | 24.1%       | 16.1%              | 13.0%         | 12.7%         | 3.5%        |
| 15 s chunks (20 s at most) | 0/76         | 24.7%       | 13.0%       | 13.9%              | 13.2%         | 11.6%         | 3.9%        |
| filter, 30 s chunks        | 2/77         | 22.4%       | 9.9%        | 13.3%              | 12.5%         | 12.6%         | 3.5%        |
| filter, 15 s chunks        | 0/78         | 9.8%        | 6.2%        | 14.2%              | 13.2%         | 11.6%         | 3.9%        |

The filter row with 30 s chunks is the app's filter run on whole files, as a file job does. The 15 s
row with the filter is the SciPy prototype run on each chunk. The app's filter reproduces the
prototype (a test pins it to the prototype's output) except on digital silence: the clean tracks'
pauses are exact zeros, which the app leaves out of the noise estimate and the prototype counts as
noise, turning itself off (the prototype gives 13.0% and 3.4% there). On every file without exact
zeros the two agree to 70 dB. Heavy noise
(phone band and brown noise at 12 dB) stays at about 91% under the filter, and 57% with 15 s chunks.

The filter is spectral subtraction: 512-sample Hann frames every 128 samples, each frequency's noise
taken as the 10th percentile of its magnitude over the clip, each bin scaled by
`max(1 - 1.5 × noise / magnitude, 0.1)`. It's mild: white noise in the pauses of a test tone goes down
about 4.7 dB. It is scale-free, so a clean recording's own noise floor is turned down by as much; the
transcripts stay about the same.

## Decision

- **The filter goes in, for file jobs only** (`run_job` in `transcription_jobs.rs`): voice notes,
  Instagram messages, videos and dropped files, and their retries. It costs about nothing on clean
  audio and fixes most of the drift at the noise real messages have. Dictation, and "transcribe again"
  on a dictation, are left as they are: the microphone is close, and nothing drifted there. It runs
  whatever the speech model, though only Parakeet was measured.
- **15 s chunks stay out for now.** They help the drift as much again, but they make clean Spanish a
  little worse (13.0% to 13.2%, mixed 3.5% to 3.9%), and they change dictation too, since the chunker
  is shared. If messages still drift with the filter, this is the next lever.

## Limitations

- Synthetic voices, and steady synthetic noise. Street noise, voices in the background and music
  change over time, and a percentile estimate follows them less well.
- One real message showed the drift; its three copies aren't independent.
- The language test counts function words, so a short chunk with few of them reads as mixed.
- The filter's time wasn't measured in the app yet; it logs it (`Turned down the noise in`).
- The measuring scripts were one-off and aren't kept; the method above is enough to rebuild them.
