# OCR fallback for screen words (issue #5)

Status: approved by the lead, 2026-12-23 (the owner delegated the decisions).

## Why

Screen words come from UI Automation text. Some apps give little of it: Cursor gave 4 terms in the
S2 measurements, and canvas-drawn or custom-painted apps give none. The vocabulary spec (section
"Non-goals") allows OCR as a fallback "only if measurement shows a gap in apps the owner uses";
Cursor is one.

## Measurement first

Windows' own OCR (`Windows.Media.Ocr`, part of Windows, local, no download) on a synthetic
1920x1080 editor image (Consolas on a dark background, 12 planted names among code words):

| Font  | Lines | OCR time (ms, 4 runs) | Planted names found |
| ----- | ----- | --------------------- | ------------------- |
| 12 px | 63    | 133, 123, 102, 93     | 11/12               |
| 14 px | 54    | 103, 85, 126, 137     | 12/12               |
| 16 px | 47    | 83, 68, 73, 69        | 12/12               |

Only the Spanish recognizer is installed on the owner's machine (the Windows display language); it
reads Latin script, so English names come through. Fast and accurate enough to be worth it.

A real window of the test's own at 100% display scaling (11 px system text) read 8 of 10 names
("Okonküo" for Okonkwo, "Marianovic" for Marjanovic); the same pixels enlarged twice read 10 of 10.
Hence decision 3's enlarging.

## Goals

- When capture cleared the window but found fewer than 5 screen words, read the window's own
  pixels with OCR and pick screen words from that text with the same rules.
- Within the dictation: the words join the list the corrector uses at stop, and are remembered as
  seen at the paste, exactly as screen words are.

## Non-goals

- Replacing UI Automation: OCR runs only when it fell short.
- The live decoder's boost for this dictation: it starts before OCR could finish. (A batch
  decode reads its list at stop, so OCR words that came in time do reach it, as screen words do.)
- OCR languages beyond what Windows has installed.

## Anti-goals

- Reading any window but the one dictated into: the pixels come from that window alone
  (`PrintWindow` with full content), so neither other windows nor Aedo's own overlay are read.
- Keeping pixels or text: both live only during the OCR. Logs carry sizes, counts and times.
- Slowing a dictation: OCR runs on a thread of its own, below normal priority, one at a time.

## Decisions

1. **Switch and exclusions.** Same switch, "Use words on screen". OCR runs only for a window capture
   cleared (not excluded, no password field focused, not a private window, not a fullscreen
   browser), and only for the dictation that capture was for. Pixels show what UI Automation's
   rules leave out, so the walk must also have gone through the whole window (not stopped at its
   300 elements, 20,000 characters or 120 ms, and no call failed, which skips a subtree) without
   meeting a password element or an element whose password or off-screen answer is unknown: a
   password shown with a browser's eye button stays a password element, and OCR would read it. A cleared window that gave no text at all still goes to OCR.
2. **When.** After capture, when fewer than 5 screen words came from it (counting a capture that
   arrived too late as none).
3. **Pixels.** `PrintWindow(hwnd, PW_RENDERFULLCONTENT)` into a 32-bit bitmap the window's size.
   Below 150% display scaling (window DPI under 144) the copy is enlarged twice by GDI's halftone
   `StretchBlt` before OCR. The image OCR gets, enlarged or not, must fit OCR's
   `MaxImageDimension` (10,000 px a side here) and 10 million pixels (a full-HD window doubled is
   8.3 million; each copy of the image is then about 40 MB, freed as soon as the next exists): a
   window whose doubled image wouldn't fit is read as it is, and one that doesn't fit at all is not
   read.
4. **OCR.** `OcrEngine::TryCreateFromUserProfileLanguages`, on a `SoftwareBitmap` (BGRA8, alpha
   ignored). The text is its lines joined by line breaks.
5. **Words.** `extract` on that text as window text, with the recent pastes and blocked words as
   for capture. The words join the ticket's screen words, after them and without duplicates, under
   the same 20-word cap, so the stop list, the paste's seen words and learning treat them as screen
   words. Only a capture in time (150 ms) starts OCR; OCR's own result has no time limit, since the
   decoder has already started by then and only the stop list can use it.
6. **Late results.** OCR for a ticket that is gone, cancelled or whose stop list is already made
   is dropped. (An OCR that lands between the stop list and the paste reaches only the paste's seen
   words; accepted.) One OCR runs at a time; one still running after 5 s is abandoned and the next
   starts a new thread.

## Approaches considered

- **Windows.Media.Ocr on the window's own pixels (chosen).** Built in, local, fast (above), no new
  dependency or download.
- **A bundled OCR model (Tesseract, PaddleOCR).** A download and a runtime for what Windows does.
- **Screen copy (BitBlt) of the window's rectangle.** Picks up whatever covers the window, including
  Aedo's overlay and other apps' pop-ups: reads windows that weren't dictated into.

## Left to the builder

Threading details, the tests, and how the result reaches the ticket, within the decisions above.
