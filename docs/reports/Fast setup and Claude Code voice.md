# Download during onboarding, warm the mic, disappear

A two-minute path from download to first dictation is realistic on Windows, macOS and Linux. Getting there means copying the _shape_ of Mullvad's setup, not its technology. That shape is:

- a small signed installer;
- no account;
- at most one consent moment;
- an app that opens itself onto a single screen where the defaults are already chosen.

For a local voice app, the heavy payload is a ~485-670 MB Parakeet speech model plus a ~90 MB Kokoro voice. Start fetching it in the background on the first screen, so it downloads while the user grants permissions and tests the mic. At 100 Mbps that takes 45-60 s. Wall-clock time is therefore set by the download and by macOS permission prompts, not by installing.

Claude Code's `/voice` is a cloud feature. A native audio addon streams 16 kHz PCM over a WebSocket to Anthropic, which reportedly forwards it to Deepgram. Its UX patterns all work locally:

- recording starts on key-down, and audio is buffered while the engine gets ready;
- interim text appears dimmed;
- text goes in at the cursor;
- cancel restores what was there before;
- project names are passed as vocabulary hints;
- each failure has its own error message.

A system-wide app also avoids Claude Code's two worst problems. It can get real key-up events instead of guessing hold and release from terminal key-repeat, and it has no 0.9-1.15 s connection handshake.

Locally, the model is not what makes dictation feel slow, because Parakeet decodes in tens of milliseconds on an RTX GPU. What users actually hit is lost first words from a cold or Bluetooth mic. The fix is a warm stream with 200-300 ms of audio kept from just before the key press. The serious risks are in packaging:

- **CUDA:** bundling it inflates installers toward 1.9 GB, and an unsigned CUDA binary downloaded after install broke one dictation app on exactly an RTX 5060 under Smart App Control.
- **macOS:** permission grants go stale when the app is re-signed.
- **Linux:** under Wayland, hotkeys and text insertion work differently on each desktop.

The recommended build is a Tauri/Rust app forked from Handy. It uses Vulkan or Metal by default, runs inference in a supervised worker that can fall back to CPU, keeps models outside the installer, and uses one hotkey family: hold Ctrl+Win (Fn on Mac) to dictate, and a sibling chord to read selected text aloud.

## Mullvad's speed comes from deleted decisions, not fast code

Mullvad's Windows install, as documented, is short:

1. Double-click a small "loader".
2. Accept one UAC prompt that names "Mullvad VPN AB".
3. Click **Download & install**. The loader fetches the real installer from a CDN and verifies it.
4. Click **Finish**, which also launches the app.

