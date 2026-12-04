# Local Voice: design spec (v1, Windows)

Date: 2026-12-02. Status: approved by the owner to proceed autonomously (owner delegated engineering decisions; calls marked **[builder call]** were made by the builder, not the owner).

Background research: `docs/reports/Local system wide voice tools.md` and `docs/reports/Fast setup and Claude Code voice.md`.

## 1. Intent

A free, open-source desktop app that gives any computer two superpowers, fully on-device:

1. **Dictate anywhere.** Focus any text box, hold a key, speak, release: the text appears, with a live preview while speaking (like Claude Code's voice mode) and a local cleanup pass.
2. **Read anything aloud.** Select text in any app, press a key: it is read aloud in a natural voice.

Who it is for: first the owner (Windows 11 laptop, RTX 5070 Laptop 8 GB, AMD iGPU + NVIDIA dGPU), then friends and anyone who wants it. Not a commercial product.

Why: commercial dictation is cloud-first and subscription-based; local open-source dictation exists (Handy) but nobody ships local dictation **and** local read-aloud in one simple app. The bar for "simple" is Mullvad VPN: installed and working in about two minutes, one obvious action, everything else tucked away.

## 2. Goals, non-goals, anti-goals

Goals (v1):

- G1. Dictation into any focused text field on Windows 11, English and Spanish (English optimized first).
- G2. Live preview while speaking, final text inserted on key release.
- G3. Local LLM cleanup pass (punctuation, filler words, false starts) — conservative, never rewrites meaning.
- G4. Read selected text aloud in any app, English and Spanish, with instant stop.
- G5. Download-to-first-dictation in about 2 minutes on a 100 Mbps connection.
- G6. Feels instant (targets in section 6).
- G7. Elegant, minimal UI: one status, two shortcuts, a gear for everything else.

Non-goals (v1):

- macOS and Linux builds (keep upstream's cross-platform code working where we don't touch it, but no testing or packaging).
- Dictation history UI and custom vocabulary (tracked as GitHub issues). Upstream's existing history and custom-words features stay as they are; we neither surface nor remove them.
- Code signing, auto-update infrastructure, store listings (winget etc.) — a later "release" milestone.
- Languages beyond English and Spanish.
- Voice cloning, voice commands / command mode, meeting transcription.

Anti-goals (would be failure even if it "works"):

- Any audio or text leaving the machine (other than model/binary downloads from fixed URLs).
- Losing the user's first words, or pasting the wrong thing (stale clipboard).
- Clobbering the user's clipboard permanently or polluting Win+V clipboard history.
- A settings-heavy first run; asking the user to choose models or GPUs before they've dictated once.
- A cleanup pass that changes what the user said.

## 3. Constraints

- Windows 11 first. Hardware floor: NVIDIA RTX 5060 class (8 GB VRAM) or better. Dual-GPU laptops are common (the owner's is one): the NVIDIA GPU must be used, never the iGPU.
- RTX 50 (Blackwell, sm_120): avoid bundled CUDA; prefer Vulkan (ggml) and ONNX Runtime CPU/DirectML. Driver R570+.
- VRAM budget on 8 GB: STT (~2 GB) + cleanup LLM (~1.5–2.5 GB) + TTS (CPU or <1 GB) must leave headroom for the user's other apps.
- Fully offline after first-run downloads.
- Open source, MIT (inherited). Third-party licenses respected: Parakeet (CC-BY-4.0, attribution), Kokoro (Apache-2.0), espeak-ng (GPL-3.0, shipped as a separate executable with license + source link), llama.cpp (MIT), cleanup model license recorded.
- Developed and tested on the owner's laptop, autonomously, with every change committed to GitHub.

## 4. Approaches considered

| Approach                          | What it is                                                                                                                                                                                           | Trade-offs                                                                                                                                                                                                                                                                                                                                                                                                                |
| --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **A. Fork Handy (chosen)**        | Bring Handy (cjpais/Handy, MIT, Rust/Tauri, ~41k stars, v0.10.x) into this repo with its git history, keep it as `upstream`, and add read-aloud, a local cleanup engine, simplified UI and defaults. | Inherits mature, hard-won pieces we need: low-level hotkeys with real key-up, "Reliable Paste" with clipboard restore and history exclusion, Vulkan Parakeet/Whisper via `transcribe-cpp`, supervised engine process with CPU fallback, live streaming overlay, onboarding with background model download, post-processing hook. Cost: a large codebase to learn; heavy native build toolchain (MSVC, CMake, Vulkan SDK). |
| B. Fresh Tauri app reusing crates | New app using `handy-keys`, `transcribe-cpp`, Parrot's `tts-rs`.                                                                                                                                     | Clean and small, but re-implements paste reliability, overlay, onboarding, downloader, supervision — the parts users actually complain about. Months of work to reach Handy's robustness.                                                                                                                                                                                                                                 |
| C. Python app                     | faster-whisper / kokoro-onnx in Python with a tray UI.                                                                                                                                               | Fastest to prototype, worst at the 2-minute goal: huge CUDA wheels, fragile DLL pinning, PyInstaller bundles of hundreds of MB, Smart App Control issues. Fails G5.                                                                                                                                                                                                                                                       |

Why A: the owner's objective is that it "works well" and installs in two minutes. Handy already meets most of the dictation half of that bar; our value is the read-aloud half, the cleanup, and ruthless simplification. Parrot (rishiskhare/parrot, MIT) proves a Handy-lineage app can host Kokoro read-aloud, and its `tts-rs` crate and selection-probe logic can be vendored.

## 5. Design

### 5.1 Repository and identity

- Merge Handy's `main` (with history) into this repo; add `upstream` remote for future merges. Keep internal module/crate names (`handy_app_lib`, etc.) to keep upstream merges cheap; change only user-facing identity. **[builder call]**
- Working product name **"Local Voice"**, bundle identifier distinct from Handy so both can be installed side by side. Name is easy to change later. **[builder call]**
- Our additions live in clearly separated modules (e.g. `src-tauri/src/tts/`, `src-tauri/src/selection/`, `src-tauri/src/cleanup/`) so `git log`/`git blame` traces each feature, and upstream merges conflict rarely.

### 5.2 Dictation (inherited, tuned)

- STT model default: **Parakeet TDT 0.6B v3** (GGUF, multilingual incl. English and Spanish, auto language) on Vulkan. Whisper large-v3-turbo stays available in settings.
- GPU: on multi-GPU systems the discrete NVIDIA device is selected automatically (fix if upstream picks the iGPU).
- Shortcut: **hold Ctrl+Win** to talk (Windows), release to insert. Esc cancels. Keep upstream's hands-free/toggle options if present. **[builder call]**
- First-word protection: use upstream's recording pre-roll / warm-mic options; enable by default whatever measurement shows is needed to never clip the first word (built-in mics); Bluetooth handled per upstream's existing mode.
- Insertion: upstream's clipboard + paste ("Reliable Paste") default, unchanged.

### 5.3 Live preview (G2)

- Behaves like Claude Code: while the key is held, a compact overlay near the bottom-center shows the transcript-so-far, still-tentative words dimmed, settled words solid. Nothing is typed into the target app until release. On release the overlay shows a brief "inserting" state and the final text is pasted.
- Final text comes from a full-clip decode (or upstream's stream finalize if its quality is equal), never from concatenated partials.
- Use upstream's live/streaming machinery (`managers/transcription/live.rs`, streaming overlay). If upstream's live mode doesn't support Parakeet v3 on Windows, the fallback is periodic re-decode of the growing buffer every ~400–600 ms (Parakeet decodes 10 s of audio in tens of ms on GPU) — the builder picks whichever meets the latency targets with less code.
- Preview on by default.

### 5.4 Cleanup pass (G3)

- A local, built-in post-processing provider ("Local (built-in)") plugged into upstream's existing post-processing pipeline (`llm_client.rs`, OpenAI-compatible, loopback-aware).
- Runtime: llama.cpp's `llama-server` run as a supervised child process on localhost (Vulkan build), started lazily and kept warm while the app runs; unloaded with the same idle policy as the STT model. A sidecar avoids linking a second copy of ggml into the app. **[builder call]**
- Model: a small instruct model, ≤ ~1.5 GB download, good in English and Spanish. The builder benchmarks 2–3 candidates (e.g. Qwen3-1.7B, Gemma 3 1B, Qwen2.5-1.5B, quantized) on a fixed EN+ES test set for faithfulness and latency, and picks one. **[builder call]**
- Prompt: punctuation, capitalization, remove filler words and obvious false starts, keep wording; output only the text. Guardrails: if the output is empty, much longer/shorter than the input, or looks like an answer rather than an edit, insert the raw transcript instead.
- Downloaded in the background _after_ the first successful dictation (it does not count against the 2-minute setup). Turns on automatically once ready; a single toggle in settings.
- Live preview shows raw text; the cleaned text is what gets inserted.

### 5.5 Read aloud (G4)

- Shortcut: **tap Alt+Win** to read the current selection; tap again or press Esc to stop. **[builder call]** (Avoids AltGr/Ctrl+Alt on Spanish layouts and the Game Bar's Win+Alt+letter shortcuts; verified to not open the Start menu.)
- Selection capture: (1) UI Automation `TextPattern.GetSelection` on the focused element; (2) fallback: Parrot-style clipboard probe — snapshot clipboard, write sentinel, release held non-Ctrl modifiers, send Ctrl+C, wait, read, restore, and exclude from clipboard history/cloud sync. Nothing selected → a gentle "Select some text first" overlay hint.
- Synthesis: **Kokoro-82M** (ONNX via ONNX Runtime), vendored from Parrot's `tts-rs` (MIT), espeak-ng (separate GPL executable + data) for phonemes. Execution provider: CPU first; DirectML (or another GPU EP) only if measured time-to-first-audio misses the target.
- Language: detect English vs Spanish from the text (upstream already ships `whatlang`); default voices `af_heart` (EN) and `ef_dora` (ES). **[builder call]**
- Streaming: split into sentences, make the first chunk short, synthesize ahead while playing, play gaplessly via `rodio`. Stop is instant (drop the sink, cancel pending synthesis).
- Overlay shows a "Reading…" state with a stop affordance. Speed setting (0.8×–1.5×) in settings.
- Models (~90–330 MB depending on precision) downloaded during onboarding alongside Parakeet.

### 5.6 Setup in two minutes (G5)

- Installer: per-user NSIS (no admin prompt), small (no CUDA). Unsigned in v1: the README tells friends how to get past SmartScreen ("More info → Run anyway"). Signing is a later milestone.
- First run flow (adapting upstream onboarding): **Welcome → Microphone permission → Try dictation → Try read-aloud → Done.** The model choice screen is removed from the default path: Parakeet v3 + Kokoro are auto-picked and start downloading the moment the app opens, while the user goes through the earlier screens. A progress indicator appears only if downloads aren't finished when needed.
- The try-it screens double as verification: dictate into a box, then read that text aloud.
- Budget (100 Mbps): ~0.5 GB Parakeet + ~0.1–0.35 GB Kokoro ≈ 45–75 s of downloading overlapped with screens.

### 5.7 UI (G7)

- **Tray panel, not a regular window** (owner decision, 2026-12-03, after using the M1 build: "Mullvad doesn't open a real app, it opens something like a menu on top of the Windows bar; easier to navigate and more intuitive"). Clicking the tray icon toggles a small frameless panel anchored above the tray (about 360×560), with no title bar and no taskbar button. It hides when it loses focus or on Esc. It is the only UI: first run, home and settings all happen inside it, with a back arrow for sub-pages, as in Mullvad.
- Home: status ("Ready" / "Getting ready…" / problem with one action), the two shortcuts shown as keycaps, and a small test area. Everything else behind a gear: a short "General" page (microphone, "Keep microphone ready", shortcuts, language, cleanup toggle, voice speed) and "Advanced" for everything inherited.
- "Keep microphone ready" (owner decision, 2026-12-03): off by default, with a short line explaining the trade-off. On means the first word is never clipped, and Windows shows the mic as in use while the app runs. It is upstream's `always_on_microphone`, moved out of the Debug page.
- Tray icon with the same status. The app lives in the tray; there is no window to close.
- Overlay: one small pill bottom-center with states: listening (level meter + live text), inserting, reading (stop), hint/error.
- Visual polish is iterated with screenshots after each UI change.

### 5.8 Latency targets (G6)

Measured on the owner's RTX 5070 Laptop:

- Key release → text inserted, no cleanup: ≤ 250 ms p50 for a 5–10 s utterance.
- With cleanup: ≤ 650 ms p50.
- Read-aloud hotkey → first audio: ≤ 400 ms p50 for a short paragraph.
- First word never lost when speaking immediately after pressing the key (built-in mic).
- Preview updates at least every ~600 ms while speaking.

## 6. Testing and verification

- Unit tests for every new module (text chunking, language pick, guardrails, selection probe logic, provider wiring).
- Pipeline tests without a microphone: TTS generates English and Spanish WAVs → STT transcribes them → word error rate checked; cleanup run on a fixed EN+ES fixture set.
- On-device end-to-end on the owner's laptop: scripts drive Notepad and a browser text box (SendInput hotkeys, selection), read logs, and measure latencies. A debug-only "audio file as microphone" input source may be added to automate dictation e2e. **[builder call]**
- Screenshots of every UI change, reviewed as a user would, then iterated.

## 7. Documentation

- `README.md`: user-facing (what it does, install, SmartScreen note, shortcuts, privacy, credits).
- `BUILD.md`: Windows build prerequisites as actually needed on a fresh machine.
- `docs/architecture.md`: what Local Voice adds on top of Handy (modules, data flow, sidecars, downloads) and how to merge upstream.
- `THIRD_PARTY_NOTICES` for models and binaries.

## 8. Decisions from the builder review

A builder review against Handy v0.10.2 found these facts; each decision is a **[builder call]** the owner can override.

1. **No pre-roll upstream.** Handy has `always_on_microphone` (off) but no buffer of audio from before the key press. An always-open mic means a permanent mic-in-use indicator and Bluetooth headsets dropping to call quality. Decision: default stays **mic opens on key-down** (privacy first). Measure first-word clipping on the owner's built-in mic; if words are clipped, add a short pre-roll ring buffer used only when the user enables "Keep microphone ready" (offered for built-in/wired mics, explained in one line).
2. **Parakeet v3 is not a streaming model upstream** (`streaming: false`), so upstream gives it no ~600 ms live preview. Decision: build the **periodic re-decode of the growing buffer** (≈500 ms cadence) through the engine worker, cancelling any in-flight partial on key release. Parakeet v3 stays the default (it auto-detects EN/ES; the streaming Nemotron model fixes the language up front).
3. **Upstream ships cloud post-processing providers, an updater pointed at Handy, and Handy's model CDN.** Decision: the UI offers only the **Local (built-in)** cleanup provider (cloud provider code left in place but unreachable from the UI, to keep upstream merges cheap); the updater is **disabled** until our release milestone; model URLs point at **Hugging Face** (or other first-party sources), not Handy's CDN. Privacy claim in README: "audio and text never leave your computer".
4. **Ctrl+C fallback is dangerous in terminals** (it interrupts running processes). Decision: in console/terminal windows (conhost, Windows Terminal, VS Code/terminal-hosting apps detected by window class/exe), **never inject Ctrl+C**; use UI Automation only, else show "Couldn't read the selection here".
5. **Cleanup trade-off.** Faithfulness beats latency: if no candidate meets 650 ms p50 faithfully, keep the faithful model and relax the target for long utterances rather than ship a model that rewrites. Prefer Apache-2.0 models (Qwen family). The background download shows a one-line, dismissible notice with its size; no blocking prompt.
6. **Upstream runs post-processing only on a second shortcut, off by default.** Decision: apply cleanup in the **main** dictation path when enabled; remove the second default binding from the simplified UI.
7. **Hotkey edge cases.** Abort a dictation if a non-modifier key is pressed during the Ctrl+Win chord (lets Windows' Ctrl+Win+arrow etc. work normally); keep upstream's hold-or-toggle semantics (a short tap toggles hands-free mode, taught by the try-it screen) rather than ignoring short taps; never let a Win release open the Start menu (upstream's menu-mask, re-tested on the owner's machine); pressing dictate while reading aloud stops playback first.
8. **Below the hardware floor.** Run with upstream's CPU fallback and a one-line notice; cleanup auto-disabled on CPU.
9. **Measuring setup.** The clock starts when the installer is launched and stops at the first successful dictation in the try-it screen. Installer target: < 40 MB.

## 9. Left to the builder

Implementation details, module boundaries within the constraints above, the cleanup model choice (by benchmark), execution providers (by measurement), exact overlay visuals (by screenshot iteration), test tooling.
