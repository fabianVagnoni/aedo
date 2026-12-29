# Skipped speech

Problem: Parakeet TDT 0.6B v3 sometimes leaves out whole sentences and gives no sign of it. It
happens mostly when the language changes inside a piece of audio.

**Result: decoding again, alone, the stretches where the voice detector hears speech and no word came
out recovers nearly all of it.** With Spanish and English by turns, 45 of 550 words lost become 1.
Dictations in one language keep exactly the same text, and 96 clips with noise, music, a crowd or
laughter gain no word. The check is `src-tauri/src/managers/transcription/skipped.rs`.

## Method

- Measured on 2026-12-29 with a debug build of the app itself (`handy --transcribe-file`), before and
  after, on the RTX 5070 laptop GPU (Vulkan), with `parakeet-tdt-0.6b-v3-Q8_0.gguf`.
- Lost words: deletions in the word alignment with the text spoken, after lowercasing and keeping
  letters, digits and apostrophes.
- Audio: synthetic voices (Kokoro).
  - **Dictations**: 30 clips of 26 to 31 s, ten everyday sentences each, pauses of 0.25 to 0.6 s,
    two voices (one per clip), a little white noise.
  - **Meetings**: several voices taking turns, with many unusual names. The fast one has almost no
    pauses.
  - **Not speech**: two sentences or more with about 4 s of something else between them. White and
    brown noise, clicks, breath, humming and 21 pieces of music (Windows' alarms and ringtones), each
    at two levels; and sound the detector takes for speech: five people at once (at two levels),
    reversed speech, and a short syllable repeated as in laughter.

## Results

| Audio                                 | Words | Lost before | Lost after | Clips with the same text |
| ------------------------------------- | ----- | ----------- | ---------- | ------------------------ |
| Dictation, Spanish                    | 531   | 0           | 0          | 6 of 6                   |
| Dictation, English                    | 562   | 0           | 0          | 6 of 6                   |
| Dictation, one English sentence in it | 535   | 0           | 0          | 6 of 6                   |
| Dictation, half Spanish, then English | 550   | 9           | 0          | 5 of 6                   |
| Dictation, changing every sentence    | 550   | 45          | 1          | 2 of 6                   |
| Meeting, both languages by turns      | 1,020 | 249         | 10         | 0 of 1                   |
| Meeting, Spanish                      | 873   | 9           | 9          | 1 of 1                   |
| Meeting, English                      | 976   | 1           | 1          | 1 of 1                   |
| Meeting, Spanish, fast                | 873   | 105         | 44         | 0 of 1                   |
| Noise, clicks, breath, humming, music | –     | –           | –          | 72 of 72                 |
| Crowd, reversed speech, laughter      | –     | –           | –          | 24 of 24                 |

The words recovered are as good as the others: wrong and extra words rise only where many are
recovered (the two-language meeting, 82 to 98 wrong and 21 to 28 extra; the fast one, 106 to 96 and 12
to 25).

**Time.** Five repeats of one clip, one app at a time: no measurable change without a hole (about
0.5 s for 30 s of audio in a debug build), and about 0.1 s more with one.

## Why a confidence of 0.95

Without a threshold, 13 of the 24 clips the detector is fooled by gained words ("second page nobody
has chance"), which today's app doesn't write. The model's mean token confidence tells them apart.
Stretches of 1.5 to 6 s decoded alone, and how many would be kept:

| Kept from | Speech, clean | Speech, noisy | Reversed | Crowd of 4 to 7 | 3 voices at once | Repeated syllable |
| --------- | ------------- | ------------- | -------- | --------------- | ---------------- | ----------------- |
| 0.92      | 54 of 56      | 152 of 168    | 0 of 45  | 1 of 45         | 15 of 45         | 10 of 45          |
| 0.95      | 53 of 56      | 143 of 168    | 0 of 45  | 0 of 45         | 6 of 45          | 6 of 45           |

Much of the real speech under 0.95 is text the model got wrong anyway, often drifting into English
("The equipped terminated" for "El equipo terminó"). A stretch refused stays skipped, as it was before
the check. With three voices at once, what is kept is mostly words one of them did say.

Loudness was tried as a second test and left out. The model already writes a clear voice 20 dB below
the speaker's when it speaks the same language, so refusing one only here would change little.

## Limits

- Synthetic voices only: no real microphone, no people talking over each other, no real laughter.
- Fast speech without pauses still loses words (44 of 873): some of what is skipped comes back under
  the threshold.
- Speech in a language Parakeet doesn't know, or words shorter than 0.8 s, stay skipped.
- A clear voice in the background in the other language, which the model used to skip, can now be
  written, as one in the same language always was.
- Only Parakeet TDT 0.6B v3 was measured; the check runs for its non-streaming relatives too.
