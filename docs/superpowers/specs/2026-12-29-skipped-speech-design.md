# Skipped speech: design

Approved by the owner on 2026-12-29. Small change: one new module and three one-line hooks.

## Why

Parakeet TDT 0.6B v3 sometimes skips whole sentences and gives no sign of it. One synthetic voice
that changes between Spanish and English every sentence lost 45 of 550 words; with one change
halfway, 9 of 550; in one language, none. The words that did come out carry their times, and the
voice detector hears the speech that has none, so the hole can be found and decoded on its own.

## Goal

What is said comes out, in dictation, files and voice notes, when the languages alternate.

Not goals: better words where the model did write something; a new setting; the live preview's dim
text (it is replaced within a second); models other than Parakeet's batch ones, which haven't shown
this and haven't been measured.

It would be a failure if noise or music turned into words, or if ordinary dictation got slower.

## Approaches

1. **Find the holes and decode them again (chosen).** Fixes the cause we can see, wherever it comes
   from. Costs nothing when there is no hole.
2. **Shorter pieces.** Cutting at 8 s loses less, but still loses (43 of 1,019 words on a synthetic
   meeting), and needs more joins in every ordinary dictation.
3. **Another model.** None that runs on today's engine is known not to do it.

## How it works

New module `src-tauri/src/managers/transcription/skipped.rs`.

1. A piece is decoded as today. Parakeet's words come with their times.
2. **Gaps:** stretches of the piece at least 0.8 s long with no word within 0.3 s. A recording has its
   silence cut out (at most 0.9 s is left between two words), so an ordinary dictation has none, and
   the check ends here. No detector is loaded.
3. **Speech in the gap:** the voice detector scores only the gaps, each from 1 s earlier so it has
   context. A hole is at least 0.8 s of speech, where silences of up to 0.5 s don't split it.
4. Each hole, with 0.25 s on each side but never past the neighbouring words, is decoded alone.
5. What comes back counts only if the model is sure of it: a mean token confidence of 0.95 or more
   (added while testing: without it, people talking in the background came out as invented
   sentences). It is then checked for holes once more the same way, and no further.
6. The recovered words go in between their neighbours, by time, and the text is rebuilt from the
   words. With nothing recovered the text is left exactly as the model wrote it.

Rules:

- Only for a loaded model with `arch == "parakeet"` that doesn't stream.
- If the words don't rebuild the text exactly, the check does nothing: it couldn't place what it finds.
- A hole that covers the whole piece (over 98%) isn't decoded again: it would be the same run.
- A cancel stops it like any run. Any other failure (detector or engine) keeps the first text and logs.
- Logs carry counts and seconds, never text.

Hooks: `ChunkedDecode::decode` (dictation and clips), `transcribe_in_chunks` (files, voice notes) and
the whole-clip run call `run_checked` instead of `run_batch`. The preview keeps `run_batch`.

## Tests

- Unit, with made-up words and a made-up detector and decoder: no gap means no detector and no second
  run; a hole between, before and after words; silence in a gap; several holes; the second round stops;
  a cancel; a failing detector; words that don't rebuild the text.
- On the device, through the app itself (`--transcribe-file`), before and after: the 30 dictations of
  the measurement; the fixtures in one language must come out byte for byte the same.
- Invented words: gaps filled with noise, music, clicks and breath, and with sound that the detector
  takes for speech (a crowd, reversed speech, laughter), before and after.

## Left to the builder

Names, log wording, and whether a recovered word that repeats its neighbour needs dropping (only if
the measurement shows it).