([Mullvad Windows guide](https://mullvad.net/en/help/install-mullvad-app-windows)).

The flow has no EULA screen, no component picker and no install-path choice. The loader launched in May 2025. It is signed with Mullvad's release key and pulls from "a global network of third-party content delivery networks". It "may be re-used for upgrading your app installation", so one code path handles both first install and updates ([Mullvad loader blog](https://mullvad.net/en/blog/2025/5/19/launching-mullvad-vpn-loader)). On Linux the recommended path is Mullvad's apt/dnf repository instead: two commands on Fedora and five on Ubuntu/Debian ([Mullvad Linux guide](https://mullvad.net/en/help/install-mullvad-app-linux)). No source actually measures a "two-minute" Mullvad install. The feeling comes from how few decisions the flow contains.

The second deletion is identity. A Mullvad account is a random number plus time remaining: "no username, no password, no email address" ([Mullvad data policy](https://mullvad.net/en/help/no-logging-data-policy)). "Sign up" is one in-app button, and "log in" is pasting that number ([Mullvad app guide](https://mullvad.net/en/help/using-mullvad-vpn-app)). This removes every form, verification email and password-recovery flow. A local voice app can go further and have **no account at all**.

The third deletion is configuration. The main screen answers one question: am I protected, and where do I appear to be? It shows a red or green state, one primary button (**Connect**) and one secondary choice (**Switch location**). The defaults are made for the user:

- Since 2026.2 the app picks a relay in the user's own country, falling back to Sweden.
- The kill switch is always on and cannot be disabled.

Advanced options such as MTU, IP overrides and anti-censorship sit two levels down behind a gear icon ([Mullvad app guide](https://mullvad.net/en/help/using-mullvad-vpn-app); [CHANGELOG](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/CHANGELOG.md)). A padlock in the tray or menu bar shows state at all times, so the window can stay closed. That was the explicit 2017 design goal: "Protecting one's online privacy should be easy for anyone" ([Mullvad 2017 blog](https://mullvad.net/en/blog/2017/10/12/announcing-new-mullvadvpn-app)).

Underneath, the architecture supports the simplicity. A privileged Rust daemon owns all security state. The Electron GUI and the `mullvad` CLI are thin clients that subscribe to its events over gRPC, through a Unix socket or a Windows named pipe ([mullvadvpn-app README](https://github.com/mullvad/mullvadvpn-app); [architecture.md](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/docs/architecture.md)). Updates follow the same calm pattern:

- in-app updates on Windows and macOS since 2025.8;
- gradual rollouts;
- version checks "hourly and on interaction";
- a yellow dot on the tray icon instead of a modal dialog.

([CHANGELOG](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/CHANGELOG.md)).

| Mullvad move                                                       | Equivalent for a local voice app                                                                             |
| ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------ |
| Small signed loader fetches the payload from a CDN and verifies it | Small signed app; the in-app **model downloader is the loader** (CDN + Hugging Face mirror, SHA-256, resume) |
| Account number only                                                | No account, no sign-in, no telemetry opt-in screen                                                           |
| Nearest server and kill switch chosen for you                      | Mic, model size, compute device and hotkey chosen from detected hardware                                     |
| One status, one button, everything else behind a gear              | Idle / listening / speaking state, one "try it" action, settings two levels deep                             |
| Root daemon + thin GUI + CLI over gRPC                             | **Per-user** engine process + thin UI + CLI over local IPC, with no root needed                              |
| Yellow tray dot, staged rollout, hourly checks                     | Same, for app updates _and_ optional larger models                                                           |
| Full Disk Access requested only when split tunneling is enabled    | Accessibility/paste permissions requested only when first needed, with a usable fallback if denied           |

Three Mullvad lessons are cautionary:

- **Recovery is the hard part.** The loader was temporarily pulled over "difficulties with recovering from situations where the installer failed to upgrade the app" ([Mullvad loader blog](https://mullvad.net/en/blog/2025/5/19/launching-mullvad-vpn-loader)). Design resume and rollback before the happy path.
- **Windows security tools will interfere.** Mullvad's own guide lists antivirus interference and Smart App Control blocking the uninstaller. Mullvad finished signing its uninstaller and Electron binaries only in 2026.5 ([Mullvad Windows guide](https://mullvad.net/en/help/install-mullvad-app-windows); [CHANGELOG](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/CHANGELOG.md)).
- **Mullvad's elevation prompt doesn't apply here.** It exists because the firewall needs root. Speech needs none, so a per-user install can skip the UAC prompt entirely, a step Mullvad cannot remove.

## Claude Code's voice is cloud streaming inside excellent local UX

### How it works

Claude Code's dictation is enabled with `/voice`. It has two modes:

- **Hold:** hold Space to talk. This is the default, and the key can be rebound through `voice:pushToTalk`.
- **Tap:** tap to start, tap again to stop.

It works in the CLI on all three OSes, in WSL2 with WSLg, and in VS Code. It requires a Claude.ai subscription sign-in and a local microphone, and Anthropic states plainly: "Audio is not processed locally" ([Claude Code voice docs](https://code.claude.com/docs/en/voice-dictation)).

**Capture.** Audio comes from a bundled native module. Debug logs call it `audio-capture-napi`. On Linux, if the module can't load, Claude Code falls back to `arecord` or SoX `rec` ([docs](https://code.claude.com/docs/en/voice-dictation)).

**Transport.** Audio streams to `wss://api.anthropic.com/api/ws/speech_to_text/voice_stream` ([issue #61370](https://github.com/anthropics/claude-code/issues/61370)). Community reverse-engineering, which I have not verified, describes the protocol as 16 kHz linear16 PCM frames, `KeepAlive` and `CloseStream` messages, and `TranscriptText`/`TranscriptEndpoint` replies. It describes Anthropic as wrapping Deepgram, probably Nova-3, in its own JSON format ([stt-switch](https://github.com/gitjfmd/stt-switch); [ccb.agent-aura.top](https://ccb.agent-aura.top/docs/features/voice-mode)). Anthropic has not named a vendor.

**Latency handling.** The key latency trick shows up in the logs: `starting recording session immediately` → `buffering audio while WebSocket connects`. The socket took about 0.9-1.15 s to connect, and no audio was lost in the meantime ([#61370](https://github.com/anthropics/claude-code/issues/61370); [#50433](https://github.com/anthropics/claude-code/issues/50433)).

**The prompt box.** Most of Claude Code's polish is here:

- Speech appears "as you speak, dimmed until the transcript is finalized", inserted at the cursor so typing and dictation mix freely.
- The cursor turns into a mic-level bar, which is disabled when reduced motion is preferred.
- Esc restores the prompt "to what it held before the recording started".
- Tap mode auto-submits only when the transcript has three or more words.
- Recording stops after 60 s with no new words or 10 minutes in total, and says why it stopped.
- The project name and git branch are sent as recognition hints automatically.
- "No audio detected from microphone" (a silent mic) is reported separately from "No speech detected" (audio but no words) and from "Voice connection failed".

([docs](https://code.claude.com/docs/en/voice-dictation); [changelog](https://code.claude.com/docs/en/changelog)).

### Where it breaks

More than 60 voice-related changelog entries between March and December 2026 show where it hurts. A terminal never sends key-up events, so hold mode watches key-repeat. That causes three problems:

- a "warmup" before recording starts;
- lost first words ([#44194](https://github.com/anthropics/claude-code/issues/44194));
- on Linux, recordings that end by themselves after about 3 s ([#34101](https://github.com/anthropics/claude-code/issues/34101)).

A Windows report lost the **first ~4 seconds** of every recording because the stream opened only after the key press ([#40528](https://github.com/anthropics/claude-code/issues/40528)). Owning native capture on three OSes caused its own failures ([changelog](https://code.claude.com/docs/en/changelog); [#31065](https://github.com/anthropics/claude-code/issues/31065)):

- a Windows build shipped without its `.node` binary;
- eager module loading froze the UI for 1-8 s;
- CoreAudio initialization after system wake blocked for 5-8 s;
- the macOS binary needed the `audio-input` entitlement before the OS would even show the mic prompt;
- a cached module recorded silence after the default input device changed.

### What a local version can copy and what it avoids

Every stage maps to a local equivalent. A system-wide tool with an OS-level keyboard hook avoids both of the root causes above.

| Stage       | Claude Code                                                     | Local replacement                                                                    |
| ----------- | --------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| Trigger     | Terminal key-repeat inference; warmup; release guessed by timer | OS hook (`WH_KEYBOARD_LL`, CGEventTap, GlobalShortcuts portal) with true key-down/up |
| Capture     | Native addon, opened on key press                               | Always-warm stream (wired/USB mics) with a 200-300 ms pre-roll ring buffer           |
| Transport   | WebSocket, ~1 s handshake, buffered meanwhile                   | In-process or local IPC; model already resident                                      |
| Recognition | Cloud streaming, interim + final                                | Parakeet v3 batch on release; optional Nemotron 3.5 streaming for live preview       |
| Vocabulary  | Project name + git branch as keyterms                           | Unresearched for Parakeet; Granite Speech accepts up to 2,000 bias terms             |
| Insertion   | Into its own prompt box, at the cursor                          | Clipboard + paste into any app (Ctrl+Shift+V for terminals)                          |
| Cancel/undo | Esc restores the pre-recording prompt                           | Esc discards; one-paste insertion makes the target app's Ctrl+Z a clean undo         |

The local swap has already been shown to work. stt-switch reroutes Claude Code's `voice_stream` to local MLX-Whisper or Moonshine through the `VOICE_STREAM_BASE_URL` variable. Its author reports 14-89 ms per 3 s clip on an M5 Max, against "~300-500 ms typical" for the cloud path; these are self-reported, unverified figures ([stt-switch](https://github.com/gitjfmd/stt-switch)). For real-time streaming, NVIDIA's cache-aware Nemotron streaming models work in chunks as short as 80 ms and reuse encoder state instead of re-encoding overlapping windows ([Nemotron streaming card](https://huggingface.co/nvidia/nemotron-speech-streaming-en-0.6b)). Your app does not need to hook into Claude Code at all: a system-wide dictation hotkey already works in any terminal running Claude Code, provided paste uses the terminal's Ctrl+Shift+V.

## Two minutes is a download budget, so start downloading on screen one

### Comparable apps converge on six screens, and Handy's is the template

The leading apps follow nearly the same sequence: language → permissions → mic test → shortcut → model → a guided practice dictation. **Handy**'s 2026 flow (Welcome → Permissions → Model → Demo → Try it → All set) is the most refined open-source version, and it gets several details right ([Handy OnboardingFlow.tsx](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/OnboardingFlow.tsx); [Model.tsx](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/screens/Model.tsx); [usePermissions.ts](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/usePermissions.ts); [TryIt.tsx](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/screens/TryIt.tsx)):

- **Model download:** picking a model starts the download at once, and switching models mid-download pauses rather than showing a dialog.
- **Permissions:** the screen polls until each permission is granted, so "no relaunch is needed", and it is skipped entirely when nothing needs granting.
- **Practice:** the first real dictation goes into an in-app note.
- **Recovery inside the flow:** a silent mic opens the mic picker inline, and a slow take sends the user back to choose a faster model.
- **Persistence:** progress survives quitting the app.

Other apps show what to avoid:

- **Murmure** tells Mac users to "Restart Murmure for the permissions to take effect" and to re-grant Accessibility and Input Monitoring after every update ([Murmure README](https://github.com/Kieirra/murmure)).
- **Wispr Flow** puts browser sign-in, setup questions and a privacy preference ahead of the first dictation ([Wispr setup guide](https://docs.wisprflow.ai/articles/3152211871-setup-guide)).
- **Superwhisper** promises dictation in "less than a minute", but its default mode uses _cloud_ models ([Superwhisper quickstart](https://superwhisper.com/docs/get-started/quickstart.md)).

No local app publishes a measured time to first dictation.

### A ~575 MB first payload fits; Qwen3-TTS and CUDA do not

Model and runtime choice decides most of the budget. Times below are my arithmetic, assuming 100 Mbps gives ~10-11 MB/s in practice.

| Payload                                    | Size         | ~Time at 100 Mbps | First run?           |
| ------------------------------------------ | ------------ | ----------------- | -------------------- |
| Handy installer (Tauri, no model)          | 14-32 MB     | 2-3 s             | Yes                  |
| Parakeet TDT 0.6B v3, GGUF Q4_K_M / Q5_K_M | 485 / 549 MB | 45-50 s           | Yes                  |
| Parakeet v3, ONNX int8                     | ~670 MB      | ~60 s             | Alternative          |
| Kokoro-82M, ONNX q8                        | ~86-92 MB    | ~8 s              | Yes, right after STT |
| Whisper large-v3-turbo f16                 | 1.6 GB       | ~2.5 min          | Defer                |
| Qwen3-TTS 0.6B / 1.7B                      | 2.5 / 4.5 GB | 4 / 7 min         | Defer                |
| Ollama Windows installer (bundles CUDA)    | 1.86 GB      | ~2.8 min          | Cautionary example   |
| OpenWhispr Setup.exe (Electron)            | 268 MB       | ~25 s             | Cautionary example   |

Sources: [Handy v0.10.2](https://github.com/cjpais/Handy/releases/tag/v0.10.2); [Parakeet GGUF](https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf); [Parakeet ONNX](https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/tree/main); [Kokoro ONNX](https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/tree/main/onnx); [whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp); [Qwen3-TTS 0.6B](https://huggingface.co/Qwen/Qwen3-TTS-12Hz-0.6B-Base); [Ollama releases](https://github.com/ollama/ollama/releases); [OpenWhispr v1.12.2](https://github.com/OpenWhispr/openwhispr/releases/tag/v1.12.2).

Handy's downloader is a good reference for the "loader" role ([Handy download.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/managers/model/download.rs); [model.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/managers/model.rs)). It:

- pulls from its own CDN with SHA-256 hashes, or from Hugging Face into the shared HF cache, and detects models already there;
- resumes partial downloads with HTTP `Range`;
- uses stall timeouts so "a wedged transfer can neither hang the download forever nor ignore a cancel";
- retries against a mirror;
- deletes the partial file when a hash check fails.

Bundling the model in the installer is the alternative, and Murmure does it: its packages are 605-688 MB ([Murmure releases](https://github.com/Kieirra/murmure/releases)). That makes every update a 600 MB download, so it suits an offline or enterprise build, not the default.

The budget breaks on slow links. Below about 50 Mbps, the Parakeet download alone takes longer than every other step combined. The UI should show progress honestly and let the user finish everything else in the meantime.

### GPU runtimes: ship Vulkan and Metal, keep CUDA optional and signed

Bundling CUDA is the biggest single cause of installer bloat and of new failure modes. Handy instead ships the ggml **Vulkan** backend on Windows and Linux and **Metal** on Apple Silicon. Intel Macs and Windows ARM fall back to CPU ([Handy Cargo.toml](https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml)). That is how Handy keeps installers at 14-32 MB.

OpenWhispr's separate "CUDA acceleration pack" shows what goes wrong otherwise. On an **RTX 5060 with Windows 11 and Smart App Control on**, every dictation failed with "spawn UNKNOWN". Smart App Control blocked the unsigned CUDA binary that was downloaded after install. The automatic fallback covered a failed CUDA _initialization_ but not a blocked _spawn_, and removing the pack did not restore CPU mode ([OpenWhispr #3511](https://github.com/OpenWhispr/openwhispr/issues/3511)). The same project hit a second RTX 50-series problem: whisper.cpp CUDA returned empty text on sm_120 cards unless flash attention was disabled ([OpenWhispr #3215](https://github.com/OpenWhispr/openwhispr/issues/3215)).

Vulkan has known failures too: BSOD reports, and dual-GPU laptops silently running on the integrated GPU ([Handy #1755](https://github.com/cjpais/Handy/issues/1755); [Handy #2358](https://github.com/cjpais/Handy/issues/2358)). The fix is to enumerate adapters and pin the discrete NVIDIA device explicitly. Any RTX 50 card also needs an R570+ driver ([NVIDIA Blackwell guide](https://forums.developer.nvidia.com/t/software-migration-guide-for-nvidia-blackwell-rtx-gpus-a-guide-to-cuda-12-8-pytorch-tensorrt-and-llama-cpp/321330)).

**Kokoro on Windows.** Kokoro runs on ONNX, and Windows 11 24H2+ offers a path that avoids bundling CUDA. Windows ML downloads NVIDIA's TensorRT-RTX execution provider on demand for "GeForce RTX 30XX and above", keeps it updated through Windows Update, and falls back to DirectML (now labelled legacy) or CPU ([Windows ML EPs](https://learn.microsoft.com/en-us/windows/ai/new-windows-ml/supported-execution-providers); [KB5103216](https://support.microsoft.com/en-us/servicing/os/windows/ai-components/2026/06/kb5103216-nvidia-tensorrt-rtx-execution-provider-update-version-2-2606-3-0)). This path matters because Kokoro on CPU is not instant: Kokoro-FastAPI measured ~3.5 s to first audio on an old i7, against <1 s on an M3 Pro ([Kokoro-FastAPI](https://github.com/remsky/Kokoro-FastAPI)).

**Kokoro on Linux** is the open question. The choices are a signed, downloaded ONNX Runtime CUDA pack (244-377 MB as sherpa-onnx packages it) or CPU with a very short first chunk ([sherpa-onnx releases](https://github.com/k2-fsa/sherpa-onnx/releases)).

### Permissions decide the critical path, and each OS differs

**macOS** has the most expensive steps. Microphone access gets a native prompt. Accessibility prompts once, and after that "only System Settings can allow it", so the app must deep-link there and poll for the grant ([Handy usePermissions.ts](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/usePermissions.ts)). A listen-only event tap triggers a _separate_ Input Monitoring permission, while an Accessibility-granted tap can both listen and post events. Using the latter means one fewer toggle ([Apple Dev Forums 828052](https://developer.apple.com/forums/thread/828052)). Grants also go stale: "Updating, reinstalling, or rebuilding the app can leave an entry pointing to the old copy" ([OpenWhispr macOS guide](https://docs.openwhispr.com/platform/macos.md)). Keeping the Developer ID signing identity stable avoids Murmure's re-grant-after-every-update problem.

**Windows** needs two mic toggles, "Microphone access" and "Let desktop apps access your microphone" ([Wispr setup guide](https://docs.wisprflow.ai/articles/3152211871-setup-guide)). Signing is harder than it used to be:

- "EV code signing certificates no longer bypass SmartScreen reputation checks."
- Azure Artifact Signing "does not provide instant SmartScreen trust".

([MS SmartScreen reputation](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation); [MS code signing options](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options)). Handy resolved its SmartScreen warnings through Azure identity validation, and it is distributed through winget ([Handy #13](https://github.com/cjpais/Handy/issues/13); [Handy README](https://github.com/cjpais/Handy)).

**Linux** is the least reliable for a two-minute promise. The GlobalShortcuts portal reports both press and release, so push-to-talk works. It covers KDE, Hyprland and Sway, and GNOME from version 48 ([XDG GlobalShortcuts](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html); [GNOME 48](https://release.gnome.org/48/developers/)). Text insertion is split by desktop:

- **X11:** xdotool.
- **wlroots compositors:** wtype.
- **GNOME and KDE:** ydotool or uinput, both of which need the `input` group and a logout.
- **Otherwise:** clipboard-only mode.

([OpenWhispr Linux guide](https://docs.openwhispr.com/platform/linux.md); [Handy README](https://github.com/cjpais/Handy)). Each path has its own failures: Mutter drops uinput events ([OpenWhispr #956](https://github.com/OpenWhispr/openwhispr/issues/956)), and KDE RemoteDesktop portal sessions go stale and stall paste for 6-19 s ([OpenWhispr #1614](https://github.com/OpenWhispr/openwhispr/issues/1614)). Any setup step that requires a logout breaks the two-minute budget, so it should come after first success, with clipboard mode working until then.

### The two-minute script, per OS

These are my estimates. No product publishes measured times.

| Step                                                                | Windows                      | macOS                                                   | Linux                                                      |
| ------------------------------------------------------------------- | ---------------------------- | ------------------------------------------------------- | ---------------------------------------------------------- |
| Download installer (~15-30 MB)                                      | ~5 s                         | ~5 s                                                    | ~5 s (or `apt install` from a repo)                        |
| Install and auto-launch                                             | Per-user NSIS, no UAC, ~10 s | Drag to Applications, first-open check, ~15 s           | deb/rpm or AppImage, ~15 s                                 |
| Welcome: language prefilled from OS locale; **STT download starts** | 5 s                          | 5 s                                                     | 5 s                                                        |
| Permissions                                                         | Mic toggles check, ~5-10 s   | Mic prompt + Accessibility in System Settings, ~25-40 s | Detect session and desktop; portal shortcut consent, ~10 s |
| Mic level check                                                     | ~10 s                        | ~10 s                                                   | ~10 s                                                      |
| Hotkey shown, not configured                                        | ~5 s                         | ~5 s                                                    | ~5 s                                                       |
| Try it: dictate a sentence, then select it and hear it read         | ~25 s                        | ~25 s                                                   | ~25 s (also test paste into an external app)               |
| **Total** (model done in the background by "Try it")                | **~65-75 s**                 | **~90-105 s**                                           | **~75-90 s**                                               |

### Updates must preserve the second run

Tauri's updater requires signed updates, which "can't be disabled". It can read a static `latest.json`, and on Windows the `passive` install mode is recommended ([Tauri updater](https://v2.tauri.app/plugin/updater/)). Handy publishes `.sig` files for every package format ([Handy v0.10.2](https://github.com/cjpais/Handy/releases/tag/v0.10.2)). Its early MSI asked for admin rights on every update, which shows why the per-user installer should be the default ([Handy #562](https://github.com/cjpais/Handy/issues/562)). Keep models out of the app bundle so app updates stay at 14-30 MB. Use Mullvad's pattern on top: staged rollout, a tray dot, verification before running, and a tested rollback.

## Feeling instant depends on the first 300 ms of speech, not the model

### What "instant" means

Nielsen's limits are 0.1 s for a response to feel like direct manipulation and 1 s to keep the user's flow of thought ([NN/g](https://www.nngroup.com/articles/response-times-3-important-limits/)). The only first-party budget from a dictation product is Wispr Flow's: text inserted "within 700ms of when they stop speaking", split into <200 ms ASR, <200 ms LLM cleanup and <200 ms network ([Wispr technical challenges](https://wisprflow.ai/post/technical-challenges)).

Locally, the network share disappears and recognition shrinks. Parakeet ran at 451× real time on an RTX 5090, about 67 ms for a 30 s clip ([sovereign-asr-bench](https://huggingface.co/datasets/witcheer/sovereign-asr-bench)). An RTX 5060 has less compute; my estimate is still well under 200 ms for typical 5-15 s utterances, but this has not been measured.

| Leg                            | Wispr (cloud)                                    | Local target on RTX 5060 / Apple Silicon  |
| ------------------------------ | ------------------------------------------------ | ----------------------------------------- |
| Key-down to capture            | Not published; users lose first words on BT mics | 0 ms (warm stream + pre-roll)             |
| Audio tail flush after release | —                                                | ≤20-30 ms                                 |
| ASR                            | <200 ms                                          | ~30-150 ms (estimate)                     |
| LLM cleanup                    | <200 ms                                          | Off by default; 0-250 ms if enabled       |
| Network                        | <200 ms                                          | 0                                         |
| Paste                          | —                                                | ~30-80 ms                                 |
| **Release to text**            | **~700 ms**                                      | **~100-250 ms; ~350-500 ms with cleanup** |

### Lost first words are the real latency bug

Lost first words are the most-reported failure across products. Wispr's own support page tells users to "wait a moment after pressing the hotkey, especially on wireless mics" ([Wispr docs](https://docs.wisprflow.ai/articles/3566082841-fix-missing-first-words-in-transcriptions)). Two fixes exist in practice:

- **Pre-roll buffer:** murmur-core keeps a 200 ms buffer of audio running while idle and moves it into the recording on start, so "the first word isn't clipped" ([murmur-core capture.rs](https://docs.rs/murmur-core/0.1.3/src/murmur_core/audio/capture.rs.html)).
- **Always-on mic:** Handy added an "Always on Microphone" mode after users reported a slow-starting audio subsystem ([Handy discussion #456](https://github-users.yhajoa.workers.dev/cjpais/Handy/discussions/456)).

Always-on capture collides with Bluetooth. Holding a headset mic open switches the headset to its hands-free profile and degrades audio quality "until the mic is no longer in use" ([Apple Support](https://support.apple.com/102217); [Parallels KB](https://kb.parallels.com/en/124349)). Wispr's mic picker warns that AirPods "may be slow to start" and recommends the built-in mic ([Wispr AirPods doc](https://docs.wisprflow.ai/articles/8533503284-knwon-audio-playback-airpod-issues-ios-macos)). The design that follows:

- Keep the stream warm only for built-in, USB and wired mics.
- For Bluetooth, open the stream on key-down, show "mic waking…" until real samples arrive, and default the _input_ to the built-in mic.
- Play the start sound only once capture is actually live.

Cold models hurt just as much. Kokoro-FastAPI needs ~5 s to reload after an unload ([Kokoro-FastAPI](https://github.com/remsky/Kokoro-FastAPI)). Keep models resident, and make idle-unload (useful for gamers who need the VRAM) opt-in.

### Batch on release is enough; streaming adds trust, not speed

For push-to-talk, decoding the whole clip with Parakeet on release is simpler and more accurate. Streaming is worth adding for a different reason: a live preview builds confidence. One user on HN: "I find the preview to be really important for building trust that it actually understands what I'm saying" ([HN 50009740](https://news.ycombinator.com/item?id=50009740)).

Nemotron 3.5 ASR Streaming 0.6B lets you choose the chunk size at runtime, from 80 to 1,120 ms. Its average FLEURS word error rate improves from 10.38% at 80 ms to 8.84% at 1.12 s, and it ships a q8_0 GGUF for NeMo-Speech.cpp ([Nemotron 3.5 card](https://huggingface.co/nvidia/nemotron-3.5-asr-streaming-0.6b)). The best combination is the "sharpen" pattern: stream a preview into the floating pill, then re-decode the full clip with Parakeet on release ([Fora Soft](https://www.forasoft.com/learn/ai-for-video-engineering/articles-ai/whisper-flow-app-engineering-walkthrough)). Keep the preview in the pill, never in the target field. Streaming partial text into arbitrary apps through the clipboard would be fragile and would pollute their undo history.

### Read-aloud: short first chunk, instant stop

Small TTS models reach first audio quickly on a GPU:

- **Kokoro:** ~300 ms in Kokoro-FastAPI at a large chunk size; ~46-59 ms per request with ONNX Runtime on CUDA or TensorRT in fastkokoro (hardware unspecified).
- **Qwen3-TTS:** ~152-170 ms on an RTX 4090 with CUDA graphs.

([Kokoro-FastAPI](https://github.com/remsky/Kokoro-FastAPI); [fastkokoro](https://pypi.org/project/fastkokoro/0.6.1/); [faster-qwen3-tts](https://pypi.org/project/faster-qwen3-tts/0.3.1/)). On Apple Silicon, a Core ML Kokoro port runs 12-79× faster than real time ([kokoro-coreml](https://huggingface.co/mattmireles/kokoro-coreml)). An mlx-audio build produced silent output on an M3 Max, so test Mac builds carefully ([HF discussion](https://huggingface.co/mlx-community/Kokoro-82M-bf16/discussions/5)).

Perceived speed comes from three techniques:

- Synthesize a deliberately short first chunk (the first clause) and generate later sentences behind playback, as Parrot's "shorten first chunk" option does.
- Join chunks with 10 ms crossfades.
- Drop stale chunks by request ID, so pressing the hotkey again stops playback instantly ([Parrot tts.rs](https://github.com/rishiskhare/parrot/blob/main/src-tauri/src/managers/tts.rs)).

macOS Speak Selection sets the bar for controls: rate, skip one sentence back or forward, pause and stop, with optional word and sentence highlighting ([Apple Support](https://support.apple.com/guide/mac-help/mh27448)).

### Interaction conventions the leaders already share

The leading apps converge on a modifier-only chord held to talk:

- **Wispr Flow:** **Ctrl+Win** on Windows and **Fn** on Mac, with Ctrl+Opt on Macs without Fn. Double-pressing within half a second latches hands-free mode, and a second chord family (Ctrl+Win+Alt, Fn+Ctrl) triggers a separate mode ([Wispr hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free)).
- **OpenWhispr:** the same choices, plus Ctrl+Super on Wayland and **F8** on GNOME/X11, where modifier-only combos fail ([OpenWhispr hotkeys](https://docs.openwhispr.com/help/dictation/hotkeys.md)).

Right Alt is a poor default on Spanish and other AltGr layouts, because Windows sends a synthetic Left Ctrl before it ([OpenWhispr key listener](https://github.com/OpenWhispr/openwhispr/blob/main/resources/windows-key-listener.c)).

The calm pattern on screen is a small bottom-center pill with live level bars, a start ping, and **no stop sound**: the pasted text is the confirmation ([Wispr UX reference](https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md)). Safety nets:

- Esc cancels. Superwhisper asks for confirmation only when cancelling recordings over 30 s ([Superwhisper rec window](https://superwhisper.com/docs/get-started/interface-rec-window)).
- Very short taps are treated as accidental.
- History and "paste last" recover text whose paste failed ([Handy README](https://raw.githubusercontent.com/cjpais/Handy/main/README.md)).

## Recommendations: build a Mullvad-shaped Handy that also reads aloud

The decisions below combine the evidence above with the earlier finding that Handy (MIT, Tauri/Rust) is the best base to build on.

| Area           | Recommendation                                                                                                                                                                                            | Evidence                                                                                           |
| -------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| Base           | Fork Handy; add Parrot-style read-aloud and UIA/AX selection capture                                                                                                                                      | Handy's onboarding, downloader and supervisor are the best references; Parrot shows the fork works |
| Shell          | Tauri, per-user install, no UAC; tray/menu-bar only after onboarding                                                                                                                                      | 14-32 MB vs 268-536 MB for Electron; Handy #562                                                    |
| Process model  | Engine in a supervised child process; UI and a CLI as thin clients over local IPC; fall back to CPU on init failure _and_ on spawn failure                                                                | Mullvad's daemon split; OpenWhispr #3511                                                           |
| STT default    | Parakeet v3 GGUF Q5_K_M on Vulkan (Windows/Linux) or Metal (Mac); discrete GPU pinned; benchmark Q4/Q5/Q8 on your own speech before locking                                                               | Handy backends; iGPU bug #2358                                                                     |
| TTS default    | Kokoro q8 ONNX: Windows ML TensorRT-RTX on Win11 24H2+, Core ML on Mac, CPU fallback; Qwen3-TTS offered after first success                                                                               | Windows ML EP docs; kokoro-coreml; download sizes                                                  |
| CUDA           | Not in v1. Later only as an optional, **signed**, downloaded pack, if benchmarks show Vulkan is too slow                                                                                                  | Ollama 1.86 GB; #3511 on RTX 5060                                                                  |
| Model delivery | Download starts on the Welcome screen; own CDN + HF mirror, SHA-256, Range resume, stall watchdog; models outside the bundle                                                                              | Handy download.rs; Mullvad loader lessons                                                          |
| Onboarding     | Welcome (locale prefilled) → permissions with polling → mic level → hotkey shown → Try it (dictate, then select and hear) → tray                                                                          | Handy flow; table above                                                                            |
| Dictation key  | Hold **Ctrl+Win** (Windows), **Fn**/Ctrl+Opt (Mac), Ctrl+Super or F8 (Linux); double-tap latches; Esc cancels; ignore taps under ~0.4 s                                                                   | Wispr, OpenWhispr conventions                                                                      |
| Read-aloud key | Sibling chord in the same family (e.g. Ctrl+Win+Alt / Fn+Ctrl); same chord or Esc stops; while speaking, offer pause, skip sentence and speed                                                             | Wispr second-mode chords; Parrot; Speak Selection                                                  |
| Capture        | Warm stream + 250 ms pre-roll for wired, USB and built-in mics; key-down open for Bluetooth with a "waking" state                                                                                         | murmur-core; Wispr BT docs                                                                         |
| Feedback       | Pill with level meter; start ping when capture is live; no stop sound; spinner only after ~300 ms; distinct silent-mic and no-speech errors                                                               | Wispr UX ref; Claude Code error states                                                             |
| Insertion      | One clipboard paste (a clean undo in the target app), Ctrl+Shift+V for terminals, history + "paste last"                                                                                                  | Prior report; Handy                                                                                |
| Permissions    | Ask for each one when its feature first needs it; work in clipboard mode if Accessibility or paste setup is denied; stable signing identity on Mac; logout-requiring Linux steps only after first success | Mullvad Full Disk Access; Murmure anti-pattern                                                     |
| Distribution   | Windows: signed NSIS + winget (Store optional). Mac: notarized DMG with the `audio-input` entitlement + Homebrew. Linux: apt/dnf repo + AppImage, Flatpak once portal paths work                          | Tauri docs; Claude Code 2.1.74; Handy #1555                                                        |
| Updates        | Signed Tauri updater, staged rollout, tray dot, verified install with rollback                                                                                                                            | Mullvad CHANGELOG; Tauri updater                                                                   |

Run three benchmarks on a real RTX 5060 before committing:

1. **Vulkan vs CUDA:** Parakeet release-to-text latency, to settle whether CUDA is ever needed.
2. **Kokoro time to first audio** on Windows ML TensorRT-RTX vs CPU.
3. **Install-to-first-dictation wall-clock time** on a fresh VM for each OS.

Then ship the third as a product metric: the app can time "launch → first successful paste" locally and show it on the All-set screen.

## Conclusion

For an app like this, the Mullvad "loader" is not a separate bootstrapper. A Tauri installer is already loader-sized, so the loader is the model downloader inside the app. Mullvad's lesson that recovery matters more than the happy path therefore applies to resumable, verified model fetches and to the GPU fallback chain, not to the installer. The second minute is where competitors lose users: macOS permission prompts, Windows Smart App Control, and Linux Wayland paste setup. These steps need the most design care, and the best approach is to postpone any step that would block first success.

Claude Code is evidence for local-first, not against it. Its most polished parts (instant capture, dimmed previews, snapshot cancel, separate error states) are client-side ideas any local app can copy. Its most persistent bugs come from things a local, OS-level tool doesn't have: a network handshake and a terminal that never reports key release. Three gaps remain. No product has a measured install-to-dictation time, nobody has published a Vulkan-vs-CUDA comparison for Parakeet on Blackwell, and vocabulary biasing for Parakeet has not been researched. Measure the first two before marketing "two minutes" or "instant", and investigate the third before promising coding-vocabulary accuracy.
