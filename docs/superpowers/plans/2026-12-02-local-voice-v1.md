# Local Voice v1 (Windows) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn the merged Handy codebase into Local Voice: local dictation with a Claude-style live preview and a local cleanup pass, plus local read-aloud of selected text, behind a two-minute setup and a minimal UI, on Windows 11 with an RTX 5060-class GPU.

**Architecture:** Keep Handy's pipeline (hotkey → recorder → VAD → `transcribe-cpp` engine worker → paste). Add three self-contained modules: `tts/` + `selection/` (read-aloud), `cleanup/` (llama.cpp `llama-server` sidecar plugged into Handy's post-processing hook), and a small shared `assets.rs` downloader for non-STT files. Live preview extends Handy's existing chunked decode instead of adding a streaming model. UI changes are confined to onboarding, the main window and the overlay.

**Tech Stack:** Tauri 2, Rust (stable, MSVC), React + TypeScript + Tailwind, Bun, `transcribe-cpp` (ggml/Vulkan), ONNX Runtime (`ort`) for Kokoro, llama.cpp `llama-server` (Vulkan build), `windows` crate (UI Automation), `rodio`.

**Spec:** `docs/superpowers/specs/2026-12-02-local-voice-design.md` (read section 8, "Decisions from the builder review", first: it overrides earlier sections where they differ).

## Global Constraints

