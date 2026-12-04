# Open-Source, Local, System-Wide Speech-to-Text (Dictation) Applications — Catalog (as of 2026-12-02)

Method note: GitHub star counts, last-push dates, licenses and primary languages below were pulled live from the GitHub REST API on 2026-12-02 (via `gh api repos/<owner>/<repo>`). Feature and stack details come from each project's README, fetched the same day. Where a README is the only source, the claim is the project's own and was not independently tested. The GitHub API rate-limited partway through issue searches, so the RTX-50 issue sweep covers 11 repos rather than every project.

## Which open-source projects exist, who builds them, and how are they built?

### Takeaway

The space is crowded and fast-moving. **Handy (cjpais, ~41.2k stars, Rust/Tauri, MIT)** is the clear leader for cross-platform local dictation, including on Windows. It is followed by **OpenWhispr (~12.5k, Electron, MIT)**, **FluidVoice (~13.4k, macOS Swift, Windows in beta)**, **Hex (anomalyco, ~9.4k, Rust, Mac/Win/Linux)** and **VoiceInk (~7.3k, macOS only)**. Almost every 2025–2026 newcomer follows the same template:

- Hold or toggle a global hotkey.
- Silero VAD trims silence.
- Transcribe locally with whisper.cpp/GGML or ONNX (sherpa-onnx / onnx-asr) running Whisper or **NVIDIA Parakeet TDT 0.6B v3** (now the default model in many apps).
- Optionally clean up the text with an LLM (Ollama, llama.cpp or BYOK cloud).
- Insert the text by clipboard + simulated Ctrl+V, with keystroke typing as a fallback.

### Cited Findings

**Tier 1 — large, actively maintained, cross-platform (Windows included)**

