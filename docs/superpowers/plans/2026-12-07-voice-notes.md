# Voice notes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A voice note saved from a messenger, or saved by Win+Alt+V on a WhatsApp Web voice note, is transcribed locally and its text shown in a card that never takes focus.

**Architecture:** A new fork module `src-tauri/src/voice_notes/` watches Downloads, decides which new files are voice notes, copies each under a neutral name and hands it to upstream's file jobs (`TranscriptionJobManager::transcribe_file`). One module thread owns all state; a second one feeds files to upstream in order. A card window of our own (`src/voicenote/`) shows each note's state and text. The shortcut finds the WhatsApp voice note under the pointer through UI Automation and invokes WhatsApp's own "Download" menu item; a claim ties the file that lands to that bubble.

**Tech Stack:** Rust (Tauri 2, tauri-specta, `windows` 0.61: UI Automation, WindowsAndMessaging), React + TypeScript + Tailwind, i18next, `tauri-plugin-store`, `tauri-plugin-clipboard-manager`, symphonia + libopus (upstream's decoder).

**Spec:** `docs/superpowers/specs/2026-12-07-voice-notes-design.md` (revision 5; Tasks 11–12 implement revision 4, Tasks 13–14 revision 5). Read it before any task; § numbers refer to it.

Revision 2 of this plan answers a review against the code (3 critical, 10 important, 20 minor): the module starts after the managers and event registry exist; job events only enter a channel; files are fed to upstream one at a time; the overlay's helpers become `pub(crate)`; frontend tests use `bun` + `node:assert`; `.amr` is dropped; the Downloads path comes from Tauri.

## Global Constraints

- Windows only for the watcher, the shortcut and the card. CI runs `cargo test` on Ubuntu, so Windows-only code is `#[cfg(windows)]`, with no-op stubs elsewhere; `voice_notes/mod.rs` starts with `#![cfg_attr(not(windows), allow(dead_code))]`. On other platforms the setting is hidden and the binding defaults to `""`.
- Fork code lives in `src-tauri/src/voice_notes/` and `src/voicenote/`; upstream files get hooks of a few lines (AGENTS.md).
- No network traffic of our own. No telemetry.
- Logs hold counts, durations, ms timings, History entry ids and fixed reason strings. Never an original file name, a path inside Downloads, a window title, a UIA label or transcript text. Never format an error from `transcribe_file`, the file system or UIA into a log or notice detail.
- Rust sends codes, never display strings. Every UI string goes through i18n: real English and Spanish, the English text copied to every other locale (`bun run check:translations`). Sentence case.
- Exact values: binding `transcribe_voice_note`, Windows default `alt+super+v`; setting `voice_notes_enabled`, default `true`; poll 250 ms; stable = same size on two looks 250 ms apart; candidates live 30 s; size cap `32 * 1024 * 1024` bytes; claim window 10 s; keep the newest 10 finished voice notes; card width 360 logical px, height clamped 72..=360 logical px; typing area 100 logical px; pick budgets 400 ms (find), 1 s (menu), 3 s (abandon).
- UIA labels, exact match only: options `Button` "Abrir opciones del mensaje" / "Open message options"; Download `MenuItem` "Descargar" / "Download". Nothing else is ever invoked; no positional fallback.
- Neutral copy: `<app data>/voice_notes/<millis>/Voice note from WhatsApp.<ext>` (`… from Telegram`, `… from Signal`, or `Voice note.<ext>`), `<app data>` from `crate::portable::app_data_dir(app)`.
- Upstream's History reads and deletes are `async`: call them only from the module's own std threads with `tauri::async_runtime::block_on`, never from a Tauri event listener or a tokio worker.
- Checks before every commit: `cargo test --lib -j 6 -- <filter>` for the task, `cargo fmt --check` (from `src-tauri`), `bun x prettier --check <changed files>`, `bun run lint` when TS changed, `bun run check:translations` when locales changed. Never `bun run format` repo-wide.
- Owner's laptop: builds at BelowNormal priority with `-j 6`, on the RTX 5070; test scripts never inject keys, move the mouse, steal focus or use the clipboard; on-device `#[ignore]` tests run only with `--exact`. Commit `src/bindings.ts` only when the task changes commands or events, and only that regeneration.
- Commits: one minimal feature per commit, conventional messages, files staged by name, the session trailer.

## Review Focus

1. **A browser download that renames into place** (`Unconfirmed 1.crdownload` → `WhatsApp Ptt ….ogg`): taken once, after it is stable, never as the partial name. Task 2 `renamed_partial_is_taken_once_when_stable`.
2. **Many notes at once** (20 in a row): all get items and text, decoded one at a time, none deleted by retention while queued. Task 3 `retention_never_touches_unfinished`; Task 4 `files_are_fed_in_order_one_at_a_time`; Task 10 stress.
3. **The user deletes one of our queued notes from History**: no panic, the item disappears. Task 4's listener only forwards to a channel (reviewed structurally) and Task 10 Step 2 (live).
4. **The card over WhatsApp's typing box**: never covers the window's bottom 100 logical px. Task 5 `card_never_covers_typing_area`.
5. **The shortcut outside WhatsApp, on a text message, or while read aloud's Alt+Win is held**: no UIA call outside WhatsApp, nothing invoked on a non-voice row, read aloud never fires. Task 6 `whatsapp_windows_are_recognised`, `text_row_is_not_a_voice_note`; Task 7 `voice_note_press_spoils_read_aloud_tap`.

## Principles (owner-required)

- **Documentation:** each task documents the code it adds (module docs state the rules they enforce); Task 8 writes the architecture section, the AGENTS.md list entry and the README paragraph; Task 9 the benchmark page.
- **Parsimony:** reuse upstream file jobs, the overlay hint, `create_automation()`, `selection::windows_desktop::exe_name`, `vocabulary::capture::Rect`, Tauri's `download_dir()`, the vocabulary bench's WER code; no new crates, no new Windows features; no tidying of Downloads (spec §5.4).
- **Modularity:** each task is one commit (two where marked), each a feature a reviewer can accept alone; no task depends on a later one.

## File Structure

| File                                                                                   | Responsibility                                                                                                                 |
| -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| `src-tauri/src/voice_notes/mod.rs`                                                     | Wiring: managed `VoiceNotes` state, `start`, the module and feed threads, readiness, job events, commands, the setting command |
| `src-tauri/src/voice_notes/files.rs`                                                   | Pure rules: which names count, partial names, the Ogg Opus mono check, the cap, the app a file came from, the neutral name     |
| `src-tauri/src/voice_notes/watch.rs`                                                   | The folder watcher: baseline, polling, candidates, taken set; `Folder` trait, real and fake                                    |
| `src-tauri/src/voice_notes/store.rs`                                                   | Ids of our History entries (`voice_notes.json`) and the retention choice                                                       |
| `src-tauri/src/voice_notes/card.rs`                                                    | The card window: creation, placement math, height, show; Copy, Cancel, Close commands                                          |
| `src-tauri/src/voice_notes/pick.rs`                                                    | The shortcut's search over a `Tree` trait: window check, slider parser, labels, find and save                                  |
| `src-tauri/src/voice_notes/pick_uia.rs`                                                | The real `Tree` over UI Automation on its own worker (Windows)                                                                 |
| `src-tauri/src/voice_notes/claim.rs`                                                   | Matching a pick to the file that lands                                                                                         |
| `src-tauri/src/voice_notes/bench.rs`                                                   | `#[cfg(test)]`, `#[ignore]` on-device accuracy and timing                                                                      |
| `src/voicenote/{index.html,main.tsx,VoiceNoteCard.tsx,voiceNote.ts,voiceNote.test.ts}` | The card's page, its pure helpers and their test                                                                               |
| `scripts/make_voice_note_fixtures.py`, `scripts/requirements-voice-notes.txt`          | Opus fixtures from the vocabulary bench's clips                                                                                |

Upstream hooks: `settings.rs`, `actions.rs`, `lib.rs`, `overlay.rs` (two `pub(crate)`), `capabilities/default.json`, `vite.config.ts`, `package.json` (`test:voicenote`), `src/stores/settingsStore.ts`, `src/components/panel/GeneralPage.tsx`, `src/overlay/RecordingOverlay.tsx` (hint union), locales, `AGENTS.md`, `docs/architecture.md`, `README.md`. Fork file opened up: `vocabulary/bench.rs` (helpers `pub(crate)`).

---

### Task 0: Device facts (controller, with the owner)

Not code. Results go in the SDD ledger (`.superpowers/sdd/<plan>/progress.md`); Task 6's labels and budgets follow them.

- [ ] **Step 1:** The owner opens WhatsApp Web in Chrome on a chat of their choice. Run the hover probe (`C:\Users\Usuario\AppData\Local\Temp\claude\1f5c0fe81e7d3c4e\b9c82d2c-2ffd-4cca-bae8-df55b62e672f\scratchpad\wa\chain.ps1`), in English if WhatsApp Web can be switched to English; record the English options and Download labels, or "English unverified".
- [ ] **Step 2:** Record a `FindAllBuildCache(DataItem)` under the chat Document: cold (after a Chrome restart) and warm.
- [ ] **Step 3:** The same probe once in Edge. Record WhatsApp Desktop, Firefox and Brave as unverified.

### Task 1: Which saved files are voice notes

**Files:** Create `src-tauri/src/voice_notes/files.rs`, `src-tauri/src/voice_notes/mod.rs` (module docs, `mod files;`); Modify `src-tauri/src/lib.rs` (`mod voice_notes;`).

**Interfaces — Produces:**

- `pub(crate) enum App { WhatsApp, Telegram, Signal, Unknown }` (`Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type`, `#[serde(rename_all = "snake_case")]`)
- `pub(crate) enum Wants { No, IfMonoOpus, Yes }`
- `pub(crate) fn wants(file_name: &str) -> Wants` — `.ogg`/`.opus`/`.oga` (any case) → `IfMonoOpus`; `.m4a .mp3 .aac .wav .weba` named `WhatsApp Audio…`, `WhatsApp Ptt…` or `signal-…` → `Yes`; partial names and everything else → `No`.
- `pub(crate) fn is_partial(file_name: &str) -> bool` — ends with `.crdownload`, `.part`, `.tmp`, `.partial`, `.download` (any case).
- `pub(crate) fn is_mono_opus(head: &[u8]) -> bool` — starts with `OggS`; `OpusHead` at some offset `p` within the first 64 bytes with `p + 9 < head.len()`; `head[p + 9] == 1`.
- `pub(crate) const MAX_AUTO_BYTES: u64 = 32 * 1024 * 1024;`
- `pub(crate) fn app_of(file_name: &str, in_telegram_folder: bool) -> App`
- `pub(crate) fn neutral_name(app: App, ext: &str) -> String`

- [ ] **Step 1: Write the failing tests** (`files.rs`, `#[cfg(test)] mod tests`):

```rust
fn fixture_head() -> Vec<u8> {
    let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/tone_440hz_mono.opus")).unwrap();
    bytes[..64].to_vec()
}
fn opus_head_at(head: &[u8]) -> usize { head.windows(8).position(|w| w == b"OpusHead").unwrap() }

#[test] fn ogg_family_needs_the_header_check() {
    for n in ["WhatsApp Ptt 2026-12-05 at 15.48.07.ogg", "x.OPUS", "y.oga"] { assert_eq!(wants(n), Wants::IfMonoOpus); }
}
#[test] fn other_audio_counts_only_with_a_messenger_name() {
    assert_eq!(wants("WhatsApp Audio 2026-12-05 at 1.2.3.m4a"), Wants::Yes);
    assert_eq!(wants("signal-2026-12-05-120000.aac"), Wants::Yes);
    assert_eq!(wants("WhatsApp Ptt 2026.amr"), Wants::No);
    assert_eq!(wants("song.mp3"), Wants::No);
    assert_eq!(wants("report.pdf"), Wants::No);
}
#[test] fn partial_names_are_never_wanted() {
    for n in ["Unconfirmed 1234.crdownload", "WhatsApp Ptt.ogg.part", "a.ogg.tmp", "b.partial", "c.download"] {
        assert!(is_partial(n)); assert_eq!(wants(n), Wants::No);
    }
}
#[test] fn mono_opus_header_is_recognised() {
    let head = fixture_head();
    let p = opus_head_at(&head);
    assert!(is_mono_opus(&head));
    let mut stereo = head.clone(); stereo[p + 9] = 2; assert!(!is_mono_opus(&stereo));
    let mut vorbis = head.clone(); vorbis[p..p + 8].copy_from_slice(b"\x01vorbisX"); assert!(!is_mono_opus(&vorbis));
    assert!(!is_mono_opus(&head[..p + 9]));
    assert!(!is_mono_opus(b"OggS"));
}
#[test] fn app_comes_from_the_name_or_the_folder() {
    assert_eq!(app_of("WhatsApp Ptt 2026.ogg", false), App::WhatsApp);
    assert_eq!(app_of("audio_2026.ogg", true), App::Telegram);
    assert_eq!(app_of("signal-2026.aac", false), App::Signal);
    assert_eq!(app_of("x.ogg", false), App::Unknown);
}
#[test] fn neutral_name_hides_the_original() {
    assert_eq!(neutral_name(App::WhatsApp, "ogg"), "Voice note from WhatsApp.ogg");
    assert_eq!(neutral_name(App::Unknown, "m4a"), "Voice note.m4a");
}
```

- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes::files` — compile failure.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Same command — 6 passed.
- [ ] **Step 5:** Commit `feat(voice-notes): which saved files are voice notes`.

### Task 2: The Downloads watcher

**Files:** Create `src-tauri/src/voice_notes/watch.rs`.

**Interfaces:**

- Consumes: Task 1.
- Produces:
  - `pub(crate) struct Probe { pub size: u64, pub cloud: bool, pub readable: bool, pub created: SystemTime, pub modified: SystemTime }`
  - `pub(crate) trait Folder { fn last_write(&self, dir: &Path) -> Option<SystemTime>; fn names(&self, dir: &Path) -> Vec<String>; fn probe(&self, path: &Path) -> Option<Probe>; fn head(&self, path: &Path) -> Option<Vec<u8>>; }`
  - `pub(crate) struct DiskFolder;` — `std::fs::metadata` on the path itself (never `DirEntry::metadata`); on Windows `MetadataExt::file_attributes()` with `0x400000` (recall on data access), `0x40000` (recall on open), `0x1000` (offline) meaning cloud, `false` elsewhere; `readable` = `File::open` succeeds; `head` reads at most 64 bytes.
  - `pub(crate) struct Taken { pub path: PathBuf, pub size: u64, pub app: App, pub created: SystemTime, pub too_big: bool }`
  - `pub(crate) struct Watcher` with `pub fn new(downloads: PathBuf, folder: &dyn Folder) -> Self` (baseline of `downloads` and `downloads/Telegram Desktop`) and `pub fn tick(&mut self, now: Instant, folder: &dyn Folder) -> Vec<Taken>`.

Rules (spec §5.2): a directory is listed only when its `last_write` differs from the last tick's (or it just appeared; the Telegram folder is looked for every tick); new names with `wants != No` become candidates with a first-seen `Instant`; each tick every candidate is probed; it is taken when size > 0, not cloud, readable, and its size equals the previous tick's; `IfMonoOpus` candidates are taken only if `head` passes `is_mono_opus`, else dropped; a candidate first seen more than 30 s ago is dropped; `too_big = size > MAX_AUTO_BYTES`; taken files are remembered by (path, size, modified), and that set is pruned of paths no longer listed whenever a directory is listed.

- [ ] **Step 1: Write the failing tests** with a `FakeFolder` (`RefCell` map path → probe fields and head bytes; a per-dir counter as `last_write`; a `names` call counter):
  - `baseline_files_are_never_taken`
  - `new_file_is_taken_once_when_stable` (tick 1 none, tick 2 one `Taken`, tick 3 none)
  - `renamed_partial_is_taken_once_when_stable`
  - `growing_file_waits_then_times_out` (size changes every tick for 31 s of `Instant` time → never taken)
  - `zero_byte_placeholder_is_rechecked` (0 bytes for 2 ticks, then 500 bytes stable with no directory change → taken)
  - `stereo_or_vorbis_ogg_is_skipped`, `cloud_placeholder_is_skipped`, `unreadable_then_readable_is_taken`
  - `too_big_is_flagged` (`MAX_AUTO_BYTES + 1`)
  - `telegram_folder_appearing_later_counts` (`App::Telegram`)
  - `unchanged_directory_is_not_listed` (`names` count stays 0)
  - `disk_folder_reads_a_real_directory` (temp dir under `std::env::temp_dir()`; write `x.crdownload`, rename to `WhatsApp Ptt x.ogg` holding the fixture's bytes; taken once)
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes::watch` — fails.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Same command — passes. Add `#[ignore]` `watcher_idle_cost_with_5000_files`: 400 ticks over a temp dir holding 5,000 files with no change; assert total time < 100 ms and print it; run it with `cargo test --lib -j 6 -- --ignored --exact --nocapture voice_notes::watch::tests::watcher_idle_cost_with_5000_files`.
- [ ] **Step 5:** Commit `feat(voice-notes): watch Downloads for saved voice notes`.

### Task 3: Retention of our History entries

**Files:** Create `src-tauri/src/voice_notes/store.rs`.

**Interfaces — Produces:**

- `pub(crate) struct Entry { pub id: i64, pub finished: bool, pub saved: bool, pub has_text: bool }` — the caller passes only entries that still exist. `finished`: during a session, the module has seen `Finished` or `Failed` for it; at start, `has_text`.
- `pub(crate) const KEEP: usize = 10;`
- `pub(crate) fn to_delete(ours_newest_first: &[Entry], open_on_card: &[i64], keep: usize) -> Vec<i64>` — among `finished && !saved` entries not on the card, all but the newest `keep`.
- `pub(crate) fn to_delete_at_start(ours_newest_first: &[Entry], keep: usize) -> Vec<i64>` — `to_delete(.., &[], keep)` plus every entry with `!has_text && !saved` (a quit mid-job).
- `pub(crate) struct IdStore` over `app.store(crate::portable::store_path("voice_notes.json"))`, key `entry_ids` (`Vec<i64>`, newest first): `load(app) -> Self`, `add(&mut self, app, id)`, `remove(&mut self, app, ids: &[i64])`, `ids(&self) -> &[i64]`.

- [ ] **Step 1: Write the failing tests:** `keeps_the_newest_ten_finished` (12 finished → the 2 oldest); `retention_never_touches_unfinished` (newest 19 unfinished, 1 finished → none); `starred_entries_are_kept` (12 finished, the oldest saved → only the second oldest); `entries_on_the_card_are_kept`; `start_also_clears_our_empty_entries` (one `has_text = false` within the newest 10 → deleted); `start_keeps_a_starred_empty_entry`.
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes::store` — fails. **Step 3:** implement. **Step 4:** passes.
- [ ] **Step 5:** Commit `feat(voice-notes): keep the last ten voice notes we created`.

### Task 4: From a saved file to its text

**Files:** Modify `src-tauri/src/voice_notes/mod.rs`; `src-tauri/src/settings.rs` (field, `default_voice_notes_enabled`, tests); `src-tauri/src/lib.rs` (start call, specta commands and event); `src/stores/settingsStore.ts`.

**Interfaces:**

- Consumes: Tasks 1–3; `TranscriptionJobManager::{transcribe_file(PathBuf) -> Result<HistoryEntry>, cancel(i64)}`; `TranscriptionJob` / `TranscriptionJobStatus` (tauri-specta event; `TranscriptionJob::listen_any`); `HistoryManager::{get_entry_by_id, delete_entry}` (async); `ModelManager::get_model_info`; `settings.{voice_notes_enabled, onboarding_completed, selected_model}`; `app.path().download_dir()`; `crate::portable::app_data_dir`.
- Produces:
  - Setting `voice_notes_enabled: bool` with `#[serde(default = "default_voice_notes_enabled")]` → `true`; command `change_voice_notes_enabled_setting(app, enabled: bool) -> Result<(), String>`; store updater `voice_notes_enabled: (value) => commands.changeVoiceNotesEnabledSetting(value as boolean)`.
  - `#[serde(tag = "state", rename_all = "snake_case")] pub enum NoteState { Saving, NotSaved, Waiting, Transcribing { percent: u8 }, Done, Failed, ModelNotReady, TooLong }` (specta)
  - `pub struct VoiceNote { pub id: u64, pub app: App, pub length_secs: Option<u32>, pub state: NoteState, pub text: Option<String> }` (specta)
  - Event `VoiceNotesChanged { notes: Vec<VoiceNote> }` (tauri-specta, newest first); command `voice_notes_list() -> Vec<VoiceNote>`.
  - `pub(crate) fn model_ready(app) -> bool` — the selected model's `ModelInfo` has `is_downloaded && !is_downloading`.
  - `pub(crate) fn watching(app) -> bool` — `voice_notes_enabled && onboarding_completed && model_ready`.
  - `pub(crate) enum Msg` (at least `Job(TranscriptionJob)`, `Queued { card_id: u64, result: Result<i64, ()> }`, `TooLong { card_id: u64 }`, `Cancel(u64)`, `Close`) and `pub(crate) struct VoiceNotes { tx: Mutex<Sender<Msg>>, notes: Mutex<Vec<VoiceNote>> }`, managed with `app.manage`.
  - `pub(crate) fn start(app: &AppHandle)` — called in `lib.rs` right after `initialize_core_logic(&app_handle);` (~line 1142), never on the `--transcribe-file` headless path. It empties `<app data>/voice_notes/`, spawns the threads below, and registers `TranscriptionJob::listen_any(app, move |e| { let _ = tx.send(Msg::Job(e.payload)); })` (the closure does nothing else).

Threads:

- **`voice-notes`** owns the note list, the `IdStore`, the watcher, the map entry id → card id, and the last job status of the 64 most recent entry ids (events can arrive before `transcribe_file` returns). It loops on `recv_timeout(250 ms)`: on timeout it re-reads readiness every 2 s (a change into `watching` builds a new `Watcher`, a fresh baseline) and ticks the watcher, sending each `Taken` to the feed; it does every History read, every retention delete (`jobs.cancel(id)` then `block_on(hm.delete_entry(id))`) and every `VoiceNotesChanged` emit. On its first loop it runs `to_delete_at_start` and drops store ids whose entries are gone.
- **`voice-notes-feed`** takes `(card_id, Taken)` in order: `too_big` → `Msg::TooLong`; else copy to the neutral path, `transcribe_file(copy)`, delete the copy's folder, `Msg::Queued`. One file at a time.

Mapping (spec §5.5): `Queued` → `Waiting`; `Running{p}` → `Transcribing{p}`; `Failed` → `Failed`; `Finished` → read the entry: text non-empty → `Done` + text, else remove the item. A `transcribe_file` `Err` → `Failed` plus `notices::raise(app, Notice::new(NoticeCode::FileTranscriptionFailed, NoticeSource::File))` without detail, and the log `"voice note: could not queue"`. A file taken while `!model_ready` → `ModelNotReady`, not fed. After each `Done` or `Failed`, run `to_delete` and delete. Logs: entry id, size in KB, ms.

- [ ] **Step 1: Write the failing tests:**
  - `settings.rs`: `voice_notes_are_on_by_default`; stored settings JSON without the field loads with `true`.
  - `mod.rs` pure helpers: `fn next_state(status: &TranscriptionJobStatus) -> Option<NoteState>` → `job_events_map_to_note_states`; `fn on_finished(text: Option<&str>) -> Option<NoteState>` → `finished_without_text_removes_the_item`; `fn copy_path(base: &Path, millis: u128, app: App, ext: &str) -> PathBuf` → `copy_path_never_contains_the_original_stem` (original `"WhatsApp Ptt 2026-12-05 at 15.48.07.ogg"`); `struct Recent` (bounded last-status map) → `early_events_are_applied_after_mapping`, `recent_keeps_only_64`.
  - `files_are_fed_in_order_one_at_a_time`: the feed loop is a function generic over the submit step (`FnMut(&Path) -> Result<i64, ()>`); with a fake that records calls and asserts no overlap, 20 files come out in order.
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes` and `cargo test --lib -j 6 -- settings::tests::voice_notes` — fail.
- [ ] **Step 3:** Implement the setting, the threads, the listener, the commands, the event, `start`.
- [ ] **Step 4:** Both commands pass; `cargo fmt --check`.
- [ ] **Step 5:** Commit `feat(voice-notes): transcribe saved voice notes through file jobs` (with `src/bindings.ts` regenerated by one debug run).

### Task 5: The card

Two commits.

**Files:** Create `src-tauri/src/voice_notes/card.rs`, `src/voicenote/index.html`, `main.tsx`, `VoiceNoteCard.tsx`, `voiceNote.ts`, `voiceNote.test.ts`; Modify `src-tauri/src/overlay.rs` (`pub(crate)` on `get_monitor_with_cursor` and `windows_text_scale_factor`), `vite.config.ts` (input `voicenote`), `src-tauri/capabilities/default.json` (window `voice_notes_card`), `package.json` (`"test:voicenote": "bun src/voicenote/voiceNote.test.ts"`), `src-tauri/src/lib.rs` (commands), `voice_notes/mod.rs` (show on new items), locales.

**Interfaces — Produces:**

- Reuse `crate::vocabulary::capture::Rect` (physical px).
- `pub(crate) enum Anchor { Bubble { bubble: Rect, window: Rect }, Corner }`
- `pub(crate) fn card_bounds(anchor: &Anchor, work_area: Rect, scale: f64, text_scale: f64, height_logical: f64) -> Rect` — width `360 · scale · text_scale`; height `clamp(72, 360) · scale · text_scale`; Bubble: right of the bubble (8 logical px gap) if it fits inside `window`, else left, else Corner; bottom = the bubble's bottom, never below `window.bottom − 100 · scale`; then clamped into `work_area`. Corner: bottom-right of `work_area`, 12 logical px margin.
- `pub(crate) fn create(app)` — called from `start` (never inside a sync command: building a window there deadlocks on Windows). Hidden window `voice_notes_card` on `src/voicenote/index.html`, built like `overlay::create_recording_overlay` (no decorations, transparent, `focusable(false)`, `focused(false)`, `skip_taskbar(true)`, always on top, portable webview dir).
- `pub(crate) fn show(app, anchor: Anchor)` — remembers the anchor; places with native `SetWindowPos(HWND_TOPMOST, SWP_NOACTIVATE)` on the anchor's monitor (`app.monitor_from_point`, `Monitor::work_area()`); shows after the first height report, or after 500 ms at 72 px; re-places after `show()`.
- Commands: `voice_notes_card_height(app, height: f64)`, `voice_note_copy(app, id: u64) -> Result<(), String>` (under `crate::selection::clipboard_lock()`, clipboard-manager `write_text`), `voice_note_cancel(app, id: u64)`, `voice_notes_close(app)`, `voice_notes_demo(app)` (always registered; returns at once unless `cfg!(debug_assertions)`; fills one item per state).
- `voice_notes/mod.rs`: every new item calls `card::show(app, Anchor::Corner)` unless a claim gave a bubble (Task 7).
- Frontend `voiceNote.ts`: `formatLength(secs: number): string`, `stateKey(state: NoteState["state"]): string`.

- [ ] **Step 1: Write the failing placement tests** (`card.rs`): `incoming_bubble_gets_the_card_on_its_right`, `outgoing_bubble_at_the_right_edge_gets_it_on_its_left`, `card_never_covers_typing_area`, `no_room_either_side_falls_back_to_the_corner`, `height_is_clamped`, `scale_150_and_text_scale_125_are_applied`, `card_stays_inside_the_work_area`.
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes::card` — fails. **Step 3:** implement placement, window, commands. **Step 4:** passes.
- [ ] **Step 5:** Commit `feat(voice-notes): the card window and its placement`.
- [ ] **Step 6:** Write `voiceNote.test.ts` (`node:assert`): `formatLength(7) === "0:07"`, `formatLength(94) === "1:34"`, `formatLength(3723) === "1:02:03"`, `stateKey` for every state. `bun run test:voicenote` — fails.
- [ ] **Step 7:** Build the page. Newest first; each item: app name (`voiceNote.app.whatsapp|telegram|signal|unknown`), length when known, then per state: `voiceNote.state.saving` "Saving…", `.notSaved` "WhatsApp didn't save it to Downloads", `.waiting` "Waiting…", `.transcribing` (bar + Cancel `voiceNote.cancel`), the text (selectable) + Copy `voiceNote.copy`, `.failed` "Couldn't transcribe it", `.modelNotReady` "Speech model isn't ready", `.tooLong` "Too long for a voice note. Drop it on Local Voice to transcribe it."; header × `voiceNote.close`. The first height is sent from `useLayoutEffect` (`root.scrollHeight`), later ones from a `ResizeObserver`. Theme and language as `src/overlay/main.tsx` does (`applyTheme(getStoredTheme())`, `syncThemeFromSettings()`, `theme-changed`, language from settings), with its production `contextmenu` block. Spanish real; other locales English.
- [ ] **Step 8:** `bun run test:voicenote` passes; `bun run lint`; prettier check; `bun run check:translations`. In the dev app call `voice_notes_demo`, capture the card window alone with PrintWindow, light and dark, English and Spanish; check it as a first-time user; on the device check that the card shows at all (hidden WebView2), that its buttons click without activating it, and whether drag-selecting text works.
- [ ] **Step 9:** Commit `feat(voice-notes): the card's page` (screenshots under `docs/screenshots/voice-notes/`).

### Task 6: Finding the WhatsApp voice note (pure logic)

**Files:** Create `src-tauri/src/voice_notes/pick.rs`.

**Interfaces — Produces:**

- `pub(crate) const OPTIONS_LABELS: [&str; 2] = ["Abrir opciones del mensaje", "Open message options"];` (Task 0 may correct the English)
- `pub(crate) const DOWNLOAD_LABELS: [&str; 2] = ["Descargar", "Download"];`
- `pub(crate) fn is_whatsapp(exe: &str, title: &str) -> bool` — `WhatsApp.Root.exe`, or `chrome.exe`/`msedge.exe`/`brave.exe`/`firefox.exe` with "WhatsApp" in the title (case-insensitive).
- `pub(crate) fn parse_length(slider_value: &str) -> Option<u32>` — `"0:00/1:34"` → 94; `"1:02:03/1:10:00"` → 4200; `"0:12"`, `""`, `"abc"` → `None`.
- `pub(crate) trait Tree { type El: Clone; fn at(&self, x: i32, y: i32) -> Option<Self::El>; fn control_type(&self, e: &Self::El) -> Option<i32>; fn name(&self, e: &Self::El) -> Option<String>; fn rect(&self, e: &Self::El) -> Option<Rect>; fn parent(&self, e: &Self::El) -> Option<Self::El>; fn find_all(&self, root: &Self::El, control_type: i32) -> Vec<Self::El>; fn value(&self, e: &Self::El) -> Option<String>; fn invoke(&self, e: &Self::El) -> bool; }` (`find_all` returns elements with type, name and rect cached).
- `pub(crate) struct Note<E> { pub row: E, pub document: E, pub length_secs: Option<u32>, pub bubble: Rect }`
- `pub(crate) enum Miss { NotANote, CouldNotSave }`
- `pub(crate) fn find_note<T: Tree>(t: &T, x: i32, y: i32) -> Result<Note<T::El>, Miss>` — `at`; walk up ≤ 12 parents to a DataItem, noting the nearest Document; if no DataItem but a Document was hit, `find_all(document, DataItem)` and take the one whose rect contains (x, y). A voice note iff the row has a Slider whose `parse_length(value)` is `Some`; bubble = the Slider's parent's rect, else the row's.
- `pub(crate) fn save_note<T: Tree>(t: &T, note: &Note<T::El>, wait: impl FnMut() -> bool) -> Result<(), Miss>` — the options Button by exact label in `find_all(row, Button)`; invoke; poll `find_all(document, MenuItem)` for an exact Download label, calling `wait` between polls (it sleeps 50 ms and returns false once the 1 s menu budget is gone); invoke it; with no match, invoke the options button again (closes the menu) and return `CouldNotSave`.
- Control type constants with a `#[cfg(windows)]` test pinning them to the SDK (Button 50000, MenuItem 50011, Slider 50015, DataItem 50029, Document 50030), as `vocabulary/capture.rs` does.

- [ ] **Step 1: Write the failing tests** with a `FakeTree` (nodes with type, name, rect, value, parent, children; records invoked names): `voice_row_under_slider_is_found_with_its_length` (94); `document_hit_searches_the_rows`; `text_row_is_not_a_voice_note` (`NotANote`, nothing invoked); `english_and_spanish_labels_save_the_note` (invoked = options, Download); `reaction_only_menu_invokes_nothing` (row with reaction toggles and "Responder al mensaje", no options button → `CouldNotSave`, nothing invoked); `menu_without_download_closes_the_menu` (invoked = options, options); `download_button_of_a_never_loaded_note_is_not_the_menu_item` (the "Descargar mensaje de voz" Button is never invoked); `walk_stops_after_twelve_parents`; `slider_lengths_parse`; `whatsapp_windows_are_recognised` (`("chrome.exe", "(3) WhatsApp - Google Chrome")` and `("WhatsApp.Root.exe", "WhatsApp")` true; `("Code.exe", "WhatsApp notes")` and `("chrome.exe", "Gmail")` false).
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes::pick` — fails. **Step 3:** implement. **Step 4:** passes.
- [ ] **Step 5:** Commit `feat(voice-notes): find a WhatsApp voice note and its Download item`.

### Task 7: The Win+Alt+V shortcut, end to end

**Files:** Create `src-tauri/src/voice_notes/pick_uia.rs`, `src-tauri/src/voice_notes/claim.rs`; Modify `settings.rs` (binding + test), `actions.rs` (`ACTION_MAP`), `src/overlay/RecordingOverlay.tsx` (hint union), locales (`overlay.hint.pointAtVoiceNote` "Point at a voice note", `overlay.hint.couldNotSaveVoiceNote` "Couldn't save this note", `overlay.hint.modelNotReady` "Speech model isn't ready"; the binding's name and description next to the other bindings'), `voice_notes/mod.rs`.

**Interfaces:**

- Consumes: Task 6; `card::{Anchor, show}`; `model_ready`, `watching`; `crate::tts::read_aloud::{on_other_key, is_reading}`; `crate::tray::dictation_in_progress`; `selection::windows_desktop::exe_name`; `selection::uia::create_automation`; `overlay::show_overlay_hint`.
- Produces:
  - `pub(crate) const BINDING: &str = "transcribe_voice_note";` and `pub(crate) fn on_press(app: &AppHandle)`; a `VoiceNoteAction` in `actions.rs` whose `start` calls `crate::tts::read_aloud::on_other_key(app)` and then `voice_notes::on_press(app)`, and whose `stop` does nothing. (`on_other_key` voids read aloud's Alt+Win tap even when the key watcher's hook runs after the blocking one.)
  - `pub(crate) struct Busy(AtomicBool)` with `fn try_begin(&self) -> Option<BusyGuard>` (the guard clears on drop): the "pick in flight" guard.
  - `pick_uia.rs`: worker thread `voice-notes-uia` (COM multithreaded, own `IUIAutomation` from `create_automation()`, a cache request for ControlType, Name, BoundingRectangle; `FindAllBuildCache`), a `UiaTree` implementing `Tree`; `pub(crate) fn run_pick(x: i32, y: i32) -> Result<Picked, Miss>` with `pub(crate) struct Picked { pub length_secs: Option<u32>, pub bubble: Rect, pub window: Rect }`; a worker still busy 3 s after a pick started is abandoned (generation pattern of `vocabulary/capture.rs`); past the 400 ms find budget → `Miss::NotANote`.
  - `claim.rs`: `pub(crate) struct Claim { pub invoked: SystemTime, pub opened: Instant, pub length_secs: Option<u32>, pub anchor: Anchor, pub card_id: u64 }`; `pub(crate) fn belongs(claim: &Claim, file_name: &str, created: SystemTime, now: Instant) -> bool` — within 10 s of `opened`, the name starts `WhatsApp Ptt` or `WhatsApp Audio`, `created + 500 ms ≥ invoked`; `pub(crate) fn expired(claim: &Claim, now: Instant) -> bool`.
  - `Msg::Picked(Picked)` to the `voice-notes` thread, which opens the claim, adds a `Saving` item, calls `card::show(Anchor::Bubble{..})`, and, if not `watching`, runs its own `Watcher` (fresh baseline) for those 10 s. Each `Taken` goes to the open claim first (`belongs` → the item gets the claim's length and anchor), else becomes a new unclaimed item; an expired claim turns its item into `NotSaved`.

`on_press` order (spec §5.3), logged as ms from the press: if `dictation_in_progress`, `is_reading`, a claim is open, or `Busy` is taken → return; `!model_ready` → hint `modelNotReady`; `GetCursorPos`, `WindowFromPoint`, `GetAncestor(GA_ROOT)`, `exe_name`, `InternalGetWindowText` → `!is_whatsapp` → hint `pointAtVoiceNote` (no UIA call); else `run_pick` on a spawned thread holding the guard: `NotANote` → hint `pointAtVoiceNote`; `CouldNotSave` → hint `couldNotSaveVoiceNote`; `Ok` → `Msg::Picked`.

- [ ] **Step 1: Write the failing tests:**
  - `settings.rs`: `windows_voice_note_defaults_to_win_alt_v` (`"alt+super+v"` on Windows, `""` elsewhere; parses as a `handy_keys::Hotkey`).
  - `claim.rs`: `file_in_time_belongs`, `late_file_does_not_belong`, `file_created_before_invoke_is_not_claimed`, `non_whatsapp_name_does_not_belong`, `expired_after_ten_seconds`.
  - `mod.rs`: `second_press_during_a_pick_is_ignored` (`try_begin` twice → `Some`, `None`; after the guard drops → `Some`).
  - `voice_note_press_spoils_read_aloud_tap`: with read aloud's tap state pressed, the voice-note action's `start` leaves the tap spoiled so its release reads nothing. Use read aloud's existing tap test seam in `tts/read_aloud.rs`; if none reaches it, factor `VoiceNoteAction::start` through a function taking the two calls as closures and assert their order.
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes` and `cargo test --lib -j 6 -- settings::tests::windows_voice_note` — fail.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Both pass; `cargo fmt --check`; `bun run lint`; `bun run check:translations`.
- [ ] **Step 5:** Commit `feat(voice-notes): Win+Alt+V saves the WhatsApp voice note under the pointer`.

### Task 8: Settings, help and documentation

**Files:** Modify `src/components/panel/GeneralPage.tsx` (Windows only: `ShortcutInput shortcutId="transcribe_voice_note"` in Shortcuts; a group `settings.panel.voiceNotes` with a `ToggleSwitch` for `voice_notes_enabled`, description `settings.panel.voiceNotesDescription` "When you save a voice note to Downloads, its text appears in a card. Or point at a WhatsApp voice note and press Win+Alt+V.", and `settings.panel.voiceNotesNoDownloads` "Local Voice can't find your Downloads folder." when the command `voice_notes_downloads_found() -> bool` (added in `mod.rs`) says false); `AGENTS.md` (module list entry); `docs/architecture.md` ("Voice notes": module map, threads, flow, privacy rules, the label table and how to update it, the deferred tidying); `README.md` (one paragraph and the shortcut); locales.

- [ ] **Step 1:** Implement; prettier check; `bun run lint`; `bun run check:translations`.
- [ ] **Step 2:** Screenshot General (light, dark, Spanish) in the dev app; check it as a first-time user.
- [ ] **Step 3:** Commit `feat(voice-notes): the setting and shortcut in General`, then `docs: voice notes` (two commits).

### Task 9: Accuracy and timing benchmark

**Files:** Create `scripts/requirements-voice-notes.txt` (pinned `soundfile` and `numpy` with hashes, like `scripts/requirements-fixtures.txt`), `scripts/make_voice_note_fixtures.py`, `src-tauri/src/voice_notes/bench.rs` (`#[cfg(test)] mod bench;` in `mod.rs`), `docs/benchmarks/voice-notes.md`; Modify `src-tauri/src/vocabulary/bench.rs` (`pub(crate)` on the model loader, WAV reader and WER pieces it needs).

- [ ] **Step 1:** The script reads `.bench/vocab/clips/*.wav` (16 kHz), resamples to 48 kHz, writes `.bench/voicenotes/<id>.ogg` as `OGG`/`OPUS` mono with a `compression_level` chosen so the average is 18–24 kbit/s (it prints the average). Generate the English and Spanish clips of the `dev` and `holdout2` halves, in `.bench/venv-audio`.
- [ ] **Step 2:** `voice_note_accuracy_on_device` (`#[ignore]`): transcribe each clip from WAV and from Opus (decoded with upstream's `decode_audio_file`) with the model at `LOCAL_VOICE_MODEL`, no vocabulary; WER per language for both; gate: Opus WER ≤ WAV WER + 1.0 point per language. Also time decode plus transcription warm for a 2-minute Opus concatenation, and the model load cold.
- [ ] **Step 3:** `cargo test --lib -j 6 -- --ignored --exact --nocapture voice_notes::bench::voice_note_accuracy_on_device`.
- [ ] **Step 4:** Write `docs/benchmarks/voice-notes.md` (method, table, timings, gate).
- [ ] **Step 5:** Commit `test(voice-notes): Opus accuracy and timing benchmark`.

### Task 10: Live testing, stress and polish (controller, with the owner where WhatsApp is involved)

- [ ] **Step 1:** Restart the dev app on the branch; confirm logs hold no file names or Downloads paths from our module or upstream's decode (grep the dev logs for `WhatsApp Ptt` and `\Downloads`).
- [ ] **Step 2:** Stress with files only (no input injection): 20 Opus notes copied into Downloads at once (in order, one decode at a time); a > 32 MiB file; a 3-hour WAV named `WhatsApp Audio ….wav`; a corrupt `.ogg` with a valid head; a 0-byte file; a file held open by another process; a file growing for 20 s; deleting one of our queued notes from History; Cancel; × with notes queued; quit mid-job and restart; the setting off mid-job; a file with no model installed. Each fix is its own commit with a test.
- [ ] **Step 3:** With the owner, on a chat the owner chooses, in Chrome and once in Edge: right-click → Download; Win+Alt+V on an incoming and an outgoing note, a played and a never-loaded note, a note half out of view; Win+Alt+V outside WhatsApp and on a text message; 10 quick presses; read aloud not firing on Win+Alt+V; Win+Shift+S still working; the card on each monitor; Copy with WhatsApp in front. Timing gates from the logs: press → Download invoked ≤ 500 ms; file landing → text ≤ 2 s for a 2-minute note. Screenshots of the card only; a GIF of the card appearing beside a bubble with the chat blurred.
- [ ] **Step 4:** Update the spec with a revision note if anything changed, and the benchmark page with the live timings. Open the follow-up issues of spec §8 when the PR opens.

---

### Task 11: The shortcut's file goes to the Recycle Bin once transcribed (spec §5.4, revision 4)

**Files:** Create `src-tauri/src/voice_notes/tidy.rs`; Modify `voice_notes/mod.rs` (remember, per claimed item, the taken file's path, size, creation time and the slider length; act when its job finishes with text).

**Interfaces:**

- Consumes: `Taken` (path, size, created), `Claim.length_secs`, the item's History entry (its `file_name` names the WAV the job saved under `recordings/`; its header gives the decoded length).
- Produces: `pub(crate) fn may_tidy(t: &Tidy) -> Result<(), Keep>` (pure: every rule of §5.4 except the bin), with `pub(crate) struct Tidy { pub claimed: bool, pub slider_secs: Option<u32>, pub decoded_secs: Option<f64>, pub now: Option<(u64, SystemTime)>, pub taken: (u64, SystemTime), pub has_text: bool }` and `pub(crate) enum Keep { NotClaimed, LengthMismatch, Changed, NoText }`; `#[cfg(windows)] pub(crate) fn recycle(path: &Path) -> Result<(), RecycleError>` (`SHQueryRecycleBinW` on the volume root, then `IFileOperation::DeleteItem` with `FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT` and `FOFX_RECYCLEONDELETE`, on a short-lived thread with COM apartment-threaded); a no-op `Err` stub elsewhere.

- [ ] **Step 1: Failing tests** in `tidy.rs`: `claimed_file_with_text_is_tidied`; `unclaimed_file_is_kept`; `length_off_by_more_than_one_second_is_kept` (slider 94, decoded 96.2 → kept; 94.8 → tidied); `no_slider_length_still_tidies_on_the_other_rules`; `changed_or_gone_file_is_kept` (size or creation time differs, or `now` is None); `failed_or_empty_transcript_keeps_the_file`. A `#[cfg(windows)]` `#[ignore]` on-device test `recycle_moves_a_temp_file_to_the_bin` (a temp file on the system volume; afterwards it is gone from its folder; the test says how to restore it, and never runs in CI).
- [ ] **Step 2:** `cargo test --lib -j 6 -- voice_notes::tidy` fails.
- [ ] **Step 3:** Implement. The module calls it from `on_job` when an item's job finishes with text, off the module thread's hot path (spawn the recycle; never block the module thread on COM). Logs: `voice notes: tidied the saved note` / `voice notes: kept the saved note (<reason code>)`, nothing else.
- [ ] **Step 4:** Tests pass; `cargo fmt --check`; run the ignored test once with `--exact`. It leaves one empty temp file of ours in the Recycle Bin; the report says so. Never empty or otherwise touch the bin.
- [ ] **Step 5:** Commit `feat(voice-notes): the shortcut's file goes to the Recycle Bin once transcribed`.

### Task 12: The download popup tip (spec §5.6, revision 4)

**Files:** Modify `voice_notes/store.rs` (key `download_tip_shown`, default false), `voice_notes/mod.rs` (`VoiceNote` gains `tip: bool`, true on the first claimed note to finish with text while the key is false; a command `voice_notes_tip_seen()` sets the key and clears the flag; × does the same when a tip is showing), `src/voicenote/VoiceNoteCard.tsx`, locales (`voiceNote.downloadTip`, `voiceNote.gotIt`).

- [ ] **Step 1: Failing tests:** `store.rs` `tip_shown_round_trips`; `mod.rs` `tip_goes_on_the_first_claimed_note_only` (pure helper), `voiceNote.test.ts` tip rendering helper if one exists.
- [ ] **Step 2–4:** Implement; the tip renders under that note's text in the card's muted style with a "Got it" button; regenerate bindings by a debug run and commit only these hunks; `bun run lint`, `bun run check:translations`, tsc, prettier on changed files, `cargo test --lib -j 6 -- voice_notes`.
- [ ] **Step 5:** Commit `feat(voice-notes): a one-time tip for the browser's download popup`; the controller screenshots the card with the tip (light and dark).

### Task 13: A click outside closes the card (spec §5.6, revision 5)

**Files:** Create `src-tauri/src/voice_notes/outside.rs` (the hook thread and a pure decision); Modify `voice_notes/card.rs` (keep the card's current physical rect in a shared atomic/mutex readable by the hook; start the hook on show, stop on hide), `voice_notes/mod.rs` (an `OutsidePress` message on the module channel; close as × does when every item is finished).

**Interfaces:**

- Produces: `pub(crate) fn closes_on_outside_press(items: &[ItemState]) -> bool` (pure: true only when the card has items and none is Saving, Waiting or Transcribing; use the module's existing item-state type), `pub(crate) fn is_outside(rect: (i32, i32, i32, i32), x: i32, y: i32) -> bool` (rect is left, top, right, bottom in physical px; right/bottom exclusive), `#[cfg(windows)] pub(crate) struct OutsideHook` with `start(rect: Arc<…>, on_press: Sender<…>) -> OutsideHook` and `Drop` that unhooks and ends the thread (`PostThreadMessageW(WM_QUIT)` and join). No-op stubs elsewhere.

- [ ] **Step 1: Failing tests:** `is_outside` (inside, each edge, outside on each side, a negative-coordinate monitor); `closes_on_outside_press` (all finished → true; any Saving/Waiting/Transcribing → false; empty → false); `outside_press_closes_like_x_and_persists_tip` against the module's pure close path if one exists, otherwise a pure helper. An `#[ignore]` on-device test `hook_starts_and_stops_cleanly` (start, drop, start again; no mouse input injected).
- [ ] **Step 2–4:** Implement; the hook callback only handles `WM_LBUTTONDOWN`, `WM_RBUTTONDOWN`, `WM_MBUTTONDOWN` (and `WM_NCxBUTTONDOWN` is not delivered to LL hooks, nothing more needed), reads the rect without blocking (`try_lock` or atomics), sends on a channel, and always returns `CallNextHookEx`. Logs: `voice notes: closed by an outside click` only. `cargo test --lib -j 6 -- voice_notes`, `cargo fmt --check`; run the ignored test once with `--exact`.
- [ ] **Step 5:** Commit `feat(voice-notes): a click outside closes the card`; update `docs/architecture.md`'s card paragraph and the README sentence about closing the card if there is one.

### Task 14: A slow browser gets its own hint, and each press logs its stage timings (spec §5.3, revision 5)

**Files:** Modify `voice_notes/pick.rs` (`Miss` gains `Slow`), `voice_notes/pick_uia.rs` (abandon and a busy-past-budget submit return `Miss::Slow`; stage timings), `voice_notes/mod.rs` (`HINT_SLOW = "whatsappSlow"`; `on_press`/`start_pick` stage timings), locales (`overlay.hint.whatsappSlow`: en "WhatsApp was slow to answer. Press again.", es "WhatsApp tardó en responder. Vuelve a pulsar.", English elsewhere).

- [ ] **Step 1: Failing tests:** `pick.rs` — a pick whose tree never answers within `ABANDON_AFTER` (existing fake clock) maps to `Miss::Slow` where it can be decided purely; `mod.rs` — `hint_for(Miss::Slow) == "whatsappSlow"`, `hint_for(Miss::CouldNotSave) == "couldNotSaveVoiceNote"`, `hint_for(Miss::NotANote) == "pointAtVoiceNote"` (extract `hint_for` as a pure fn).
- [ ] **Step 2–4:** Implement. `RecvTimeoutError::Timeout` in `run_pick` → `Miss::Slow`; `submit` returning `None` because the previous pick is still running stays `CouldNotSave`'s sibling "pick skipped" (unchanged). Stage timings: one `debug!` line per press, fixed format `voice notes: pick stages ms: checks=… window=… queued=… point=… found=… menu=… download=…` (absent stages as `-`), measured with `Instant` from the press; never coordinates, names or labels. `cargo test --lib -j 6 -- voice_notes`, `cargo fmt --check`, `bun run check:translations`, prettier on changed JSON.
- [ ] **Step 5:** Commit `feat(voice-notes): a slow browser gets its own hint, and a press logs its stage timings`.

## Self-review notes

- Spec coverage: §5.2 → Tasks 1–2, 4; §5.3 → Tasks 6–7; §5.4 → Task 7; §5.5 → Tasks 3–4; §5.6 → Task 5; §5.7 → Task 8; §5.8 → Tasks 4, 7; §6 → Global Constraints, Task 10 Step 1; §7 → Tasks 1–7 (unit), 9 (accuracy, timing), 10 (stress, device, Edge); §8 → Tasks 8–10.
- Types: `App` (1) → `Taken` (2), `VoiceNote` (4); `Rect` (reused) and `Anchor` (5) → `pick` (6), `Claim` (7); `Taken` (2) → feed (4), claim (7); `model_ready`, `watching` (4) → `on_press` (7).
- Ordering: no task needs a later one; Task 4's items have no UI until Task 5, by design.