- Windows 11 only for v1; do not knowingly break upstream macOS/Linux code paths you don't touch, but don't test them.
- Hardware floor: NVIDIA RTX 5060 class, 8 GB VRAM. On multi-GPU machines the NVIDIA GPU is used, never the iGPU.
- No bundled CUDA. GPU work goes through Vulkan (ggml) or ONNX Runtime (CPU/DirectML).
- Languages: English and Spanish; English is the optimization target.
- Nothing leaves the machine except fixed-URL downloads of models/binaries, each verified by SHA-256.
- Latency targets (owner's RTX 5070 Laptop): release→text ≤ 250 ms p50 (5–10 s utterance) without cleanup; ≤ 650 ms p50 with cleanup; read-aloud hotkey→first audio ≤ 400 ms p50; preview refresh ≤ ~600 ms; first word never lost (built-in mic).
- Setup: installer launch → first successful dictation ≈ 2 min at 100 Mbps; installer < 40 MB; per-user install, no admin prompt.
- Default shortcuts (Windows): dictate = hold `Ctrl+Win` (upstream hold-or-toggle semantics kept); read aloud = tap `Alt+Win`; `Esc` cancels/stops.
- Default voices: `af_heart` (EN), `ef_dora` (ES). Default STT model: Parakeet TDT 0.6B v3 (`handy-computer/parakeet-tdt-0.6b-v3-gguf/parakeet-tdt-0.6b-v3-Q8_0.gguf`).
- Never inject Ctrl+C into terminal/console windows. Never leave the user's clipboard changed; mark temporary clipboard data excluded from history/cloud.
- User-facing strings go through i18n (`src/i18n/locales/en/translation.json`, plus `es`; `bun run check:translations` must pass).
- Licenses: keep Handy's MIT `LICENSE`; vendored code keeps its license file; record every model/binary in `THIRD_PARTY_NOTICES.md`.
- Commits: conventional prefixes (`feat:`, `fix:`, `docs:`, `chore:`, `refactor:`, `test:`), one minimal feature per commit, `Co-Authored-By` trailer, push after every task.

## Review Focus

1. **Read-aloud with nothing selected, or with the focus in a terminal** → a short overlay hint ("Select some text first" / "Couldn't read the selection here"); never a Ctrl+C into a console; clipboard unchanged. Test lives in Task 12.
2. **Very long selection (≥ 5,000 words)** → first audio within the target, memory bounded (synthesis stays ≤ 2 chunks ahead), Stop silences within 100 ms. Test lives in Task 11.
3. **Cleanup engine missing, still downloading, crashed or slow** → the raw transcript is inserted within the post-process timeout; no hang, no empty paste. Test lives in Task 8.
4. **Hotkey pressed before models are downloaded** → overlay notice that it's still getting ready (dictation) or the voice is downloading (read-aloud); no crash, no silent nothing. Test lives in Task 13 (read-aloud) and Task 14 (dictation during onboarding).
5. **TTS input with mixed English/Spanish, URLs, code, emoji or only symbols** → reads what's readable, skips what isn't, never panics; symbol-only input behaves like "nothing selected". Test lives in Task 10.

---

## Principles (owner-required)

### Documentation

Docs change in the task whose behavior they describe, never in a separate "docs pass":

- `BUILD.md` — Task 0 (real Windows prerequisites found while building).
- `docs/architecture.md` (new) — started in Task 1 (fork identity, upstream merge procedure), extended in Tasks 6, 7, 9, 12 (one section per added module).
- `docs/benchmarks/` (new) — Task 2 (STT/GPU), Task 6 (cleanup model choice), Task 9 (TTS engine choice), Task 16 (setup timing). Every "[builder call] by measurement" decision cites its benchmark file.
- `THIRD_PARTY_NOTICES.md` (new) — Task 6, extended in Tasks 7 and 9.
- `README.md` — rewritten for users in Task 16 (install, SmartScreen, shortcuts, privacy, credits).
- `AGENTS.md` — Task 1: add a "Local Voice fork" section at the top (identity, our modules, upstream merge rules, that upstream's PR/issue templates don't apply here).
- Frontend docs: none exist beyond AGENTS.md; UI changes are documented by screenshots attached to the commit's PR-less history in `docs/screenshots/` (Task 15) and by AGENTS.md's frontend structure list when new components are added.

### Parsimony (what we deliberately don't build)

- No streaming STT model: preview reuses Handy's chunked decode plus a tentative tail decode (Task 5).
- No CUDA, no TensorRT, no DirectML until a benchmark proves CPU/Vulkan misses a target.
- No renaming of internal crates/modules (`handy_app_lib` etc.): only user-facing identity changes, keeping upstream merges cheap.
- Cloud post-processing providers are hidden from the UI, not deleted.
- One generic asset downloader for both sidecar binaries and TTS/LLM models; STT keeps Handy's catalog downloader.
- No CI/release pipeline, signing or auto-update in v1 (updater disabled).
- No new settings beyond: `cleanup_enabled`, `read_aloud_speed`, and the `read_aloud` binding. Everything else uses upstream settings.
- Any task may be dropped if its benchmark shows upstream already meets the target (Task 3 in particular).

### Modularity and commit strategy

- New code lives in new modules (`src-tauri/src/assets.rs`, `cleanup/`, `tts/`, `selection/`, `src-tauri/crates/tts-rs/`); edits to upstream files are small hooks that call into them.
- Vendored third-party code is committed alone (`chore: vendor ...`) before any edit to it.
- Each task produces 1–3 commits, each a minimal, buildable, testable feature; the build and `cargo test` pass at every commit.
- Push to `origin/main` after every task; tag `v0.1.0-m1` … at milestone ends (M1 after Task 5, M2 after Task 8, M3 after Task 13, M4 after Task 16).

---

## File Structure

| Path                                                                | Responsibility                                                                                      | Task      |
| ------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- | --------- |
| `src-tauri/tauri.conf.json`                                         | identity, updater off, no signing, NSIS per-user                                                    | 1         |
| `src-tauri/src/catalog/mod.rs`                                      | drop Handy CDN mirror                                                                               | 1         |
| `src-tauri/examples/bench_stt.rs`                                   | decode WAVs, print per-file latency/device                                                          | 2         |
| `scripts/make_fixtures.ps1`                                         | generate EN/ES test WAVs (SAPI now, Kokoro later)                                                   | 2         |
| `src-tauri/src/managers/gpu_pick.rs`                                | prefer discrete GPU under Auto                                                                      | 3         |
| `src-tauri/src/settings.rs`                                         | new defaults, `cleanup_enabled`, `read_aloud_speed`, `read_aloud` binding, `local_builtin` provider | 4, 7, 13  |
| `src-tauri/src/managers/transcription/preview.rs`                   | preview cadence + text assembly for chunked mode                                                    | 5         |
| `src-tauri/src/managers/transcription/chunked.rs`                   | emit committed + tentative preview                                                                  | 5         |
| `src-tauri/src/assets.rs`                                           | download/verify/unzip non-STT assets                                                                | 6         |
| `src-tauri/src/cleanup/{mod,server,guard,prompt}.rs`                | llama-server sidecar, guardrails, prompt                                                            | 7, 8      |
| `src-tauri/crates/tts-rs/`                                          | vendored Kokoro engine (or replacement chosen in Task 9)                                            | 9         |
| `src-tauri/src/tts/{mod,engine,chunk,voice,player}.rs`              | synthesis, chunking, voice pick, streaming playback                                                 | 9–11      |
| `src-tauri/src/selection/{mod,uia,probe}.rs`                        | read selected text: UIA first, clipboard probe fallback                                             | 12        |
| `src-tauri/src/actions.rs`                                          | `ReadAloudAction`; cleanup in main path                                                             | 8, 13     |
| `src-tauri/src/overlay.rs`, `src/overlay/RecordingOverlay.tsx`      | `reading` and hint states, live preview styling                                                     | 5, 13, 15 |
| `src/components/onboarding/*`                                       | new flow, auto-pick, try read-aloud                                                                 | 14        |
| `src/components/home/Home.tsx` (new), `src/App.tsx`, settings pages | Mullvad-style main window                                                                           | 15        |

---

## Milestone 0 — Build and baseline

### Task 0: Build upstream on this laptop

**Files:** Modify `BUILD.md` (Windows section).

- [ ] **Step 1:** Confirm toolchain: `rustc --version`, `bun --version`, `cmake --version`, `echo $env:VULKAN_SDK`, MSVC present (`vswhere -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64`). Expected: all present (MSVC requires the owner's UAC approval; if missing, stop and ask).
- [ ] **Step 2:** `bun install`; download the Silero VAD model per AGENTS.md "Model Setup".
- [ ] **Step 3:** `cd src-tauri; cargo test` — Expected: all upstream tests pass (record any pre-existing failures in the commit message; don't fix upstream).
- [ ] **Step 4:** `bun run tauri dev`; screenshot the main window (PowerShell `System.Drawing` screen capture to the scratchpad) and confirm it renders.
- [ ] **Step 5:** Add to `BUILD.md` any Windows prerequisite or gotcha actually hit (exact winget ids, env vars, first-build duration).
- [ ] **Step 6:** Commit `docs: note Windows build prerequisites found on a fresh machine`; push.

### Task 1: Identity, updater off, no Handy CDN

**Files:** Modify `src-tauri/tauri.conf.json`, `src-tauri/src/catalog/mod.rs:36`, `src-tauri/src/settings.rs` (`update_checks_forced_disabled`), `AGENTS.md`; Create `docs/architecture.md`.

**Interfaces:** Produces: app identifier `com.localvoice.app`, productName `Local Voice` (window title, tray, installer).

- [ ] **Step 1: Test** — add to `catalog/mod.rs` tests: `mirror_fallbacks("handy-computer/parakeet-tdt-0.6b-v3-gguf/parakeet-tdt-0.6b-v3-Q8_0.gguf").is_empty()`; add to settings tests: `update_checks_forced_disabled() == true` on all builds.
- [ ] **Step 2:** Run `cargo test catalog settings` — Expected: both FAIL.
- [ ] **Step 3:** Set `MIRRORS` to empty; make `update_checks_forced_disabled()` return `true` (comment: re-enable at the release milestone); in `tauri.conf.json` set `productName` "Local Voice", `identifier` "com.localvoice.app", remove the Windows `signCommand`/trusted-signing block and the updater `endpoints`/`pubkey`, set `createUpdaterArtifacts: false`, `bundle.targets: ["nsis"]`, `bundle.windows.nsis.installMode: "currentUser"`.
- [ ] **Step 4:** `cargo test` passes; `bun run tauri dev` shows "Local Voice" in the window title and tray tooltip (screenshot).
- [ ] **Step 5:** Write `docs/architecture.md` §"Fork and upstream" (what changed, `git fetch upstream && git merge upstream/main` procedure, where our modules live) and the AGENTS.md fork section (see Principles).
- [ ] **Step 6:** Commits: `chore: rename app identity to Local Voice`, `chore: disable updater and Handy CDN mirror until our release pipeline exists`, `docs: describe the fork and upstream merge procedure`; push.

### Task 2: STT benchmark harness and baseline numbers

**Files:** Create `src-tauri/examples/bench_stt.rs`, `scripts/make_fixtures.ps1`, `docs/benchmarks/stt.md`; fixtures go to `src-tauri/tests/fixtures/speech/` (gitignored if > 1 MB total; the script regenerates them).

**Interfaces:** Produces: `cargo run --example bench_stt -- --model <path.gguf> [--device auto|cpu|<key>] <wav>...` printing one line per file: `file, audio_s, decode_ms, device, text`. Produces fixtures `en_short.wav` (~3 s), `en_med.wav` (~8 s), `en_long.wav` (~25 s), `es_short.wav`, `es_med.wav`, plus `<name>.txt` reference transcripts.

- [ ] **Step 1:** `make_fixtures.ps1` synthesizes the fixture sentences with `System.Speech` (an installed Spanish voice if present; otherwise skip ES and note it), 16 kHz mono WAV, and writes the reference `.txt`.
- [ ] **Step 2:** `bench_stt.rs` loads a model with `transcribe_cpp` directly (same `Backend`/`DeviceSelector` types the worker uses), lists devices, warms up once, decodes each WAV 5×, prints the median.
- [ ] **Step 3:** Run it on Parakeet v3 Q8_0 with `auto`, each listed GPU key, and `cpu`. Expected output: one line per file/device.
- [ ] **Step 4:** Record in `docs/benchmarks/stt.md`: device list (does Auto pick the RTX 5070 or the Radeon 860M?), median decode ms per fixture per device, simple WER vs reference, and the decision for Task 3 (needed or skip) and Task 5 (tail-decode budget).
- [ ] **Step 5:** Commit `test: add STT benchmark example and speech fixtures script`, `docs: record STT baseline on RTX 5070 Laptop`; push.

### Task 3: Prefer the discrete GPU (skip if Task 2 shows Auto already picks it)

**Files:** Create `src-tauri/src/managers/gpu_pick.rs`; Modify `src-tauri/src/managers/transcription.rs` (`resolve_gpu_device`, ~line 1919).

**Interfaces:** Produces `pub fn preferred_gpu_key(devices: &[DeviceInfo]) -> Option<String>` — returns the key of the `DeviceType::Gpu` device with the most memory; `None` if there is no discrete GPU (then upstream Auto behavior stands). `resolve_gpu_device` uses it when the setting is `Auto` and the user hasn't chosen a device.

- [ ] **Step 1: Test** `preferred_gpu_key` with `[Igpu(Radeon 860M, 2 GB), Gpu(RTX 5070, 8 GB)] → Some(rtx_key)`, `[Igpu only] → None`, `[] → None`, `[Gpu 8 GB, Gpu 12 GB] → 12 GB key`.
- [ ] **Step 2:** Run — FAIL. **Step 3:** Implement. **Step 4:** Run — PASS; rerun `bench_stt` through the app path (`--device auto`) and confirm the RTX is used (log line).
- [ ] **Step 5:** Commit `feat: prefer the discrete GPU when transcription device is automatic`; push.

## Milestone 1 — Dictation defaults and live preview

### Task 4: Local Voice dictation defaults

**Files:** Modify `src-tauri/src/settings.rs` (`get_default_settings`, ~959–1024).

**Interfaces:** Windows default `transcribe` binding = `ctrl+super` (use the key-name string `handy-keys` accepts for the Windows key — check `shortcut/handy_keys.rs` parsing and the keyboard test file `src/lib/utils/keyboard.test.ts`); `transcribe_with_post_process` default binding = empty (unbound); `selected_model` default stays empty (onboarding sets it, Task 14).

- [ ] **Step 1: Test** in settings tests: default Windows `transcribe.default_binding == "ctrl+super"` (exact string per handy-keys), `transcribe_with_post_process.default_binding == ""`.
- [ ] **Step 2:** FAIL → implement → PASS.
- [ ] **Step 3: On-device check** — run the app, hold Ctrl+Win in Notepad, speak (acoustic loopback: play `en_short.wav` through the speakers with `scripts/play.ps1`), release: text is pasted; the Start menu does not open; `Ctrl+Win+→` still switches desktops without starting a lingering recording (if it does, add the abort-on-other-key rule here with a test in `transcription_coordinator.rs`).
- [ ] **Step 4:** Measure first-word clipping: speak/play immediately at key-down 10×; if any first word is lost, open a follow-up task "Keep microphone ready (pre-roll)" per spec §8.1 before Task 5. Record the result in `docs/benchmarks/stt.md`.
- [ ] **Step 5:** Commit `feat: default to hold Ctrl+Win for dictation`; push.

### Task 5: Live preview for chunked models (Parakeet v3)

**Files:** Create `src-tauri/src/managers/transcription/preview.rs`; Modify `chunked.rs` (emit after each committed chunk; schedule tail decodes), `actions.rs:590-607` (show the streaming overlay when the decode is `Chunked` and the overlay style is Live), `src/overlay/RecordingOverlay.tsx` (dim tentative text; it already renders `committed`/`tentative`).

**Interfaces:**

- Consumes: `emit_stream_text(app, committed: &str, tentative: &str)` (transcription.rs:1432), `EngineSupervisor::transcribe(pcm, RunOptions)`, `ChunkedDecode::push`.
- Produces: `pub(super) struct PreviewClock { interval: Duration, last: Option<Instant>, in_flight: bool }` with `fn due(&mut self, now: Instant) -> bool` and `fn done(&mut self)`; `pub(super) fn assemble(committed: &[String], tentative: &str) -> (String, String)` (joins committed chunks with single spaces, trims, returns `(committed, tentative)`).

Behavior: each chunk the decoder commits is appended to `committed` and emitted. Every `interval` (default 500 ms) while recording, if no tail decode is in flight, decode the uncommitted tail (samples since the last cut) with `transcribe` and emit it as `tentative`. On key release, never cancel (cancel kills the worker): let an in-flight tail decode finish and ignore its result; the final text is upstream's `ChunkedDecode::finish` result, unchanged.

- [ ] **Step 1: Test** `PreviewClock`: first call due; second call within 500 ms not due; not due while `in_flight`; due again 500 ms after `done()`. Test `assemble(["Hello there.", " How are"], " you") == ("Hello there. How are", "you")`.
- [ ] **Step 2:** FAIL → implement `preview.rs` → PASS.
- [ ] **Step 3:** Wire into `chunked.rs` and `actions.rs`; `cargo test` passes.
- [ ] **Step 4: On-device** — play `en_long.wav` via loopback while holding the key; screenshot the overlay mid-utterance (text visible, tentative dimmed); measure preview refresh interval and release→paste time from logs over 10 runs; append to `docs/benchmarks/stt.md`. Expected: refresh ≤ 600 ms, release→paste ≤ 250 ms p50.
- [ ] **Step 5:** Commits `feat: emit committed chunk text as live preview`, `feat: add tentative tail decode to live preview`, `feat: show live preview overlay for chunked models`; push; tag `v0.1.0-m1`.

## Milestone 2 — Local cleanup

### Task 6: Shared asset downloader + cleanup model choice

**Files:** Create `src-tauri/src/assets.rs`, `docs/benchmarks/cleanup.md`, `THIRD_PARTY_NOTICES.md`, `scripts/bench_cleanup.ps1`, `src-tauri/tests/fixtures/cleanup/{en,es}.jsonl`.

**Interfaces:** Produces

```rust
pub struct Asset { pub id: &'static str, pub url: &'static str, pub sha256: &'static str, pub size: u64, pub dest: &'static str /* relative to app data dir */, pub unzip: bool }
pub enum AssetState { Missing, Downloading { done: u64, total: u64 }, Ready(PathBuf), Failed(String) }
pub async fn ensure(app: &AppHandle, asset: &Asset, on_progress: impl Fn(u64, u64) + Send) -> Result<PathBuf, String>;
pub fn state(app: &AppHandle, asset: &Asset) -> AssetState;
```

Resumable download to `<dest>.part`, SHA-256 verify, atomic rename, optional zip extract to a directory named `dest`. Reuse helpers from `managers/model/download.rs` where they're `pub(crate)`-able; don't duplicate its resume logic.

- [ ] **Step 1: Test** (`assets.rs` tests, local HTTP served by a test `TcpListener`): full download verifies; wrong hash → `Err` and no file at `dest`; interrupted download resumes from `.part`; zip asset extracts.
- [ ] **Step 2:** FAIL → implement → PASS.
- [ ] **Step 3: Cleanup benchmark** — fixtures: 20 EN + 10 ES raw transcripts with fillers/false starts and a hand-written expected cleanup each. `bench_cleanup.ps1` downloads a pinned `llama-server` Vulkan Windows release zip and 2–3 candidate GGUFs (Apache-2.0 first: small Qwen instruct models, ≤ ~1.5 GB, Q4_K_M), runs each fixture through `/v1/chat/completions` with the Task 8 prompt (draft it here), records median latency and a faithfulness score (word-level edit distance to expected; any added/removed content words flagged).
- [ ] **Step 4:** Record results and the chosen model + llama.cpp build (URLs, SHA-256, sizes, licenses) in `docs/benchmarks/cleanup.md` and `THIRD_PARTY_NOTICES.md`. Rule: faithfulness first (spec §8.5).
- [ ] **Step 5:** Commits `feat: add verified asset downloader for sidecar binaries and models`, `docs: benchmark local cleanup models and pick one`; push.

### Task 7: Local cleanup engine (llama-server sidecar)

**Files:** Create `src-tauri/src/cleanup/mod.rs`, `cleanup/server.rs`; Modify `settings.rs` (`cleanup_enabled: bool`, default `true`; add provider `local_builtin` to `default_post_process_providers()`), `lib.rs` (manage `CleanupEngine` state).

**Interfaces:**

- Consumes: `assets::{Asset, ensure, state}`.
- Produces:

```rust
pub const LLAMA_SERVER: Asset; pub const CLEANUP_MODEL: Asset;   // values from docs/benchmarks/cleanup.md
pub struct CleanupEngine { /* child process, port, last_used */ }
impl CleanupEngine {
    pub fn new() -> Self;
    pub async fn ensure_running(&self, app: &AppHandle) -> Result<String /* base_url */, CleanupError>;
    pub fn is_ready(&self, app: &AppHandle) -> bool;       // assets present (not necessarily running)
    pub fn stop(&self);
}
pub fn server_args(model: &Path, port: u16, vulkan_device: Option<u32>) -> Vec<String>;
```

`server_args` pins `--host 127.0.0.1 --port <port> -m <model> -ngl 99 -c 2048 --no-webui` and selects the same physical GPU as Task 3 (`--device VulkanN`). Port: OS-assigned free port. Health: poll `GET /health` until 200 (timeout 20 s). Process: killed on app exit and after `model_unload_timeout` idle (reuse the setting). Provider `local_builtin`: label "Local (built-in)", base_url filled at runtime from `ensure_running`, OpenAI format, `supports_structured_output: true`.

- [ ] **Step 1: Test** `server_args` exact vector for a sample path/port/device; `local_builtin` present in defaults and is the default `post_process_provider_id`.
- [ ] **Step 2:** FAIL → implement → PASS.
- [ ] **Step 3: On-device** — with assets present, `ensure_running` returns a URL and `/health` is 200; the process exits when the app quits (check Task Manager / `Get-Process llama-server`).
- [ ] **Step 4:** Extend `docs/architecture.md` §"Cleanup engine"; commit `feat: run a local llama.cpp server for the cleanup pass`; push.

### Task 8: Cleanup in the main dictation path

**Files:** Create `src-tauri/src/cleanup/guard.rs`, `cleanup/prompt.rs`; Modify `actions.rs` (`TranscribeAction::stop` ~834–851 and `process_transcription_output` ~458), settings UI (hide cloud providers and the second shortcut; one "Clean up my dictation" toggle bound to `cleanup_enabled`), `notices.rs` + i18n (one warning notice: cleanup skipped).

**Interfaces:**

- Consumes: `CleanupEngine::ensure_running`, `llm_client::send_chat_completion_with_schema`.
- Produces: `pub fn accept_cleanup(raw: &str, cleaned: &str) -> bool`; `pub fn cleanup_system_prompt() -> &'static str`; `fn should_clean(settings: &AppSettings, engine_ready: bool, on_gpu: bool) -> bool` (`cleanup_enabled && engine_ready && on_gpu`).

Prompt fixes: keep the speaker's language (English or Spanish) and wording; fix punctuation/capitalization; remove filler words (um, uh, eh, este, o sea when used as filler) and immediate repetitions/false starts; never answer, summarize or add content; output only the text. `accept_cleanup` rejects: empty output; char-length ratio outside 0.6–1.4 (for raw ≥ 20 chars); output starting with an assistant preamble ("Sure", "Here", "Claro", "Aquí"); output containing a newline when raw had none.

Background download: after the first successful dictation (TranscriptionCompleteEvent outcome typed), if `cleanup_enabled` and assets missing, start `assets::ensure` for both assets and show one dismissible notice with the total size.

- [ ] **Step 1: Test** `accept_cleanup` cases: identical → true; filler removed (`"um so I think we should go"` → `"So I think we should go."`) → true; empty → false; `"Sure! Here is the cleaned text: ..."` → false; output 2× longer → false. `should_clean` truth table. **Review Focus 3:** a test that, with the engine unreachable (`base_url` pointing at a closed port), `process_transcription_output` returns the raw text within `POST_PROCESS_TIMEOUT` (use a short test timeout).
- [ ] **Step 2:** FAIL → implement → PASS.
- [ ] **Step 3: On-device** — dictate the cleanup fixtures via loopback (EN and ES): cleaned text pasted; measure release→paste p50 over 10 runs; screenshot the settings page with the single toggle. Expected ≤ 650 ms p50, or per spec §8.5 note the relaxation in `docs/benchmarks/cleanup.md`.
- [ ] **Step 4:** Commits `feat: guard and prompt for the local cleanup pass`, `feat: apply cleanup to the main dictation shortcut`, `feat: download the cleanup model in the background after first dictation`; push; tag `v0.1.0-m2`.

## Milestone 3 — Read aloud

### Task 9: TTS engine (Kokoro) and choice by measurement

**Files:** Create `src-tauri/crates/tts-rs/` (vendored from rishiskhare/parrot `src-tauri/crates/tts-rs`, MIT, with its LICENSE) **or** add the alternative chosen below; Create `src-tauri/src/tts/mod.rs`, `tts/engine.rs`, `docs/benchmarks/tts.md`; Modify `Cargo.toml`, `THIRD_PARTY_NOTICES.md`.

**Interfaces:** Produces

```rust
pub const KOKORO_MODEL: Asset; pub const KOKORO_VOICES: Asset; pub const ESPEAK: Asset; // if the chosen engine needs them
pub struct TtsEngine;  // loaded once, kept warm
impl TtsEngine {
    pub fn load(app: &AppHandle) -> Result<Self, TtsError>;
    pub fn synthesize(&self, text: &str, voice: &str, speed: f32) -> Result<Vec<f32>, TtsError>; // mono, 24 kHz
}
pub const SAMPLE_RATE: u32 = 24_000;
```

- [ ] **Step 1: Spike (throwaway branch-free, in `examples/`)** — compare (a) Parrot's `tts-rs` (ort + espeak-ng executable + espeak-ng-data; find how Parrot ships espeak-ng on Windows in `src-tauri/src/model_families/kokoro.rs`) with (b) `sherpa-rs`/sherpa-onnx Kokoro. Criteria: builds on Windows MSVC, English and Spanish output intelligible, time-to-first-audio for a 12-word sentence on CPU, install size. Record in `docs/benchmarks/tts.md`; pick one. If CPU TTFA > 300 ms for 12 words, test the DirectML EP and record.
- [ ] **Step 2:** Commit the vendored crate alone if (a): `chore: vendor Parrot's tts-rs Kokoro engine (MIT)`.
- [ ] **Step 3: Test** (`tts/engine.rs`, `#[ignore]` unless assets present, run explicitly): `synthesize("Hello world.", "af_heart", 1.0)` returns > 0.5 s of non-silent audio; `synthesize("Hola, ¿cómo estás?", "ef_dora", 1.0)` likewise.
- [ ] **Step 4:** Implement `TtsEngine`; run the ignored tests with `cargo test tts -- --ignored` — PASS. Write the output to WAV and listen-check by transcribing it with `bench_stt` (round-trip WER ≤ 10% EN, ≤ 15% ES); record in `docs/benchmarks/tts.md`.
- [ ] **Step 5:** Extend `docs/architecture.md` §"Read aloud"; commit `feat: synthesize speech locally with Kokoro`; push.

### Task 10: Speech chunking and voice choice

**Files:** Create `src-tauri/src/tts/chunk.rs`, `tts/voice.rs`.

**Interfaces:** Produces `pub fn split_for_speech(text: &str) -> Vec<String>` and `pub fn pick_voice(text: &str) -> &'static str` (uses `audio_toolkit::detect_output_language(text, &["en".into(), "es".into()])`; `Some("es")` → `ef_dora`, anything else → `af_heart`).

Chunking rules: normalize whitespace; drop text with no letters or digits (returns empty vec); replace URLs with "link"; split into sentences on `.!?…` and Spanish `¡¿` boundaries and newlines; first chunk ≤ 12 words (split at a comma or word boundary if longer); later chunks ≤ 40 words (merge short sentences up to that limit).

- [ ] **Step 1: Test** — `split_for_speech("")` → `[]`; `"🙂 *** ---"` → `[]` (Review Focus 5); first chunk of a 50-word sentence has ≤ 12 words; `"Visit https://example.com/a?b=c now."` contains `"link"` and not `"https"`; mixed `"Hello. ¿Qué tal? Fine."` → 3-or-fewer chunks with no lost words; `pick_voice("Hola, ¿cómo estás? Muy bien, gracias.") == "ef_dora"`; `pick_voice("Hello, how are you?") == "af_heart"`; `pick_voice("fn main() {}") == "af_heart"`.
- [ ] **Step 2:** FAIL → implement → PASS.
- [ ] **Step 3:** Commit `feat: split text for low-latency speech and pick EN/ES voice`; push.

### Task 11: Streaming player with instant stop

**Files:** Create `src-tauri/src/tts/player.rs`; Modify `audio_feedback.rs` (extract the output-device selection block into `pub(crate) fn open_output_sink(app) -> Result<(OutputStream, Sink), String>` and use it in both places).

**Interfaces:**

- Consumes: `TtsEngine::synthesize`, `split_for_speech`, `pick_voice`, `open_output_sink`.
- Produces:

```rust
pub trait Synth: Send + Sync { fn synth(&self, text: &str, voice: &str, speed: f32) -> Result<Vec<f32>, String>; }
pub struct ReadAloud { /* cancel flag, join handles */ }
impl ReadAloud {
    pub fn start(synth: Arc<dyn Synth>, sink: Sink, text: String, speed: f32) -> Self; // synth thread stays ≤ 2 chunks ahead
    pub fn stop(&self);            // silences within 100 ms, cancels pending synthesis
    pub fn is_playing(&self) -> bool;
}
```

`TtsEngine` implements `Synth`. Gapless: append each chunk to the same `Sink`; a 30 ms fade-in/out per chunk boundary.

- [ ] **Step 1: Test** with a fake `Synth` (returns 1 s of tone per chunk, counts calls) and a null sink: 10-chunk text → synth never more than 2 chunks ahead of playback; `stop()` → `is_playing() == false` within 100 ms and no further synth calls; **Review Focus 2:** a 5,000-word input starts (first synth call) immediately and peak queued audio ≤ 2 chunks.
- [ ] **Step 2:** FAIL → implement → PASS.
- [ ] **Step 3:** Commit `refactor: share output sink selection with feedback sounds`, `feat: stream synthesized speech with instant stop`; push.

### Task 12: Read the selected text

**Files:** Create `src-tauri/src/selection/mod.rs`, `selection/uia.rs`, `selection/probe.rs`; Modify `Cargo.toml` (`windows` features: `Win32_UI_Accessibility`, `Win32_System_Com`), `paste_tx/windows.rs` (make `snapshot_clipboard`/`restore_snapshot`/history-exclusion publishing `pub(crate)`), `input.rs` (`send_copy_ctrl_c(enigo)` mirroring `send_paste_ctrl_v` with VK 0x43, releasing held Shift/Alt/Win but not Ctrl).

**Interfaces:** Produces

```rust
pub enum Selection { Text(String), Empty, Unsupported }
pub fn capture_selection(app: &AppHandle) -> Selection;      // UIA first, then probe unless terminal
pub fn is_terminal_window(class_name: &str, exe_name: &str) -> bool;
```

Terminal rule: class `ConsoleWindowClass`, `CASCADIA_HOSTING_WINDOW_CLASS`, `PseudoConsoleWindow`, or exe `WindowsTerminal.exe`, `wezterm-gui.exe`, `alacritty.exe`, `mintty.exe`, `cmd.exe`, `powershell.exe`, `pwsh.exe` → terminal. For Electron editors hosting terminals (VS Code `Code.exe`), UIA first; if UIA yields nothing, the probe is still allowed (Ctrl+C there copies or does nothing unless the terminal panel is focused — accepted risk, documented). Probe: snapshot clipboard → write sentinel (`__LV_SELECTION_PROBE_<ms>__`, history-excluded) → `send_copy_ctrl_c` → poll up to 150 ms → read → restore snapshot; still sentinel → `Empty`.

- [ ] **Step 1: Test** `is_terminal_window` table (all names above → true; `Notepad`/`notepad.exe`, `Chrome_WidgetWin_1`/`chrome.exe` → false). Probe logic behind a `trait Clipboard` with a fake: sentinel unchanged → `Empty`; text copied → `Text`; clipboard always restored to the snapshot. **Review Focus 1:** with a fake foreground "terminal", `capture_selection` never calls `send_copy_ctrl_c` and returns `Unsupported` when UIA is empty.
- [ ] **Step 2:** FAIL → implement → PASS.
- [ ] **Step 3: On-device** — a script opens Notepad with a paragraph, selects a sentence (SendInput Shift+arrows), calls a debug command that logs `capture_selection`: expected `Text(<sentence>)` via UIA, clipboard content unchanged before/after. Repeat in Edge (a text area and a plain web paragraph), Windows Terminal (expect UIA or `Unsupported`, never a Ctrl+C), and with nothing selected (`Empty`). Record the per-app method in `docs/architecture.md` §"Selection".
- [ ] **Step 4:** Commits `feat: read selected text through UI Automation`, `feat: fall back to a safe clipboard probe outside terminals`; push.

### Task 13: Read-aloud shortcut and overlay

**Files:** Modify `settings.rs` (binding `read_aloud`, Windows default `alt+super`; `read_aloud_speed: f32` default 1.0, clamp 0.8–1.5), `actions.rs` (`ReadAloudAction` in `ACTION_MAP`), `overlay.rs` + `RecordingOverlay.tsx` (states `reading` and `hint`), `utils.rs::cancel_current_operation` (also stops reading), `TranscribeAction::start` (stops reading first), i18n en/es, `lib.rs` (manage `TtsState { engine: OnceCell<TtsEngine>, session: Mutex<Option<ReadAloud>> }`), model download of TTS assets (via `assets::ensure`, kicked off at app start if missing — onboarding shows progress in Task 14).

**Interfaces:** `ReadAloudAction::start` toggles: if a session is playing → stop; else `capture_selection` → `Text` → start session + `show_overlay_state("reading")`; `Empty` → hint "Select some text first"; `Unsupported` → hint "Couldn't read the selection here"; assets not ready → hint "Voice is still downloading". `stop` (key release) does nothing. Overlay hides when playback ends.

- [ ] **Step 1: Test** a pure decision function `fn read_aloud_decision(playing: bool, assets_ready: bool, sel: &Selection) -> ReadAloudStep { Stop, Start(String), Hint(HintKind) }` covering all branches (**Review Focus 4**: `assets_ready == false` → `Hint(Downloading)`); `read_aloud_speed` clamps.
- [ ] **Step 2:** FAIL → implement → PASS.
- [ ] **Step 3: On-device** — Notepad: select a paragraph, tap Alt+Win: audio starts; measure hotkey→first audio from logs 10× (target ≤ 400 ms p50); tap again: stops; Esc stops; start a dictation while reading: reading stops first; Alt+Win alone never opens the Start menu or Game Bar. Screenshots of `reading` and `hint` overlay states. Append numbers to `docs/benchmarks/tts.md`.
- [ ] **Step 4:** Commits `feat: add read-aloud shortcut`, `feat: show reading and hint states in the overlay`; push; tag `v0.1.0-m3`.

## Milestone 4 — Two-minute setup and a quiet UI

### Task 14: Onboarding: auto-pick, download early, try both

**Files:** Modify `src/components/onboarding/onboardingStore.ts` (`STEP_ORDER` = `welcome → permissions → try → read → done`), `OnboardingFlow.tsx` (auto-pick + start downloads on mount), `screens/Welcome.tsx` (copy), Create `screens/TryRead.tsx`; reuse `TryIt.tsx`; new Tauri command `start_voice_assets_download` + event `voice-assets-progress`; i18n en/es.

**Interfaces:** On mount: pick Parakeet v3 (`handy-computer/parakeet-tdt-0.6b-v3-gguf/parakeet-tdt-0.6b-v3-Q8_0.gguf`) via `downloadPick` and call `start_voice_assets_download` (Kokoro assets). `TryIt` keeps its upstream lessons (hold and tap). `TryRead` shows the user's own dictated sentence (from the try step) pre-selected in a text box and asks them to press Alt+Win; success when a `reading` session starts. Progress shows inline only on a screen that needs a download that hasn't finished.

- [ ] **Step 1: Test** (bun `node:assert` script like `keyboard.test.ts`, added as `test:onboarding`): `STEP_ORDER` equals the five steps; persisted old step `"model"` or `"demo"` migrates to `"try"`. **Review Focus 4:** pressing the dictation shortcut before Parakeet finishes downloading shows the upstream "model downloading" notice in the overlay (on-device check in Step 3).
- [ ] **Step 2:** FAIL → implement → PASS.
- [ ] **Step 3: On-device** — delete app data (`%APPDATA%\com.localvoice.app`, models), launch, go through onboarding with a stopwatch log; screenshot every screen; review each screenshot as a first-time user (clarity, one primary action, no jargon) and fix what reads poorly. Record timings in `docs/benchmarks/setup.md`.
- [ ] **Step 4:** Commits `feat: auto-pick models and download them from the first screen`, `feat: add a try-read-aloud onboarding step`, `refactor: drop model and demo screens from first run`; push.

### Task 15: Mullvad-style tray panel and overlay polish

**Files:** Create `src/components/home/Home.tsx`; Modify `src/App.tsx` (Home as the landing view; gear opens settings), `src/components/Sidebar.tsx` and settings pages (General: microphone, dictation shortcut, read-aloud shortcut, language, cleanup toggle, voice speed; Advanced: everything inherited), `src/overlay/RecordingOverlay.{tsx,css}`; add screenshots to `docs/screenshots/`; update AGENTS.md frontend structure.

**Tray panel (spec §5.7, owner decision 2026-12-03):** the main window becomes a frameless, always-on-top panel (~360×560, `decorations: false`, `skipTaskbar: true`, not resizable) toggled by a left click on the tray icon, positioned above the tray icon from the tray click rect (clamped to the work area of that monitor), hidden on blur and on Esc. Onboarding (Task 14) and settings render inside it with a back arrow. "Keep microphone ready" (`always_on_microphone`) moves from Debug to General, default off. Test: a pure `panel_position(tray_rect, panel_size, work_area) -> (x, y)` with cases for a bottom taskbar, a top taskbar, and an icon near the screen edge.

**Interfaces:** Home shows: status line (Ready / Getting ready… with progress / problem with one action), two keycap rows ("Hold Ctrl Win to dictate", "Tap Alt Win to read aloud"), a small test text area. No other controls.

- [ ] **Step 1:** Implement Home + settings regrouping; `bun run lint`, `bun run check:translations`, `bun run build` pass.
- [ ] **Step 2: Screenshot loop** — capture Home (light and dark), settings General/Advanced, every overlay state (listening with preview, inserting, reading, hint, error). Review each as a first-time user; list concrete issues; fix; recapture. Stop when a fresh-eyes pass (a subagent shown only the screenshots and the spec §5.7) finds no clarity or consistency issue worth fixing.
- [ ] **Step 3:** Commits `feat: add a minimal home screen`, `refactor: group settings into General and Advanced`, `style: polish overlay states`; push.

### Task 16: Installer, setup timing, user docs

**Files:** Modify `README.md` (user-facing rewrite), `BUILD.md`; Create `docs/benchmarks/setup.md` (if not already), finalize `THIRD_PARTY_NOTICES.md`, `docs/architecture.md`.

- [ ] **Step 1:** `bun run tauri build`; check the NSIS installer size (< 40 MB) and that it installs per-user without a UAC prompt.
- [ ] **Step 2: Fresh-install timing** — uninstall, wipe app data and models, run the installer, time installer-launch → first successful dictation in onboarding (3 runs); record in `docs/benchmarks/setup.md` with connection speed measured at the time.
- [ ] **Step 3:** README: what it does (two shortcuts), install (download, SmartScreen "More info → Run anyway"), privacy statement, hardware requirements, credits (Handy, Parrot, Kokoro, Parakeet, llama.cpp, model licenses).
- [ ] **Step 4:** Draft GitHub release `v0.1.0` with the installer attached (draft only; owner publishes).
- [ ] **Step 5:** Commits `docs: user-facing README for Local Voice`, `docs: record fresh-install timing`; push; tag `v0.1.0-m4`.

---

## Self-review notes

- Spec coverage: G1 Tasks 0–4; G2 Task 5; G3 Tasks 6–8; G4 Tasks 9–13; G5 Tasks 14, 16; G6 measured in Tasks 2, 4, 5, 8, 13, 16; G7 Tasks 14–15. Spec §8 items 1→Task 4 step 4, 2→Task 5, 3→Tasks 1 and 8, 4→Task 12, 5→Tasks 6/8, 6→Tasks 4/8, 7→Tasks 4/13, 8→Task 8 (`should_clean` requires GPU) and upstream CPU fallback, 9→Tasks 1/16.
- Deviation from spec §8.7: upstream's hold-or-toggle semantics are kept (a short tap toggles hands-free mode, as upstream's onboarding teaches) instead of ignoring short taps; it is proven behavior and the try-it screen teaches it.
