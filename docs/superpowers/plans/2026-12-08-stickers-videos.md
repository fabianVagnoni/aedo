# Sound stickers, videos and Instagram voice messages Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Videos saved from a messenger are transcribed like voice notes; Win+Alt+V on a WhatsApp sound sticker or an Instagram voice message plays it inaudibly and transcribes what it captured; with descriptions on, stickers and videos also get a one-or-two-sentence description from a local audio-and-vision model.

**Architecture:** The voice-notes module (`src-tauri/src/voice_notes/`) grows three parts. Files: the watcher and the shortcut learn videos (new kind, foreground rule, 60 s claim), and a video's sound goes through upstream's file jobs as before. Listening (`listen/`, `volume.rs`): the pick finds a sticker's sound button or Instagram's play button, the browser's audio sessions go to volume 1e-4 behind a journal and a guardian process, process loopback captures the browser's audio while the app presses play, and the capture becomes a WAV fed to the same file jobs. Descriptions (`describe/`, `frames.rs`): a second `llama-server` on Gemma 4 E4B gets the first 30 s of sound, three frames and Parakeet's words, and its answer is written into the History entry's text.

**Tech Stack:** Rust (Tauri 2, tauri-specta, `windows` 0.61: UI Automation, WASAPI process loopback and audio sessions, Media Foundation source reader, GDI), `image` 0.25 (PNG, already in the tree through Tauri), `reqwest` (loopback only), React + TypeScript + Tailwind, i18next.

**Spec:** `docs/superpowers/specs/2026-12-08-stickers-videos-design.md` (revision 2, approved 2026-12-08). It extends `docs/superpowers/specs/2026-12-07-voice-notes-design.md`; read both before any task. § numbers refer to the stickers-videos spec.

Revision 2 of this plan answers a review against the code (1 critical, 8 important, 14 minor). The main changes:

- The volume journal is per program, so a session created mid-listen is journaled before it is turned down.
- A browser with no audio session is never refused.
- Task 5 updates `pick_uia` so it builds.
- No names are cached outside Instagram's player.
- New features and crates are listed per task.
- Every COM call has an owning MTA thread.
- A listen gets its card id from a shared counter, and the pick replies before it listens.
- Non-Windows stubs are stated.
- The description server's device test sends the largest request.
- Rust and card changes for a new state share one commit.

## Global Constraints

- Everything here is Windows only. CI runs `cargo test` on Ubuntu: Windows-only code is `#[cfg(windows)]` with no-op stubs elsewhere; pure logic (rules, plans, request bodies, prompts) compiles and is tested everywhere.
- Fork code lives in `src-tauri/src/voice_notes/` (new: `listen/`, `volume.rs`, `frames.rs`, `describe/`) and `src/voicenote/`; upstream files get hooks of a few lines (AGENTS.md). `cleanup/server.rs` is ours and may be refactored.
- No network traffic of our own beyond the two new fixed-URL, SHA-256-verified model downloads (and the existing server binary asset). Requests to the description server go to `127.0.0.1` through a client built with `.no_proxy()`.
- Logs: counts, durations in ms, sizes in KB, History entry ids, fixed reason strings. Never a file name, a path inside Downloads, a window title, an exe name, a UIA name, coordinates, transcript text or description text. Never format an error from the file system, UIA, WASAPI, Media Foundation or the description server's body into a log or notice.
- Never invoke anything but the exact labels: WhatsApp options `Button` "Abrir opciones del mensaje" / "Open message options", Download `MenuItem` "Descargar" / "Download", sticker sound `Button` "Sonido del sticker" / "Sticker sound" (English provisional), Instagram play `Button` "Reproducir" / "Play" (English provisional). Never "Ver transcripción", never a reaction. In Instagram, read button names only among the player's direct children.
- Exact values (spec §5): video extensions `mp4 mov m4v webm`; `MAX_VIDEO_BYTES = 128 * 1024 * 1024`; foreground window 10 s; video claim 60 s, names starting `WhatsApp Video`; Instagram walk ≤ 4 parents; volume while listening `1e-4`, left-over tolerance `±1e-5`; capture gain `1e4`, clamp ±1; capture 16 kHz mono f32; refusal meter window 200 ms; sticker stop 1 s below −60 dBFS (20 ms windows) after sound; Instagram stop at slider max within 0.3 s, or 2 s still after sound; nothing heard 5 s; caps 30 s (sticker), 600 s (Instagram); put back: re-press, wait ≤ 2 s for silence, quiet ≤ 10 s; screen frames every 250 ms; description: first 30 s, silence below −50 dBFS RMS, ≤ 3 frames, ≤ 512 px long side, PNG, `temperature 0`, `max_tokens 120`, `cache_prompt false`, `chat_template_kwargs.enable_thinking false`, words cut ≤ 600 characters, request timeout 30 s, health and warm-up timeouts 180 s each, idle stop 2 min.
- Model assets (spec §5.4): `gemma-4-E4B-it-Q4_0.gguf` 4,590,807,392 B, sha256 `a555b900214b477d8880e7832e0b8925e139b0159640036b09fe472b6f2097f2`; `mmproj-gemma-4-E4B-it-Q8_0.gguf` 559,874,848 B, sha256 `9257f21a0f5358204b4a612cff83fad2e56412f4f607f0049331ce60c0cf9d34`; both from `https://huggingface.co/ggml-org/gemma-4-E4B-it-GGUF/resolve/main/<file>`.
- Description server args, verbatim: `-m <model> --mmproj <projector> -ngl 99 -c 4096 -np 1 --no-slots --jinja --reasoning off --no-webui -t 4 --host 127.0.0.1 --port <port>`, plus `--device VulkanN` from cleanup's `choose_vulkan_device`.
- Rust sends codes, never display strings. Every UI string goes through i18n, real English and Spanish, English copied to the other locales (`bun run check:translations`). Sentence case. Hints fit 215 px of 12 px text in English and Spanish.
- Upstream History reads and writes are called only from the module's own std threads (`tauri::async_runtime::block_on` where async), never from a Tauri listener or tokio worker.
- Checks before every commit: `cargo test --lib -j 6 -- <filter>` for the task, `cargo fmt --check` (from `src-tauri`), `cargo clippy --lib -j 6` without new warnings in touched files, `bun x prettier --check <changed files>`, `bun run lint` when TS changed, `bun run check:translations` when locales changed, `bun run test:voicenote` when `src/voicenote/` changed. Never `bun run format` repo-wide.
- Owner's laptop: builds at BelowNormal priority with `-j 6`; the dev app runs with `--no-watch` and is restarted only after telling the owner; tests never inject keys, move the mouse, steal focus, use the clipboard, or touch the owner's real History (use a separate data dir or a snapshot); on-device `#[ignore]` tests run only with `--exact`. No test turns down a program other than one it started itself, except the Task 9 device check, done with the owner. Commit `src/bindings.ts` only when the task changes commands or events, and only that regeneration (the stray `isLaptop` hunk stays out).
- Commits: one minimal feature per commit, conventional messages, files staged by name, ending with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.

## Review Focus

1. **The browser stays turned down after an abnormal end**: a panic on the listen thread, a COM callback panic, the default output device changing mid-listen, the app killed. Expected: volume back within a second (or at the next start). Task 7 `turn_down_guard_restores_on_drop`, Task 8 `guardian_restores_when_the_app_dies` (ignored, device), Task 12 `device_change_stops_and_restores`.
2. **Sound already playing in another tab, or the browser muted, when the user presses**: nothing is touched, the hint says why. Task 7 `playing_browser_is_refused`, `muted_browser_is_refused`; Task 12 `refusal_touches_no_volume`.
3. **A long video still being written** (Telegram Desktop writes in place; a 100 MB file arriving over a minute): taken once when stable, not dropped at the voice-notes 30 s candidate timeout. Task 2 `slow_video_is_taken_when_stable_after_sixty_seconds` (videos get a 120 s timeout).
4. **Win+Alt+V pressed again during a listen, or ten stickers in a row**: the second press stops the first listen, never starts another; each sticker gets its own item; the journal never takes 1e-4 as an original. Task 7 `existing_entry_keeps_its_original`; Task 12 `press_during_listen_stops_it`.
5. **Descriptions under load** (10 stickers, or the server failing to start): words show at once, descriptions run one at a time in order, a failed start fails the queued descriptions quickly instead of retrying per item. Task 16 `describe_queue_is_ordered`, `failed_start_fails_queued_items_without_retrying`.

## Principles (owner-required)

