# System-wide text-to-speech tools ("select text anywhere, press hotkey, hear it") — catalog, with emphasis on local neural TTS

Research date: 2026-12-02. GitHub star counts and last-push dates were pulled live via the GitHub API on 2026-12-02 (snapshot; they change). Unless noted, product claims come from the vendor's own page or repo README.

## Built-in OS features (Windows Narrator / natural & HD voices, Edge Read Aloud, macOS Spoken Content, Linux Orca / speech-dispatcher)

### Takeaway

Every major desktop OS ships a "speak selection" or screen-reader path. Only Windows Narrator (natural/HD voices) and macOS (Premium/Siri voices) offer neural-quality voices on-device. Microsoft has not opened the Narrator natural/HD voices to third-party apps: they work inside Narrator, Magnifier, Edge, and Microsoft read-aloud surfaces, and the only bridge to other apps is an unofficial SAPI hack. On Linux, Piper can be plugged into speech-dispatcher, which makes it usable by Orca and other apps.

### Cited Findings

**Windows Narrator natural voices**

- Narrator natural voices "use modern, on-device text-to-speech" and "once downloaded are supported without an internet connection." The feature is available on Windows 11 22H2 and later. — [MS Narrator history appendix J](https://support.microsoft.com/en-US/Accessibility/windows/narrator/appendix-j-history-of-narrator-updates); [MS Appendix G troubleshooting natural voices](https://support.microsoft.com/en-US/accessibility/windows/narrator/appendix-g-troubleshooting-narrator-natural-voices-setup-issues)
- Natural voices listed by Microsoft:
  - en-US: Guy, Jenny, Aria
  - en-GB: Ryan, Sonia
  - en-IN: Prabhat, Neerja
  - zh: Yunxi, Xiaoxiao
  - es-ES: Alvaro, Elvira
  - es-MX: Jorge, Dalia
  - ja: Keita, Nanami
  - fr: Henri, Denise
  - pt: Antonio, Francisca
  - de: Conrad, Katja
  - ko: InJoon, SunHi

  Each voice is installed separately from Narrator settings ("Add natural voices"). — [MS Appendix A: supported languages and voices](https://support.microsoft.com/en-us/accessibility/windows/narrator/appendix-a-supported-languages-and-voices)

- **HD voices (November 2025 release):**
  - They are "high-definition English (US) voices … powered by Azure's latest on-device text-to-speech models," for Narrator and Magnifier. The voice model is downloaded before use.
  - en-US HD voices: Andrew (male) and Ava (female). French and Chinese HD voices are also mentioned.

  — [Windows blog: 2025 a year in recap, Windows accessibility (2025-12-03)](https://blogs.windows.com/windowsblog/2025/12/03/2025-a-year-in-recap-windows-accessibility/); [MS Complete guide to Narrator](https://support.microsoft.com/en-us/help/22798)

- **Third-party access via NaturalVoiceSAPIAdapter** (gexgd0419, C++, 1,042 stars, pushed 2026-10-27):
  - It exposes three voice sources as a SAPI 5 engine: Narrator natural voices (offline), Edge Read Aloud online voices (no subscription), and Azure voices (your own key).
  - The README calls it "more like a hack than a proper solution" because it relies on encryption keys extracted from system files. Microsoft "has not allowed third-party apps" to use these voices, so it may break after any update.
  - Local Narrator voices work on Win7+. Store-based voice installation needs Win10 build 17763+.

  — [GitHub NaturalVoiceSAPIAdapter](https://github.com/gexgd0419/NaturalVoiceSAPIAdapter)

- A search summary of the same project says the latest version of the Narrator voices stopped working with the adapter. I could not confirm this on the fetched README, which only warns that breakage can happen. — [GitHub NaturalVoiceSAPIAdapter](https://github.com/gexgd0419/NaturalVoiceSAPIAdapter)

**Edge Read Aloud**

- Edge Read Aloud's natural voices are cloud-powered. A 2020 Microsoft Q&A answer says they are unavailable offline or outside Edge (dated). — [Microsoft Q&A](https://learn.microsoft.com/en-us/answers/a/2428002)
- One user reports that Narrator voices cannot be selected as a Word Read Aloud speaker. The workaround reported is saving the doc as a web page and opening it in Edge (user-reported). — [Microsoft Tech Community thread](https://techcommunity.microsoft.com/discussions/windows11/pls-suggest-the-best-ai-voice-generator-that-works-well-in-windows-11/4511526)

**macOS Spoken Content**

- "Speak selection" is under System Settings > Accessibility > Read & Speak (Spoken Content). The default hotkey is Option-Esc and is changeable. Extra voices are added via "Manage Voices." — [Apple Support mh27448](https://support.apple.com/guide/mac-help/mh27448)
- Premium/Siri voices are claimed to be 100–300+ MB one-time downloads that then work offline. This comes from a vendor blog, not confirmed by Apple. — [voice.ai blog](https://voice.ai/hub/tts/how-to-do-text-to-speech-on-mac/)
- An Apple Community thread reports the system voice selection resetting/empty after an OS update. — [Apple Community thread 253051899](https://discussions.apple.com/thread/253051899)

**Linux: Orca and speech-dispatcher**

- Speech-dispatcher supports Piper "only through a generic interface module that interacts through a custom shell command," which also needs an audio player. The config is `AddModule "piper" "sd_generic" "piper.conf"`, and `DefaultModule piper` makes it the default. — [Arch Wiki: Speech dispatcher](https://wiki.archlinux.org/title/Speech_dispatcher); [openSUSE piper-tts README.speech-dispatcher](https://build.opensuse.org/projects/home:mcepl/packages/piper-tts/files/README.speech-dispatcher.md?expand=0)
- Orca lists the Piper module in its Voice tab ("piper-generic default voice"). The Raspberry Pi magazine notes Orca+Piper has "comparatively slow reading performance" in a terminal and needs more resources. — [Raspberry Pi magazine: Transcription and speech synthesis](https://magazine.raspberrypi.com/articles/transcription-and-speech-synthesis); [Blog: natural voice for Orca](https://cugerone.netlify.app/blog/how-to-use-a-more-natural-voice-for-gnome-s-orca-screen-reader/)
- Common pitfalls (forum reports): installing piper-tts alone is not enough, the module must be selected and the user service restarted, and Orca must be restarted to switch synth. — [Manjaro forum](https://forum.manjaro.org/t/text-to-speech-modules-piper-tts-not-recognized/189665)
- A KDE accessibility mailing list post (2026-08) is titled "Successful Jovie replacement." Jovie was KDE's old TTS front-end. I did not read its contents. — [kde-accessibility list](https://mail.kde.org/pipermail/kde-accessibility/2026-August/003493.html)

### Inferences

- On Windows, the best-sounding offline voices (Narrator natural/HD) are locked to Microsoft surfaces. A custom tool on Windows 11 cannot use them in a supported way, which is a key reason to bring your own local model (Kokoro/Piper etc.).
- Windows has no native "speak selection" equivalent to macOS Option-Esc outside Narrator. Narrator is a full screen reader, which is heavy for sighted users who only want read-aloud. This is the gap that tools like AlienVox explicitly target.

### Gaps

- I found no Microsoft doc saying Narrator HD voices are offline. Offline support is stated for natural voices only.
- I did not find whether HD voices require Copilot+/NPU hardware.
- I did not verify the current state of Edge Read Aloud's offline voice support (the source is from 2020).
- I did not find official Apple documentation of Premium/Siri voice sizes or offline behavior.

## Screen readers & accessibility (NVDA, JAWS, neural-voice add-ons)

### Takeaway

NVDA can use local neural voices through the Sonata add-on (formerly Piper-for-NVDA). Through the NaturalVoiceSAPIAdapter hack, any SAPI5-using screen reader can use the Microsoft natural voices. Screen readers favor responsiveness over naturalness, and neural voices are a niche there.

### Cited Findings

- **sonata-nvda** (mush42, Python, GPL-2, 75 stars, last push 2025-06-23):
  - An NVDA speech synth driver for neural TTS, supporting Piper.
  - It was renamed from "Piper-for-NVDA" to Sonata in v3.0-beta.1 because more models are planned.
  - It runs on "Sonata," a Rust neural-TTS engine by Musharraf Omer.
  - v2.0 moved TTS into a separate process for responsiveness. v3.0-beta.1 added "fast variants" of Piper voices that improve responsiveness significantly.
  - No voices are bundled: a voice manager prompts you to download them.
  - The latest seen release is v3.0-beta.3. Update instructions mention killing leftover `sonata-grpc` tasks, which implies a gRPC out-of-process server.

  — [GitHub releases sonata-nvda](https://github.com/mush42/piper-nvda/releases/); [newreleases v2.0-beta2](https://newreleases.io/project/github/mush42/sonata-nvda/release/v2.0-beta2)

- A Welsh-only fork exists from Bangor University's Uned Technolegau Iaith. It works only on x86/x64 Windows, not ARM64. — [techiaith/nvda-addon](https://awesome.ecosyste.ms/projects/github.com%2Ftechiaith%2Fnvda-addon)
- A Nov 2025 NVDA users group thread reports a "can't find voices" error with Sonata voices. — [nvda-users Google Group](https://groups.google.com/a/nvaccess.org/g/nvda-users/c/IH6BbJD9bGs)
- NVDA maintains an "ExtraVoices" wiki listing third-party synth drivers/voices. — [NVDA wiki ExtraVoices](https://github.com/nvaccess/nvda/wiki/ExtraVoices)
- There is a guide for training Piper voices that is accessible with a screen reader. — [Piper-Training-Guide-with-Screen-Reader](https://github.com/ZachB100/Piper-Training-Guide-with-Screen-Reader)

### Inferences

- The sonata-nvda architecture (out-of-process Rust/ONNX engine, "fast" low-latency voice variants) is a useful reference for low-latency local TTS on Windows.
- Activity has slowed (no push since mid-2025).

### Gaps

- No research was done on JAWS's neural voice options (e.g., Vocalizer Expressive), which are within reach but were not searched.
- Not covered: NVDA add-on store listings for Kokoro-based drivers.
- Not covered: general blind-community sentiment toward neural voices (e.g., preference for eSpeak at high speeds). I believe this preference is common, but I did not source it.

## Commercial tools (Speechify, NaturalReader, ElevenReader, Balabolka, others) — local vs cloud

### Takeaway

Speechify launched a native Windows app on 2026-03-31 with optional on-device TTS/STT and NPU/GPU acceleration. It is the main commercial product combining system-wide dictation and read-aloud on Windows. ElevenReader is mobile-first with no confirmed native desktop "read any app" feature. NaturalReader and the freeware Balabolka and clipboard readers rely on SAPI voices or cloud voices.

### Cited Findings

**Speechify for Windows**

- Launched 2026-03-31 on the Microsoft Store for x64 and Arm64. Users choose cloud or on-device processing.
- On-device models include TTS, voice activity detection and STT ("voice data never leaves the user's machine").
- Acceleration uses the NPU on Copilot+ PCs, with GPU acceleration as a fallback.
- Features include system-wide shortcuts, dictation into any input field, and "OCR-based text capture from the screen."
- Pricing was not stated on the launch page.

— [Speechify news](https://speechify.com/news/speechify-windows-app-on-device-voice-ai/); [TechCrunch 2026-03-31](https://techcrunch.com/2026/03/31/speechifys-windows-app-uses-local-models-for-transcription-and-dictation/)

**Speechify (other platforms, pricing)**

- Speechify's Windows page mentions press-and-hold right Alt for dictation and "60+ lifelike AI voices." A 2026 review claims "1,000+ voices in 60+ languages" for Premium (conflicting). — [Speechify Windows](https://speechify.com/en/windows/); [DEV review 2026](https://dev.to/techsifted/speechify-review-2026-the-best-text-to-speech-app-for-students-and-power-readers-142e)
- The Mac App Store listing advertises "Offline Voices." Offline voices on Windows are unconfirmed. — [Mac App Store Speechify for Desktop](https://apps.apple.com/us/app/speechify-for-desktop/id1624912180?mt=12)
- Pricing is inconsistent across aggregators and the free tier is limited. Check speechify.com for the current price. — [DEV pricing 2026](https://dev.to/techsifted/speechify-pricing-2026-free-vs-premium-vs-unlimited-what-you-actually-get-4hel)

**NaturalReader**

- Its desktop software advertises selecting text in any app and pressing a hotkey to hear it. The listed OS requirements are dated (Win7–Win10). — [NaturalReader software](https://naturalreaders.com/software.html); [Softpedia NaturalReader](https://www.softpedia.com/get/Multimedia/Audio/Other-AUDIO-Tools/Free-NaturalReader.shtml)

**ElevenReader**

- The official listings are iOS/Android. The app ingests uploads, pasted text and links.
- The only "desktop" app found is an unaffiliated WebCatalog wrapper. No system-wide read-aloud was found.
- It uses cloud ElevenLabs voices.

— [App Store ElevenReader](https://apps.apple.com/us/app/elevenreader-text-to-audio/id6479373050); [WebCatalog](https://webcatalog.io/apps/elevenreader)

**Balabolka and clipboard readers (Windows freeware)**

- Balabolka is Windows-only freeware using installed (SAPI) voices, which work offline. Its workflow is manual copy/paste or clipboard. — [Audeus comparison (competitor blog)](https://www.audeus.com/product-reviews/balabolka-vs-elevenreader)
- Read4Me TTS Clipboard Reader reads clipboard contents with a SAPI5 voice when a hotkey is pressed. — [SourceForge read4mecbr](https://sourceforge.net/projects/read4mecbr)
- VOVSOFT Clipboard Reader reads the clipboard via a button and has a "Read Automatically" option. — [MajorGeeks](https://www.majorgeeks.com/files/details/vovsoft_clipboard_reader.html)

**TextAloud**

- A paid Windows TTS app recommended in an MS Q&A thread as having more natural voices. — [Microsoft Q&A](https://learn.microsoft.com/en-us/answers/a/2428002)

**Sotto**

- Listed on Product Hunt as "Local read-aloud for selected text on macOS" (not investigated further). — [Product Hunt Sotto](https://www.producthunt.com/p/sotto-7/sotto-3fb008d4-a845-4f83-9a4f-f5d1a9b03474)

### Inferences

- Speechify is the closest commercial analogue to the user's planned tool (local STT plus TTS, system-wide, on Windows), but it is a subscription product.
- Freeware Windows readers are stuck with SAPI voices unless paired with NaturalVoiceSAPIAdapter or a neural SAPI engine.

### Gaps

- I did not verify current pricing for Speechify, NaturalReader, Voice Dream or TTSReader.
- Not researched: Voice Dream (now iOS/macOS, subscription), TTSReader (web), or whether NaturalReader's current desktop version has offline neural voices.
- Speechify's Windows mechanism for reading selected text (vs OCR) was not described on its pages.

## Open-source / hobbyist system-wide read-aloud with local neural TTS (GitHub catalog)

### Takeaway

2025–2026 produced a wave of small "select, hotkey, Kokoro/Piper speaks" apps. Most are low-star solo projects. The notable exceptions:

- **Parrot** (Handy fork, Kokoro, Rust/Tauri, cross-platform, 187 stars)
- **CopySpeak** (Tauri, 16 engines, 23 stars)
- **Speech Note** (Linux only, STT+TTS, 1.7k stars)

None of these combine mature system-wide STT and TTS on Windows. The popular STT apps (Handy, 41k stars; OpenWhispr, 12.5k stars) are dictation-only.

### Cited Findings

**Windows / cross-platform desktop readers**

| Project                                                 | Stars / last push | Stack                                                                            | OS                                                 | Engines                                                                                                                                                                                                                     | Capture                                               | Notes                                                                                                                                                                                                                                                            |
| ------------------------------------------------------- | ----------------- | -------------------------------------------------------------------------------- | -------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Parrot** (rishiskhare/parrot)                         | 187 / 2026-11-21  | Tauri 2, Rust backend, React/TS UI, rodio + cpal audio, MIT                      | macOS, Windows, Linux (X11/Wayland notes)          | Kokoro-82M (~115 MB, 54 voices / 9 languages) via vendored `tts-rs` crate; CPU-only, no GPU mentioned                                                                                                                       | Mechanism not documented                              | Fork of Handy (cjpais) reusing its Tauri architecture/audio pipeline. Hotkeys: Ctrl+Space speak (Option+Space mac), Alt+P pause/resume. Streams audio before full synthesis; "fast first response" option; configurable playback speed; Linux SIGUSR1/2 toggles. |
| **CopySpeak** (ilyaizen/CopySpeak; API name CopySpeech) | 23 / 2026-11-25   | Rust + Tauri 2, Svelte 5                                                         | Windows, macOS (Intel build), Linux                | 16 engines. Local: Kale (Windows default, English), tiny-voca, Kokoro, Piper, Kitten, Qwen3-TTS, Pocket. Cloud: Edge-TTS, OpenAI, ElevenLabs, Cartesia, Fish Audio, xAI, Mistral, Gemini, Azure. Plus any CLI/HTTP endpoint | "Double-copy" (copy the same text twice within 1.5 s) | Local engines start after the "first audio window" (streaming). Windows-only volume ducking of other apps. Wayland blocks global hotkeys. Browser companion extension.                                                                                           |
| **AlienVox** (mameen/AlienVox)                          | 2 / 2026-11-07    | Python 3.11, PySide6, pynput hotkeys, pywin32, PyTorch/transformers, PyInstaller | Windows 10/11 (SAPI); ML engines also on mac/Linux | SAPI5, MS Speech Platform, Kokoro-82M, Piper, Dia, VibeVoice (+ Chatterbox, F5-TTS, OuteTTS; Qwen3-TTS under evaluation); GPU used for Kokoro, Chatterbox, etc.                                                             | `capture.py`: "WM_COPY → clipboard fallback"          | Positioned as a replacement for Windows Speak Selection. Global hotkey Ctrl+Esc. Rate/pitch/volume sliders. Includes an MCP server and a Claude Code skill. An earlier Rust/Tauri prototype is deprecated.                                                       |
| **TinyReadAloud** (dorofino/TinyReadAloud)              | 5 / 2026-03-12    | Python, Kokoro ONNX with GPU acceleration                                        | Windows tray                                       | Kokoro                                                                                                                                                                                                                      | Not documented                                        | "Select text, press Ctrl+Alt+R, hear it"; press again to stop; speed settings; auto-language detection; also bundles dictation and grammar features.                                                                                                             |
| **Piper-Tray** (jame25/Piper-Tray)                      | 33 / 2025-11-16   | C#                                                                               | Windows tray                                       | Piper                                                                                                                                                                                                                       | Not documented                                        | Lightweight tray utility.                                                                                                                                                                                                                                        |

Sources: [Parrot](https://github.com/rishiskhare/parrot); [CopySpeak](https://github.com/ilyaizen/CopySpeak); [AlienVox](https://github.com/mameen/AlienVox); [TinyReadAloud](https://gh.r-mj.com/dorofino/TinyReadAloud); [Piper-Tray](https://github.com/jame25/Piper-Tray)

**macOS**

- **KokoroTTS** (kjyv): Swift, 36 stars. — [GitHub](https://github.com/kjyv/KokoroTTS/wiki)
- **hibiki** (RobertTLange): "agent-first" TTS menu bar app and CLI, 3 stars. A fork, jsap7/hibiki, adds a floating Speak button for any app. — [GitHub](https://github.com/jsap7/hibiki)
- **Orator**: 0 stars, hotkey-driven, macOS. — [GitHub](https://github.com/Jerry38no89/Orator)
- **aloud-tts**: Kokoro via MLX, fully offline. — [PyPI](https://pypi.org/project/aloud-tts/)

**Linux**

- **Speech Note / dsnote** (mkiol): C++/Qt, 1,726 stars, pushed 2026-12-02.
  - STT engines: Vosk, whisper.cpp (incl. Parakeet), Faster Whisper, april-asr, Qwen3-ASR, Coqui STT.
  - TTS engines: Piper, Kokoro, Coqui, Mimic 3, RHVoice, espeak-ng, WhisperSpeech, Parler-TTS, F5-TTS, Qwen3-TTS, and others.
  - CUDA/ROCm come via Flatpak add-ons (NVIDIA add-on is ~4.3 GiB).
  - Global shortcuts exist; on Wayland they require the GlobalShortcuts portal.
  - CLI actions include `start-reading-text --text`. Selection/clipboard reading is not documented.
  - No Windows build.

  — [GitHub dsnote](https://github.com/mkiol/dsnote)

- **Pied** (Elleo): Flutter/Dart, GPL-3, 308 stars, active 2026-12-02. It installs and configures Piper for speech-dispatcher and manages voice downloads. Ships as Snap and Flatpak. — [GitHub Pied](https://github.com/Elleo/pied)
- **PiperRead** (RonanDavalan): Python, 4 stars. Reads mouse-selected or clipboard text on Wayland and X11 via `read.sh`. — [PiperRead](https://github.qingwei-s.workers.dev/RonanDavalan/PiperRead)
- **Lexaloud**: hotkey-triggered local reader. Install dependencies include wl-clipboard and xclip. — [PyPI lexaloud](https://pypi.org/project/lexaloud/)
- **mintPiper** (evuraan): 39 stars, last push 2024. — [GitHub](https://github.com/evuraan/mintPiper)
- **piper-speak**: AUR package. — [AUR](https://aur.archlinux.org/packages/piper-speak)
- A Snap "vibesupertonic" reads selected text aloud in a natural voice that runs locally. — [Snapcraft](https://snapcraft.io/install/vibesupertonic/debian)
- **vim-piper**: 32 stars. — [GitHub](https://github.com/wolandark/vim-piper)

**Engines and servers underpinning these tools**

- **Piper:**
  - rhasspy/piper (11,341 stars, last push 2025-08) is archived/moved.
  - The successor is OHF-Voice/piper1-gpl (6,499 stars, active 2026-12-01).

  — [rhasspy/piper](https://github.com/rhasspy/piper); [piper1-gpl](https://github.com/OHF-Voice/piper1-gpl)

- **Kokoro-FastAPI** (remsky): 5,752 stars, active 2026-12-01. An OpenAI-compatible Kokoro-82M server for CPU or NVIDIA/AMD GPU, with websockets, timestamps, SSML and a read-along web UI. It is the common backend for hotkey scripts and browser extensions. — [GitHub](https://github.com/remsky/Kokoro-FastAPI)
- **nazdridoy/kokoro-tts**: CLI, 2,061 stars, supports EPUB/PDF input and voice blending. — [GitHub](https://github.com/nazdridoy/kokoro-tts)
- **PierrunoYT/Kokoro-TTS-Local**: 376 stars. — [GitHub](https://github.com/PierrunoYT/Kokoro-TTS-Local)

**Browser and plug-in level readers**

- **Read Aloud extension** (Read-Aloud/read-aloud): 1,800 stars, active 2026-11. An issue (#375) discusses Piper. — [GitHub](https://github.com/Read-Aloud/read-aloud); [issue 375](https://github.com/ken107/read-aloud/issues/375)
- **Kokoro Web / Kokoro Reader** (Firefox): need a local Kokoro server or binary. — [Kokoro Reader AMO](https://addons.mozilla.org/firefox/addon/kokoro-reader/)
- **Kokoro TTS Sender** (Chrome). — [Chrome store](https://chromewebstore.google.com/detail/kokoro-tts-sender/befhghjhbjpjnbamdginljoiaafoclmf)
- **voicedock** (n8watkins): Chrome extension that uses browser TTS or a local Piper server. — [GitHub](https://github.com/n8watkins/piper-tts)
- **Zotero-TTS** and the **Obsidian "Local TTS Reader"** plugin. — [Zotero forum](https://forums.zotero.org/discussion/133382/); [Obsidian](https://www.obsidianstats.com/plugins/local-tts-reader)

**STT-only apps (relevant as a base for STT+TTS)**

- **Handy** (cjpais): Rust/Tauri, 41,168 stars, offline STT. — [GitHub](https://github.com/cjpais/Handy)
- **OpenWhispr**: JS/Electron, 12,546 stars. Dictation with local Parakeet/Whisper or cloud BYOK. — [GitHub](https://github.com/OpenWhispr/openwhispr)
- Parrot shows that the Handy codebase can be repurposed for TTS. — [Parrot](https://github.com/rishiskhare/parrot)

### Inferences

- There is clear whitespace for a polished, GPU-accelerated Windows app that does both local STT (Handy/OpenWhispr-style) and local TTS (Parrot/AlienVox-style) in one tray app.
  - Speechify is the only product found that bundles both, and it is commercial.
  - Speech Note bundles both but is Linux-only.
- A Handy fork (Tauri/Rust) is a proven starting point; Parrot did exactly this for TTS.
- Kokoro-82M is the de facto engine choice in 2026 hobby tools, with Piper as the lighter fallback. Newer engines (Kitten, Pocket, Qwen3-TTS, VibeVoice, Chatterbox) appear as options in CopySpeak, AlienVox and Speech Note.

### Gaps

- I couldn't confirm star counts for TinyReadAloud mirrors vs origin. The gh API returned 5 stars for dorofino/TinyReadAloud.
- Lexaloud's GitHub repo was not located.
- Parrot's text-capture method is undocumented in its README; the Handy lineage suggests clipboard/enigo-style simulated input, but this is unverified.
- I didn't search for other combined STT+TTS Windows apps beyond these (e.g., VoiceInk is macOS STT only; not verified).

## Mechanisms: text capture, streaming, interruption, speed, chunking

### Takeaway

Hobby tools almost universally get text through the clipboard: a simulated copy (Ctrl+C or WM_COPY) followed by a clipboard read, "double-copy" triggers, or reading the clipboard directly. Linux tools read the X11/Wayland PRIMARY selection via xclip or wl-paste. Low latency comes from streaming the first audio chunk before full synthesis, plus fast/smaller voice variants and an out-of-process engine.

### Cited Findings

- AlienVox captures selected text via "WM_COPY → clipboard fallback" (sends a copy message to the focused window, else falls back to the clipboard). — [AlienVox](https://github.com/mameen/AlienVox)
- CopySpeak avoids hotkeys entirely with "double-copy" (copy the same text twice within 1.5 s). It notes Wayland blocks global hotkeys. — [CopySpeak](https://github.com/ilyaizen/CopySpeak)
- Read4Me reads the clipboard on hotkey. — [SourceForge](https://sourceforge.net/projects/read4mecbr)
- The classic Linux pattern is `xclip -o` (PRIMARY selection, no copy needed) piped to a TTS command bound to a keyboard shortcut. — [DEV: Read selected text out loud on Ubuntu](https://dev.to/tylerlwsmith/read-selected-text-out-loud-on-ubuntu-linux-45lj); [gist](https://gist.github.com/c3rb3ru5d3d53c/9840c38fe8defde55a551746f3d628af)
- Lexaloud depends on wl-clipboard and xclip, covering Wayland and X11. — [PyPI lexaloud](https://pypi.org/project/lexaloud/)
- Reed supports wl-paste, xclip or xsel. — [Reed](https://github.404890603.workers.dev/AzisK/Reed)
- The Arch wiki shows a Piper stdin-to-player pipeline and notes `pw-play` needs `-` to read stdin. — [Arch Wiki](https://wiki.archlinux.org/title/Speech_dispatcher)
- Speech Note inserts text into the focused window: X11 works directly, and Wayland needs the ydotool daemon. — [dsnote](https://github.com/mkiol/dsnote)
- Parrot recommends xdotool, wtype or dotool on Linux. — [Parrot](https://github.com/rishiskhare/parrot)
- macOS Spoken Content captures selection at the OS level (the Accessibility layer) via Option-Esc. — [Apple Support](https://support.apple.com/guide/mac-help/mh27448)
- Speechify Windows offers OCR capture from screen as another route. — [Speechify news](https://speechify.com/news/speechify-windows-app-on-device-voice-ai/)

**Streaming, latency, stop and speed**

- **Parrot:**
  - Streaming playback starts before the full text is synthesized.
  - A "fast first response" option exists.
  - Pause/resume is on Alt+P.
  - Playback speed is configurable.

  — [Parrot](https://github.com/rishiskhare/parrot)

- **CopySpeak:** local engines start after the "first audio window." — [CopySpeak](https://github.com/ilyaizen/CopySpeak)
- **TinyReadAloud:** pressing the hotkey again stops playback, and there are speed settings. — [TinyReadAloud](https://gh.r-mj.com/dorofino/TinyReadAloud)
- **sonata-nvda:** latency is handled by moving synthesis to a separate process (gRPC) and offering "fast" Piper voice variants. — [sonata-nvda releases](https://github.com/mush42/piper-nvda/releases/)
- **Kokoro-FastAPI:** offers websockets/streaming and word timestamps, useful for read-along highlighting. — [Kokoro-FastAPI](https://github.com/remsky/Kokoro-FastAPI)

### Inferences

- On Windows, the robust approach mirrors the common pattern:
  1. Save the clipboard.
  2. Send Ctrl+C (or WM_COPY).
  3. Wait for the clipboard sequence number to change.
  4. Read the text.
  5. Restore the clipboard.

  UI Automation TextPattern (GetSelection) is a cleaner, non-clobbering option where supported (Edge/Chromium, Office, WinUI apps), but app coverage is uneven. These two points are my synthesis; I found no project README citing UIA TextPattern use.

- Sentence-level chunking plus playing the first chunk while synthesizing the next is the standard way to get sub-second first audio. On an RTX 5070, Kokoro's GPU synthesis is far faster than real time, so first-sentence latency dominates.

### Gaps

- I found no sourced documentation of any read-aloud tool using UIA TextPattern or the macOS AXSelectedText attribute directly. This should be verified in code (e.g., NVDA/Narrator do use UIA).
- I found no sources on clipboard-restore behavior in these tools.
- I found no benchmark data on end-to-end latency for these apps.

## Gaps & user complaints (robotic voices, cloud dependency, subscriptions, latency)

### Takeaway

The recurring pain points, explicitly addressed by the projects' own positioning:

- Built-in SAPI voices sound robotic.
- The good Microsoft voices are locked to Narrator/Edge.
- Commercial apps (Speechify, ElevenReader) are cloud or subscription based.
- Linux neural integration is fiddly.
- Neural voices can be slower or heavier than formant synths for screen-reader use.

### Cited Findings

- The NaturalVoiceSAPIAdapter project exists because Microsoft "has not allowed third-party apps" to use the Narrator/Edge natural voices. It "could stop working at any time." — [NaturalVoiceSAPIAdapter](https://github.com/gexgd0419/NaturalVoiceSAPIAdapter)
- An MS Q&A user asking for better voices outside Edge was pointed to the paid TextAloud. Edge's good voices are cloud-only. — [Microsoft Q&A](https://learn.microsoft.com/en-us/answers/a/2428002)
- A Windows 11 forum thread asks for "the best AI voice generator that works well in Windows 11." The user reports Narrator voices can't be used as Word read-aloud speakers. — [Tech Community](https://techcommunity.microsoft.com/discussions/windows11/pls-suggest-the-best-ai-voice-generator-that-works-well-in-windows-11/4511526)
- Local projects market against the cloud: Parrot says "Your text never leaves your machine," and the voicedock extension says "No cloud APIs, no subscriptions." — [Parrot](https://github.com/rishiskhare/parrot); [voicedock](https://github.com/n8watkins/piper-tts)
- Speechify's free tier is limited (slower speeds, fewer voices, voice typing requires Premium). — [DEV pricing 2026](https://dev.to/techsifted/speechify-pricing-2026-free-vs-premium-vs-unlimited-what-you-actually-get-4hel)
- ElevenReader is reported as more dependent on its online ecosystem. This comes from a competitor blog, so it is biased. — [Yaps blog](https://www.yaps.ai/da/blog/elevenreader-alternative)
- Linux: Orca+Piper is slower in terminals and resource-heavy. Setup pitfalls include manual module configuration and service restarts. — [Raspberry Pi magazine](https://magazine.raspberrypi.com/articles/transcription-and-speech-synthesis); [Manjaro forum](https://forum.manjaro.org/t/text-to-speech-modules-piper-tts-not-recognized/189665)
- Sonata voices give a "can't find voices" error (NVDA users, Nov 2025). — [nvda-users](https://groups.google.com/a/nvaccess.org/g/nvda-users/c/IH6BbJD9bGs)
- Wayland blocks global hotkeys, which forces workarounds like double-copy or the GlobalShortcuts portal. — [CopySpeak](https://github.com/ilyaizen/CopySpeak); [dsnote](https://github.com/mkiol/dsnote)
- macOS: voice selection resets after OS updates. — [Apple Community](https://discussions.apple.com/thread/253051899)

### Inferences

- Opportunities for the user's planned Windows tool:
  - Fully local, GPU-backed (RTX 5070) Kokoro or newer engines.
  - Combined STT+TTS in one tray app.
  - Robust selection capture with clipboard restore.
  - Instant stop/skip hotkeys.
  - Sentence streaming.
  - Speed control.
- These address exactly the complaints above, and no open-source Windows app currently delivers all of them in a mature form; the existing ones have few stars and solo maintainers.

### Gaps

- I did not obtain direct Reddit (r/LocalLLaMA, r/Blind, r/accessibility) or Hacker News threads. Search results surfaced GitHub/PyPI instead, so first-hand user complaint quotes from those communities are missing.
- I found no quantitative survey data on user preferences.