- **Handy** — author Chris Pais (`cjpais`; replies on HN as `sipjca`). MIT. **41,168 stars**, last push 2026-11-27. Rust. — [GitHub API / repo](https://github.com/cjpais/Handy)
  - **Platforms and install:** Windows, macOS and Linux. Also on winget (`winget install cjpais.Handy`) and Homebrew; both are community-maintained. — [Handy README](https://github.com/cjpais/Handy)
  - **Trigger modes:** hold to record and release to stop, tap to toggle, or Hold-only / Toggle-only modes. — [Handy README](https://github.com/cjpais/Handy)
  - **Insertion:** pastes into the focused field. — [Handy README](https://github.com/cjpais/Handy)
  - **VAD:** Silero. — [Handy README](https://github.com/cjpais/Handy)
  - **Models:** Whisper Small/Medium/Turbo/Large in GGML `.bin` format (whisper.cpp family) "with GPU acceleration when available", plus "Parakeet V3 — CPU-optimized … automatic language detection". A recommended "Parakeet Unified EN 0.6B" ships as GGUF Q8_0 (731 MB). — [Handy README](https://github.com/cjpais/Handy)
  - **GPU backend:** on Windows, GPU acceleration is Vulkan. Handy asks the Vulkan loader to skip implicit layers "to avoid crashes caused by overlay and capture hooks" (#2049). — [Handy README](https://github.com/cjpais/Handy)
  - **Framework:** Tauri ("Tauri team for the excellent Rust-based app framework"). — [Handy README](https://github.com/cjpais/Handy)
  - **Extensibility:** CLI flags (`--toggle-transcription`, `--toggle-post-process`, `--cancel`, `--start-hidden`) and SIGUSR2 for Wayland keybinding. A "transcription hook" executable can rewrite text before paste (macOS/Linux only). — [Handy README](https://github.com/cjpais/Handy)
  - **Windows limitation:** Handy cannot paste into apps running as administrator. — [Handy README](https://github.com/cjpais/Handy)
  - **Linux paste:** defaults to Shift+Insert. Needs xdotool (X11), wtype or dotool (Wayland), or ydotool (Ubuntu 26.04). Falls back to `enigo`. The overlay is disabled by default on Linux because it can steal focus. — [Handy README](https://github.com/cjpais/Handy)
  - **Clipboard race (issue #502):** the old clipboard is restored after a fixed delay, so the app can paste the previous clipboard contents. A "Reliable Paste (Beta)" option on macOS/Windows uses clipboard read notifications instead. — [Handy README](https://github.com/cjpais/Handy)
  - **LLM post-processing:** exists but is an alpha feature in the debug menu (per the maintainer on HN, Jan 2026). — [HN thread 46628397](https://news.ycombinator.com/item?id=46628397)
  - **HN launch:** "Handy – Free open source speech-to-text app", 247 points / 110 comments, 2026-01-15. — [awesome-voice-typing table](https://github.com/primaprashant/awesome-voice-typing)
  - **Growth:** +4,333 stars in the 30 days before 2026-12-02 (11.8% growth). — [awesome-voice-typing](https://github.com/primaprashant/awesome-voice-typing)

- **OpenWhispr** — org OpenWhispr; originally HeroTools/open-whispr, which now redirects. MIT. **12,546 stars**, pushed 2026-12-02. — [repo](https://github.com/OpenWhispr/openwhispr)
  - **Platforms:** Windows (.exe), macOS, Linux (.AppImage/.deb/.rpm). — [OpenWhispr README](https://github.com/OpenWhispr/openwhispr)
  - **Stack:** "React 19, TypeScript, Tailwind CSS v4, Electron 41, better-sqlite3, whisper.cpp, sherpa-onnx, shadcn/ui". Parakeet runs through sherpa-onnx (ONNX Runtime). Local LLM through llama.cpp. — [OpenWhispr README](https://github.com/OpenWhispr/openwhispr)
  - **Local models:** "Orukeet, Whisper, NVIDIA Parakeet", plus Cohere. — [OpenWhispr README](https://github.com/OpenWhispr/openwhispr)
  - **GPU:** "GPU-accelerated local Whisper on Metal, CUDA, and Vulkan (AMD/Intel)". — [OpenWhispr README](https://github.com/OpenWhispr/openwhispr)
  - **Beyond dictation:** dictation translation hotkey, voice-assistant hotkey that edits highlighted text in place, meeting transcription with diarization, and notes. — [OpenWhispr README](https://github.com/OpenWhispr/openwhispr)
  - **Pricing / cloud:** freemium cloud tier ("2,000 hosted words/week"), while local transcription is unlimited and free with no account. — [OpenWhispr README](https://github.com/OpenWhispr/openwhispr)
  - **Growth:** +2,030 stars in 30 days (19.4%). — [awesome-voice-typing](https://github.com/primaprashant/awesome-voice-typing)

- **Hex** — kitlangton/Hex (Swift, macOS) is **archived**, and the README points to "github.com/anomalyco/hex". — [kitlangton/Hex](https://github.com/kitlangton/Hex)
  - **New repo:** anomalyco/hex, MIT, **9,430 stars**, Rust, pushed 2026-12-02. Describes itself as "Local voice dictation for mac, windows and linux". — [anomalyco/hex](https://github.com/anomalyco/hex)
  - **Features:** hold or tap mode. Re-paste last dictation with Ctrl-Alt-V on Windows/Linux. Cleanups, user scripts and an optional "OpenCode rewrite". Annotate (screen and voice) and Meetings. — [Hex README](https://github.com/anomalyco/hex)
  - **Models:** default is Parakeet Unified English on English systems. Also Parakeet v3 (25 European languages), SenseVoice Small (CJK+EN), Parakeet v2 and "Underdog Bark 3.0". — [Hex README](https://github.com/anomalyco/hex)
  - **Builds:** Windows x64 and ARM64 installers. — [Hex README](https://github.com/anomalyco/hex)
  - **Windows/NVIDIA quirks from issues:**
    - "NVIDIA Instant Replay treats Hex as the running game, breaking Alt+F10 saves" (#1308). — [issue](https://github.com/anomalyco/hex/issues/1308)
    - "Hex crashes on Ctrl+Space when another app's dxcompiler.dll is on PATH" (#587). — [issue](https://github.com/anomalyco/hex/issues/587)
    - The repo references a GPU/HUD layer called "Rune" and wgpu. — [PR 253](https://github.com/anomalyco/hex/pull/253), [issue 982](https://github.com/anomalyco/hex/issues/982)

- **Whispering (Epicenter)** — author Braden Wong (`braden-w`). The old braden-w/whispering repo is archived ("Moved to EpicenterHQ/epicenter"). Now lives at EpicenterHQ/epicenter `apps/whispering`. AGPL-3.0. Monorepo has **4,853 stars**, pushed 2026-12-02. — [braden-w/whispering](https://github.com/braden-w/whispering), [EpicenterHQ/epicenter](https://github.com/EpicenterHQ/epicenter)
  - **Stack:** Tauri desktop app plus a browser build from the same Svelte code. Native recorder plugin `tauri-plugin-epicenter-recorder`. — [Whispering README](https://github.com/EpicenterHQ/epicenter/tree/main/apps/whispering)
  - **Models:** Parakeet is the default (via ONNX Runtime). — [Whispering README](https://github.com/EpicenterHQ/epicenter/tree/main/apps/whispering)
  - **Insertion:** "The text always reaches the clipboard; paste at the cursor presses the paste keys as well. The clipboard is never put back as it was." This deliberately avoids clipboard-restore races. — [Whispering README](https://github.com/EpicenterHQ/epicenter/tree/main/apps/whispering)
  - **HN launch:** "Show HN: Whispering – Open-source, local-first dictation you can trust", 591 points / 152 comments, 2025-08-18. This is the largest HN launch in this category found. — [awesome-voice-typing](https://github.com/primaprashant/awesome-voice-typing)

- **Amical** — amicalhq. MIT. **1,669 stars**, pushed 2026-11-24. — [repo](https://github.com/amicalhq/amical)
  - **Platforms:** macOS and Windows, including Windows ARM. "Linux is not supported because the app does not yet have a Linux native helper." — [Amical README](https://github.com/amicalhq/amical)
  - **Stack:** Electron + TypeScript. A Swift native helper on macOS and a **C# (.NET) native helper on Windows**. — [Amical README](https://github.com/amicalhq/amical)
  - **Models and GPU:** whisper.cpp runs both Whisper and Parakeet, with Metal on macOS and **Vulkan on Windows**. — [Amical README](https://github.com/amicalhq/amical)
  - **Other:** Silero VAD. Push-to-talk, hands-free or floating widget. Ollama for formatting. — [Amical README](https://github.com/amicalhq/amical)

- **Voicetypr** — moinulmoin/voicetypr redirects to ideaplexa/voicetypr. AGPL-3.0. **749 stars**, pushed 2026-12-02. — [repo](https://github.com/ideaplexa/voicetypr)
  - **Stack:** Tauri v2 + Rust + React.
  - **Models:** Whisper on macOS and Windows; Parakeet sidecar on Apple Silicon only.
  - **Windows GPU design:** "Optional Vulkan acceleration runs in an isolated sidecar process and falls back to CPU". The main executable is kept "CPU-safe".
  - **Licensing:** source is open, but the binary is trial then "lifetime license".
  - Source for all of the above: [Voicetypr README](https://github.com/ideaplexa/voicetypr)

- **Murmure** — author Kieirra. AGPL-3.0. **1,178 stars**, pushed 2026-12-01. TypeScript + Tauri. — [repo](https://github.com/Kieirra/murmure)
  - **Platforms:** Windows (winget `Kieirra.Murmure`, SignPath-signed), macOS and Linux.
  - **Models:** Parakeet TDT 0.6B v3, including a "parakeet-ultra" fine-tune by Moondream (int8 ONNX).
  - **Post-processing:** local-LLM post-processing.
  - **Linux:** uses the xdg-desktop-portal GlobalShortcuts portal on KDE/Hyprland/Sway.
  - **Windows bug it fixed:** "first words are lost on some laptops, the overlay shows immediately but the recording seems to start with a delay".
  - Source for all of the above: [Murmure README](https://github.com/Kieirra/murmure)

- **SpeakoFlow** — AbhishekBarali. MIT. **413 stars**, pushed 2026-12-02. Rust + Tauri 2. — [repo](https://github.com/AbhishekBarali/SpeakoFlow)
  - **Platforms:** Windows, macOS and Linux.
  - **Models:** catalog of 69 STT models: Parakeet (default), Nemotron, Canary, Cohere Transcribe, Whisper, Moonshine, Voxtral, Qwen3-ASR, GigaAM, Granite Speech, SenseVoice.
  - **Cleanup / assistant:** built-in llama.cpp engine fully offline, or Ollama / LM Studio.
  - **TTS for spoken replies:** Kokoro, Kitten, Pocket TTS, Supertonic.
  - **Lineage:** downloads `silero_vad_v4.onnx` from blob.handy.computer, which suggests it shares lineage with or borrows from Handy (inference).
  - Source for all of the above: [SpeakoFlow README](https://github.com/AbhishekBarali/SpeakoFlow)

- **OpenTypeless** — tover0314-w. MIT. **717 stars**. Rust + Tauri. Windows, macOS and Linux. — [repo](https://github.com/tover0314-w/opentypeless)
  - **Output:** "Keyboard simulation, clipboard paste/copy-only, **Windows SendInput**, clipboard restore, and output-failure diagnostics".
  - **Local backends:** mostly a BYOK cloud tool. Local use goes through self-hosted endpoints (a Speaches server running `Systran/faster-whisper-large-v3`, Ollama).
  - Source for the above: [OpenTypeless README](https://github.com/tover0314-w/opentypeless)

- **OpenLess** — Open-Less org. **4,215 stars**, Rust.
  - **License:** AGPL-3.0-only for 2.0; 1.x was MIT.
  - **Platforms:** macOS, Windows, Linux, Android, iOS and HarmonyOS.
  - **Engines:** "~30 ASR engines + 20+ LLMs". Local options are Apple Speech / **Windows Foundry** / sherpa / MLX. Focus is LLM-polished prompts and a "0.3s" post-processing claim. The community base is Chinese (LinuxDo).
  - Source for all of the above: [OpenLess README](https://github.com/Open-Less/openless)

- **Voquill** — voquill/voquill (the awesome list links josiahsrc/voquill). **1,037 stars**, TypeScript, license NOASSERTION. Overlay and hotkeys on macOS/Windows/Linux. "run Whisper locally (with optional GPU acceleration) or point to a cloud provider". — [Voquill README](https://github.com/voquill/voquill)

- **SayIt** — crosswk. AGPL-3.0. **517 stars**. Tauri + React. Windows and macOS. — [SayIt README](https://github.com/crosswk/SayIt)
  - **Local mode:** seven GGUF models: Parakeet Unified EN, SenseVoice Small, Fun-ASR Nano, Nemotron 3.5 ASR and three Qwen3-ASR sizes.
  - **Build:** needs the **Vulkan SDK**; Metal on Mac.
  - **Default mode:** uses a public trial server; it is not local by default.

- **Tambourine Voice** — kstonekuan. AGPL-3.0. **396 stars**. Tauri app plus a Python server. Mostly cloud STT/LLM; local through Faster-Whisper (`WHISPER_DEVICE=cuda`) and Ollama. — [Tambourine README](https://github.com/kstonekuan/tambourine-voice)

**Windows-focused Python tools**

- **WhisperWriter** — Sav Bell (`savbell`). GPL-3.0. **1,106 stars**. **Last push 2024-08-24, so effectively dormant.** — [repo](https://github.com/savbell/whisper-writer)
  - **Stack:** PyQt5 UI. Local faster-whisper (CTranslate2) or the OpenAI API.
  - **Modes:** `press_to_toggle`, `hold_to_record`, `continuous`, `voice_activity_detection`.
  - **Input:** `input_method` defaults to `pynput` (simulated keystrokes).
  - **GPU setup:** cuBLAS for CUDA 12 + cuDNN 8. The README warns that cuDNN 9 breaks it and points to Purfview's whisper-standalone-win for the NVIDIA DLLs.
  - Source for the above: [WhisperWriter README](https://github.com/savbell/whisper-writer)

- **Whisper Key (whisper-key-local)** — PinW. MIT. **206 stars**, pushed 2026-11-04. — [Whisper Key README](https://github.com/PinW/whisper-key-local)
  - **Stack:** Python with faster-whisper-style config (`whisper.device` cpu/cuda).
  - **GPU:** "detects your GPU on first launch and offers one-press install of the required runtime libraries", supporting NVIDIA CUDA and AMD ROCm.
  - **Modes / VAD:** toggle or push_to_talk. VAD precheck "to prevent hallucinations on silence".
  - **Insertion:** clipboard paste with `paste_preserve_clipboard`, or direct type.

- **Whisper Local** — drajb. MIT. **210 stars**. faster-whisper. Windows 10+ and macOS. — [Whisper Local README](https://github.com/drajb/whisper-local)
  - **Hotkey:** Ctrl+Win push-to-talk.
  - **Extras:** floating pill overlay, snippets, mouse-button dictation, deterministic "smart formatting", Ollama rephrase of selected text.
  - **GPU:** NVIDIA CUDA and AMD ROCm.

- **VoiceFlow** — infiniV. MIT. **440 stars**, last push 2026-06-21. Windows and Linux. — [VoiceFlow README](https://github.com/infiniV/VoiceFlow)
  - **Stack:** Pyloid (PySide6 + Qt WebEngine) with faster-whisper.
  - **GPU:** CUDA auto-detect.
  - **Linux input:** evdev, with wtype/ydotool on Wayland.

- **OpenWhisper** (Knuckles92). MIT. **311 stars**. Python/Qt. Windows, Linux and macOS. — [OpenWhisper README](https://github.com/Knuckles92/OpenWhisper)
  - **Default on Windows x64:** Parakeet Unified through a bundled `transcribe.cpp` runtime using **Vulkan**.
  - **Optional CUDA:** CUDA wheels for local Whisper.

- **CapsWriter-Offline** — HaujetZhao. **7,183 stars**. Windows. Local, Chinese-focused (Paraformer/SenseVoice-type engines per the awesome list; the README was not fetched). — [awesome-voice-typing](https://github.com/primaprashant/awesome-voice-typing)

- **Chirp** — Whamp. Windows, local Parakeet TDT ("Dictates into Windows apps"). Listed in awesome-voice-typing; details not verified. — [awesome-voice-typing](https://github.com/primaprashant/awesome-voice-typing)

**macOS-only (useful reference designs, not usable on the user's Windows box)**

- **VoiceInk** — Prakash Joshi Pax (`Beingpax`). **7,262 stars**, Swift, pushed 2026-12-02. — [VoiceInk README](https://github.com/Beingpax/VoiceInk)
  - **License discrepancy:** the README says GPL v3, but the GitHub API reports "NOASSERTION".
  - **Engines:** whisper.cpp, FluidAudio (Parakeet) and SenseVoice Small.
  - **Licensing model:** source is open, but buying a license is encouraged.

- **FluidVoice** — altic-dev. **13,415 stars**. Swift.
  - **License:** GPLv3 since 2026-02-23; earlier releases were Apache-2.0.
  - **Windows:** a Windows **beta** is distributed via fluidvoice.com/windows.
  - **Models:** Fluid Speech Pro/Mini/Pico (own models, CC BY 4.0 weights), Parakeet TDT v2/v3, Parakeet Flash realtime EOU, Nemotron Speech 3.5, Qwen3 ASR, Cohere Transcribe, Whisper.
  - **Insertion:** via the Accessibility APIs.
  - Source for the above: [FluidVoice README](https://github.com/altic-dev/FluidVoice)

- **Other macOS apps:**
  - OpenSuperWhisper (Starmel, 3,190 stars, MIT, Swift) — [repo](https://github.com/Starmel/OpenSuperWhisper)
  - FreeFlow (zachlatta / Zach Latta, 3,172 stars, MIT, Swift). **Cloud by default (Groq)**; can point to local OpenAI-compatible servers. — [FreeFlow README](https://github.com/zachlatta/freeflow)
  - TypeWhisper (1,955 stars) — [GitHub search](https://github.com/TypeWhisper/typewhisper-mac)
  - Muesli (1,684 stars) — [GitHub search](https://github.com/Muesli-HQ/muesli)
  - parrot (1,385 stars) — [GitHub search](https://github.com/humanitas-labs/parrot)
  - macparakeet (801 stars) — [GitHub search](https://github.com/moona3k/macparakeet)
  - Ghost Pepper (WhisperKit). "Show HN: Ghost Pepper – Local hold-to-talk speech-to-text for macOS", 467 points / 200 comments, 2026-04-06. — [awesome-voice-typing](https://github.com/primaprashant/awesome-voice-typing)
  - Yap (Apple Speech; Show HN 104 points, 2026-07-27) — [awesome-voice-typing](https://github.com/primaprashant/awesome-voice-typing)

**Linux-focused**

- **nerd-dictation** — Campbell Barton (`ideasman42`). GPL-3.0. **1,951 stars**, last push 2025-10-10. — [nerd-dictation README](https://github.com/ideasman42/nerd-dictation)
  - **Stack:** Python with VOSK-API (Kaldi). Streams keystrokes via xdotool (default), ydotool, dotool or wtype.
  - **GUI front-end:** Elograf. — [awesome-voice-typing](https://github.com/primaprashant/awesome-voice-typing)

- **Voxtype** — Pete (`peteonrails`). MIT. **1,848 stars**, Rust, pushed 2026-12-02. Wayland-first. — [Voxtype README](https://github.com/peteonrails/voxtype)
  - **Engines:** nine: Whisper, Parakeet, Moonshine, SenseVoice, Paraformer, Dolphin, Omnilingual, Cohere, OpenVINO Whisper.
  - **GPU:** "separate CUDA 12 and CUDA 13 binaries for every NVIDIA driver generation, Vulkan for Whisper across vendors". MIGraphX for AMD and OpenVINO NPU for Intel.
  - **Typing fallback chain:** wtype → dotool → ydotool → clipboard.
  - **Text processing:** spoken punctuation, replacement tables, and an optional LLM / shell pipe.
  - **Packaging:** also on Homebrew for macOS.

- **hyprwhspr** — goodroot. MIT. **1,292 stars**, Python. Wayland and X11. — [hyprwhspr README](https://github.com/goodroot/hyprwhspr)
  - **Models:** Cohere Transcribe, Parakeet TDT V3, Orukeet, Whisper, Qwen3-ASR.
  - **Backends:** Parakeet via onnx-asr on CPU; CUDA (NVIDIA) and Vulkan (AMD/Intel).
  - **Modes:** five recording modes.
  - **Insertion:** wl-clipboard + wtype.

- **Vocalinux** — VocaHQ (formerly jatinkrmalik). AGPL-3.0. **1,061 stars**. — [Vocalinux README](https://github.com/VocaHQ/vocalinux)
  - **Engines:** whisper.cpp (default, Vulkan on AMD/Intel/NVIDIA), OpenAI Whisper (CUDA), Faster Whisper, VOSK, Parakeet (sherpa-onnx CPU).
  - **Injection:** xdotool / IBus / wtype / ydotool / clipboard.

- **BlahST** — QuantiusBenignus. BSD-3. **181 stars**, last push 2025-07-25. Shell scripts on whisper.cpp. — [BlahST README](https://github.com/QuantiusBenignus/BlahST)
  - **Extras:** "blooper" continuous dictation loop, llama.cpp LLM chat, and **spoken answers (speech-to-speech)**.

- **WhisperTux** — cjams. MIT. **78 stars**. Python GUI on whisper.cpp, with ydotool daemon typing. — [WhisperTux README](https://github.com/cjams/whispertux)

- **whisper_dictation** — themanyone. GPL-2.0. **295 stars**. whisper.cpp + llama.cpp. Requires 4 GiB+ VRAM. — [README](https://github.com/themanyone/whisper_dictation)

- **Speed of Sound** — zugaldia. MIT. **215 stars**. Kotlin/Java-GI GTK. sherpa-onnx. Types via **XDG Desktop Portals**. — [README](https://github.com/zugaldia/speedofsound)

- **waystt** — sevos. GPL-3.0. **126 stars**, Rust. Wayland, signal-driven. — [repo](https://github.com/sevos/waystt)

- **whisper-overlay** — oddlama. MIT. **92 stars**. Dormant since 2024-07. — [repo](https://github.com/oddlama/whisper-overlay)

- **Speech Note (dsnote)** — Michał Kosciesza (`mkiol`). MPL-2.0. **1,726 stars**, C++/Qt. — [dsnote README](https://github.com/mkiol/dsnote)
  - **Scope:** a Linux and Sailfish note-taking, reading and translating app rather than a pure hotkey dictation tool.
  - **STT engines:** Coqui STT, Vosk, whisper.cpp+Parakeet, Faster Whisper, april-asr.
  - **TTS engines:** Piper, Coqui, Parler-TTS, F5-TTS, Qwen3-TTS and others.
  - **Distribution:** Flatpak on Flathub.

**File transcribers often confused with dictation tools (not system-wide typing)**

- **Buzz** — Chidi Williams. MIT. **23,251 stars**. Python. Offline file transcription and translation. CUDA for NVIDIA and Vulkan for whisper.cpp. — [Buzz README](https://github.com/chidiwilliams/buzz)
- **Vibe** — thewh1teagle. MIT. **8,308 stars**. Rust/Tauri. whisper.cpp with Vulkan/CoreML. Whisper, Nemotron 3.5 and Parakeet TDT v3. — [Vibe README](https://github.com/thewh1teagle/vibe)

**Command-and-control / Talon-adjacent (grammar-based voice control, Windows-friendly)**

- dragonfly (LGPL-3.0, 418 stars, pushed 2026-08) — [repo](https://github.com/dictation-toolbox/dragonfly)
- Caster (361 stars, pushed 2026-11-30) — [repo](https://github.com/dictation-toolbox/Caster)
- kaldi-active-grammar (daanzu, AGPL-3.0, 349 stars) — [repo](https://github.com/daanzu/kaldi-active-grammar)

**Libraries and building blocks (not end-user apps)**

- whisper.cpp — 55,786 stars — [repo](https://github.com/ggml-org/whisper.cpp)
- faster-whisper — 27,183 stars — [repo](https://github.com/SYSTRAN/faster-whisper)
- RealtimeSTT (KoljaB) — 10,267 stars, Apache-2.0, "low-latency … with advanced voice activity detection, wake word" — [repo](https://github.com/KoljaB/RealtimeSTT)
- WhisperLive (Collabora) — 4,372 stars — [repo](https://github.com/collabora/WhisperLive)

**Older or minor variants**

- foges/whisper-dictation — 221 stars, last push 2024-07 — [repo](https://github.com/foges/whisper-dictation)
- doctorguile/faster-whisper-dictation — 29 stars, last push 2023-12 — [repo](https://github.com/doctorguile/faster-whisper-dictation)
- j3soon/whisper-to-input — an **Android keyboard**, not desktop — [repo](https://github.com/j3soon/whisper-to-input)

**Curated tracker:** primaprashant/awesome-voice-typing (221 stars, updated 2026-12-02) lists about 50 tools with platform, engine and 30-day star growth. Other entries not detailed here: Glimpse (macOS/Windows, whisper.cpp + Parakeet), Freestyle, HNS, TranscriptionSuite, YazSes, VOXD, whisrs, Speak to AI, OSTT. — [awesome-voice-typing](https://github.com/primaprashant/awesome-voice-typing)

### Inferences

- **Model shift:** Parakeet TDT 0.6B v3/v2 (and "Parakeet Unified" GGUF) has displaced Whisper as the default model in most 2026 apps (Handy, Hex, Murmure, Whispering, OpenWhispr, SpeakoFlow, OpenWhisper). Whisper large-v3-turbo stays the multilingual or high-accuracy option. Newer options are appearing: Cohere Transcribe, Qwen3-ASR, Nemotron 3.5 ASR, Moonshine, SenseVoice.
- **Dominant stack:** Tauri (Rust + web UI) is the dominant stack for new cross-platform apps (Handy, Whispering, Murmure, Voicetypr, SpeakoFlow, OpenTypeless, SayIt, Tambourine, Vibe). Electron is second (OpenWhispr, Amical). Python + Qt is used by the older or simpler Windows tools.
- **Windows GPU path:** most Windows apps reach NVIDIA GPUs through **Vulkan (ggml)** rather than CUDA, to avoid shipping CUDA DLLs. The CUDA-path apps are Python/faster-whisper tools and OpenWhispr's optional CUDA pack. **No project found uses DirectML**; OpenLess mentions "Windows Foundry" for local ASR.
- **Fork base:** for a Windows 11 + RTX 5070 user, Handy is the most mature open-source base to study or fork (MIT, Rust, Windows first-class). Amical's C# Windows native helper and OpenTypeless's SendInput path are useful references for text insertion.

### Gaps

- I did not find open-source repos named "WhisperTyping" or a "SpeechPulse"-like tool. WhisperTyping appears to be closed-source (not verified).
- Numen (Linux, Vosk) is not on GitHub under the guessed names. It is believed to live on sourcehut; not verified.
- READMEs were not fetched for CapsWriter-Offline, Chirp, Glimpse, Ghost Pepper or OpenSuperWhisper, so engine and insertion details for those rest on the awesome-list summary.
- `debpalash/VoiceStudio` showed 121,735 stars in GitHub search. It is a TTS / voice-cloning app, not dictation, and the star count looks anomalous; not investigated.

## Which ones support Windows well and NVIDIA GPUs specifically? Any known issues with RTX 50-series (Blackwell)?

### Takeaway

Best-supported on Windows:

- **Handy:** Vulkan GPU path, winget.
- **OpenWhispr:** CUDA and Vulkan.
- **Hex:** x64 and ARM64.
- **Amical:** Vulkan, C# helper.
- **Murmure:** signed, winget, Parakeet.
- **Voicetypr:** isolated Vulkan sidecar.
- **SpeakoFlow.**
- Python tools with CUDA: Whisper Key, Whisper Local, VoiceFlow, OpenWhisper.

RTX 50-series (sm_120) problems are real but mostly fixed upstream or have workarounds:

- CTranslate2/faster-whisper **int8 fails on RTX 50** (fixed Dec 2025; use float16 on older builds).
- whisper.cpp CUDA **flash-attention + greedy decoding returns empty text on sm_120** (open, Nov 2026).
- Handy's **Vulkan path has triggered Windows BSODs on NVIDIA cards including an RTX 5090** (closed as stale, unresolved).

### Cited Findings

- **CTranslate2 #1865, "GeForce RTX 50XX – cuBLAS failed with status CUBLAS_STATUS_NOT_SUPPORTED"** (opened 2025-03-10). — [CTranslate2 #1865](https://github.com/OpenNMT/CTranslate2/issues/1865)
  - **Symptom:** on RTX 50-series, int8, int8_float16, int8_float32 and int8_bfloat16 fail. float16, float32 and bfloat16 work.
  - **Workarounds:** use float16. Purfview's fork has a commit to "Disable INT8 for sm120 - Blackwell GPUs".
  - **Status:** closed as completed on 2025-12-01 via PR #1937.
- **Related CTranslate2 items:**
  - "Add Blackwell targets to CUDA 12 release builds" (PR #2156, closed 2026-11-15; whether it merged was not verified). — [PR 2156](https://github.com/OpenNMT/CTranslate2/pull/2156)
  - "Feature request: CUDA 13 support" (#1933, open). — [issue 1933](https://github.com/OpenNMT/CTranslate2/issues/1933)
  - "Fix ThreadPool shutdown deadlock on Windows with CUDA" (PR #2027, open). — [PR 2027](https://github.com/OpenNMT/CTranslate2/pull/2027)
- **faster-whisper #1260:** "It does not work normally on the RTX 5070 TI" (closed 2025-03). Only the title was retrieved. — [faster-whisper #1260](https://github.com/SYSTRAN/faster-whisper/issues/1260)
- **Buzz #1134:** "Unable to get Buzz to operate RTX 5090 with build 1.3.0 on Windows 11" (2025-03, closed). — [Buzz #1134](https://github.com/chidiwilliams/buzz/issues/1134)
- **OpenWhispr #3215 (open, 2026-11-13):** RTX 5080 (sm_120), Ubuntu 24.04, driver 580.126.09. — [OpenWhispr #3215](https://github.com/OpenWhispr/openwhispr/issues/3215)
  - **Symptom:** the CUDA whisper-server returns empty text in about 40 ms.
  - **Root cause:** **flash attention + greedy decoding**. It reproduces on upstream whisper.cpp master built for `sm_120a` (linked whisper.cpp #4175). The `small` model gives garbage, and a PTX build works.
  - **Workarounds:** `--no-flash-attn` (about 0.17 s for a 7 s clip) or beam_size > 1. No maintainer response yet.
- **OpenWhispr #3004:** "Transcription speed on RTX 5080" (open; title only). — [OpenWhispr #3004](https://github.com/OpenWhispr/openwhispr/issues/3004)
- **Handy #1755, "GPU (Vulkan) acceleration triggers UNEXPECTED_STORE_EXCEPTION BSOD":** — [Handy #1755](https://github.com/cjpais/Handy/issues/1755)
  - **Original report:** RTX 5090, driver 610.62, Windows 11, Handy v0.9.4.
  - **Replications:** GTX 1080 and RTX 3070 Laptop (crash in `nvoglv64.dll`, then a 0x4E PFN_LIST_CORRUPT bugcheck).
  - **Workaround:** CPU mode.
  - **Status:** closed by the maintainer on 2026-10-01 "as stale … unless can be replicated". No fix identified.
- **Other Handy GPU issues:**
  - #2358 (open): "Windows dual-GPU: Whisper silently runs on the iGPU while logs report the dGPU (~40x slower)". — [issue 2358](https://github.com/cjpais/Handy/issues/2358)
  - #2533: "After an NVIDIA driver error, every model load fails with 'out of memory (status 7)' until Handy is restarted". — [issue 2533](https://github.com/cjpais/Handy/issues/2533)
  - #1775: "ggml-vulkan device contexts persist after model unload and degrade system-wide GPU/compositor performance". — [issue 1775](https://github.com/cjpais/Handy/issues/1775)
- **whisper.cpp #3455:** "Vulkan support broken at v1.8.0" (2025-10, closed). — [whisper.cpp #3455](https://github.com/ggml-org/whisper.cpp/issues/3455)
- **Voxtype** ships separate CUDA 12 and CUDA 13 builds "for every NVIDIA driver generation" (Linux). — [Voxtype README](https://github.com/peteonrails/voxtype)
- **Voicetypr** isolates Vulkan in a sidecar so GPU crashes fall back to CPU. This is a design response to exactly these driver risks. — [Voicetypr README](https://github.com/ideaplexa/voicetypr)
- **WhisperWriter** documents cuDNN 8 vs 9 and CUDA 11 vs 12 incompatibilities in the faster-whisper stack. — [WhisperWriter README](https://github.com/savbell/whisper-writer)

### Inferences

- **On an RTX 5070:**
  - The faster-whisper/CTranslate2 path needs a recent CTranslate2 (post-Dec-2025 fix) or float16 compute type.
  - whisper.cpp CUDA builds should either disable flash attention or use beam search until whisper.cpp #4175 is resolved.
  - The Vulkan path (Handy, Amical) avoids CUDA versioning but has had driver-level crash reports on NVIDIA under Windows.
- Parakeet 0.6B runs fast enough on CPU (Handy describes it as "CPU-optimized"), so a GPU is optional for English dictation. This sidesteps most Blackwell issues.

### Gaps

- The RTX-50 issue search was cut short by GitHub API rate limits. Murmure, Hex, Vibe and others were only partially checked, and Amical, Voicetypr, SpeakoFlow and Whisper Key were not checked at all.
- I have no first-hand reports of Handy or OpenWhispr specifically on an RTX 5070 on Windows 11.
- I could not confirm whether whisper.cpp #4175 is fixed.

## What do users say are the weaknesses / pain points (latency, accuracy, insertion reliability, setup difficulty)?

### Takeaway

Recurring complaints:

- **Text insertion reliability:** clipboard-restore races, admin or elevated windows, held modifier keys, VDI/Citrix, Wayland.
- **Start-of-recording latency and lost first words:** worse with Bluetooth mics.
- **Accuracy on jargon and names:** custom-word dictionaries are only text replacement.
- **Whisper hallucinations on silence.**
- **No true streaming-to-cursor.**
- **Linux/Wayland setup friction.**
- **GPU/driver brittleness on Windows.**

### Cited Findings

- **Latency on Handy:** "there was always a 1-2sec delay before it would actually start transcribing" (mrroryflint, M4 Mac with AirPods Max). The maintainer said Bluetooth "does not work super well at the moment". An "Always-On Microphone" debug option and model unloading trade memory against latency. — [HN 46628397](https://news.ycombinator.com/item?id=46628397)
- **Murmure lost first words** on some Windows laptops ("the overlay shows immediately but the recording seems to start with a delay"). — [Murmure README](https://github.com/Kieirra/murmure)
- **Accuracy trade-off:** Parakeet V3 is "stunningly fast (near-instant)" with a small accuracy drop versus Whisper Turbo (d4rkp4ttern). — [HN 46628397](https://news.ycombinator.com/item?id=46628397)
- **Vocabulary:** users want dictionaries and per-word confidence. Handy's "Custom Words" is described as "more directly text replacements". — [HN 46628397](https://news.ycombinator.com/item?id=46628397)
- **Insertion failures:**
  - Handy pasted the _previous_ clipboard under load (issue #502). — [Handy README](https://github.com/cjpais/Handy)
  - Handy cannot paste into admin apps on Windows. — [Handy README](https://github.com/cjpais/Handy)
  - A held Ctrl key turns text into control characters in Emacs. — [HN 46628397](https://news.ycombinator.com/item?id=46628397)
  - The "don't modify clipboard" setting really restores the clipboard. — [HN 46628397](https://news.ycombinator.com/item?id=46628397)
  - Clipboard paste is blocked in VDI/Citrix, which led a user to build "DictaFlow" to type characters instead. — [HN 46628397](https://news.ycombinator.com/item?id=46628397)
  - OpenWhispr: "stt does not work in terminal and coding cli" (#184). — [issue](https://github.com/OpenWhispr/openwhispr/issues/184)
  - OpenWhispr: "Windows: Pause key fails global shortcut registration despite native RegisterHotKey success" (#2675). — [issue](https://github.com/OpenWhispr/openwhispr/issues/2675)
- **Whispering's stance on the clipboard:** it never restores the clipboard, because restoring caused races. — [Whispering README](https://github.com/EpicenterHQ/epicenter/tree/main/apps/whispering)
- **Hallucinations:**
  - OpenWhispr #1458: "Local Whisper: hallucinated tails on trailing silence ('Thank you for watching')". — [issue](https://github.com/OpenWhispr/openwhispr/issues/1458)
  - Whisper Key enables a VAD precheck "to prevent hallucinations on silence". — [Whisper Key README](https://github.com/PinW/whisper-key-local)
- **Streaming:** users want text streamed to the cursor or a live preview. — [HN 46628397](https://news.ycombinator.com/item?id=46628397)
  - A third-party guide says Handy is not real-time streaming. — [Better Stack guide](https://betterstack.com/community/guides/ai/handy-offline/)
  - FluidVoice and Whisper Local offer live-preview overlays. — [FluidVoice README](https://github.com/altic-dev/FluidVoice), [Whisper Local README](https://github.com/drajb/whisper-local)
- **Setup friction:**
  - Windows WebView2 dependency is not documented (Handy). — [HN 46628397](https://news.ycombinator.com/item?id=46628397)
  - Linux needs xdotool/wtype/dotool/ydotool plus `input` group or uinput permissions (Handy, WhisperTux, Voxtype). — [Handy README](https://github.com/cjpais/Handy), [WhisperTux README](https://github.com/cjams/whispertux), [Voxtype README](https://github.com/peteonrails/voxtype)
  - KDE lacks key-release events, so toggle mode is required (Voxtype). — [Voxtype README](https://github.com/peteonrails/voxtype)
  - The Windows faster-whisper stack has CUDA/cuDNN DLL version pinning (WhisperWriter). — [WhisperWriter README](https://github.com/savbell/whisper-writer)
- **Linux overlay focus:** an overlay window can steal focus and break paste on Linux (Handy disables it by default). — [Handy README](https://github.com/cjpais/Handy)

### Inferences

- **Insertion is the hardest engineering problem on Windows**, more than ASR. The main options are:
  - clipboard + Ctrl+V with careful restore timing or clipboard-read notifications;
  - SendInput unicode typing for clipboard-hostile targets;
  - an accessibility-based approach.
- **UIPI:** elevation (integrity level) blocks injection into admin apps unless the dictation tool itself runs elevated or uses uiAccess.

### Gaps

- I did not systematically mine Reddit (r/LocalLLaMA, r/software) threads, so user sentiment comes mostly from one HN thread plus GitHub issues and READMEs.
- I found no quantitative latency or WER benchmarks comparing these apps head-to-head.

## Do any also do text-to-speech (read selected text aloud)?

### Takeaway

TTS is rare among dictation apps.

- **Speech Note (dsnote, Linux)** is the only mature app combining offline STT with a full set of TTS engines.
- **SpeakoFlow** speaks assistant replies with local Kokoro, Kitten, Pocket TTS or Supertonic.
- **BlahST** speaks LLM answers back.

No major Windows dictation app (Handy, OpenWhispr, Hex, Amical, Murmure) advertises a "read selected text aloud" feature in its README.

### Cited Findings

- **Speech Note:** offline STT (Vosk, whisper.cpp, Faster Whisper, Coqui STT, april-asr) plus TTS (Piper, Coqui TTS, Parler-TTS, F5-TTS, Qwen3-TTS, RHVoice, espeak, MBROLA, Mimic3). Linux and Sailfish only; Flatpak. — [dsnote README](https://github.com/mkiol/dsnote)
- **SpeakoFlow:** "Replies are spoken by a voice on your computer (Kokoro, Kitten, Pocket TTS, or Supertonic)", with cloud options OpenAI, ElevenLabs and others. Runs on Windows, macOS and Linux. — [SpeakoFlow README](https://github.com/AbhishekBarali/SpeakoFlow)
- **BlahST:** LLM answers and translations "are both spoken back and" made available to paste; also has speech-to-speech chat (`blahstbot`, `blahstream`). Linux only. — [BlahST README](https://github.com/QuantiusBenignus/BlahST)

### Inferences

- A combined local dictation + "read selection aloud" tool for Windows appears to be an underserved niche. Kokoro / Piper-class local TTS models are already used by SpeakoFlow and Speech Note, so they are proven to integrate.

### Gaps

- I did not check every app's settings for hidden TTS features; the finding is based on READMEs only.
- I did not survey standalone Windows read-aloud tools, which are out of scope.
