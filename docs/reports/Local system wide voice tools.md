# Local dictation is solved; local read-aloud isn't

Fully local, system-wide dictation on Windows already exists and works well, but nobody has shipped a polished tool that combines local dictation with local "read the selected text aloud" on Windows. On the dictation side, about a dozen open-source apps converge on the same design: a global push-to-talk hotkey, Silero VAD, NVIDIA's Parakeet TDT 0.6B v3 or Whisper running locally, and clipboard-plus-Ctrl+V insertion. **Handy** (MIT, Rust/Tauri, ~41k GitHub stars) leads, followed by OpenWhispr, Hex, Amical and Murmure. Funded commercial players such as Wispr Flow ($2B valuation), Aqua and Willow are cloud-only. Microsoft's own on-device dictation cleanup works only on Copilot+ NPUs and only in English, so a typical RTX laptop or desktop gets no polished local option from the OS. On the read-aloud side, the field is a scatter of small solo projects: Parrot (a Handy fork running Kokoro), CopySpeak, AlienVox and TinyReadAloud. The only products that bundle both directions are Speechify (commercial, subscription) and Speech Note (Linux-only). For an RTX 5070 with 8 GB (laptop) or 12 GB (desktop), the models are not the hard part. Parakeet v3 handles English and Spanish dictation in tens of milliseconds and about 2 GB of VRAM. Kokoro-82M (English) and Qwen3-TTS (Spanish, cloning) cover reading aloud. The hard engineering is Windows plumbing (hotkey hooks, clipboard races, UIPI, focus) and Blackwell/sm_120 driver and toolkit pitfalls. The clearest opening for a new tool is one tray app on Windows that does GPU-accelerated local STT and TTS together, with careful insertion and capture.

## A dozen open-source apps already dictate locally into any Windows field

