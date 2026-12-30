# Skipped speech

Problem: Parakeet TDT 0.6B v3 sometimes leaves out whole sentences and gives no sign of it. It
happens mostly when the language changes inside a piece of audio.

**Result: decoding again, alone, the stretches where the voice detector hears speech and no word came
out recovers nearly all of it, with synthetic voices.** Dictations that change language every sentence lose 1 word of 550
instead of 45. Three recordings made once it was finished, and measured once, lose 27 of 2,445 instead
of 469.
Dictations in one language keep exactly the same text, and 96 clips with noise, music, a crowd or
laughter between the sentences gain no word. A pause of ten seconds with other people talking can
bring in some of what they say (see Limits). The check is
`src-tauri/src/managers/transcription/skipped.rs`.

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
  - **Long crowds**: 9 to 11 s of three or five people talking at once between two sentences, about
    as loud as the speaker or 10 dB below. **Numbers**: phone numbers, amounts, dates and codes. **Hesitations**:
    a held "eeeh" or "mmm" of 1.1 to 2.2 s after each sentence.

## Results

| Audio                                     | Words | Lost before | Lost after | Clips with the same text  |
| ----------------------------------------- | ----- | ----------- | ---------- | ------------------------- |
| Dictation, Spanish                        | 531   | 0           | 0          | 6 of 6                    |
| Dictation, English                        | 562   | 0           | 0          | 6 of 6                    |
| Dictation, one English sentence in it     | 535   | 0           | 0          | 6 of 6                    |
| Dictation, half Spanish, then English     | 550   | 9           | 0          | 5 of 6                    |
| Dictation, changing every sentence        | 550   | 45          | 1          | 2 of 6                    |
| Meeting, Spanish                          | 873   | 9           | 9          | 1 of 1                    |
| Meeting, English                          | 976   | 1           | 1          | 1 of 1                    |
| Meeting, both languages by turns          | 1,020 | 249         | 10         | 0 of 1                    |
| Meeting, Spanish, fast                    | 873   | 105         | 23         | 0 of 1                    |
| 2 more meetings, languages mixed          | 1,569 | 242         | 49         | 0 of 2                    |
| 2 more meetings, languages mixed, fast    | 1,569 | 337         | 5          | 0 of 2                    |
| 2 more meetings, Spanish, fast            | 1,746 | 111         | 11         | 0 of 2                    |
| **Last**: meeting, languages mixed        | 786   | 114         | 2          | 0 of 1                    |
| **Last**: meeting, languages mixed, fast  | 786   | 260         | 9          | 0 of 1                    |
| **Last**: meeting, Spanish, fast          | 873   | 95          | 16         | 0 of 1                    |
| Noise, clicks, breath, humming, music     | –     | –           | –          | 72 of 72                  |
| Crowd, reversed speech, repeated syllable | –     | –           | –          | 24 of 24                  |
| Numbers, Spanish and English              | –     | –           | –          | 8 of 8                    |
| Hesitations, Spanish and English          | –     | –           | –          | 7 of 8 (3 words added)    |
| Long crowds                               | –     | –           | –          | 17 of 24 (73 words added) |

The words recovered are about as good as the others: over the eleven meetings that change, wrong words
go from 1,036 to 1,120 and extra ones from 185 to 255, for 1,388 words recovered. What the model wrote
in the first run is never changed, and no sentence is written twice (checked in all 181 clips; in one long crowd, four
words are: the first run had garbled them).

**Time.** Six repeats of one clip, one app at a time, medians after the first run. A 30 s dictation
without a hole takes 0.35 s before and after; with a sentence recovered, 0.32 s and 0.39 s; with 4 s of
a crowd in it, 0.15 s and 0.37 s. The worst case is a recording that is nothing but a crowd: 30 s of it
take 0.3 s before and 1.3 s after.

## Pauses inside a sentence

The first version split a hole at every silence of more than 0.5 s. The first recording of a real voice
showed the fault: one person with a laptop microphone, 38 s as dictation keeps it, starting in Spanish
and going on in English. People stop for a second inside a sentence. Cut there, its pieces came out
worse and less sure (0.76, 0.91 and 0.82), so all were refused and the whole sentence stayed lost. As
one stretch it came out almost word for word, at 0.965.

