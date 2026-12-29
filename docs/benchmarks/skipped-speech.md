# Skipped speech

Problem: Parakeet TDT 0.6B v3 sometimes leaves out whole sentences and gives no sign of it. It
happens mostly when the language changes inside a piece of audio.

**Result: decoding again, alone, the stretches where the voice detector hears speech and no word came
out recovers nearly all of it.** Dictations that change language every sentence lose 1 word of 550
instead of 45. Three recordings made once it was finished, and measured once, lose 27 of 2,445 instead
of 469.
Dictations in one language keep exactly the same text, and 96 clips with noise, music, a crowd or
laughter gain no word. The check is `src-tauri/src/managers/transcription/skipped.rs`.

## Method

- Measured on 2026-12-29 with a debug build of the app itself (`handy --transcribe-file`), before and
  after, on the RTX 5070 laptop GPU (Vulkan), with `parakeet-tdt-0.6b-v3-Q8_0.gguf` and the Silero
  voice detector.
- Lost words: deletions in the word alignment with the text spoken, after lowercasing and keeping
  letters, digits and apostrophes.
- Audio: synthetic voices (Kokoro).
  - **Dictations**: 30 clips of 26 to 31 s, ten everyday sentences each, pauses of 0.25 to 0.6 s,
    two voices (one per clip), a little white noise.
  - **Meetings**: about 5 minutes each, several voices taking turns, with many unusual names. The fast
    ones have almost no pauses. The last three were made when the check was finished and measured
    once; the halves were settled with the others in sight. All use the same sentences, in another
    order.
  - **Not speech**: two sentences or more with about 4 s of something else between them. White and
    brown noise, clicks, breath, humming and 21 pieces of music (Windows' alarms and ringtones), each
    at two levels; and sound the detector takes for speech: five people at once (at two levels),
    reversed speech, and a short syllable repeated as in laughter.

## Results

| Audio                                     | Words | Lost before | Lost after | Clips with the same text |
| ----------------------------------------- | ----- | ----------- | ---------- | ------------------------ |
| Dictation, Spanish                        | 531   | 0           | 0          | 6 of 6                   |
| Dictation, English                        | 562   | 0           | 0          | 6 of 6                   |
| Dictation, one English sentence in it     | 535   | 0           | 0          | 6 of 6                   |
| Dictation, half Spanish, then English     | 550   | 9           | 0          | 5 of 6                   |
| Dictation, changing every sentence        | 550   | 45          | 1          | 2 of 6                   |
| Meeting, Spanish                          | 873   | 9           | 9          | 1 of 1                   |
| Meeting, English                          | 976   | 1           | 1          | 1 of 1                   |
| Meeting, both languages by turns          | 1,020 | 249         | 10         | 0 of 1                   |
| Meeting, Spanish, fast                    | 873   | 105         | 23         | 0 of 1                   |
| 2 more meetings, languages mixed          | 1,569 | 242         | 13         | 0 of 2                   |
| 2 more meetings, languages mixed, fast    | 1,569 | 337         | 5          | 0 of 2                   |
| 2 more meetings, Spanish, fast            | 1,746 | 111         | 11         | 0 of 2                   |
| **Last**: meeting, languages mixed        | 786   | 114         | 2          | 0 of 1                   |
| **Last**: meeting, languages mixed, fast  | 786   | 260         | 9          | 0 of 1                   |
| **Last**: meeting, Spanish, fast          | 873   | 95          | 16         | 0 of 1                   |
| Noise, clicks, breath, humming, music     | –     | –           | –          | 72 of 72                 |
| Crowd, reversed speech, repeated syllable | –     | –           | –          | 24 of 24                 |

The words recovered are about as good as the others: over the eleven meetings that change, wrong words
go from 1,036 to 1,118 and extra ones from 185 to 257, for 1,424 words recovered. What the model wrote in the
first run is never changed, and nothing is written twice (checked in two of the last three).

**Time.** Six repeats of one 30 s clip, one app at a time, medians after the first run: 0.32 s before
and 0.33 s after without a hole; 0.30 s and 0.36 s with a sentence recovered; 0.14 s and 0.36 s with
4 s of a crowd in the gap, the worst case (it is tried, and its halves).

## Why halves

A first version decoded each hole once and checked the answer once more. It still lost 44 words in the
fast Spanish meeting, 40 of them in a row: given 14 s of clear speech, the model wrote nothing at all.
Cut elsewhere, the same audio came out whole.

Pieces of 6 to 14 s taken at random from the six meetings added while testing, decoded alone:

| First answer             | Pieces     | Words in it | Kept after halving |
| ------------------------ | ---------- | ----------- | ------------------ |
| Sure (confidence ≥ 0.95) | 198 of 228 | 4,720       | not halved         |
| Unsure                   | 25 of 228  | 451         | 661                |
| Nothing                  | 5 of 228   | 0           | 107                |

The unsure ones had mostly drifted into the wrong language ("The metro passa cada 5 minutos"), and
their halves came out right ("El metro pasa cada cinco minutos"). Pieces that give nothing are about as
frequent at 3 s as at 16 s, so shorter pieces alone wouldn't help.

What halving costs, in 45 stretches of each sound that fools the detector (1.5 to 6 s) and 40 longer
ones (6 to 14 s). How many write something:

| Sound             | Short, no halves | Short, as built | Long, no halves | Long, as built |
| ----------------- | ---------------- | --------------- | --------------- | -------------- |
| Reversed          | 0 of 45          | 1 of 45         | 0 of 40         | 0 of 40        |
| Crowd of 4 to 7   | 0 of 45          | 0 of 45         | 0 of 40         | 4 of 40        |
| 3 voices at once  | 6 of 45          | 7 of 45         | 2 of 40         | 15 of 40       |
| Repeated syllable | 6 of 45          | 6 of 45         | 3 of 40         | 5 of 40        |

With several voices at once, what is written is mostly a sentence one of them did say. Halving short
unsure stretches too was tried and left out: four more of the 180 short ones wrote something, with
over three times the decodes.

## Why a confidence of 0.95

Without a threshold, 13 of the 24 clips the detector is fooled by gained words ("second page nobody
has chance"), which today's app doesn't write. The model's mean token confidence tells them apart.
Stretches of 1.5 to 6 s decoded alone, and how many would be kept:

| Kept from | Speech, clean | Speech, noisy | Reversed | Crowd of 4 to 7 | 3 voices at once | Repeated syllable |
| --------- | ------------- | ------------- | -------- | --------------- | ---------------- | ----------------- |
| 0.92      | 54 of 56      | 152 of 168    | 0 of 45  | 1 of 45         | 15 of 45         | 10 of 45          |
| 0.95      | 53 of 56      | 143 of 168    | 0 of 45  | 0 of 45         | 6 of 45          | 6 of 45           |

A short stretch refused stays skipped, as it was before the check.

Loudness was tried as a second test and left out. The model already writes a clear voice 20 dB below
the speaker's when it speaks the same language, so refusing one only here would change little.

## Limits

- Synthetic voices only: no real microphone, no real laughter, no hesitations ("eeeh") held for a
  second.
- Only the Silero detector was measured, not Earshot, and only on a GPU: on a CPU every decode, and so
  every hole, takes longer.
- Speech in a language Parakeet doesn't know, or words shorter than 0.8 s, stay skipped.
- A clear voice in the background in the other language, which the model used to skip, can now be
  written, as one in the same language always was.
- What the model did write in the wrong language in the first run stays as it is: only gaps are looked
  at.
- Only Parakeet TDT 0.6B v3 was measured; the check runs for its non-streaming relatives too.