The open-source dictation space grew fast in 2025-2026, and Windows is well covered. **Handy**, by Chris Pais (`cjpais`), is the reference implementation. It has **41,168 stars** and added 4,333 of them in the 30 days before Dec 2, 2026. It runs on Windows, macOS and Linux, installs via winget, offers hold-to-talk and toggle modes, and runs Whisper (GGML) or Parakeet V3 with Silero VAD ([Handy](https://github.com/cjpais/Handy); [awesome-voice-typing](https://github.com/primaprashant/awesome-voice-typing)). Its January 2026 Hacker News launch drew 247 points ([HN 46628397](https://news.ycombinator.com/item?id=46628397)). **OpenWhispr** (12.5k stars, Electron) adds a lot on top of dictation: CUDA and Vulkan GPU paths, a local llama.cpp model for cleanup, a hotkey that edits highlighted text by voice, and meeting transcription. Local transcription is free and unlimited, with a freemium cloud tier alongside ([OpenWhispr](https://github.com/OpenWhispr/openwhispr)). Several others have real Windows builds:

- **Hex**: Rust, 9.4k stars, x64 and ARM64 installers, Parakeet by default ([Hex](https://github.com/anomalyco/hex)).
- **Amical**: Electron with a **C#/.NET native helper on Windows**, using whisper.cpp over Vulkan ([Amical](https://github.com/amicalhq/amical)).
- **Murmure**: winget, a SignPath-signed binary, Parakeet ([Murmure](https://github.com/Kieirra/murmure)).
- **Voicetypr**: isolates its Vulkan GPU code in a crash-safe sidecar process ([Voicetypr](https://github.com/ideaplexa/voicetypr)).
- **SpeakoFlow**: a 69-model catalog and local llama.cpp cleanup ([SpeakoFlow](https://github.com/AbhishekBarali/SpeakoFlow)).

Whispering, which had the category's biggest HN launch (591 points), is a Tauri app that now lives in the Epicenter monorepo ([Whispering](https://github.com/EpicenterHQ/epicenter/tree/main/apps/whispering)).

| App        | Stars (Dec 2026) | Stack                | Windows GPU path             | Default/notable models                   | License            |
| ---------- | ---------------- | -------------------- | ---------------------------- | ---------------------------------------- | ------------------ |
| Handy      | 41,168           | Rust + Tauri         | Vulkan (ggml)                | Parakeet V3, Whisper                     | MIT                |
| OpenWhispr | 12,546           | Electron + C helpers | CUDA, Vulkan                 | Parakeet (sherpa-onnx), Whisper          | MIT                |
| Hex        | 9,430            | Rust                 | — (x64 + ARM64 builds)       | Parakeet Unified EN, Parakeet v3         | MIT                |
| Whispering | 4,853 (monorepo) | Tauri + Svelte       | ONNX Runtime                 | Parakeet                                 | AGPL-3.0           |
| Amical     | 1,669            | Electron + C# helper | Vulkan                       | Whisper, Parakeet                        | MIT                |
| Murmure    | 1,178            | Tauri                | —                            | Parakeet TDT v3 (int8 ONNX)              | AGPL-3.0           |
| Voicetypr  | 749              | Tauri v2             | Vulkan sidecar, CPU fallback | Whisper                                  | AGPL (paid binary) |
| SpeakoFlow | 413              | Rust + Tauri 2       | —                            | Parakeet + 68 others; Kokoro TTS replies | MIT                |

Sources: the repos linked above.

The audience splits by platform. The polished Mac-only tools (VoiceInk, FluidVoice, Ghost Pepper, OpenSuperWhisper) are useful as design references but cannot run on Windows. FluidVoice has only a Windows beta ([FluidVoice](https://github.com/altic-dev/FluidVoice)). Linux tools target Wayland users: Voxtype, hyprwhspr and nerd-dictation ([Voxtype](https://github.com/peteonrails/voxtype); [nerd-dictation](https://github.com/ideasman42/nerd-dictation)). The older Python tools for Windows are WhisperWriter, Whisper Key, VoiceFlow and Whisper Local. WhisperWriter has been **dormant since Aug 2024** and documents CUDA/cuDNN version pinning headaches ([WhisperWriter](https://github.com/savbell/whisper-writer)).

The commercial market looks very different. **Wispr Flow** raised $280M at a **$2B valuation** in Aug 2026. It is cloud-only on Mac, Windows, iOS and Android and charges about $12/month ([TechCrunch](https://techcrunch.com/2026/08/17/wispr-raises-280m-at-2b-valuation-as-it-looks-beyond-dictation/); [Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026)). Aqua Voice, Willow and Typeless are cloud-first at similar prices. Local processing on Windows comes only from smaller vendors. Superwhisper (Windows since Dec 2025) offers free local Whisper, but its Windows build reportedly lags the Mac version ([AlternativeTo](https://alternativeto.net/news/2025/12/ai-powered-transcription-tool-superwhisper-has-officially-launched-a-windows-version); [Spokenly blog](https://spokenly.app/blog/superwhisper-for-windows)). Spokenly and Voibe also offer local modes ([Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026)). Wispr's Windows client draws complaints about ~800 MB idle RAM and app freezes, though these come mostly from competitor blogs ([Letterly](https://letterly.app/blog/wispr-flow-review/); [MetaWhisp](https://metawhisp.com/blog/wispr-flow-review/)).

The OS itself fills little of this gap. **Win+H Voice Typing needs online speech recognition** ([Microsoft privacy doc](https://support.microsoft.com/windows/speech-voice-activation-inking-typing-and-privacy-149e0e60-7c93-dedd-a0d8-5731b71a4fef)). Voice Access "Fluid dictation" adds on-device grammar and filler cleanup via Phi Silica, but only on Copilot+ PCs and only in English locales ([Microsoft Support](https://support.microsoft.com/en-US/accessibility/windows/voice-access/fluid-dictation)). An RTX 5070 machine that isn't Copilot+-certified, dictating in Spanish, gets nothing local from Microsoft.

## The shared blueprint: hook, VAD, Parakeet, paste

The leading tools have independently arrived at nearly the same architecture. Their source code shows where the hard problems are.

### Hotkeys moved from RegisterHotKey to low-level hooks

Tauri's stock global-shortcut plugin uses `RegisterHotKey`. That API reports only key-down, so the plugin detects release by polling `GetAsyncKeyState` every 50 ms ([global-hotkey](https://github.com/tauri-apps/global-hotkey/blob/dev/src/platform_impl/windows/mod.rs)). Push-to-talk needs reliable key-up and modifier-only chords, so the mature tools switched to `WH_KEYBOARD_LL` hooks. Handy uses its own `handy-keys` crate, which supports hotkey blocking, modifier-only chords and mouse-button triggers ([handy-keys](https://github.com/handy-computer/handy-keys)). OpenWhispr runs its hook in a **separate native C process** that prints `KEY_DOWN`/`KEY_UP` to stdout, because Electron's JS thread can't meet the hook's latency budget ([OpenWhispr key listener](https://github.com/OpenWhispr/openwhispr/blob/main/resources/windows-key-listener.c)).

That budget is the main hazard. Windows **silently removes an LL hook** whose callback exceeds `LowLevelHooksTimeout` (at most 1 s since Windows 10 1709), and the app gets no notification ([Microsoft docs](https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc)). handy-keys therefore re-installs its hooks after suspend/resume. It also injects an AutoHotkey-style "mask key" so that a swallowed Win or Alt hotkey doesn't open the Start menu ([handy-keys listener](https://github.com/handy-computer/handy-keys/blob/main/src/platform/windows/listener.rs)). OpenWhispr handles AltGr layouts, where Windows sends a synthetic Left Ctrl before each Right Alt ([OpenWhispr](https://github.com/OpenWhispr/openwhispr/blob/main/resources/windows-key-listener.c)).

### Text insertion is the hardest problem, and everyone uses the clipboard

Every surveyed open-source tool defaults to **clipboard + simulated Ctrl+V**. None uses UIA `ValuePattern.SetValue` or a TSF text service. Clipboard paste handles accents, emoji and every keyboard layout in one atomic action. Character-by-character `KEYEVENTF_UNICODE` typing "can drop capitals and accented characters" on non-US layouts, per Handy, and that matters for Spanish ([Handy](https://github.com/cjpais/Handy)).

The tools differ in how they handle the clipboard afterwards. Handy's original fixed-delay restore sometimes pasted the _previous_ clipboard contents under load (issue #502). Its "Reliable Paste" mode now uses **delayed rendering**: it publishes `CF_UNICODETEXT` with a NULL handle and treats the resulting `WM_RENDERFORMAT` message as a read receipt. It restores the snapshot only if `GetClipboardSequenceNumber` hasn't changed, and it tags the transient data so Win+V history and cloud clipboard skip it ([Handy paste_tx](https://github.com/cjpais/Handy/blob/main/src-tauri/src/paste_tx/windows.rs)). Whispering takes the opposite approach and **never restores** the clipboard, accepting that "a paste that does not land costs the person one ⌘V" ([Whispering paste.rs](https://github.com/EpicenterHQ/epicenter/blob/main/apps/whispering/src-tauri/src/paste.rs)). OpenWhispr's native paste helper does three extra things ([OpenWhispr fast-paste](https://github.com/OpenWhispr/openwhispr/blob/main/resources/windows-fast-paste.c)):

- It detects terminals by window class or executable name and sends Ctrl+Shift+V to them.
- It releases modifiers the user is still holding before injecting.
- It captures the target window at record start and re-activates it before pasting.

Some failures remain unsolved everywhere. `SendInput` is subject to UIPI, so it can't reach elevated windows, and it fails silently ([SendInput docs](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput)). Handy says outright that it can't paste into admin apps ([Handy](https://github.com/cjpais/Handy)). The only sanctioned bypass is a **signed `uiAccess="true"` binary installed under Program Files** ([UIA security overview](https://learn.microsoft.com/windows/win32/winauto/uiauto-securityoverview)). Citrix and VDI sessions block clipboard paste entirely, which pushed one user to build a character-typing alternative ([HN 46628397](https://news.ycombinator.com/item?id=46628397)).

### Audio, overlay, process isolation and packaging

The Rust apps capture audio with `cpal` (WASAPI), trim silence with Silero VAD, and play audio with `rodio` ([Handy device.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/audio_toolkit/audio/device.rs)). The recording overlay must never take focus, or the paste lands in the wrong window. Handy creates it as non-focusable and always-on-top, and re-asserts `HWND_TOPMOST` with `SWP_NOACTIVATE` ([Handy overlay.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/overlay.rs)).

Handy's most transferable idea is its **engine supervisor**. All native inference runs in a child process, so "a GPU driver fault, GGML_ASSERT abort, or hang then kills only the worker," which is then retried on CPU ([Handy engine_supervisor](https://github.com/cjpais/Handy/blob/main/src-tauri/src/engine_supervisor/mod.rs)). The supervisor also unloads idle models on a configurable timeout, which frees VRAM for games ([Handy settings.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/settings.rs)).

For packaging, Tauri dominates new apps (Handy, Whispering, Murmure, Voicetypr, SpeakoFlow, Parrot), with Electron second. On Windows x64, Handy ships a **Vulkan ggml backend rather than CUDA**, which avoids bundling CUDA DLLs ([Handy Cargo.toml](https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml)). I found no project using DirectML.

The pain points users report match these hard spots:

- Clipboard races, admin windows and modifier keys still held from the hotkey.
- Lost first words and 1-2 s start delays, worse with Bluetooth microphones.
- Custom-word lists that are really just text replacement.
- Whisper hallucinating "Thank you for watching" on silence.
- No streaming of text to the cursor while speaking.

Sources: [HN 46628397](https://news.ycombinator.com/item?id=46628397); [Murmure](https://github.com/Kieirra/murmure); [OpenWhispr #1458](https://github.com/OpenWhispr/openwhispr/issues/1458).

## Read-aloud on Windows is a scatter of solo projects

The TTS half of the problem looks much weaker. The best offline voices on Windows, Narrator's natural and HD voices, are locked to Microsoft surfaces. The only bridge to other apps is **NaturalVoiceSAPIAdapter**, which its own author calls "more like a hack than a proper solution" because it relies on keys extracted from system files ([NaturalVoiceSAPIAdapter](https://github.com/gexgd0419/NaturalVoiceSAPIAdapter)). Windows also has no lightweight "speak selection" hotkey like macOS's Option-Esc ([Apple Support](https://support.apple.com/guide/mac-help/mh27448)). Users are left with Narrator, a full screen reader, or Edge's cloud-backed Read Aloud ([Microsoft Q&A](https://learn.microsoft.com/en-us/answers/a/2428002)).

The open-source local readers are all small:

| Project       | Stars | Stack                       | Engine                                    | Text capture                                                  |
| ------------- | ----- | --------------------------- | ----------------------------------------- | ------------------------------------------------------------- |
| Parrot        | 187   | Tauri 2 / Rust (Handy fork) | Kokoro-82M, CPU                           | Ctrl+C sentinel probe on Windows/Linux; AX selection on macOS |
| CopySpeak     | 23    | Tauri 2 / Svelte            | 16 engines incl. Kokoro, Piper, Qwen3-TTS | "Double-copy" within 1.5 s                                    |
| AlienVox      | 2     | Python / PySide6            | SAPI, Kokoro, Piper, Chatterbox, more     | WM_COPY, then clipboard fallback                              |
| TinyReadAloud | 5     | Python                      | Kokoro ONNX on GPU                        | Ctrl+Alt+R (mechanism undocumented)                           |
| Piper-Tray    | 33    | C#                          | Piper                                     | Clipboard                                                     |

Sources: [Parrot](https://github.com/rishiskhare/parrot); [CopySpeak](https://github.com/ilyaizen/CopySpeak); [AlienVox](https://github.com/mameen/AlienVox); [TinyReadAloud](https://gh.r-mj.com/dorofino/TinyReadAloud); [Piper-Tray](https://github.com/jame25/Piper-Tray).

**Parrot** is the most instructive. It shows the Handy codebase can be repurposed for TTS. On Windows it captures the selection by writing a unique sentinel to the clipboard, sending Ctrl+C, waiting 120 ms, reading the clipboard, and restoring it. If the sentinel is still there, nothing was selected ([Parrot actions.rs](https://github.com/rishiskhare/parrot/blob/main/src-tauri/src/actions.rs)). It releases Shift, Alt and Win before injecting the copy, because otherwise "Ctrl+Shift+P leaves Shift held, turning the injected Ctrl+C into Ctrl+Shift+C (which opens Windows Terminal)." It deliberately leaves Ctrl alone ([Parrot input.rs](https://github.com/rishiskhare/parrot/blob/main/src-tauri/src/input.rs)). Playback streams by text chunk with request IDs, so stale chunks are dropped. Chunks are joined with 10 ms crossfades, a "shorten first chunk" option reduces time to first audio, and pressing the hotkey again stops playback ([Parrot tts.rs](https://github.com/rishiskhare/parrot/blob/main/src-tauri/src/managers/tts.rs)).

A cleaner capture path exists but no read-aloud tool uses it. UIA `IUIAutomationTextPattern::GetSelection` reads the selection without touching the clipboard ([Microsoft docs](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationtextpattern-getselection)). OpenWhispr already calls it in production to detect live selections and editable fields ([OpenWhispr text monitor](https://github.com/OpenWhispr/openwhispr/blob/main/resources/windows-text-monitor.c)), and Chromium on Windows has used native UIA by default since Chrome 138 ([Chrome for Developers](https://developer.chrome.com/blog/windows-uia-support-update)). Coverage is uneven, though. Electron apps keep Chromium's lazy accessibility tree, so the copy-probe remains the necessary universal fallback ([Chromium accessibility](https://www.chromium.org/developers/accessibility/windows-accessibility/)).

Very few products cover both directions. **Speechify** launched a native Windows app on Mar 31, 2026. It offers optional on-device TTS, VAD and STT, NPU acceleration with GPU fallback, dictation into any field, and OCR screen capture, all under a subscription ([TechCrunch](https://techcrunch.com/2026/03/31/speechifys-windows-app-uses-local-models-for-transcription-and-dictation/)). **Speech Note** combines Whisper/Parakeet STT with Piper, Kokoro, F5 and Qwen3-TTS, but runs only on Linux ([dsnote](https://github.com/mkiol/dsnote)). Among dictation apps, SpeakoFlow uses local Kokoro or Kitten voices only to speak assistant replies, and no major Windows dictation app advertises reading selected text aloud ([SpeakoFlow](https://github.com/AbhishekBarali/SpeakoFlow)).

## Parakeet v3 and Kokoro fit an 8 GB RTX 5070 with room to spare

### Speech-to-text: speed matters more than leaderboard rank

The top of the late-2026 Hugging Face Open ASR Leaderboard won't run on this hardware. It includes a 7-model ensemble at about 25 GB, NVIDIA Nemotron 3.5 Transcribe (34B MoE, with a quick start that targets an 80 GB GPU) and Salesforce SOV-Transcribe-1 (26.6B). The models that fit 8-12 GB sit within about 2 WER points of each other ([ThinkScribe leaderboard transcription, v1.17.0, Nov 2026](https://thinkscribe.ai/en/blog/open-speech-recognition-models-2026)). Leaderboard versions are not comparable: Parakeet v3 shows 6.34% on its 2025 card but 7.04% in the Nov 2026 snapshot. Always quote the snapshot date.

| Model                      | Eng. avg WER (Nov 2026) | Batched RTFx | Params | Spanish                | License     | Fit for dictation                           |
| -------------------------- | ----------------------- | ------------ | ------ | ---------------------- | ----------- | ------------------------------------------- |
| Parakeet TDT 0.6B v3       | 7.04                    | 6,322        | 0.6B   | Yes (FLEURS 3.45)      | CC-BY-4.0   | Best default: fast, auto-LID, punctuation   |
| Parakeet TDT 0.6B v2       | 6.93                    | 6,148        | 0.6B   | No                     | CC-BY-4.0   | English-only alternative                    |
| Nemotron 3.5 ASR Streaming | —                       | —            | 0.6B   | Yes (FLEURS 4.1-4.9)   | OpenMDW-1.1 | True streaming, 80 ms-1.12 s chunks         |
| Qwen3-ASR 1.7B             | 6.15                    | 836          | 1.7B   | Yes (52 langs)         | Apache-2.0  | Accuracy pick; streaming only via vLLM      |
| Granite Speech 5.0 2B      | 6.68                    | 548          | 2B     | Yes                    | Apache-2.0  | Keyword bias up to 2,000 terms              |
| Cohere Transcribe          | 6.72                    | 924          | 2B     | Yes, reportedly weaker | Apache-2.0  | Offline only; transcribes non-speech        |
| Whisper large-v3-turbo     | 8.75                    | 809          | 0.8B   | Yes (~99 langs)        | MIT         | Universal fallback; hallucinates on silence |

Sources: [ThinkScribe](https://thinkscribe.ai/en/blog/open-speech-recognition-models-2026); [Parakeet v3 card](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3); [Nemotron card](https://huggingface.co/nvidia/nemotron-3.5-asr-streaming-0.6b); [Qwen3-ASR](https://github.com/QwenLM/Qwen3-ASR); [Cohere blog](https://huggingface.co/blog/CohereLabs/cohere-transcribe-03-2026-release).

**For English-plus-Spanish push-to-talk, Parakeet TDT 0.6B v3 is the right default.** Its Spanish WER (FLEURS 3.45, MLS 4.39) is as good as its English. It detects the language per utterance, and transducer models are structurally resistant to Whisper's silence hallucinations ([Parakeet v3 card](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3); [OpenWhispr blog](https://openwhispr.com/blog/parakeet-vs-whisper-vs-nemotron)).

On an RTX 5090, parakeet.cpp ran Parakeet v2 at **451x real time in 2.0 GB of VRAM**, against 117x and 2.5 GB for Whisper turbo ([sovereign-asr-bench](https://huggingface.co/datasets/witcheer/sovereign-asr-bench)). That works out to about 67 ms for a 30-second utterance. An RTX 5070 has roughly a third to half of the 5090's compute, so expect it to stay under ~200 ms. This is my estimate; I found no measured RTX 5070 latency.

Some options matter less than they first appear:

- **True streaming** (Nemotron 3.5 ASR Streaming, Voxtral Realtime) helps only if you want live partial text while speaking. For push-to-talk, transcribing the whole clip on key-up gives full-context accuracy at similar perceived latency.
- **Voxtral Mini 4B Realtime** needs a GPU with at least 16 GB in BF16, which rules it out here ([Voxtral card](https://huggingface.co/mistralai/voxtral-mini-4b-realtime-2602)).
- **Moonshine v2** is English-only and Kyutai STT covers only English and French, so both fail the Spanish requirement ([arXiv 2602.12241](https://arxiv.org/abs/2602.12241)).
- **Spanglish within a sentence** is weakly supported by all of these models.

### Text-to-speech: Kokoro for English, Qwen3-TTS for Spanish

No open TTS model is near the proprietary frontier, which sits roughly 200-300 Elo higher on Artificial Analysis. **Kokoro-82M** stands out for its size: Elo 1060 with 82M parameters, Apache-2.0, 54 voices across 9 languages ([Artificial Analysis](https://artificialanalysis.ai/text-to-speech/leaderboard); [Kokoro VOICES.md](https://huggingface.co/hexgrad/Kokoro-82M/blob/main/VOICES.md)). Its English voices grade A to A-. Its three Spanish voices are ungraded, and the docs warn non-English support "may be absent or thin," so test them by ear before committing.

For Spanish quality, **Qwen3-TTS** (Jan 2026, Apache-2.0, 0.6B/1.7B) publishes a Spanish WER of 1.13 for the 1.7B model, close to ElevenLabs' 1.08, with higher speaker similarity (0.81 vs 0.62). It also offers 3-second voice cloning and claims ~97 ms first-packet streaming ([Qwen3-TTS README](https://raw.githubusercontent.com/QwenLM/Qwen3-TTS/HEAD/README.md); [arXiv 2601.15621](https://arxiv.org/html/2601.15621)). These are vendor numbers, and its Arena Elo may reflect the API product rather than the open weights.

Two other permissively licensed options:

- **Chatterbox Multilingual** (MIT, 23 languages, dedicated Latin American and Spain Spanish packs). It needs about 3.5 GB of VRAM, or 2.3 GB for English-only Turbo. The upstream repo was **archived in Aug 2026** and every output carries a watermark ([Chatterbox README](https://cdn.jsdelivr.net/gh/resemble-ai/chatterbox@master/README.md); [NVIDIA ACE card](https://docs.nvidia.com/ace-for-games/chatterbox-tts/nvigi-chatterbox-model-card.html)).
- **VibeVoice-Realtime-0.5B** (MIT, ~200-300 ms first audio). It matters mainly for speaking LLM output as it streams in ([VibeVoice card](https://huggingface.co/microsoft/VibeVoice-Realtime-0.5B)).

Several popular models are poor fits. Fish Audio S2 Pro, the highest-Elo open-weights model, needs ~24 GB and is non-commercial. XTTS-v2 is non-commercial, and F5-TTS weights are reportedly CC-BY-NC ([fish-speech](https://github.com/fishaudio/fish-speech); [ocdevel](https://ocdevel.com/blog/20250720-tts)). Licenses don't matter for personal use but do matter if you distribute.

**VRAM budget.** Parakeet (~2 GB) plus Kokoro (tiny; it can even run on CPU) fits easily on the 8 GB laptop, leaving room for Chatterbox Turbo or a small cleanup LLM. The 12 GB desktop can keep Qwen3-TTS 1.7B or Chatterbox Multilingual resident alongside Whisper turbo. I found no measured VRAM figures for Qwen3-TTS or for STT and TTS running together, so treat these budgets as estimates.

### Blackwell (sm_120) is mostly fixed, but stale binaries still break

CUDA 12.8 is the first toolkit with native Blackwell support, and PyTorch needs version 2.7 or later with cu128 wheels. Older torch ships no sm_120 kernels ([NVIDIA migration guide](https://forums.developer.nvidia.com/t/software-migration-guide-for-nvidia-blackwell-rtx-gpus-a-guide-to-cuda-12-8-pytorch-tensorrt-and-llama-cpp/321330); [PyTorch forum](https://discuss.pytorch.org/t/cuda-support-for-rtx-50x-on-windows/221309)). The specific known failures:

| Stack                        | RTX 50 issue                                                          | Status / workaround                                    |
| ---------------------------- | --------------------------------------------------------------------- | ------------------------------------------------------ |
| CTranslate2 / faster-whisper | int8 compute types fail with `CUBLAS_STATUS_NOT_SUPPORTED`            | Fixed Dec 2025 (PR #1937); on older builds use float16 |
| whisper.cpp CUDA (sm_120a)   | Flash attention + greedy decoding returns empty text                  | Open (Nov 2026); use `--no-flash-attn` or beam > 1     |
| Handy Vulkan on Windows      | BSODs reported on RTX 5090, 3070 Laptop, 1080                         | Closed as stale, unresolved; CPU mode avoids it        |
| Handy dual-GPU laptops       | Whisper silently runs on the iGPU (~40x slower)                       | Open                                                   |
| PyTorch TTS stacks           | Triton ptxas "sm_120 not defined"; xformers doesn't recognize CC 12.0 | Avoid FlashAttention/Triton/xformers on Windows        |

Sources: [CTranslate2 #1865](https://github.com/OpenNMT/CTranslate2/issues/1865); [OpenWhispr #3215](https://github.com/OpenWhispr/openwhispr/issues/3215); [Handy #1755](https://github.com/cjpais/Handy/issues/1755); [Handy #2358](https://github.com/cjpais/Handy/issues/2358); [PyTorch forum](https://discuss.pytorch.org/t/rtx-5070-ti-blackwell-pytorch-nightly-triton-still-getting-sm-120-is-not-defined-for-option-gpu-name-error/220460).

The dual-GPU bug matters directly for an RTX 5070 _laptop_. The practical Windows-native paths are:

- **STT:** sherpa-onnx (ONNX Runtime) for Parakeet and Nemotron, or whisper.cpp for Whisper.
- **TTS:** kokoro-onnx or sherpa-onnx Kokoro, with PyTorch ≥2.7 cu128 for Qwen3-TTS (skipping FlashAttention, which its README marks optional).

NeMo officially supports only Linux, and vLLM is Linux-first, so both mean WSL2 ([Parakeet v3 card](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3); [Qwen3-ASR](https://github.com/QwenLM/Qwen3-ASR)). I found no source confirming sm_120 kernels in onnxruntime-gpu releases, so test that first.

## Four gaps a new Windows tool could own

**First, nobody has combined local STT and TTS in one tray app on Windows.** Handy and OpenWhispr only dictate. Parrot, CopySpeak and AlienVox only read, and have at most 187 stars. Speechify bundles both behind a subscription, and Speech Note bundles both on Linux only ([Speechify](https://speechify.com/news/speechify-windows-app-on-device-voice-ai/); [dsnote](https://github.com/mkiol/dsnote)). Parrot proves that the Handy codebase (MIT) can take a TTS engine, so a fork that keeps Handy's dictation and adds Parrot-style read-aloud is a short, low-risk path.

**Second, no tool targets NVIDIA GPU users.** Commercial reviewers found no Windows dictation product marketed to RTX/CUDA owners ([Agentpedia](https://agentpedia.codes/blog/best-ai-dictation-apps-wispr-flow-alternatives-2026)). Microsoft's local cleanup needs a Copilot+ NPU and English. The open-source leaders deliberately use Vulkan to avoid CUDA DLLs, at an unmeasured speed cost and with reported driver crashes. A tool built for discrete NVIDIA GPUs could keep STT, TTS and a 1-4B cleanup LLM resident at once, and could fix Spanish/English terminology locally, which Fluid dictation cannot do.

**Third, the plumbing is solved piecemeal but never in one place.** Combining the best of each project would mean:

- Handy's delayed-render paste with clipboard-history exclusion.
- OpenWhispr's terminal detection and focus restore.
- Parrot's sentinel copy-probe and modifier hygiene.
- UIA `GetSelection` as the first-choice capture path, which no read-aloud tool uses yet.
- A supervised inference worker that falls back to CPU.

Elevated windows still need a signed UIAccess build, and nobody ships one.

**Fourth, bilingual quality has not been tested.** I found no independent Spanish benchmarks for dictation-style audio or Spanish TTS MOS, and no measured end-to-end latency on an RTX 5070.

## Conclusion

The question has shifted from "which model?" to "which Windows plumbing?" The model layer is effectively commoditized: free 0.6B transducers run on an RTX 5070 with little measurable WER difference from paid APIs, and Kokoro and Qwen3-TTS give good reading voices in a few gigabytes. What separates a good tool from a frustrating one is how it handles hotkey hooks, clipboard timing, focus, UIPI and GPU driver faults. Handy's source code is the best available manual for those. The market has also bent away from the user's need. Venture money went to cloud dictation with context capture, and Microsoft tied local cleanup to NPUs. That leaves the discrete-GPU Windows user, who wants both directions of voice and two languages, served only by subscriptions or fragments.

The practical implication is to build on what exists. Fork or extend Handy. Default to Parakeet v3 via ONNX or ggml. Add Kokoro (English) and Qwen3-TTS (Spanish) behind the same supervised worker. Make UIA-first selection capture the feature that sets the tool apart. Before trusting any vendor latency claim, benchmark three things on the actual RTX 5070 laptop: iGPU-vs-dGPU selection, flash-attention settings, and ONNX Runtime sm_120 support.