- **Documentation:** each new file opens with module docs stating the rules it enforces and the spec section; Task 17 writes the architecture section, AGENTS.md line, README paragraph and THIRD_PARTY_NOTICES; Task 18 the benchmark page.
- **Parsimony:** reuse upstream file jobs, the claim, tidy, card and pick machinery, cleanup's server launcher and `choose_vulkan_device`, `assets.rs`, the read-aloud download pattern. No new crates beyond two already in `Cargo.lock` as transitive dependencies, now direct: `image` 0.25.9 (`default-features = false, features = ["png"]`, Task 3) and `base64` 0.22 (Task 14). WASAPI through `windows` 0.61 directly, in the same style as the rest of the app (the spike's `wasapi` crate wraps a different `windows` version and doesn't cover session enumeration). New `windows` features, each added by the task that first needs it: `Win32_Media_MediaFoundation` (Task 3), `Win32_Media_Audio` and `Win32_System_Diagnostics_ToolHelp` (Task 7).
- **Modularity:** each task is one commit unless marked; no task depends on a later one; until Task 12 the shortcut answers "Nothing to transcribe here" on stickers and Instagram, so every commit ships working software. A Rust change that emits a new state ships with the card's handling of it in the same commit, so no commit shows a missing key.
- **COM threads:** every WASAPI, Media Foundation and UI Automation call runs on a thread that called `CoInitializeEx(COINIT_MULTITHREADED)` itself and stays alive while its objects (notification registrations above all) must live: the UIA worker (pick and listen), `voice-notes-volume` (start-up restore and its watch, Task 7), the feed thread (Media Foundation, Task 3), a fresh MTA thread joined with a 2 s timeout for `on_exit` (tao's main thread is already STA), and the guardian's `main`.
- **Non-Windows builds:** every `#[cfg(windows)]` function another module calls has a stub elsewhere returning `None`, an empty `Vec`, `false` or an `Unsupported` error, stated in its task. `main.rs` calls `is_guardian_invocation` on every OS.

## File Structure

| File                               | Responsibility                                                                                                                             |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| `voice_notes/files.rs`             | + `Kind`, `App::Instagram`, video names, `MAX_VIDEO_BYTES`, `messenger_in_front`, neutral names by kind                                    |
| `voice_notes/watch.rs`             | + `Front` trait and the foreground readings, `Taken.kind`, per-kind cap and timeout                                                        |
| `voice_notes/claim.rs`             | + video claims (60 s, `WhatsApp Video`)                                                                                                    |
| `voice_notes/pick.rs`              | + `Site`, `Target`, sticker/video/album rows, `find_player` for Instagram, `Tree::{children, range}`                                       |
| `voice_notes/pick_uia.rs`          | + Instagram window check, the new tree calls, the listen job on the UIA worker                                                             |
| `voice_notes/frames.rs`            | Video info and frames from a file (Media Foundation); sticker frames from the screen and their keep rules; PNG at ≤ 512 px                 |
| `voice_notes/volume.rs`            | Sessions of a program on every active output device, the journal, turn down / restore plans, refusals, session-created watch, the guardian |
| `voice_notes/listen/mod.rs`        | One listen: checks, turn down, capture, press, stop, put back, WAV                                                                         |
| `voice_notes/listen/capture.rs`    | Process loopback capture (include tree), gain, default-device watch                                                                        |
| `voice_notes/listen/stop.rs`       | Pure stop rules over 20 ms windows and slider readings                                                                                     |
| `voice_notes/describe/mod.rs`      | Assets, the engine (start on demand, idle stop, dictation first, exit), the queue thread, the setting command, download commands and event |
| `voice_notes/describe/server.rs`   | Server args, start through cleanup's launcher, warm-up                                                                                     |
| `voice_notes/describe/request.rs`  | Prompts, request body, silence, words cut, WAV bytes, response parse                                                                       |
| `voice_notes/mod.rs`               | Items gain kind, description, listening; new messages; feed reads video info and frames                                                    |
| `voice_notes/card.rs`              | + Stop command                                                                                                                             |
| `src/voicenote/*`                  | Kind labels, new states, Listening, description                                                                                            |
| `src/hooks/useDescribeDownload.ts` | Progress, Retry, Remove for the description model                                                                                          |

Upstream hooks: `managers/transcription_jobs.rs` (empty is fine), `main.rs` (guardian mode), `lib.rs` (`RunEvent::Exit`, commands, event, startup restore), `settings.rs` (`describe_enabled`), `Cargo.toml` (two features, `image`), `src/stores/settingsStore.ts`, `src/components/panel/GeneralPage.tsx`, `src/overlay/RecordingOverlay.tsx` (hint union), locales, docs. Fork file refactored: `cleanup/server.rs` (`launch`).

---

### Task 0: Device facts (controller, with the owner)

Not code. Results go in the SDD ledger; Tasks 5, 6 and 12 follow them, and the spec gets a revision note where they differ.

- [ ] **Step 1:** Copy the spike's clips and models list into the repo's ignored bench folder so a reboot can't lose them: `scratchpad\omni\clips\*` → `.bench/describe/clips/`, `scratchpad\omni\REPORT.md` → `.bench/describe/REPORT.md`. The 5 GB GGUFs stay where they are.
- [ ] **Step 2:** The owner opens a WhatsApp chat of their choice in Chrome. With the probe (`scratchpad\wa-probe.ps1`, owner-triggered with `! powershell … -Tag <tag>`), record: a single-video row's shape (control types and sizes, whether the length button is the only button with a duration name, and which button holds the thumbnail `Image`); the sticker sound button's name and state while its sound plays and after it ends.
- [ ] **Step 3:** The owner downloads one WhatsApp video by hand: record its file name pattern (does it start with `WhatsApp Video`?), extension, and whether it arrives as `.crdownload` first.
- [ ] **Step 4:** On an Instagram voice message, playing and after it ends: the slider's `RangeValue` maximum and value (probe extension: print `RangeValuePattern` `Maximum` and `Value`), and the English labels if the owner can switch Instagram to English (else "English unverified").
- [ ] **Step 5:** Record WhatsApp Desktop and Firefox as "listening not supported" (spec non-goal) and Edge as "to check in Task 12".

### Task 1: Empty words are a result (spec §5.5, hook)

**Files:** Modify `src-tauri/src/managers/transcription_jobs.rs` (hook, a few lines).

**Interfaces — Produces:**

- `pub fn transcribe_file_empty_ok(&self, path: PathBuf) -> Result<HistoryEntry>` — as `transcribe_file`, and the entry id goes into `Jobs::empty_ok: HashSet<i64>` before it is queued.
- In `run_job`, empty text: if `jobs.empty_ok.remove(&entry.id)` → `Ok(JobEnd::Finished { post_process_failed: false })` with the entry's text left empty (no `update_transcription`, no error, no notice); otherwise upstream's `Err("Recording contains no speech")` unchanged. The id is also removed from `empty_ok` when its job ends any other way or is cancelled.

- [ ] **Step 1: Failing tests** (`transcription_jobs.rs` tests; keep the upstream file's addition small): `empty_ok_ids_are_taken_once` (`Jobs::default()`, mark 7, `take_empty_ok(7)` → true, again → false, `take_empty_ok(8)` → false); `cancel_forgets_empty_ok` (mark 7, `unqueue`/cancel path → `take_empty_ok(7)` false). Factor the decision as `fn on_empty_text(empty_ok: bool) -> Result<JobEnd>` and test `empty_text_is_an_error_unless_empty_ok`.
- [ ] **Step 2:** `cargo test --lib -j 6 -- transcription_jobs` — fails. **Step 3:** implement. **Step 4:** passes; the existing tests still pass.
- [ ] **Step 5:** Commit `feat(voice-notes): file jobs may finish with no words`.

### Task 2: Which saved files are videos, and the foreground rule (spec §5.2)

**Files:** Modify `voice_notes/files.rs`, `voice_notes/watch.rs`, `voice_notes/mod.rs` (callers compile: pass `&WindowFront`, map `Taken.kind`; no behaviour beyond that).

**Interfaces — Produces:**

- `files.rs`: `pub(crate) enum Kind { VoiceNote, Video, Sticker, VoiceMessage }` (same derives as `App`, snake_case); `App` gains `Instagram`; `Wants` gains `Video` and `IfMessengerInFront`; `pub(crate) const VIDEO_EXTENSIONS: [&str; 4] = ["mp4", "mov", "m4v", "webm"]`; `pub(crate) const MAX_VIDEO_BYTES: u64 = 128 * 1024 * 1024;`; `pub(crate) fn kind_of(file_name: &str) -> Kind` (video extension → `Video`, else `VoiceNote`); `pub(crate) fn max_bytes(kind: Kind) -> u64`; `pub(crate) fn messenger_in_front(exe: &str, title: &str) -> Option<App>` (`Telegram.exe` → Telegram, `Signal.exe` → Signal, `chrome.exe|msedge.exe|brave.exe|firefox.exe` with "WhatsApp" → WhatsApp, with "Telegram" → Telegram, case-insensitive); `neutral_name(app: App, kind: Kind, ext: &str) -> String` (Video: `Video from WhatsApp.mp4`, `Video.mp4`; Sticker: `Sticker from WhatsApp.wav`; VoiceMessage: `Voice message from Instagram.wav`; VoiceNote unchanged).
- `wants` order: partial → `No`; video extension named `WhatsApp Video…` or `signal-…` → `Video`; the voice-notes rules (unchanged); any other audio (`ogg opus oga m4a mp3 aac wav weba`) or video extension → `IfMessengerInFront`; else `No`. In the `Telegram Desktop` folder a video is `Video`.
- `watch.rs`: `pub(crate) trait Front { fn messenger(&self) -> Option<App>; }`; `pub(crate) struct WindowFront;` (Windows: `GetForegroundWindow`, `selection::windows_desktop::exe_name`, `InternalGetWindowText` ≤ 512 units; stub `None` elsewhere); `tick(&mut self, now: Instant, folder: &dyn Folder, front: &dyn Front) -> Vec<Taken>`. `front.messenger()` is called only on ticks where a directory was listed, before that tick's new names are judged; readings `(Instant, Option<App>)` are kept 10 s. A claim-only watcher's baseline (`new_since`) never takes `IfMessengerInFront` names. Known limit, as the spec words the rule: a browser download that takes more than 10 s from its partial name to its final name, with the messenger no longer in front, isn't taken; noted in the architecture doc. A new name with `IfMessengerInFront` becomes a candidate only if some reading in the last 10 s is `Some(app)`, which becomes its app; else it is ignored for good. (The readings taken when the partial name appeared stand in for the spec's "keeps every new name for 10 s": the same evidence, without keeping names.) `Taken` gains `kind: Kind`; `too_big = size > max_bytes(kind)`; a video candidate times out after 120 s instead of 30 s (Review Focus 3).

- [ ] **Step 1: Failing tests.** `files.rs`: `messenger_videos_are_wanted` (`"WhatsApp Video 2026-12-08 at 10.00.00.mp4"`, `"signal-2026-12-08-100000.mp4"` → `Video`; `"holiday.mp4"` → `IfMessengerInFront`; `"WhatsApp Video x.mp4.crdownload"` → `No`); `other_audio_needs_a_messenger_in_front` (`"song.mp3"` → `IfMessengerInFront`; `"report.pdf"` → `No`); `video_cap_is_128_mb`; `messenger_windows_are_recognised` (`("Telegram.exe", "")` → Telegram; `("chrome.exe", "Telegram Web - Google Chrome")` → Telegram; `("msedge.exe", "(2) WhatsApp - Edge")` → WhatsApp; `("chrome.exe", "YouTube")`, `("Code.exe", "WhatsApp notes")` → None); `neutral_names_by_kind`. `watch.rs` with a `FakeFront` (a `Cell<Option<App>>` and a call counter): `messenger_named_video_is_taken_as_video`; `unknown_name_counts_when_a_messenger_was_in_front` (front Telegram when `Unconfirmed 1.crdownload` appears, front YouTube 3 s later when it becomes `clip.mp4` → taken, `App::Telegram`); `unknown_name_without_a_messenger_is_ignored`; `reading_older_than_ten_seconds_does_not_count`; `front_is_read_only_when_a_folder_changed` (counter stays 0 over idle ticks); `slow_video_is_taken_when_stable_after_sixty_seconds`; `video_over_128_mb_is_too_big`.
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes::files voice_notes::watch` — fails. **Step 3:** implement. **Step 4:** passes, and the existing voice-notes tests too.
- [ ] **Step 5:** Commit `feat(voice-notes): videos and audio from a messenger in front count`.

### Task 3: A video's information and frames (spec §5.4 "Frames", file part)

**Files:** Create `voice_notes/frames.rs`, `scripts/make_video_fixtures.py`, `scripts/requirements-video-fixtures.txt` (pinned `imageio-ffmpeg` with hashes, like `scripts/requirements-fixtures.txt`), `src-tauri/tests/fixtures/video_3s_h264_aac.mp4`, `src-tauri/tests/fixtures/video_2s_no_audio.mp4` (160×120, colour bars and a 440 Hz tone; each ≤ 100 KB); Modify `Cargo.toml` (`Win32_Media_MediaFoundation`; `image = { version = "0.25.9", default-features = false, features = ["png"] }`).

**Interfaces — Produces:**

- `pub(crate) type Png = Vec<u8>;`
- `pub(crate) struct VideoInfo { pub duration: Duration, pub has_audio: bool }`
- `pub(crate) fn frame_times(duration: Duration) -> [Duration; 3]` — 5 %, 50 %, 95 %.
- `pub(crate) fn fit(width: u32, height: u32, long_side: u32) -> (u32, u32)` — never upscales; keeps the aspect; each side ≥ 1.
- `pub(crate) fn to_png(bgra: &[u8], width: u32, height: u32) -> Option<Png>` — scales to `fit(.., 512)` (`image::imageops::resize`, `Triangle`), drops alpha, encodes PNG.
- `#[cfg(windows)] pub(crate) fn video_info(path: &Path) -> Option<VideoInfo>` and `pub(crate) fn video_frames(path: &Path, duration: Duration) -> Vec<Png>` — `MFCreateSourceReaderFromURL` with `MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING`, `MFVideoFormat_RGB32`, `SetCurrentPosition` at each `frame_times`, first sample after it; duration from `MF_PD_DURATION`; `has_audio` from selecting `MF_SOURCE_READER_FIRST_AUDIO_STREAM`. `MFStartup`/`MFShutdown` around each call on the calling thread (COM multithreaded). Rows are read with the output type's `MF_MT_DEFAULT_STRIDE` and cropped to `MF_MT_MINIMUM_DISPLAY_APERTURE` when present (a 1080p H.264 frame decodes as 1088 rows); a negative stride means bottom-up. Any failure → `None` / fewer frames, logged as a fixed reason. Non-Windows stubs: `video_info` → `None`, `video_frames` → empty.

- [ ] **Step 1: Failing tests:** `frame_times_are_five_fifty_ninety_five_percent` (10 s → 0.5, 5, 9.5 s); `fit_never_upscales_and_keeps_aspect` (`fit(1920,1080,512)` → (512,288); `fit(300,200,512)` → (300,200); `fit(10000,1,512)` → (512,1)); `png_round_trips` (a 4×2 BGRA buffer → PNG decodes with `image` to 4×2 RGB with the same colours). Windows, `#[ignore]` device: `video_info_reads_the_fixtures` (3 s ± 0.1, has audio; the no-audio fixture: 2 s, no audio); `three_frames_from_the_fixture` (3 PNGs, each decodes, 160×120, and the fixture's top colour bar is at the top: orientation).
- [ ] **Step 2:** generate the fixtures (`python scripts/make_video_fixtures.py` in `.bench/venv-audio` after `pip install --require-hashes -r scripts/requirements-video-fixtures.txt`); `cargo test --lib -j 6 -- voice_notes::frames` — fails. **Step 3:** implement. **Step 4:** passes; run the two ignored tests with `--exact`.
- [ ] **Step 5:** Commit `feat(voice-notes): read a video's length, sound track and three frames`.

### Task 4: Videos through the module and the card (spec §5.2, §5.7)

One commit (Rust and card together: the card must know every state the module emits).

**Files:** Modify `voice_notes/mod.rs`, `src/voicenote/{VoiceNoteCard.tsx,voiceNote.ts,voiceNote.test.ts}`, locales.

**Interfaces:**

- Consumes: Task 1 `transcribe_file_empty_ok`; Task 2 `Kind`, `Taken.kind`, `neutral_name`; Task 3 `video_info`.
- Produces:
  - `VoiceNote` gains `kind: Kind` and `description: Option<String>` (always `None` until Task 16) and `describe: DescribeState` with `#[serde(rename_all = "snake_case")] pub enum DescribeState { None, Describing, Failed }` (only `None` until Task 16).
  - `NoteState` gains `NoSound` and `CouldNotPlay` (the latter used from Task 12). An item `Done` with empty text means "no words".
  - `fn empty_ok(kind: Kind) -> bool` — true for `Video`, `Sticker`, `VoiceMessage`.
  - Feed: for `Kind::Video`, `video_info(&copy)` before submitting; `has_audio == false` → `Msg::NoSound { card_id }`, not submitted; empty-ok kinds go through `transcribe_file_empty_ok`. When `video_info` can't open the file, the video is submitted anyway and an error ends as `Failed`, as for a voice note (the error's text is never read).
  - `on_finished(text: Option<&str>, kind: Kind) -> Option<NoteState>` keeps an empty-ok item as `Done` with empty text instead of removing it. A video that finishes with no words and whose History WAV is silent (`pub(crate) fn is_silent(samples: &[f32]) -> bool`, RMS below −50 dBFS; read only when the words are empty) becomes `NoSound` (spec §5.2: no track or silent audio).
  - A too-big video gets `NoteState::TooBig`, shown as `voiceNote.state.tooBig` "Too big to transcribe by itself. Drop it on Local Voice to transcribe it." / "Demasiado grande para transcribirlo solo. Suéltalo en Local Voice para transcribirlo." (`TooLong` keeps its voice-note text).
  - Frontend: `kindKey(kind)`, the header shows "Video from WhatsApp" style labels (`voiceNote.kind.voiceNote|video|sticker|voiceMessage` with `{{app}}`), `voiceNote.app.instagram`; states `voiceNote.state.noSound` "This video has no sound" / "Este vídeo no tiene sonido", `voiceNote.state.noWords` "No words in this sticker" / "Este sticker no tiene palabras" (for a sticker; a video or voice message with no words shows `voiceNote.state.noSpeech` "No one speaks" / "Nadie habla"), `voiceNote.state.couldNotPlay` "Couldn't play it" / "No se pudo reproducir".

- [ ] **Step 1: Failing tests** (`mod.rs`): `videos_and_listened_items_may_have_no_words` (`empty_ok`); `finished_without_text_keeps_an_empty_ok_item` (`on_finished(Some(""), Kind::Video)` → `Some(Done)`; `Kind::VoiceNote` → `None`, unchanged); `video_without_sound_is_not_submitted` (the feed loop with a fake `info` returning `has_audio: false` → `Msg::NoSound`, submit never called); `copy_path_uses_the_kind` (`Video from WhatsApp.mp4`); `silent_video_without_words_has_no_sound` (zeros → `NoSound`; speech-level noise → `Done` with empty text); `too_big_video_is_too_big_not_too_long`. Frontend: `kindKey` for each kind; the no-words key per kind.
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes` and `bun run test:voicenote` — fail. **Step 3:** implement the module, then the card (bindings regenerated by one debug run). **Step 4:** both pass; lint, prettier, `check:translations`. Extend `voice_notes_demo` with one item per new state and kind; screenshot the card alone (PrintWindow) light/dark, English/Spanish.
- [ ] **Step 5:** Commit `feat(voice-notes): saved videos are transcribed and shown` (screenshots under `docs/screenshots/voice-notes/`).

### Task 5: What is under the pointer: stickers, videos, albums, Instagram's player (pure, spec §5.3)

**Files:** Modify `voice_notes/pick.rs`, and `voice_notes/pick_uia.rs` so the commit builds on Windows: `UiaTree` implements the three new `Tree` methods (`children` through the plain cache request; `child_buttons` through the labelled one, scoped to direct children; `range` through `IUIAutomationRangeValuePattern`), imports `site_of` instead of `is_whatsapp`, and calls the new `find_and_save`, mapping `Outcome::Listen` to `Miss::NotANote` until Task 12.

**Interfaces — Produces:**

- `pub(crate) const STICKER_SOUND_LABELS: [&str; 2] = ["Sonido del sticker", "Sticker sound"];` `pub(crate) const PLAY_LABELS: [&str; 2] = ["Reproducir", "Play"];` (Task 0 may correct the English.) `pub(crate) const IMAGE: i32 = 50006; GROUP: i32 = 50026;` pinned to the SDK in the existing `#[cfg(windows)]` test.
- `pub(crate) enum Site { WhatsApp, Instagram }`; `pub(crate) fn site_of(exe: &str, title: &str) -> Option<Site>` — WhatsApp as `is_whatsapp` (which it replaces); Instagram: `chrome.exe|msedge.exe|brave.exe` with "Instagram" in the title.
- `pub(crate) fn listens_in(exe: &str) -> bool` — `chrome.exe|msedge.exe|brave.exe`.
- `Tree` gains `fn children(&self, e: &Self::El) -> Vec<Self::El>` (direct children with control type and rect cached, **never names**: at Instagram's walk height the siblings are message bubbles and chats named with their text, and a labelled cache request would copy that text into our process), `fn child_buttons(&self, e: &Self::El) -> Vec<Self::El>` (direct `Button` children with names cached; called only on the element already identified as the player), and `fn range(&self, e: &Self::El) -> Option<(f64, f64)>` (`RangeValue` value, maximum).
- `pub(crate) struct Sticker<E> { pub sound: E, pub area: Rect, pub bubble: Rect }`; `pub(crate) struct Player<E> { pub play: E, pub slider: E, pub length_secs: Option<f64>, pub bubble: Rect }`.
- `pub(crate) enum Target<E> { VoiceNote(Note<E>), Video(Note<E>), Sticker(Sticker<E>), Player(Player<E>) }`; `Miss` gains `Album` and `NoListen` (sticker in a browser that can't listen).
- `pub(crate) fn find_target<T: Tree>(t: &T, x: i32, y: i32, site: Site, exe_listens: bool) -> Result<Target<T::El>, Miss>` — WhatsApp row decision in spec order: voice note (slider `m:ss/m:ss`), sound sticker (a `Button` named exactly a sticker-sound label; `area` = rect of the row's other `Button` that contains an `Image` ≥ 100 px each side; `!exe_listens` → `Miss::NoListen`), video (exactly one `Button` whose name `parse_clock`s, no other button containing an `Image` ≥ 100 px; length from that name), album (more than one duration or photo button) → `Miss::Album`, else `Miss::NotANote`. Instagram: from the hit, walk up ≤ 4 parents to the first element whose `children` include a `Slider` and a `Button` (types only); then `child_buttons` of that element, and a `Button` named exactly a play label → `Player` (length = `range(slider).1`), else `NotANote`. `find_and_save` keeps its budgets and only saves `VoiceNote` and `Video`; the other targets come back unsaved for the caller.
- `pub(crate) enum Outcome<E> { Saved { saved: Saved, kind: Kind }, Listen(Target<E>) }`; `find_and_save(tree, x, y, site, exe_listens, pressed, now, sleep) -> (Result<Outcome<T::El>, Miss>, Stages)` — saves `VoiceNote` and `Video` targets as before; returns `Sticker` and `Player` targets unsaved, with their elements, for the worker that found them.
- `parse_clock` becomes `pub(crate)`.

- [ ] **Step 1: Failing tests** with the existing `FakeTree` (add `children`, `child_buttons`, `range`, and a recorder of every element whose name was fetched, by `name()` or by a labelled call such as `find_all` or `child_buttons`): `sticker_row_is_a_sticker_with_its_area`; `sticker_in_firefox_is_no_listen`; `single_video_row_is_a_video_with_its_length` (button "0:31" → 31); `album_row_is_an_album_and_nothing_is_invoked`; `photo_row_is_nothing`; `voice_note_still_found_first`; `instagram_player_is_found_from_the_slider` and `…_from_the_play_button`; `instagram_player_found_inside_a_waveform_button`; `instagram_walk_stops_after_four_parents`; `instagram_reads_no_name_outside_the_player` (message bubble buttons named with text, siblings of the player and of its ancestors: none of them is ever in the fetched-names record); `instagram_never_offers_ver_transcripcion` (a "Ver transcripción" button in the player is never the target and never invoked); `sites_are_recognised` (`("chrome.exe","Instagram • Mensajes - Google Chrome")` → Instagram; `("firefox.exe","Instagram")` → None; WhatsApp cases from `whatsapp_windows_are_recognised`).
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes::pick` — fails. **Step 3:** implement. **Step 4:** passes, and `cargo build --lib -j 6` on Windows (the owner's machine) builds `pick_uia`.
- [ ] **Step 5:** Commit `feat(voice-notes): tell stickers, videos, albums and Instagram's player apart`.

### Task 6: Win+Alt+V saves a WhatsApp video (spec §5.2 "The shortcut's videos", §5.3)

**Files:** Modify `voice_notes/pick_uia.rs` (window check returns `Site`, whether the exe listens, its pid and root), `voice_notes/claim.rs`, `voice_notes/mod.rs`, `src/overlay/RecordingOverlay.tsx` (hint union), locales.

**Interfaces:**

- `pick_uia::at_pointer() -> Option<Pointer>` replaces `whatsapp_at_pointer`; `Pointer` gains `site: Site`, `listens: bool`, `pid: u32` (owner of the root window), `root: isize` (root HWND).
- `Picked` gains `kind: Kind` (`VoiceNote` or `Video`).
- `claim.rs`: `Claim` gains `kind: Kind`; `pub(crate) fn window(kind: Kind) -> Duration` (10 s voice note, 60 s video); `belongs` checks names by kind (`WhatsApp Video` for videos).
- Tidy applies to claimed videos under the same rules (`tidy::Saved` from the video's `Taken`, slider length = the button's).
- Hints: the key `overlay.hint.pointAtVoiceNote` is replaced by `overlay.hint.nothingToTranscribe` "Nothing to transcribe here" / "Aquí no hay nada que transcribir" in every locale (English text in the others; a new key, so no locale keeps the old meaning) and `HINT_POINT` names it; new `openVideoFirst` "Open the video first" / "Abre el vídeo primero" (`Miss::Album`), `stickersInChrome` "Stickers work in Chrome or Edge" / "Stickers: solo en Chrome o Edge" (`Miss::NoListen`). Until Task 12, a `Sticker` or `Player` target → `HINT_POINT`.

- [ ] **Step 1: Failing tests:** `claim.rs` `video_claim_waits_sixty_seconds`, `video_claim_takes_whatsapp_video_names_only`, `voice_note_claim_unchanged`; `mod.rs` `hint_for` covers `Album` and `NoListen`; `tidy.rs` `claimed_video_with_text_is_tidied` and `claimed_video_without_words_is_kept` (an entry with no words is deleted at the next start with its WAV, so the video stays in Downloads; intended).
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes` — fails. **Step 3:** implement. **Step 4:** passes; lint; `check:translations`.
- [ ] **Step 5:** Commit `feat(voice-notes): Win+Alt+V saves the WhatsApp video under the pointer`. The controller then checks it once with the owner on a single-video row (Task 0's shape) before Task 7.

### Task 7: The browser's audio sessions, the journal and the refusals (spec §5.5 step 2–3, §5.6 layers 1, 2, 4)

**Files:** Create `voice_notes/volume.rs`; Modify `Cargo.toml` (`Win32_Media_Audio`, `Win32_System_Diagnostics_ToolHelp`), `voice_notes/mod.rs` (`pub(crate) mod volume;`; `start` spawns the `voice-notes-volume` thread, which runs the start-up restore and owns its watch).

Why the journal is per program and not only per session: when the WhatsApp tab is silent, Chrome often has no audio session at the press. Its session appears during the listen and is turned down from the session-created notification; if that left no journal entry, a crash would leave Chrome quiet and the guardian would find nothing to restore.

**Interfaces — Produces:**

- `pub(crate) const QUIET: f32 = 1e-4; const LEFTOVER: f32 = 1e-5;`
- `pub(crate) struct Session { pub device: String, pub id: String, pub pid: u32, pub exe: String, pub volume: f32, pub muted: bool, pub active: bool, pub peak: f32 }` (`exe`: the full image path; `id`: the session instance id).
- `pub(crate) trait Mixer { fn sessions(&self) -> Vec<Session>; fn set_volume(&self, device: &str, id: &str, volume: f32) -> bool; }` — every active render endpoint.
- `#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)] pub(crate) struct Journal { pub programs: Vec<Program> }`, `Program { pub exe: String, pub devices: Vec<Original> }`, `Original { pub device: String, pub volume: f32 }`. A program with no `Original` for a device is **pending** there: its sessions on that device are restored by the left-over rule (`QUIET ± LEFTOVER` → 1.0, anything else untouched). `pub(crate) fn load(path: &Path) -> Journal` (missing or bad → empty); `pub(crate) fn save(path: &Path, j: &Journal) -> io::Result<()>` (write `<path>.tmp`, flush, rename; an empty journal deletes the file).
- `pub(crate) fn tree_pids(root: u32, all: &[(u32, u32)]) -> HashSet<u32>` — root and direct children from (pid, parent) pairs (`CreateToolhelp32Snapshot` in the real caller).
- `pub(crate) enum Refusal { Playing, Muted }`; `pub(crate) fn refusal(browser: &[Session], peaks_over_200ms: &[f32]) -> Option<Refusal>` — no sessions → `None` (the usual state of a silent browser); `Muted` only when there is at least one session and every one is muted; `Playing` if any session is active with a peak > 0.
- `fn original_of(volume: f32) -> f32` — `QUIET ± LEFTOVER` → 1.0, else the volume.
- `pub(crate) fn plan_turn_down(j: &Journal, exe: &str, browser: &[Session]) -> (Journal, Vec<(String, String, f32)>)` — adds the program if absent (pending, even with no sessions at all), adds an `Original` per device that has a session and no entry (`original_of(session volume)`); an existing `Original` is kept, never re-read; every session goes to `QUIET`.
- `pub(crate) fn plan_created(j: &Journal, exe: &str, device: &str, volume_now: f32) -> Journal` — a session that appeared while turned down: if the program has no `Original` for that device, adds `original_of(volume_now)` (Windows has already applied the program's remembered volume when the notification arrives).
- `pub(crate) fn plan_restore(j: &Journal, live: &[Session], exe: Option<&str>) -> (Journal, Vec<(String, String, f32)>)` — every live session of a journaled program back to its device's `Original`, or by the left-over rule where pending; a program that had live sessions is removed, one with none is kept; `exe: Some` limits it to one program. Programs not in the journal are never touched.
- `pub(crate) struct TurnedDown<'a, M: Mixer>` — `turn_down(mixer, journal: &Mutex<Journal>, journal_path, exe, browser) -> Result<TurnedDown, ()>` returns after saving the journal and only then setting volumes; `created(&self, device, id, volume_now)` journals through `plan_created` and saves, then sets `QUIET` (the `SessionWatch` callback calls it); `restore(self)` and `Drop` both restore that program (catching panics). The journal lives behind one `Mutex` shared by the guard and the callback.
- `#[cfg(windows)] pub(crate) struct WasapiMixer` (`IMMDeviceEnumerator::EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)`, `IAudioSessionManager2`, `IAudioSessionControl2`, `ISimpleAudioVolume`, `IAudioMeterInformation`; process image path via `QueryFullProcessImageNameW`); `pub(crate) struct SessionWatch` — `start(exes: Vec<String>, on_created: impl Fn(&str device, &str id, u32 pid, f32 volume_now) + Send + Sync + 'static) -> Option<SessionWatch>`, `RegisterSessionNotification` on every active endpoint (after `GetSessionEnumerator`, as required), the callback filters by exe, runs inline and catches panics; `Drop` unregisters. Created and dropped on the same MTA thread.
- Never the registry, the system volume, the default device or a session's mute.
- `#[cfg(all(test, windows))] pub(crate) fn play_tone_child(secs: u32) -> std::process::Child` — writes a 440 Hz WAV at −40 dBFS (quiet, so it is barely audible before it is turned down; the owner is told before the device tests run) with hound to a fresh temp dir and starts `powershell -NoProfile -Command "(New-Object Media.SoundPlayer '<wav>').PlaySync()"`: a program the test started itself, the only kind a test may turn down. Reused by Tasks 8 and 9.
- `pub(crate) fn journal_path(app) -> PathBuf` = `<app data>/listen_volume.json`; `pub(crate) fn restore_at_start(app)` — on the `voice-notes-volume` thread (MTA, lives for the app's life): `plan_restore(load, live, None)`, apply, save; for programs left (not running), a `SessionWatch` owned by that thread restores each new session of that program, then saves the journal without it.
- Non-Windows stubs: `WasapiMixer::sessions` → empty, `SessionWatch::start` → `None`, `restore_at_start` does nothing.

- [ ] **Step 1: Failing tests** with a `FakeMixer` (a `RefCell<Vec<Session>>` and a log of sets): `first_turn_down_journals_the_original_first` (journal saved before any set); `turn_down_with_no_sessions_journals_the_program_as_pending`; `session_created_mid_listen_is_journaled_before_it_is_turned_down` (`created` at volume 0.6 → journal holds 0.6 for that device before the set; a later restore puts 0.6 back); `pending_program_restores_a_quiet_session_to_full` (crash case: program pending, live session at 1e-4 → 1.0); `existing_entry_keeps_its_original` (journal says 0.8, live is 1e-4 → original stays 0.8); `quiet_session_without_entry_is_a_leftover` (1e-4 + 5e-6 at turn down → journaled as 1.0); `user_low_volume_is_kept` (0.05 → journaled and restored as 0.05; a program not in the journal at 0.05 is never touched); `two_programs_keep_separate_entries`; `restore_reaches_a_session_that_appeared_later`; `restore_keeps_programs_not_running`; `mute_is_never_changed`; `turn_down_guard_restores_on_drop` (and on a panic inside the guarded scope, `catch_unwind`); `save_is_atomic` (a leftover `.tmp` from a crash doesn't break `load`; empty journal removes the file); `tree_is_root_and_direct_children`; `playing_browser_is_refused`; `muted_browser_is_refused`; `browser_without_sessions_is_not_refused`; `quiet_browser_is_not_refused`. Windows `#[ignore]` device: `wasapi_lists_sessions_on_every_active_endpoint` (prints counts only).
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes::volume` — fails. **Step 3:** implement. **Step 4:** passes; run the ignored test with `--exact`.
- [ ] **Step 5:** Commit `feat(voice-notes): turn a browser down behind a journal, and always back up`.

### Task 8: The volume guardian and the exit hook (spec §5.6 layers 2–3)

**Files:** Modify `voice_notes/volume.rs`, `src-tauri/src/main.rs` (three lines, next to the read-aloud worker check), `src-tauri/src/lib.rs` (`pub use voice_notes::{is_guardian_invocation, run_guardian}`, re-exported through `voice_notes` since `volume` is a private module of it; `RunEvent::Exit` calls `voice_notes::on_exit(app)`), `voice_notes/mod.rs` (the re-exports and `pub(crate) fn on_exit(app)`: cancel any listen, then restore every journaled program on a fresh MTA thread joined with a 2 s timeout; Task 13 adds the description server's stop here).

**Interfaces — Produces:**

- `pub(crate) const GUARDIAN_FLAG: &str = "--volume-guardian";`
- `pub(crate) fn guardian_args(journal: &Path, handle: usize) -> Vec<String>` → `[GUARDIAN_FLAG, <journal>, <handle as decimal>]`; `fn parse_guardian_args(args: &[String]) -> Option<(PathBuf, usize)>`.
- `pub fn is_guardian_invocation() -> bool`, `pub fn run_guardian() -> i32` — initialises COM (MTA), parses the args and calls `guard`; bad args → 2. Non-Windows: `false` and 2.
- `#[cfg(windows)] fn guard(app_process: HANDLE, journal: &Path, mixer: &dyn Mixer) -> i32` — `WaitForSingleObject(app_process, INFINITE)`, then `plan_restore(load, live, None)`, applies, saves, returns 0.
- `pub(crate) fn ensure_guardian(app)` — once per app session (a `OnceLock`): `DuplicateHandle(GetCurrentProcess(), GetCurrentProcess(), …, SYNCHRONIZE, inherit = true)`, spawn `current_exe()` with `guardian_args` through `std::process::Command` (which passes `bInheritHandles = TRUE`), `CREATE_NO_WINDOW`, not in any job, then close our copy of the duplicate; failure logs a fixed reason and listening goes on.
- `RunEvent::Exit` and `on_exit` restore every journaled program. (The only `std::process::exit` in `lib.rs` is the headless `--transcribe-file` path, which never listens: no hook there.)

- [ ] **Step 1: Failing tests:** `guardian_args_round_trip`; `guardian_rejects_bad_args`; `guardian_after_a_clean_exit_does_nothing` (the app restored and emptied the journal before exiting: no sets); `guardian_after_a_kill_restores_a_session_created_mid_listen` (journal: program pending plus one `Original` 0.7 written by `created`; live sessions at 1e-4 → restored to 0.7 and to 1.0 for the pending device). Windows `#[ignore]` device `guardian_restores_when_the_app_dies`: `play_tone_child(10)`, turn it down with `turn_down` over `WasapiMixer` into a temp journal, then `mem::forget` the guard (as a crash would); start a stand-in `powershell -NoProfile -Command Start-Sleep 30`, open it with `SYNCHRONIZE`, run `guard` on a thread with that handle; kill the stand-in; assert the tone child's session is back to its original within 1 s and the journal file is gone. Never touches a browser. (Spawning the real guardian binary is checked live in Task 19 Step 4.)
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes::volume` — fails. **Step 3:** implement. **Step 4:** passes; run the ignored test with `--exact`.
- [ ] **Step 5:** Commit `feat(voice-notes): a guardian puts the browser's volume back if the app dies`.

### Task 9: Process loopback capture (spec §5.5 step 4)

**Files:** Create `voice_notes/listen/mod.rs` (module docs, `mod capture;`), `voice_notes/listen/capture.rs`; Modify `voice_notes/mod.rs` (`mod listen;`).

**Interfaces — Produces:**

- `pub(crate) const GAIN: f32 = 1e4;` `pub(crate) fn apply_gain(samples: &mut [f32])` — multiply, clamp to ±1.
- `pub(crate) fn rms_dbfs(window: &[f32]) -> f32` (−∞ guarded as −120).
- No version check: before build 19041 the process-loopback activation itself fails, and `Capture::start` maps that failure to `CaptureError::Unsupported` (the listen then shows "Couldn't play it" with nothing changed, spec §5.5 step 1). This avoids `RtlGetVersion` and its extra features.
- `#[cfg(windows)] pub(crate) struct Capture` — `start(pid: u32) -> Result<Capture, CaptureError>`: `ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, IAudioClient, AUDIOCLIENT_ACTIVATION_PARAMS { PROCESS_LOOPBACK, target pid, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE })` with a `#[implement(IActivateAudioInterfaceCompletionHandler)]` handler (catches panics), `Initialize(SHARED, LOOPBACK | EVENTCALLBACK | AUTOCONVERTPCM | SRC_DEFAULT_QUALITY)` at `WAVE_FORMAT_IEEE_FLOAT` 16 kHz mono 32-bit; a thread `voice-notes-capture` reads packets on the event into 20 ms windows, applies the gain, appends to the buffer and sends each window's `rms_dbfs` on a channel; `stop(self) -> Vec<f32>`. `pub(crate) enum CaptureError { Unsupported, Activation, Initialize }` (fixed codes, no text). The completion handler only signals an event; the `IAudioClient` is fetched with `GetActivateResult` on the calling MTA thread. Non-Windows: `Capture::start` → `Err(Unsupported)`.
- `#[cfg(windows)] pub(crate) struct DeviceWatch` — `IMMNotificationClient::OnDefaultDeviceChanged(eRender, eConsole)` sets an `Arc<AtomicBool>`; `changed() -> bool`.

- [ ] **Step 1: Failing tests:** `gain_multiplies_and_clamps` (1e-5 → 0.1; 2e-4 → 1.0; −2e-4 → −1.0); `rms_of_silence_and_full_scale` (zeros → −120; ±1 square → 0 dBFS ± 0.1). Windows `#[ignore]` device `loopback_captures_a_child_tone`: `play_tone_child(5)`, capture that child's PID for 1 s, asserts the windows' peak RMS > −50 dBFS after gain (the tone is −40 dBFS) while the child's session volume is 1e-4 (through `WasapiMixer`), and restores it.
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes::listen` — fails. **Step 3:** implement. **Step 4:** passes; run the ignored test with `--exact`.
- [ ] **Step 5 (controller, with the owner — the spec §7 device check):** a throwaway `#[ignore]` test `loopback_captures_the_browser`, parameterised by an env var holding a browser root PID, captures 5 s while the owner plays a YouTube clip at normal volume in Chrome, then in Edge: record peak RMS for the root PID and whether it is zero; then once with the clip routed to a non-default output device. If the root PID captures nothing, record it and switch the design to the audio-service child PID (spec revision). Nothing is turned down in this check.
- [ ] **Step 6:** Commit `feat(voice-notes): capture one program's audio by process loopback`.

### Task 10: When a listen stops (pure, spec §5.5 steps 6–7)

**Files:** Create `voice_notes/listen/stop.rs`; Modify `voice_notes/listen/mod.rs` (`mod stop;`).

**Interfaces — Produces:**

- Constants: `SILENCE_DBFS = -60.0`, `WINDOW = 20 ms`, `STICKER_TAIL = 1 s`, `NOTHING_HEARD = 5 s`, `STICKER_CAP = 30 s`, `INSTAGRAM_CAP = 600 s`, `SLIDER_END_SLACK = 0.3`, `SLIDER_STILL = 2 s`, `PUT_BACK_SILENCE = 2 s`, `QUIET_CAP = 10 s`.
- `pub(crate) enum Stop { Ended, NothingHeard, Cap, Paused }`
- `pub(crate) struct Rules` — `new(kind: Kind) -> Self`; `window(&mut self, at: Duration, rms_dbfs: f32) -> Option<Stop>` (at = time since the press); `slider(&mut self, at: Duration, value: f64, max: Option<f64>) -> Option<Stop>` (Instagram only); `heard(&self) -> bool`.
- `pub(crate) fn put_back(still_sounding: bool) -> PutBack` with `pub(crate) enum PutBack { RestoreNow, PressAgainThenWait }`; `pub(crate) fn may_restore(since_stop: Duration, silent_for: Duration) -> bool` — silent ≥ 100 ms, or `since_stop ≥ QUIET_CAP`.

- [ ] **Step 1: Failing tests** on synthetic window streams: `sticker_stops_one_second_after_its_sound` (0.3 s silence, 2 s at −20, then silence → `Ended` at 3.3 s ± 20 ms); `silence_before_the_sound_does_not_stop_it`; `nothing_heard_in_five_seconds`; `sticker_cap_at_thirty_seconds`; `instagram_stops_at_the_slider_end` (value reaches max − 0.2 → `Ended`); `instagram_paused_slider_stops_after_two_seconds` (only after sound); `instagram_ignores_sticker_silence_rule` (3 s gaps in speech don't stop it); `instagram_cap_at_ten_minutes`; `put_back_presses_again_only_while_sounding`; `restore_waits_for_silence_up_to_ten_seconds`.
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes::listen::stop` — fails. **Step 3:** implement. **Step 4:** passes.
- [ ] **Step 5:** Commit `feat(voice-notes): decide when a listen is over`.

### Task 11: A sticker's frames from the screen (spec §5.4 "Frames", screen part)

**Files:** Modify `voice_notes/frames.rs`.

**Interfaces — Produces:**

- `pub(crate) struct Look { pub root_in_front: bool, pub point_hits_root: bool, pub area_now: Option<Rect>, pub area_then: Rect, pub card: Option<Rect> }`; `pub(crate) fn keep(look: &Look) -> bool` — all of: root in front, point hits root, area unchanged, card absent or not overlapping.
- `pub(crate) fn pick_three<T: Clone>(kept: &[T]) -> Vec<T>` — first, middle (`len / 2`), last; fewer when fewer kept; deduplicated by index.
- `#[cfg(windows)] pub(crate) fn grab(area: Rect) -> Option<(Vec<u8>, u32, u32)>` — `GetDC(None)`, `CreateCompatibleDC`, `CreateCompatibleBitmap`, `BitBlt(SRCCOPY)`, `GetDIBits` 32-bit top-down BGRA, physical px; everything released on every path.
- `#[cfg(windows)] pub(crate) fn look(root: isize, point: (i32, i32), area_then: Rect, area_now: Option<Rect>, card: Option<Rect>) -> Look` — `GetForegroundWindow`, `WindowFromPoint` + `GetAncestor(GA_ROOT)`.

- [ ] **Step 1: Failing tests:** `frame_is_kept_only_when_every_rule_holds` (one case per failing rule, including a card overlapping by 1 px and a card touching the edge, which is kept); `three_frames_are_first_middle_last` (0 → none, 1 → 1, 2 → 2, 7 → indices 0, 3, 6). Windows `#[ignore]` device `grab_returns_the_requested_size` (a 64×48 area at (0,0) → 64×48 BGRA, 12,288 bytes; the bytes are not kept or written anywhere).
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes::frames` — fails. **Step 3:** implement. **Step 4:** passes; run the ignored test with `--exact`.
- [ ] **Step 5:** Commit `feat(voice-notes): keep a sticker's frames only while it is in plain view`.

### Task 12: Listening, end to end (spec §5.3, §5.5, §5.7)

One commit (Rust and card together).

**Files:** Modify `voice_notes/listen/mod.rs`, `voice_notes/pick_uia.rs` (the listen job on the UIA worker), `voice_notes/mod.rs`, `voice_notes/card.rs` (`voice_note_stop`), `src-tauri/src/lib.rs` (command), `src/voicenote/*`, `src/overlay/RecordingOverlay.tsx`, locales.

**Interfaces:**

- Consumes: Tasks 5–11.
- Produces:
  - `NoteState::Listening { since_ms: u64 }` (Unix ms at the press; the card computes the elapsed time).
  - Card ids come from one `static NEXT_CARD: AtomicU64` behind `pub(crate) fn next_card_id() -> u64`, which `Module` uses too (replacing its own counter), so the UIA worker can name the listen's item.
  - `pub(crate) struct ListenJob { pub kind: Kind, pub app: App, pub pid: u32, pub root: isize, pub point: (i32, i32), pub card_id: u64 }` and the cached elements, which never leave the UIA worker.
  - The pick's reply: `Answer.result` becomes `Result<Found, Miss>` with `enum Found { Saved(Saved, SystemTime), Listening { card_id: u64 } }`. The worker sends `Listening` (after the checks pass, before it turns anything down) and only then runs the listen, so `run_pick`'s timeout never fires mid-listen; `finish_pick` opens no claim for it. `listening()` turns true before that reply and false only after the volume is restored.
  - `pub(crate) enum ListenEnd { Captured { samples: Vec<f32>, frames: Vec<Png> }, CouldNotPlay, Refused(Refusal), Unsupported, Cancelled }`.
  - `pub(crate) fn stop()` / `pub(crate) fn cancel()` — set the listen's flags (one listen at a time; `pub(crate) fn listening() -> bool`).
  - `Msg::Listening { card_id, kind, app, anchor: Anchor }` and `Msg::Listened { card_id, end: ListenEnd }`.
  - Command `voice_note_stop(app, id: u64)`; × on a Listening item → `cancel()` and the item goes.
- The listen runs on the `voice-notes-uia` worker as a second job kind, right after the pick found a `Sticker` or `Player`: the worker's slot is marked listening, not busy, so the 3 s abandon never fires during it. Order (spec §5.5): sessions of `tree_pids(pid)` on every active endpoint; `refusal` (meters sampled every 20 ms for 200 ms) → `Refused`, nothing touched; `Capture::start(pid)` (checked before anything is turned down; `Unsupported` → `ListenEnd::Unsupported`, another error → `CouldNotPlay`, nothing touched either way); `ensure_guardian`; `turn_down` + `SessionWatch` for the browser's exe; `Msg::Listening`; invoke the button; every 20 ms feed `Rules::window`, every 100 ms read the slider (`range`) for a player, every 250 ms for a sticker, only while `describe_enabled` (no frames are taken otherwise), `look` (the card's rect from the shared physical rect `card` keeps for `outside`; the area re-read with `CurrentBoundingRectangle` on the sticker element, not the cached rect) + `grab` into a ring (≤ 120 frames); also stop on `stop()`, `cancel()`, `DeviceWatch::changed()`, `dictation_in_progress`, or the browser's process exiting; at the stop apply `put_back` / `may_restore` (pressing the same button again: the sticker's sound button, or Instagram's play button, which pauses the player where it stopped, so nothing plays audibly once the volume is back), then restore through the guard, drop the watch, `pick_three`, convert to PNG (`to_png`), `Msg::Listened`.
  - `on_press` while `listening()` → `stop()` and return (before the busy checks).
  - Module: `Captured` → write `<app data>/voice_notes/<millis>/Sticker from WhatsApp.wav` (or `Voice message from Instagram.wav`) with upstream's `save_wav_file` (already neutral: the feed submits it without another copy and deletes its folder once `transcribe_file_empty_ok` returns), with that kind and `empty_ok`, keep the frames for Task 16; `CouldNotPlay` → state; `Refused(Playing|Muted)` and `Unsupported` → no item, hints `browserPlaying` "Your browser is playing sound" / "El navegador está sonando", `browserMuted` "Your browser is muted" / "El navegador está silenciado", `couldNotPlay` "Couldn't play it" / "No se pudo reproducir"; `Cancelled` → item removed.
  - Card: Listening shows "Listening…" (`voiceNote.state.listening`, "Escuchando…") with `m:ss` elapsed, a Stop button (`voiceNote.stop`, "Detener") and the line `voiceNote.quietBrowser` "Your browser is quiet while it listens" / "Tu navegador está en silencio mientras escucha"; an outside click does nothing while any item is Listening.

- [ ] **Step 1: Failing tests:** `mod.rs` `press_during_listen_stops_it` (pure routing helper: `listening = true` → `PressRoute::StopListen`, no pick); `listened_capture_is_fed_as_empty_ok` (the module's handler with a fake feed records kind `Sticker`, neutral name `Sticker from WhatsApp.wav`); `refusal_touches_no_volume` (the listen's ordering function over `FakeMixer` and a fake capture: a `Playing` refusal → zero sets, capture never started); `capture_failure_turns_nothing_down`; `device_change_stops_and_restores` (fake capture flags a device change at 1 s → stop, restore sets logged); `cancel_restores_and_discards`; `listening_items_ignore_outside_clicks` (`closes_on_outside_press` with a Listening item → false). The listen's ordering is a function generic over `Mixer`, a capture trait and a clock, so these run on Linux.
      `listened_wav_is_not_copied_again` (the feed's submit sees the WAV's own path; its folder is gone afterwards); `pick_reply_for_a_listen_opens_no_claim`.
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes` and `bun run test:voicenote` (elapsed formatting) — fail. **Step 3:** implement the module, the worker's listen and the card. **Step 4:** both pass; lint, `check:translations`; demo + screenshots of the Listening item.
- [ ] **Step 5:** Commit `feat(voice-notes): Win+Alt+V listens to a sticker or an Instagram voice message`.
- [ ] **Step 6 (controller, with the owner):** one sticker and one Instagram voice message in Chrome, then Edge; Chrome's mixer volume read before and after (owner's eyes on the Volume Mixer); the device loopback during the listen below −70 dBFS (a capture of the default endpoint by an `#[ignore]` helper, numbers only). Record in the ledger.

### Task 13: The description server (spec §5.4 "Server")

**Files:** Create `voice_notes/describe/mod.rs`, `voice_notes/describe/server.rs`; Modify `cleanup/server.rs` (extract `pub(crate) async fn launch(server_dir: &Path, args: impl FnOnce(u16) -> Vec<String>, health_timeout: Duration, log_path: &Path) -> Result<Running, StartFailure>`; cleanup's `start` = `launch(.., |port| server_args(model, port, Some(device)), HEALTH_TIMEOUT, ..)` + its warm-up, behaviour unchanged), `voice_notes/mod.rs` (`mod describe;`; `on_exit` also calls `describe::stop_on_exit`, so `lib.rs` needs no new line).

**Interfaces — Produces:**

- `pub const DESCRIBE_MODEL: Asset` (id `describe-model`, dest `describe/gemma-4-E4B-it-Q4_0.gguf`, the Global Constraints URL, size, sha256, `unzip: false`) and `pub const DESCRIBE_PROJECTOR: Asset` (id `describe-projector`, dest `describe/mmproj-gemma-4-E4B-it-Q8_0.gguf`).
- `server.rs`: `pub(crate) fn server_args(model: &Path, projector: &Path, port: u16, device: Option<u32>) -> Vec<String>` (Global Constraints, verbatim order); `pub(crate) const HEALTH_TIMEOUT: Duration = 180 s; WARM_UP_TIMEOUT = 180 s; REQUEST_TIMEOUT = 30 s; IDLE_STOP = 120 s;` `pub(crate) async fn start(server_dir, model, projector, device, log_path) -> Result<Running, StartFailure>` — `launch` then one warm-up request (a 1 s silent WAV and the English prompt) within `WARM_UP_TIMEOUT`; a projector failure blames a new `BadAsset::Projector` (match the line llama-server b12927 prints when the mmproj fails to load; find it once by starting the server on a truncated copy of the projector in the device test, and pin it in a unit test of `blame`).
- `mod.rs`: `pub(crate) struct DescribeEngine` (managed): `async fn ensure_running(&self, app) -> Result<(String base_url, String key), DescribeError>` (assets ready, device from cleanup's listing and `choose_vulkan_device`, one start at a time, a failed start not retried for 60 s); `fn touch(&self)`; an idle thread stops it after `IDLE_STOP` without a request; `pub(crate) fn stop_on_exit(app)`; every entry point reaches the engine with `app.try_state::<DescribeEngine>()` (the page may ask on any OS); `pub(crate) fn available(app) -> bool` (Windows x64, and the GPU test cleanup already uses: before the server binary exists, a discrete GPU among the transcription devices; once its `--list-devices` output exists, `choose_vulkan_device` finds a device; `false` elsewhere — reuse cleanup's helpers, made `pub(crate)`, rather than copying them). A start that fails with a `BadAsset` invalidates that asset (`assets::invalidate`), as cleanup does, so the next turn-on downloads it again. `pub(crate) enum DescribeError { NotDownloaded, StartFailed, Request, Timeout }` (codes only).

- [ ] **Step 1: Failing tests:** `describe_server_args_are_pinned` (the exact vector for a sample path/port/device 1); `without_a_device_no_device_flag`; `describe_assets_match_the_spec` (sizes, hashes, URLs, `unzip == false`); `a_failed_start_waits_sixty_seconds`; `idle_stop_after_two_minutes_spares_a_request_in_flight`; cleanup's existing `server_args_pin_the_benchmarked_flags_and_the_device` still passes. `#[ignore]` device `describe_server_on_device` (models from `LOCAL_VOICE_DESCRIBE_DIR`, i.e. `.bench/describe/models`; starts, health, warm-up; then the largest real request: 30 s of a spike clip looped, three 512 px frames, 600 characters of words, through Task 14's `body` once it exists — until then a hand-built equivalent — asserting a non-empty answer within `REQUEST_TIMEOUT`; stops; prints ms only).
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes::describe cleanup::server` — fails. **Step 3:** implement. **Step 4:** passes; run the ignored test with `--exact` (with the spike's model files).
- [ ] **Step 5:** Commit `feat(voice-notes): a local server for descriptions`.

### Task 14: The description request (spec §5.4 "Request", "Prompts")

**Files:** Create `voice_notes/describe/request.rs`; Modify `Cargo.toml` (`base64`).

**Interfaces — Produces:**

- `pub(crate) enum Lang { En, Es }` — `Es` when `settings.app_language` starts with `es`, else `En`.
- `pub(crate) const PROMPT_EN: &str`, `PROMPT_ES: &str` — the spec §5.4 text verbatim; `pub(crate) fn system_prompt(lang: Lang, frames: bool) -> String` — without frames removes exactly the spec's vision parts.
- `pub(crate) struct DescribeInput { pub kind: Kind, pub samples: Vec<f32> /* 16 kHz mono, whole media */, pub words: String, pub frames: Vec<Png> }`.
- `pub(crate) const AUDIO_SECS: usize = 30; SILENCE_DBFS: f32 = -50.0; MAX_WORDS_CHARS: usize = 600;`
- `pub(crate) fn is_silent(first_30s: &[f32]) -> bool`; `pub(crate) fn cut_words(words: &str, media_secs: f32) -> String` — whole when ≤ 30 s; else the first `len × 30 / media_secs` characters cut back to a word boundary, at most 600; `pub(crate) fn wav_bytes(samples: &[f32]) -> Vec<u8>` (16-bit PCM 16 kHz mono via `hound`).
- `Cargo.toml`: `base64 = "0.22"` (already in `Cargo.lock`), `STANDARD` engine.
- `pub(crate) fn body(input: &DescribeInput, lang: Lang) -> serde_json::Value` — messages: system; user content parts: `input_audio` `{data: base64 WAV, format: "wav"}` unless silent, each frame as `image_url` `data:image/png;base64,…`, then the text: words line (only with words), the silence sentence when silent, the instruction by kind (Video → video; Sticker → sticker; no frames and not a video → audio). Fields: `temperature 0`, `max_tokens 120`, `cache_prompt false`, `chat_template_kwargs {enable_thinking: false}`.
- `pub(crate) fn parse(response: &serde_json::Value) -> Option<String>` — the first choice's content, trimmed, `None` when empty.

- [ ] **Step 1: Failing tests:** `prompts_are_the_spec_text` (exact strings); `prompts_never_name_whatsapp` (both languages, with and without frames, case-insensitive); `prompts_without_frames_drop_the_vision_parts` (exact strings); `silent_audio_is_left_out` (body has no `input_audio` part, text holds "The audio is silent."); `words_line_only_with_words`; `long_media_words_are_cut` (120 s, 1,000 chars → ≤ 250 chars at a word boundary; never > 600); `sticker_video_and_audio_instructions` (Spanish too); `request_fields_are_pinned`; `only_the_first_thirty_seconds_are_sent` (40 s of samples → WAV of 30 s); `empty_answer_is_none`.
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes::describe::request` — fails. **Step 3:** implement. **Step 4:** passes.
- [ ] **Step 5:** Commit `feat(voice-notes): build the description request`.

### Task 15: The "Describe stickers and videos" setting and its download (spec §5.4 "Setting", §5.8)

**Files:** Modify `src-tauri/src/settings.rs` (`describe_enabled`, `#[serde(default)]` false, test), `voice_notes/describe/mod.rs` (commands, event), `src-tauri/src/lib.rs` (commands, event), `src/stores/settingsStore.ts`, `src/components/panel/GeneralPage.tsx`; Create `src/hooks/useDescribeDownload.ts`; locales.

**Interfaces — Produces:**

- Command `change_describe_enabled_setting(app, enabled: bool) -> Result<(), String>` — on: save, start the download (`ensure_with_retry` for the projector, the model, and `cleanup::LLAMA_SERVER`), then warm the server in the background; off: save, stop the server, keep the files.
- Event `DescribeAssetsProgress { state: DescribeAssetsState, downloaded: u64, total: u64 }` with its own `#[serde(rename_all = "snake_case")] enum DescribeAssetsState { Missing, Downloading, Ready, Failed }` (modelled on `VoiceAssetsProgress`, whose states differ); commands `start_describe_download() -> DescribeAssetsProgress`, `remove_describe_models() -> Result<(), String>` (deletes the two model files only, never the server binary; refused while downloading), `describe_available() -> bool`.
- General page, Windows and `describe_available` only, under the voice-notes switch: `ToggleSwitch` `settings.panel.describeLabel` "Describe stickers and videos" / "Describir stickers y vídeos", description `settings.panel.describeDescription` "A local model describes what is heard and seen. One download of 5.2 GB." / "Un modelo local describe lo que se oye y se ve. Una descarga de 5,2 GB." (plus `settings.panel.describeServerToo` "and 38 MB for its server" when `cleanup::LLAMA_SERVER` is missing); under it while on: progress bar with percent (`describeDownloading`), `describeFailed` + Try again, and when ready a "Remove the model" link (`describeRemove`) shown only while the switch is off.
- The voice-notes description becomes the spec §5.8 text: "When you download a voice note or a video from a messenger, its text appears in a card. Or point at a WhatsApp voice note, video or sticker, or an Instagram voice message, and press {{shortcut}}." (Spanish real.)

- [ ] **Step 1: Failing tests:** `settings.rs` `descriptions_are_off_by_default` and a stored JSON without the field loads `false`; `describe/mod.rs` `progress_counts_only_missing_bytes` (`assets::missing_bytes` over the three assets), `remove_never_deletes_the_server`.
- [ ] **Step 2:** `cargo test --lib -j 6 -- settings::tests::descriptions voice_notes::describe` — fails. **Step 3:** implement; bindings regenerated by one debug run.
- [ ] **Step 4:** Passes; lint, prettier, `check:translations`. Screenshot General (light, dark, Spanish; off, downloading, ready) as a first-time user would see it.
- [ ] **Step 5:** Commit `feat(voice-notes): the setting to describe stickers and videos`.

### Task 16: Descriptions on the card and in History (spec §5.4 "Order", "Where it goes", §5.7)

One commit (Rust and card together).

**Files:** Modify `voice_notes/mod.rs`, `voice_notes/describe/mod.rs` (the `voice-notes-describe` thread), `src/voicenote/*`, locales.

**Interfaces:**

- Consumes: Tasks 3, 12, 13, 14.
- Produces:
  - Feed: for a video while `describe_enabled`, `video_frames(&copy, info.duration)` before submitting (the copy is deleted right after); the frames ride on `Msg::Queued` (and on `Msg::NoSound`) and wait in the item. A listened sticker's frames come from `ListenEnd::Captured`. Instagram voice messages and voice notes are never described.
  - `pub(crate) fn history_text(description: &str, words: &str) -> String` — `"<description>\n\n<words>"`, or the description alone when the words are empty.
  - The `voice-notes-describe` thread takes `(card_id, Option<i64 entry_id>, DescribeInput)` in order; `ensure_running`, POST `/v1/chat/completions` with `body`, `REQUEST_TIMEOUT`, waits (polls every 100 ms) while `dictation_in_progress`; sends `Msg::Described { card_id, result: Result<String, DescribeError> }`. A failed start fails every item already queued at that moment without another start (Review Focus 5).
  - Module: when a describable item finishes (`Done`, words or not) and the setting is on, it goes `describe: Describing`, its samples read from History's WAV (`hm.get_audio_file_path(entry.file_name)`) on the describe thread; `Described(Ok(text))` → `description = Some(text)`, `update_transcription(entry_id, history_text(..), entry.post_processed_text, entry.post_process_prompt, language)` on the module thread, `language` rebuilt as `Option<LanguageDecision>` from `entry.language` and `entry.language_source` (`None` without a source); `Err` → `describe: Failed`, no notice. A `NoSound` video is described from its frames alone, with no entry id (nothing written to History). × during Describing drops the description (the thread's result for a gone item is ignored) and keeps the words. An item Describing counts as unfinished, so an outside click doesn't close the card: `unfinished` (`mod.rs`) and `closes_on_outside_press` (`outside.rs`) take the item (state and `describe`) instead of `&NoteState`.
  - Card: the description in italics above the words, or alone; "Describing…" (`voiceNote.describing`, "Describiendo…") under the words; "Couldn't describe it" (`voiceNote.couldNotDescribe`, "No se pudo describir"). Copy copies the description, a blank line, then the words (`voice_note_copy` copies `history_text`).

- [ ] **Step 1: Failing tests:** `history_text_with_and_without_words`; `describe_queue_is_ordered` (a fake describer records order for 10 items); `failed_start_fails_queued_items_without_retrying` (fake engine fails the first `ensure_running`; 5 queued → 5 `Failed`, 1 start attempt); `voice_notes_and_instagram_messages_are_never_described`; `no_sound_video_is_described_without_history`; `closed_item_ignores_its_late_description`; `copy_text_is_description_then_words`; `describing_items_ignore_outside_clicks`.
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes` and `bun run test:voicenote` — fail. **Step 3:** implement the module, the thread and the card. **Step 4:** both pass; lint, translations; demo screenshots (a described sticker, a described video with words, Describing, Couldn't describe).
- [ ] **Step 5:** Commit `feat(voice-notes): describe stickers and videos, on the card and in History`.

### Task 17: Documentation (spec §8)

**Files:** Modify `docs/architecture.md` (voice-notes section: the kinds, the foreground rule, listening and its order, the volume guard's four layers with the journal format, descriptions, the labels table with the two new labels and how to update them), `README.md` (one paragraph: stickers, videos, Instagram, descriptions and the download), `AGENTS.md` (the module line names listening and descriptions), `THIRD_PARTY_NOTICES` (Gemma 4 E4B-it, Apache-2.0, ggml-org GGUF conversion).

- [ ] **Step 1:** Write; prettier check on the changed Markdown.
- [ ] **Step 2:** Commit `docs: sound stickers, videos and Instagram voice messages`.

### Task 18: Description accuracy and timing benchmark (spec §7 gates)

**Files:** Create `voice_notes/describe/bench.rs` (`#[cfg(test)] mod bench;`), `docs/benchmarks/voice-notes.md` section "Descriptions".

- [ ] **Step 1:** `description_gate_on_device` (`#[ignore]`): for each clip in `.bench/describe/clips/` (Task 0), build `DescribeInput` with its WAV, its three JPG frames re-encoded as PNG and Parakeet's words (model at `LOCAL_VOICE_MODEL`), run through the real server; print each answer to a git-ignored file `.bench/describe/answers-<lang>.txt` for scoring; time words → description warm and cold (after warm-up). English and Spanish (`Lang::Es`).
- [ ] **Step 2:** The controller scores 0–2 per clip as in the spike: gate ≥ 18/22 with frames, no invented quote, Spanish answers in Spanish. Timing gates: description ≤ 3 s after the words warm, ≤ 15 s cold. If the gate fails, the prompt is tuned (spec revision note) before Task 19.
- [ ] **Step 3:** Write the benchmark section (the spike's table, the gate's scores, the timings, the spill note), commit `test(voice-notes): description accuracy and timing benchmark`.

### Task 19: Live testing, stress and polish (controller, with the owner where a chat is involved)

- [ ] **Step 1:** Restart the dev app on the branch (after telling the owner); grep the dev log for file names, `\Downloads`, window titles and description text from our module: none.
- [ ] **Step 2: Files, no chat:** a 1-minute WhatsApp-named video copied into Downloads (landing → words ≤ 2 s); a video with no audio track; a 20-minute video; a 130 MB video (too big); `clip.mp4` downloaded from Telegram Web in the browser (foreground rule) and from YouTube (ignored); 10 videos at once.
- [ ] **Step 3: With the owner, in Chrome then Edge:** a sound sticker (press → words ≤ length + 2 s; the owner hears nothing; once with headphones); a sticker with no sound ("Couldn't play it"); an Instagram voice message (Instagram's "Ver transcripción" untouched); Win+Alt+V during a listen; a dictation during a listen; YouTube playing in another tab (refused); a video started in another tab mid-listen (captured into the item, the known limit — record it); 10 stickers in a row; Chrome closed mid-listen; Stop and × mid-listen.
- [ ] **Step 4: Volume comes back** (Chrome's mixer volume read by the owner each time): normal end, Stop, ×, a dictation, killing the app mid-listen (guardian), killing app and guardian (next start), Chrome closed meanwhile and reopened.
- [ ] **Step 5: Descriptions:** on, with cleanup's server running; the description server killed mid-request ("Couldn't describe it", words kept); the setting turned off mid-download; Remove; a 5 s sticker's description ≤ 3 s warm.
- [ ] **Step 6:** Recorded flows of the card only (GIFs: a sticker, a video, an Instagram message; chat never captured); each bug found is a commit with a test; update the spec with a revision note if anything changed, the benchmark page with live timings, and open the spec §8 follow-up issues with the PR.

## Self-review notes

- Spec coverage: §5.2 → Tasks 2, 4, 6; §5.3 → Tasks 5, 6, 12; §5.4 → Tasks 3, 11, 13–16; §5.5 → Tasks 1, 9, 10, 12; §5.6 → Tasks 7, 8; §5.7 → Tasks 4, 12, 16; §5.8 → Task 15; §6 → Global Constraints, Task 19 Step 1; §7 device-first checks → Task 0, Task 6 Step 5, Task 9 Step 5, Task 12 Step 6; unit tests → Tasks 1–16; gates and stress → Tasks 18–19; §8 → Task 17, Task 19 Step 6.
- Types: `Kind`, `App::Instagram` (2) → `Taken` (2), `VoiceNote` (4), `Claim` (6), `ListenJob` (12), `DescribeInput` (14); `Site`, `Target`, `Sticker`, `Player` (5) → `pick_uia` (6, 12); `Png`, `video_info`, `video_frames`, `to_png` (3) → feed (4, 16), listen (12); `Session`, `Mixer`, `Journal`, `TurnedDown`, `SessionWatch`, `refusal`, `tree_pids` (7) → guardian (8), listen (12); `Capture`, `CaptureError`, `DeviceWatch`, `apply_gain`, `rms_dbfs` (9) → listen (12); `Rules`, `put_back`, `may_restore` (10) → listen (12); `keep`, `pick_three`, `grab`, `look` (11) → listen (12); `DescribeEngine`, `DESCRIBE_*` (13) → setting (15), thread (16); `body`, `parse`, `Lang` (14) → thread (16); `DescribeState` (4) → card (16).
- Ordering: no task needs a later one; stickers and Instagram answer "Nothing to transcribe here" until Task 12; `DescribeState` is always `None` until Task 16.
- Rulings made here (builder calls on top of the spec): WASAPI through `windows` 0.61, not the `wasapi` crate; the listen runs on the UIA worker because UIA elements can't leave their thread; foreground readings instead of kept names; a 120 s candidate timeout for videos; a failed description-server start is retried after 60 s, not per item; "No one speaks" for a video or voice message with sound but no words (the spec names only the sticker's line; a silent video shows "This video has no sound" as the spec says); a journal entry per program with per-device originals and a pending state (spec §5.6 layer 1 made to cover sessions that appear mid-listen); no Windows version check (the activation's own failure means unsupported); a claimed video with no words stays in Downloads.
