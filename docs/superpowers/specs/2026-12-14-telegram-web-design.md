# Win+Alt+V in Telegram Web: design

Issue #12 (the Telegram half). Owner's request, 2026-12-14: "Let's do the Telegram", with the lead to decide and test everything.

## Intent

The owner points at a voice message or a round video message in Telegram Web and presses Win+Alt+V, as in WhatsApp Web and Instagram, and its words appear on the card. Today Telegram works only when the owner downloads the file by hand: the watcher takes it from Downloads.

## What the probe found (2026-12-14, Chrome, Telegram Web K, UI in English)

Read with a privacy-safe UI Automation probe: control types, rectangles, class names, durations, short button labels; never message text.

- **Each message is a `Group` whose class list holds the token `bubble`**, plus tokens for its kind: `round` for a round video message, `photo`, `sticker`, `emoji-big`, `is-reply` and so on. Class names are Telegram's code, not user content.
- **A round video message**: `Button "Open media"` (class `attachment media-container`) holding an `Image` of class `video-round-canvas` (Invoke) and an `Image` of class `progress-ring`. Beside it, inside the bubble, `Button "Transcribe audio"` (class `bubble-beside-button--transcribe`): Telegram's own transcription, a Premium feature that sends the audio to Telegram.
- **Telegram's right-click menu can't be opened** through UI Automation: `IUIAutomationElement3::ShowContextMenu` returns OK on the bubble, its media button and an inner image, and nothing opens. Telegram has no "message options" button. So there is no way to Telegram's own Download without a real click.
- **Invoking the round's canvas plays it.** Telegram then shows a player bar at the top of the chat: a `Group` of class `pinned-container pinned-audio`, holding `Button "Pause"`/`"Play"` (class `pinned-audio-ico`), "Previous media", "Next media", "Playback speed", `Button "Close"` (class `pinned-audio-close`) and `Slider "Playback position"` (class `progress-line__seek`, inside a `Group` of class `pinned-audio-progress`) whose RangeValue is the position and the length in seconds (6.61 s for the probed message). Invoking the canvas again pauses; invoking Close removes the bar and stops playback.
- **Voice messages** (from Telegram Web K's source, `src/components/audio.tsx`; none was on screen): a row of class `audio is-voice`, with a play toggle of class `audio-toggle` (a `<div>` without a label unless Telegram's accessibility mode is on). They share the same playback controller as round videos, so they get the same player bar. To be confirmed on the device.
- **Telegram plays on**: when a voice or round message ends, Telegram's playback controller starts the next voice or round message of the chat (`appMediaPlaybackController.ts`, `onEnded` → `next()`). A listen that waits for silence would record the next message too.

## Approaches

1. **Listen, as for Instagram (chosen).** Press play through UI Automation, capture the browser's audio with its volume turned down (the existing `listen` machinery), stop when the player bar's slider reaches the end, then close the bar so Telegram doesn't play on. Costs real time (a message takes its own length to hear; round videos are at most 60 s). Works for round videos and voice messages, the two kinds Telegram users send as speech.
2. **Telegram's Download.** Out of reach: only in the right-click menu (can't be opened, above) or the full-screen media viewer, which flashes open, starts playing, and exists for ordinary videos only.
3. **Read Telegram's own copy** from the browser's storage. Telegram Web fetches media over its own encrypted protocol into Cache Storage, not the HTTP disk cache `listen/cached.rs` reads; reaching into it is a larger privacy surface for little gain on short messages. Dropped.

## Design

### Where

- **Site.** `Site::Telegram`: a Chromium browser (Chrome, Edge, Brave: the ones the app can listen to) whose window title holds "Telegram". Decided before any UI Automation call, like the others. Telegram Desktop (Qt, no web tree) and Telegram Web A (other markup) are out: in A the pick finds nothing and says "Nothing to transcribe here".
- **What the pick reads in Telegram.** Control types, rectangles and class names; the player's slider range. **No names at all**, not even button labels: Telegram's labels are translated, its classes are not, and reading no name means no message text can reach the app. Class names join the plain cache request (all sites: they are code, not content).

### The pick (`pick.rs`, `telegram_target`)

From the element under the pointer, walk up at most 12 parents to the first `Group` whose class tokens include `bubble`. Within that bubble's descendants:

- **Round video**: the bubble has the token `round`; the press target is the descendant of class token `video-round-canvas`. Kind `Video`, area = the canvas's rectangle (frames for descriptions, as for a sticker).
- **Voice message**: a bubble with the token `voice-message`; the press target is its descendant of token `audio-toggle`. Kind `VoiceMessage`, no area. (Revised after the live test: the `audio is-voice` element of the source is not in the UI Automation tree; the probe found the bubble's class and the toggle as its direct child.)
- Anything else, or no bubble: `NotANote`. A bubble holding both is a round (rounds carry a voice-form row for their transcript).

Only those two classes are ever invoked, so "Transcribe audio" can't be pressed: a test walks every element the fake Telegram tree offers and asserts that nothing else is invoked. The pick returns `Target::Telegram` with the press target, the chat's document (to find the player bar later) and the bubble's rectangle for the card.

### The listen (`listen/`, `pick_uia.rs`)

- **Kinds and app.** A round video is `Kind::Video`, a voice message `Kind::VoiceMessage`, both `App::Telegram`: the card says "Video from Telegram" / "Voice message from Telegram" with the existing strings; a round video may be described (frames from the screen, like a sticker); neither may end with no words as an error (`empty_ok`). The Instagram cache watch is keyed on the app (`App::Instagram`), not the kind, so Telegram's listen never reads the browser's cache.
- **The slider** is not there until the press: the page finds it lazily, under the document, as the `Slider` whose parent has class token `pinned-audio-progress`, and keeps it once found.
- **Stop rules** (`stop.rs`): Instagram's, plus one for a player that plays on (`Rules::plays_on`): once sound was heard and the slider was seen moving on one maximum, a reading with another maximum (more than 0.05 s off) or a value more than 1 s back means Telegram moved to the next message: `Stop::Ended`.
- **Putting things back** (`PutBack`): for Telegram the "press" that stops the item is the player bar's **Close** (found among the bar's descendants by class token `pinned-audio-close`), never the message again: Close stops whatever plays, ours or the next, and can't start anything. At a stop on the slider's end, Close comes at the predicted end (what the slider still shows left plus a 0.1 s margin for the sound on its way, at most 0.4 s), so the message's last words are kept; at a stop on the next message, and at Stop, ×, a dictation, the cap or a device change while it plays, at once. Every Telegram listen ends with Close if the bar is still there, so the chat is left as it was.
- Everything else is the existing listen: the checks, the refusal of a playing or muted browser, the volume journal and guardian, nothing heard in 5 s, the 600 s cap, the card.

### Playing faster (added after the first live test, at the owner's request)

A message is heard in real time, so a minute's message keeps the owner waiting a minute. Telegram's player bar has a speed menu, so the listen plays the message at 2× and brings the capture back to its own speed before it is transcribed.

- **Why back to its own speed.** The speed benchmark (docs/benchmarks/voice-notes.md, "Playback speed", 2026-12-11) heard the 309 clips at 2× as Chrome plays them (WSOLA, pitch kept): English WER 11.2% → 14.0%, Spanish 11.9% → 18.4%. Stretched back to their length first: 12.2% and 13.2%. So 2× as heard is ruled out; 2× and back costs about a point, for half the wait.
- **Setting it** (probed live 2026-12-14). The bar's `Playback speed` button (class token `btn-menu-toggle`, the only one in the bar) has Expand/Collapse, not Invoke. Expanding it shows a `Menu` of class token `playback-rate-menu` under the document, with four `RadioButton` items in tweb's order of `PLAYBACK_RATES`: 0.5×, 1×, 1.5×, 2×. The selected item (SelectionItem `IsSelected`) is the current speed. Invoking an item sets that speed at once and closes the menu. The page sets it as soon as the bar is found: it reads the current speed, and unless it is already 2× invokes the fourth item. Four items, exactly one selected, or nothing is changed and the message plays at the owner's speed.
- **Putting it back.** Telegram keeps the speed in its settings, shared by voice messages and round videos. Before the bar is closed (at the stop, and at the end) the page selects the speed it found. If the bar is gone first (the owner closed it), it can't, and says so in the log; Telegram then stays at 2× until the owner changes it. A crash during a listen leaves it at 2× the same way.
- **The stop rules** take the speed: the slider's slack is 0.3 s _of listening_ (0.6 s of slider at 2×), and what is left at the end is the slider's remainder divided by the speed, plus the margin.
- **Back to its own speed** (`listen/stretch.rs`). The listen notes the capture's position (whole 20 ms windows) when the speed changed, so the capture is in parts, each with its speed: before the change at the speed found, after it at 2×. Each part is stretched by its speed with the benchmark's WSOLA, in Rust, and the parts are joined. A capture all at 1× is kept as it is.

### Privacy

- Reads in Telegram: control types, rectangles, class names, the player's slider range. Never a name, a value or text.
- Invokes in Telegram: the round's canvas, the voice message's play toggle, the player bar's speed menu (expand, and its 2× item or the item it found selected) and its Close. Nothing else. The speed is put back as found.
- Logs: fixed strings, counts and ms; never a class name list, a coordinate or a title.
- No new network call; Telegram's "Transcribe audio" is in no table and can't be pressed.

## Non-goals

Telegram Desktop; Telegram Web A; Signal (the other half of #12); ordinary videos and audio files (they open the media viewer: the user downloads them by hand and the watcher takes them, as today).

## Verification

- Unit tests on fake trees for the pick (round, voice, photo, sticker, text, the Transcribe button under the pointer, no bubble, no class names, the walk's bound, names never read), on the stop rules (the next-message rule, before and after sound), on `PutBack` (Close at the predicted end, at once otherwise) and on the listen's order with a Telegram world (plays on into the next message; Close called; nothing pressed twice).
- On the device, with the owner's Telegram Web chat: a release build, Win+Alt+V on the round video message; check the log stages, the card's text against what is said, the Volume Mixer before and after, the bar closed, the next message not recorded. Voice messages when one is on screen.