Since 2026-12-30 a silence of up to 1.5 s doesn't split a hole. In a dictation that is any pause, since
at most 0.9 s of one is kept. Measured through the app on the clips above with a silence of 0.5 to 1.5 s
added every 1.5 to 4 s, inside sentences too:

| Audio                               | Words  | Lost, 0.5 s | Lost, 1.5 s |
| ----------------------------------- | ------ | ----------- | ----------- |
| 11 meetings with pauses             | 9,222  | 289         | 102         |
| 30 dictations with pauses           | 2,728  | 0           | 0           |
| The clips without added pauses (43) | 13,799 | 136         | 136         |

Wrong words go from 879 to 909 in the meetings with pauses and extra ones from 264 to 281. The 96 clips
with noise, music, a crowd or laughter keep their text, and so do the numbers and the hesitations. In the
long crowds, 7 fewer words of other people are written.

Also measured, and left out: splitting a refused hole at its longest pause and trying both sides. It
brought back 3 more words in two meetings (1,808 words) and wrote 111 words of the long crowds instead
of 62.

## Why halves

A first version decoded each hole once and checked the answer once more. It still lost 44 words in the
fast Spanish meeting, about 40 of them in a row: given 14 s of clear speech, the model wrote nothing at
all. Cut elsewhere, the same audio came out whole. About one piece in fifty gives nothing (12 of 620 cut
at random, 3 to 32 s long), as often at 3 s as at 16 s, so shorter pieces alone wouldn't help. Its halves
do: in one of the meetings added while testing, cut as the measuring script cuts it, 65 words lost became 4.

An unsure piece could be tried in halves too. In a long one the model has mostly drifted into the wrong
language ("The metro passa cada 5 minutos"), and the halves come out right ("El metro pasa cada cinco
minutos"). Built, measured and taken out again: with a limit of 6 s, it brought back one more stretch in
ten meetings (36 words), and the long crowds went from 73 words added to 164.

## Why a confidence of 0.95

Without a threshold, 13 of the 24 clips the detector is fooled by gained words ("second page nobody
has chance"), which today's app doesn't write. The model's mean token confidence tells them apart.
Stretches of 1.5 to 6 s decoded alone, and how many would be kept:

| Kept from | Speech, clean | Speech, noisy | Reversed | Crowd of 4 to 7 | 3 voices at once | Repeated syllable |
| --------- | ------------- | ------------- | -------- | --------------- | ---------------- | ----------------- |
| 0.92      | 54 of 56      | 152 of 168    | 0 of 45  | 1 of 45         | 15 of 45         | 10 of 45          |
| 0.95      | 53 of 56      | 143 of 168    | 0 of 45  | 0 of 45         | 6 of 45          | 6 of 45           |

A stretch refused stays skipped, as it was before the check.

Loudness was tried as a second test and left out. The model already writes a clear voice 20 dB below
the speaker's when it speaks the same language, so refusing one only here would change little.

## Limits

- Synthetic voices, but for two short recordings of one person. In the first, as dictation keeps it, the
  Spanish sentence now comes back; one short remark after it doesn't. Transcribed as a file, with its
  pauses whole, the hole is 21 s in both languages, the model isn't sure of it, and it stays skipped.
- People talking for about ten seconds while the user says nothing, with voice detection taking them
  for speech: in 7 of 24 clips a sentence of theirs was written, where before none was.
- A long stretch the model drifts in stays skipped: one of 39 words did, in a meeting in two languages
  with many unusual names.
- Only the Silero detector was measured, not Earshot, and only on a GPU: on a CPU every decode, and so
  every hole, takes longer.
- Speech in a language Parakeet doesn't know, or words shorter than 0.8 s, stay skipped.
- A clear voice in the background in the other language, which the model used to skip, can now be
  written, as one in the same language always was.
- What the model did write in the wrong language in the first run stays as it is: only gaps are looked
  at.
- Only Parakeet TDT 0.6B v3 was measured; the check runs for its non-streaming relatives too.
