# Cross-platform install and onboarding for a local GPU voice app (STT dictation + TTS read-aloud) — target: working in ~2 minutes

Scope note: feature catalogs and Windows text-insertion internals are already covered in `docs/reports/Local system wide voice tools.md`. That report also covers Handy's engine supervisor and child-process CPU fallback, Blackwell/sm_120 breakages, and model quality/VRAM. These notes focus on install, first run, packaging, permissions, model delivery and updates. Release-asset sizes were pulled live from GitHub on 2026-12-02 with `gh release view`. Hugging Face file sizes came from the HF API the same day.

## 1. Onboarding flows of comparable apps (steps, time to first dictation, praise/complaints)

### Takeaway

Most leading apps converge on the same 4-6 step flow: (language) → permissions → mic test/picker → shortcut → model (local apps only) → a guided practice dictation. Handy's 2026 flow is the most refined open-source reference. It runs Welcome → Permissions → Model → Demo → Try it → All set. The model download starts on pick and runs while the user continues, the first real dictation goes into an in-app note, and progress persists across quits. Only Superwhisper publishes a time figure ("less than a minute"), for a flow that starts on cloud models.

### Cited Findings

**Handy (cjpais/Handy, Tauri/Rust, v0.10.2, 2026-11-24)**

- The onboarding screens are `Welcome`, `Permissions`, `Model`, `Demo` and `TryIt`, plus an "All set" tray panel. Progress is persisted ("Progress persists, so a relaunch or quit resumes"), and the Permissions screen is skipped when nothing needs granting. — [Handy OnboardingFlow.tsx](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/OnboardingFlow.tsx)
- The Welcome screen requires a language ("Grades need a language; Welcome never continues without one"). Model picks are then graded per language. — [Handy useOnboardingModels.ts](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/useOnboardingModels.ts)
- **Permissions screen:**
  - It asks for "Microphone (macOS, Windows) and Accessibility (macOS)". It checks, requests, then polls until granted.
  - "Granting Accessibility initializes input so no relaunch is needed."
  - On macOS, "macOS prompts once; after that, only System Settings can allow it." Asking again therefore opens System Settings.
  - On Windows, asking for the mic opens the OS settings page.
  - A heuristic detects a silently denied prompt: if Handy is still in front a moment later, there was no prompt.
  - — [Handy usePermissions.ts](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/usePermissions.ts); [Permissions.tsx](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/screens/Permissions.tsx)
- **Model screen:**
  - It shows "pick one of three suggested models, or Show all for the table".
  - Picking starts the download immediately ("Cancel the previous pick's download and start this one unless it's on disk").
  - "Switching mid-download pauses it (the partial stays on disk), so no dialog."
  - Download progress then shows in the All-set panel while the user continues.
  - — [Handy Model.tsx](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/screens/Model.tsx); [downloadPick.ts](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/downloadPick.ts)
- **Try it screen** ("Screen 5: first real dictation into a note; one take (hold or tap) ends it"):
  - It teaches both hold and tap. Onboarding forces activation mode `hold_or_toggle` so both work.
  - A silent mic triggers an inline microphone picker ("Silent mic: offer the picker inline").
  - "A take was too slow: go pick a faster model" sends the user back to the Model screen.
  - Skip is available before any take, because "dictation may not work here yet".
  - On Linux the screen warns that "working here doesn't guarantee it works in other apps" and links to handy.computer/docs/linux.
  - — [Handy TryIt.tsx](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/screens/TryIt.tsx); [OnboardingFlow.tsx](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/OnboardingFlow.tsx); [LinuxGuide.tsx](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/LinuxGuide.tsx)
- The README summary is "Launch Handy and grant the required system permissions (microphone, accessibility) → Configure keyboard shortcuts → Start transcribing". On Linux the overlay defaults to "None" because it can steal focus on X11. — [Handy README](https://github.com/cjpais/Handy)

**OpenWhispr (Electron)**

- Mac permission cards (Microphone, Accessibility, optional System Audio filed under Screen Recording, optional Screen Recording) each show "Grant Access" until they turn green. Without Accessibility, "automatic pasting stops, but text still reaches the clipboard". — [OpenWhispr macOS guide](https://docs.openwhispr.com/platform/macos.md)
- The default Mac hotkey is Globe/fn. Linux defaults are Ctrl+Super on KDE Wayland and Hyprland, and F8 on GNOME/X11, because those can't use modifier-only combos. — [macOS guide](https://docs.openwhispr.com/platform/macos.md); [Linux guide](https://docs.openwhispr.com/platform/linux.md)
- Its onboarding offers OpenWhispr Cloud (sign-in), bring-your-own-key, or local models. Sign-in is part of the funnel. — [OpenWhispr docs](https://docs.openwhispr.com/)
- Complaints about Linux onboarding:
  - The "Wayland Paste Setup" ydotool dialog appears at every start even when portal paste works ([#2475](https://github.com/OpenWhispr/openwhispr/issues/2475)).
  - The setup tells users to join the `input` group "which paste does not need" ([#3487](https://github.com/OpenWhispr/openwhispr/issues/3487)).

**Wispr Flow (cloud, commercial)**

- The official order is:
  1. Install.
  2. "Sign in via browser".
  3. Setup questions and a Privacy/data preference.
  4. Permissions: Accessibility + mic on Mac, mic on Windows. Already-granted ones are skipped.
  5. "Test your microphone" with a live level bar and "Change microphone".
  6. Shortcut test.
  7. Languages.
  8. Practice dictation (each app demo is skippable).
  9. The Flow Hub opens.
  - — [Wispr Flow setup guide](https://docs.wisprflow.ai/articles/3152211871-setup-guide)
- The default push-to-talk is fn on Mac with an Apple fn key, Ctrl+Opt on other Macs, and Ctrl+Win on Windows. — [Wispr setup guide](https://docs.wisprflow.ai/articles/3152211871-setup-guide)
- Documented failure states include "Permission request timed out. Please try again or restart the app.", mic in use by Zoom/Teams/Discord, a recommendation against Bluetooth mics, and browser sign-in not returning to the app. On Windows, both "Microphone access" and "Let desktop apps access your microphone" must be on. — [Wispr setup guide](https://docs.wisprflow.ai/articles/3152211871-setup-guide)

**Superwhisper**

- **macOS steps:**
  1. Download; the page picks the Apple Silicon or Intel build.
  2. Drag to Applications.
  3. Grant Microphone (required), Accessibility (required) and System Audio (optional).
  4. Test the mic waveform and pick a shortcut (default hold key Right ⌘; ⌥Space toggles).
  5. Practice message.
  - Setup creates a default "Message" mode that uses **cloud** models.
- **Windows steps:** the installer auto-starts to the tray, asks for mic access, then a wizard asks for language, transcription model and mic with defaults suggested, then a practice dictation.
- The docs say setup takes "less than a minute" to start dictating.
- — [Superwhisper quickstart](https://superwhisper.com/docs/get-started/quickstart.md)
- Reviews split. Some call setup seamless once permissions are granted; others say it "requires a more complex setup" with an "unintuitive user experience" and that setup is "closer to configuration than installation". — [usevoicy review](https://usevoicy.com/blog/superwhisper-review/); [makerstack review](https://makerstack.co/reviews/superwhisper-review/) (secondary review sites; quoted via search summary)

**VoiceInk (macOS)**

- It requires macOS 15+. The flow is: download, move to Applications, launch, follow onboarding.
- If Gatekeeper blocks the app, the user approves it in System Settings → Privacy & Security.
- Permissions are Microphone, Accessibility, and optional Screen Recording for "screen context".
- "Onboarding uses Parakeet V3 as its local starting point."
- Settings → General → Reset Onboarding re-runs the flow.
- — [VoiceInk docs](https://tryvoiceink.com/docs/installation)

**Murmure (Tauri)**

- The macOS README says the app "should ask for permissions to access your microphone and accessibility", then "Restart Murmure for the permissions to take effect". After an update the user must "Re-grant the Accessibility", "Re-grant the Input monitoring permission" and restart. — [Murmure README](https://github.com/Kieirra/murmure)
- Windows needs the VC++ Redistributable (MSVCP140.dll error otherwise), and "Kaspersky may block Murmure". — [Murmure README](https://github.com/Kieirra/murmure)
- GNOME Wayland "defaults to CLI mode: you must configure a custom OS shortcut before using Murmure, and Push-to-talk is not available". KDE Plasma 6, Hyprland and Sway use the GlobalShortcuts portal "with no manual setup". — [Murmure README](https://github.com/Kieirra/murmure)

**Voicetypr (Tauri)**

- The macOS flow is: "Launch the app, grant the requested permissions, and download a transcription model". — [Voicetypr README](https://github.com/moinulmoin/voicetypr)
- On Windows, "the bundled CPU transcription path [works] on every supported machine. Optional Vulkan acceleration runs in an isolated sidecar process and falls back to CPU". It is also distributed via the Microsoft Store. — [Voicetypr README](https://github.com/moinulmoin/voicetypr)

**Local LLM apps**

- LM Studio's documented first run is: check system requirements, install, open **Discover** to "Pick one of the curated options or search", then load the model in Chat. The basics page does not document hardware-based recommendation. — [LM Studio docs](https://lmstudio.ai/docs/app/basics)
- Comparison blogs rate LM Studio easiest for first-time setup and model discovery, and Ollama as "deliberately minimal" with "no GUI to navigate, no account to create". — [SitePoint](https://www.sitepoint.com/lm-studio-vs-ollama/); [DEV comparisons](https://dev.to/synsun/running-local-llms-in-2026-ollama-lm-studio-and-jan-compared-121c) (secondary, low rigor)

### Inferences

- The Handy pattern is the best template for a 2-minute target: download-on-pick with continue-while-downloading, permission polling without relaunch, the first dictation into an in-app note, and auto-routing to a faster model when a take is slow. Murmure's "restart for permissions to take effect" is the anti-pattern.
- Sign-in, setup questionnaires and privacy screens (Wispr, OpenWhispr Cloud) add steps a local-only app can skip entirely.
- For a dual STT+TTS app, the Try-it screen can verify both directions: dictate into the note, then select that text and press the read-aloud hotkey.

### Gaps

- No official onboarding details were found for Spokenly, Jan or Msty.
- No measured time-to-first-dictation exists for any local app; Superwhisper's "<1 minute" assumes cloud models.
- I could not confirm whether LM Studio auto-picks a model by VRAM in the current version.

## 2. Model delivery: sizes, hosting, download mechanics, time on 100 Mbps

### Takeaway

A sensible first-run payload is under ~600 MB: Parakeet v3 Q4_K_M GGUF (485 MB) or ONNX int8 (~670 MB), plus Kokoro q8 ONNX (~86-92 MB). That is about 45-60 s at 100 Mbps, so it fits in 2 minutes only if the download starts at the first onboarding screen and overlaps the permissions steps. Qwen3-TTS (2.5-4.5 GB) and Whisper turbo f16 (1.6 GB) must be deferred. Handy's downloader is the reference design: own CDN plus HF Hub, resumable via Range, stall watchdog, SHA-256, mirror fallback.

### Cited Findings

- **Parakeet TDT 0.6B v3 ONNX** (istupakov, used by onnx-asr and sherpa-style apps):
  - Int8 set: `encoder-model.int8.onnx` 652 MB + `decoder_joint-model.int8.onnx` 18.2 MB ≈ **670 MB**.
  - fp32 set: encoder 41.8 MB + `encoder-model.onnx.data` 2.44 GB + decoder 72.5 MB ≈ **2.55 GB**.
  - The repo totals 3.22 GB.
  - — [HF istupakov/parakeet-tdt-0.6b-v3-onnx](https://huggingface.co/istupakov/parakeet-tdt-0.6b-v3-onnx/tree/main)
- **Parakeet TDT 0.6B v3 GGUF** (Handy's current format): Q4_K_M 485 MB, Q5_K_M 549 MB, Q6_K 610 MB, Q8_0 740 MB, F16 1,256 MB, F32 2,508 MB. — [HF handy-computer/parakeet-tdt-0.6b-v3-gguf](https://huggingface.co/handy-computer/parakeet-tdt-0.6b-v3-gguf) (sizes via HF API)
- Handy retired its ONNX int8 Parakeet models (v3 int8 456 MB) in favour of GGUF repos. "Every model runs through transcribe-cpp (GGUF/ggml, native backends)." — [Handy model.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/managers/model.rs); [Handy Cargo.toml](https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml)
- **Whisper GGML (whisper.cpp):** large-v3-turbo f16 1,625 MB, q8_0 874 MB, q5_0 574 MB. The large-v3-turbo CoreML encoder (`.mlmodelc.zip`) adds 1,173 MB on Mac. — [HF ggerganov/whisper.cpp](https://huggingface.co/ggerganov/whisper.cpp)
- Handy's catalog serves Whisper from its own CDN with SHA-256: `https://blob.handy.computer/ggml-large-v3-turbo.bin` (1,549 MB), `ggml-large-v3-q5_0.bin` (1,031 MB), `whisper-medium-q4_1.bin` (469 MB), `ggml-small.bin` (465 MB). — [Handy model.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/managers/model.rs)
- **Kokoro-82M ONNX** (onnx-community): fp32 326 MB, fp16 163 MB, q8f16 86 MB, quantized 92.4 MB, uint8 177 MB, q4 305 MB. The PyTorch original `kokoro-v1_0.pth` is 327 MB. — [HF onnx-community/Kokoro-82M-v1.0-ONNX](https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/tree/main/onnx); [HF hexgrad/Kokoro-82M](https://huggingface.co/hexgrad/Kokoro-82M)
- **Qwen3-TTS (safetensors):**
  - 12Hz-0.6B-Base: model 1,829 MB + speech_tokenizer 682 MB ≈ **2.5 GB**.
  - 12Hz-1.7B-CustomVoice: 3,833 MB + 682 MB ≈ **4.5 GB**.
  - — [HF Qwen/Qwen3-TTS-12Hz-0.6B-Base](https://huggingface.co/Qwen/Qwen3-TTS-12Hz-0.6B-Base); [HF Qwen3-TTS-12Hz-1.7B-CustomVoice](https://huggingface.co/Qwen/Qwen3-TTS-12Hz-1.7B-CustomVoice)
- **Handy's download transport:**
  - The `ModelSource` enum is `Url {url, sha256}` (own CDN), `HuggingFace {repo_id, revision}` (fetched via hf-hub "into the shared HF cache (so other tools reuse it)"), or `Local`.
  - The resumable HTTP downloader keeps partials and resumes with `Range`. It handles a 200 response to a Range request by restarting from zero, and handles 416 or an already-complete partial safely.
  - Connect and stall timeouts mean "a wedged transfer can neither hang the download forever nor ignore a cancel". It then falls back to "retry loop and mirror fallback".
  - SHA-256 is verified after download; on mismatch the partial is deleted.
  - Models already in `~/.cache/huggingface/hub` are detected.
  - — [Handy download.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/managers/model/download.rs); [model.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/managers/model.rs); [Handy README](https://github.com/cjpais/Handy)
- **Bundling the model in the installer (Murmure):** the release ships `Murmure_aarch64_darwin.dmg` 605 MB, `.deb` 605 MB, `.AppImage` 676 MB and `.rpm` 688 MB, versus Handy's model-less 14-32 MB installers. — [Murmure releases 2.0.3](https://github.com/Kieirra/murmure/releases); [Handy v0.10.2](https://github.com/cjpais/Handy/releases/tag/v0.10.2)

### Inferences (download-time arithmetic, mine)

- 100 Mbps is 12.5 MB/s raw, about 10-11 MB/s effective after HTTP/TLS overhead. Approximate times:

| Download                         | Size    | Time at 100 Mbps |
| -------------------------------- | ------- | ---------------- |
| Parakeet v3 Q4_K_M               | 485 MB  | ~45 s            |
| Parakeet v3 ONNX int8            | 670 MB  | ~60 s            |
| Parakeet v3 F16 GGUF             | 1.26 GB | ~2 min           |
| Whisper turbo q5_0               | 574 MB  | ~52 s            |
| Whisper turbo f16                | 1.6 GB  | ~2.5 min         |
| Kokoro q8                        | ~90 MB  | ~8 s             |
| Qwen3-TTS 0.6B                   | 2.5 GB  | ~4 min           |
| Qwen3-TTS 1.7B                   | 4.5 GB  | ~7 min           |
| Ollama's Windows installer alone | 1.86 GB | ~2.8 min         |

- Recommendation:
  - Start the STT model download in parallel with the permissions screens; Handy starts it on the Model screen, but it could start even earlier by default.
  - Download Kokoro (~90 MB) right after STT.
  - Offer Qwen3-TTS and larger STT models only after first success, in the background.
  - Use hf-hub plus your own CDN mirror, with SHA-256 verification and Range resume.
- Bundling the STT model in the installer (Murmure) removes the network step but makes every update re-download about 600 MB. That suits an offline/enterprise build variant more than the default.

### Gaps

- Sizes were not found for: the Kokoro `voices-v1.0.bin` file, the sherpa-onnx Parakeet int8 tarball, or a Qwen3-TTS ONNX/GGUF export.
- No app was found using parallel multi-connection (segmented) downloads, other than hf-hub's "bursty parallel chunks" noted in a Handy comment.

## 3. GPU runtime packaging per OS (CUDA vs Vulkan vs ONNX Runtime EPs vs Metal), auto-detection, RTX 50 drivers

### Takeaway

Bundling CUDA is the single biggest driver of installer size and of new failure modes. Measured examples:

- Ollama's Windows installer is 1.86 GB.
- OpenWhispr downloads a separate "CUDA acceleration pack" (cudart + cuBLAS + cuBLASLt), and that pack got blocked by Smart App Control on an RTX 5060.

The small-installer pattern ships a CPU-safe core and uses Vulkan (ggml) on Windows/Linux and Metal on Apple Silicon (Handy 14-32 MB, Voicetypr). It isolates the GPU path in a child/sidecar process that falls back to CPU. For ONNX models on Windows 11 24H2+, Windows ML can download NVIDIA's TensorRT-RTX EP on demand instead of you bundling CUDA.

### Cited Findings

- Handy's backends per target:
  - Windows x86_64: transcribe-cpp `vulkan`.
  - Linux: `vulkan`.
  - Apple Silicon: `metal`.
  - Intel Macs: CPU-only ("ggml-metal compiles its embedded shader library…").
  - Windows ARM: CPU-only (vulkan-shaders-gen does not build under clang-cl).
  - — [Handy Cargo.toml](https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml)
- Handy skips Vulkan implicit layers on Windows "to avoid overlay and capture-hook crashes". — [Handy README](https://github.com/cjpais/Handy)
- **Installer sizes (latest releases, 2026-11):**

| App                           | Asset sizes                                                                                            |
| ----------------------------- | ------------------------------------------------------------------------------------------------------ |
| Handy v0.10.2                 | x64-setup.exe 16 MB, x64 .msi 31 MB, .dmg 14 MB, amd64 .deb 32 MB, .AppImage 118 MB, x86_64 .rpm 86 MB |
| OpenWhispr v1.12.2 (Electron) | Setup.exe 268 MB, arm64 .dmg 346 MB, .deb 464 MB, .AppImage 536 MB, .rpm 422 MB                        |
| Ollama v0.40.19               | OllamaSetup.exe 1,863 MB, windows-amd64.zip 1,638 MB, linux-amd64.tar.zst 1,573 MB, Ollama.dmg 222 MB  |
| Jan v0.8.8                    | x64-setup.exe 545 MB, .AppImage 679 MB, .deb 1,013 MB, universal .dmg 110 MB                           |
| Voicetypr v2.0.13             | x64-setup.exe 409 MB, aarch64 .dmg 73 MB                                                               |

Sources: [Handy release](https://github.com/cjpais/Handy/releases/tag/v0.10.2); [OpenWhispr release](https://github.com/OpenWhispr/openwhispr/releases/tag/v1.12.2); [Ollama release](https://github.com/ollama/ollama/releases); [Jan release](https://github.com/janhq/jan/releases); [Voicetypr releases](https://github.com/moinulmoin/voicetypr/releases)

- sherpa-onnx v2.0.3 Linux GPU builds are 377 MB for CUDA 12.x + cuDNN 9.x + ORT 1.28.2, and 244 MB for CUDA 13.x. The macOS universal2 shared build is 44 MB. — [sherpa-onnx releases](https://github.com/k2-fsa/sherpa-onnx/releases)
- **OpenWhispr's split GPU packaging:**
  - It offers "on-demand GPU acceleration (CUDA and Vulkan via GpuBinaryManager) exclusively for the whisper.cpp stack". The sherpa-onnx stack (Parakeet/Nemotron) is "bundled and executed as CPU-only", which "incurs high latency (often 2–4s per sentence)" ([#3381](https://github.com/OpenWhispr/openwhispr/issues/3381)).
  - The Linux CUDA pack contains `libcudart.so.12`, `libcublas.so.12` and `libcublasLt.so.12`. A pack-format change forced users to re-download it after updating ([#3222](https://github.com/OpenWhispr/openwhispr/issues/3222)).
- **OpenWhispr failure on an RTX 5060 + Windows 11 (#3511, 2026-12-01):**
  - Setup: RTX 5060 8 GB, driver 621.40, CUDA 13.5, Smart App Control ON.
  - After installing CUDA acceleration, every dictation fails with "spawn UNKNOWN": "Smart App Control blocks the unsigned CUDA whisper-server binary downloaded after install". The automatic GPU fallback "seems to cover CUDA init failure, not a blocked spawn", and "Remove" doesn't restore CPU.
  - Core files had been signed in 1.12.2, but this downloaded component was not.
  - — [OpenWhispr #3511](https://github.com/OpenWhispr/openwhispr/issues/3511)
- Also seen on RTX 50 hardware: whisper.cpp CUDA returns empty text on an RTX 5080 (sm_120) unless flash attention is disabled. — [OpenWhispr #3215](https://github.com/OpenWhispr/openwhispr/issues/3215)
- llama.cpp ships a separate `cudart-llama-bin-win-cuda-*.zip` with cudart, cublas and cublasLt DLLs. cuBLASLt alone is cited at ~432 MB for CUDA 13. — [llama.cpp releases mirror](https://github.com/tobocop2/llama.cpp/releases) (third-party fork; treat size as approximate)
- **ONNX Runtime CUDA EP versions:**
  - ORT 1.21-1.26 builds against CUDA 12.8 + cuDNN 9.x.
  - From 1.27, PyPI/NuGet GPU packages are "built with CUDA 13.0 by default". Separate CUDA 12.x packages "need CUDA 12.8+".
  - cuDNN 8 and 9 "are not interchangeable".
  - `onnxruntime-gpu[cuda,cudnn]` pulls the NVIDIA runtime wheels, and `preload_dlls()` exists since 1.21.
  - — [ORT CUDA EP docs](https://onnxruntime.ai/docs/execution-providers/CUDA-ExecutionProvider.html)
- **Windows ML:**
  - It includes CPU and DirectML (now labelled "**legacy**").
  - Vendor EPs, including NVIDIA `NvTensorRtRtxExecutionProvider`, "are downloaded on demand" on "Windows 11 PCs running version 24H2 (build 26100) or greater" via the `ExecutionProviderCatalog` APIs.
  - NvTensorRtRtx requirements: "GeForce RTX 30XX and above with minimum recommended driver version 32.0.15.5585 + Cuda version 12.5".
  - The page was updated 2026-11-20.
  - — [Windows ML supported EPs](https://learn.microsoft.com/en-us/windows/ai/new-windows-ml/supported-execution-providers)
- Microsoft says the shared Windows-wide ORT plus dynamic EP download exists to reduce app size. NVIDIA EP updates ship through Windows Update KBs (e.g., KB5103216, version 2.2606.3.0). — [Windows ML overview](https://learn.microsoft.com/windows/ai/new-windows-ml/overview); [KB5103216](https://support.microsoft.com/en-us/servicing/os/windows/ai-components/2026/06/kb5103216-nvidia-tensorrt-rtx-execution-provider-update-version-2-2606-3-0)
- **Blackwell driver floor:** "running any NVIDIA CUDA workload on NVIDIA Blackwell requires a compatible driver (R570 or higher)". CUDA 12.8 is the first toolkit with native Blackwell (CC 10.0/12.0) support. — [NVIDIA Blackwell migration guide](https://forums.developer.nvidia.com/t/software-migration-guide-for-nvidia-blackwell-rtx-gpus-a-guide-to-cuda-12-8-pytorch-tensorrt-and-llama-cpp/321330)
- Known Vulkan failure modes (Handy) are BSOD reports and a dual-GPU laptop silently using the iGPU. These are covered in the existing report ([Handy #1755](https://github.com/cjpais/Handy/issues/1755), [#2358](https://github.com/cjpais/Handy/issues/2358)).

### Inferences

- **Minimum-size, minimum-failure recipe:**
  1. Ship a signed CPU-capable core under ~50 MB.
  2. For GGUF models (Parakeet GGUF, Whisper), use ggml Vulkan on Windows/Linux and Metal on Apple Silicon.
  3. Run inference in a supervised child process that auto-retries on CPU, including when spawn itself fails (the OpenWhispr #3511 lesson).
  4. Treat CUDA as an optional, signed, downloaded "performance pack" (~250-700 MB), not the default.
- For ONNX models (Kokoro, Parakeet ONNX), Windows 11 24H2+ can use the Windows ML TensorRT-RTX EP with zero bundled CUDA. Fall back to DirectML (legacy, included) or CPU. Kokoro-82M is small enough that CPU is acceptable.
- **GPU auto-detection:**
  - Enumerate adapters (DXGI/Vulkan), prefer the discrete NVIDIA device (fixes the iGPU-on-laptop bug), and read VRAM.
  - Check the driver version is R570+ for RTX 50. If it is older, warn and use Vulkan or CPU rather than failing.
- Any binary downloaded after install must be code-signed. Windows Smart App Control blocks unsigned downloads at spawn.

### Gaps

- No measured installer-size delta was found for bundling `onnxruntime-gpu` + cuDNN 9 on Windows specifically. cuDNN 9 is commonly ~800 MB+, but I found no citable figure here.
- No download size was found for the Windows ML NvTensorRtRtx EP.
- No source confirms ggml Vulkan performance parity with CUDA on RTX 5060 for Parakeet GGUF.
- The NVIDIA CUDA EULA redistribution terms (which DLLs are redistributable) were not fetched in this session.

## 4. OS permissions and integration that onboarding must handle

### Takeaway

- **macOS** needs Microphone + Accessibility, and Input Monitoring if you use a listen-only event tap. Prompts appear once, then the app must deep-link to System Settings. TCC grants go stale after updates or re-signing unless the signing identity stays stable.
- **Windows** needs mic privacy toggles (two switches), plus code signing to get past SmartScreen and Smart App Control. EV no longer bypasses SmartScreen, and Azure Artifact Signing doesn't give instant reputation.
- **Linux Wayland** is fragmented. GlobalShortcuts portal works on KDE/Hyprland/Sway and GNOME 48+. Text injection varies by desktop: the RemoteDesktop portal, wtype (wlroots), or ydotool/uinput (needs the `input` group). Each has latency and permission pitfalls, and Flatpak needs the portal paths.

### Cited Findings

**macOS**

- Handy and Wispr both note that macOS prompts for a TCC permission only once; repeat requests must open System Settings. — [Handy usePermissions.ts](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/usePermissions.ts); [Wispr setup guide](https://docs.wisprflow.ai/articles/3152211871-setup-guide)
- A listen-only `CGEventTap` triggers **Input Monitoring**, while a default (posting) tap triggers **Accessibility**; "Accessibility specifically grants both 'post' and 'listen'". Developers report that the deep link `x-apple.systempreferences:com.apple.preferences.security?Privacy_ListenEvent` opens Input Monitoring but the app may not be listed until it attempts a tap. — [Apple Dev Forums 828052](https://developer.apple.com/forums/thread/828052); [Apple Dev Forums 122492](https://developer.apple.com/forums/thread/122492)
- Revoking Accessibility while an event tap is active can hang system input. — [Apple Dev Forums 844416](https://developer.apple.com/forums/thread/844416)
- Stale-grant problem: "Updating, reinstalling, or rebuilding the app can leave an entry pointing to the old copy". OpenWhispr has a "Reset accessibility permissions" troubleshooting button. — [OpenWhispr macOS guide](https://docs.openwhispr.com/platform/macos.md)
- Murmure tells users to re-grant Accessibility and Input Monitoring and restart after every update. — [Murmure README](https://github.com/Kieirra/murmure)
- Handy uses `hardenedRuntime: true`, an entitlements plist, and minimum macOS 10.15. — [Handy tauri.conf.json](https://github.com/cjpais/Handy/blob/main/src-tauri/tauri.conf.json)
- OpenWhispr is "signed and notarised… opens without a security warning". It warns that running from the mounted DMG "causes odd behaviour later". — [OpenWhispr macOS guide](https://docs.openwhispr.com/platform/macos.md)
- The Globe/fn key works as a hotkey only on Apple keyboards. — [Handy README](https://github.com/cjpais/Handy)
- A Secure Input fallback lost the push-to-talk key release on macOS. — [Handy #1999](https://github.com/cjpais/Handy/issues/1999)

**Windows**

- Microphone requires both "Microphone access" and "Let desktop apps access your microphone". — [Wispr setup guide](https://docs.wisprflow.ai/articles/3152211871-setup-guide)
- Handy checks Windows mic permission status natively and opens OS settings. — [Handy usePermissions.ts](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/usePermissions.ts)
- Pasting into elevated (admin) apps fails unless the dictation app also runs elevated. — [Handy README](https://github.com/cjpais/Handy)
- Code signing:
  - Microsoft docs say Artifact Signing (formerly Trusted Signing) "does not provide instant SmartScreen trust" and uses the same reputation-building model as OV.
  - "EV code signing certificates no longer bypass SmartScreen reputation checks."
  - Q&A threads (Apr-Jun 2026) report a regression where Artifact-Signed binaries got SmartScreen warnings after new intermediate CAs; a moderator said the team was looking into it.
  - — [MS code signing options](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options); [MS SmartScreen reputation](https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation); [MS Q&A regression thread](https://learn.microsoft.com/en-us/answers/questions/5855708/trusted-signing-regression-in-smartscreen-reputati)
- Handy signs Windows builds via `trusted-signing-cli` (Azure). Its early issue "SmartScreen on Windows thinks Handy may be untrustworthy" was resolved by Azure identity validation. — [Handy tauri.conf.json](https://github.com/cjpais/Handy/blob/main/src-tauri/tauri.conf.json); [Handy #13](https://github.com/cjpais/Handy/issues/13)
- Smart App Control blocks unsigned helper binaries downloaded at runtime. — [OpenWhispr #3511](https://github.com/OpenWhispr/openwhispr/issues/3511)
- Kaspersky false positives have been reported. — [Murmure README](https://github.com/Kieirra/murmure)

**Linux**

- **GNOME 48** added the GlobalShortcuts portal. Users can edit and revoke registered shortcuts in Settings. There are reports of a recurring setup-popup problem. — [GNOME 48 developer notes](https://release.gnome.org/48/developers/); [GNOME Discourse](https://discourse.gnome.org/t/issue-with-global-shortcuts-setup-popup-in-gnome-48/27946)
- The portal emits `Activated`/`Deactivated` signals, so press and release are both reported (push-to-talk is possible). — [XDG GlobalShortcuts spec](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html)
- **OpenWhispr hotkeys by desktop:**
  - Electron global shortcuts don't work on Wayland.
  - GNOME: registers custom shortcuts via D-Bus/gsettings. Hold works on GNOME ≥48; older versions need the `input` group.
  - KDE: registers through KGlobalAccel over D-Bus.
  - Hyprland: binds via `hyprctl` at each start.
  - Without `input` group membership, Hold-to-talk degrades to tap.
  - — [OpenWhispr Linux guide](https://docs.openwhispr.com/platform/linux.md)
- **OpenWhispr paste by desktop:**
  - X11: xdotool.
  - wlroots: wtype.
  - GNOME/KDE: ydotool with `ydotoold`, or a native uinput helper that needs the `input` group plus logout.
  - Otherwise it falls back to "Clipboard Mode".
  - Terminals need Ctrl+Shift+V; Konsole and VS Code use Shift+Insert.
  - — [OpenWhispr Linux guide](https://docs.openwhispr.com/platform/linux.md)
- **Paste failures reported:**
  - Mutter drops uinput key events ([OpenWhispr #956](https://github.com/OpenWhispr/openwhispr/issues/956)).
  - The KDE RemoteDesktop portal session goes stale "after only a few minutes of idle". Paste then stalled 6-19 s until failures were remembered per session and a 2.5 s token-gated timeout was added ([OpenWhispr #1614](https://github.com/OpenWhispr/openwhispr/issues/1614)).
  - Auto-paste failed on GNOME 50.1 Wayland because the ext-data-control protocol is not supported ([Handy #1742](https://github.com/cjpais/Handy/issues/1742)).
- Handy uses xdotool on X11, wtype on Wayland (preferred), dotool (needs `input` group), and ydotool on Ubuntu 26.04 Wayland "where wtype does not work". Without them it falls back to enigo. — [Handy README](https://github.com/cjpais/Handy)
- **Flatpak (Handy's tracker):**
  - Flatpak is proposed as "the universal distribution method" because atomic distros (Bazzite, Fedora Atomic, SteamOS) "cannot install ydotool/wtype/dotool".
  - Inside Flatpak, text insertion needs the RemoteDesktop portal (PR #689) and hotkeys need the GlobalShortcuts portal (PR #1287), which "requires a correct app_id".
  - Handy is not on Flathub as of 2026-12-02 (Flathub API: "App not found").
  - — [Handy #1555](https://github.com/cjpais/Handy/issues/1555)
- AppImage caveats: Handy's AppImage forces `GDK_BACKEND=x11`. OpenWhispr's AppImage/tar.gz can't register the `openwhispr://` URL scheme, so browser sign-in is unavailable. — [Handy README](https://github.com/cjpais/Handy); [OpenWhispr Linux guide](https://docs.openwhispr.com/platform/linux.md)
- On GNOME, Murmure requires a manual custom OS shortcut and has no push-to-talk. — [Murmure README](https://github.com/Kieirra/murmure)

### Inferences

- **macOS onboarding:**
  - Request Microphone first (a native prompt), then Accessibility (prompt once, then deep-link to the Accessibility pane), and poll `AXIsProcessTrusted` to auto-advance without relaunch.
  - Avoid needing Input Monitoring by using an Accessibility-granted tap.
  - Keep the Developer ID signing identity stable across updates so TCC grants survive.
- **Windows onboarding:**
  - Check both mic toggles and deep-link to `ms-settings:privacy-microphone`. I did not verify the URI in this session, but it is the standard one.
  - Sign every executable, including runtime-downloaded GPU packs.
  - Expect SmartScreen warnings on a new app regardless of certificate type. Mitigate with winget or the Microsoft Store (Voicetypr uses the Store).
- **Linux:** detect the session type and desktop, then pick the hotkey path (portal → DE-specific → `input` group) and the paste path (portal → wtype → ydotool → clipboard-only). The Try-it screen should test paste into an external app, not just an in-app note (Handy's own caveat).

### Gaps

- I found no official Apple doc listing the `Privacy_Accessibility` deep-link key; the forum confirms only `Privacy_ListenEvent`.
- I did not verify whether GNOME (Mutter) supports keyboard injection via the RemoteDesktop portal without a per-session consent dialog.
- Flathub's policy on `--device=all`/uinput for such apps is unknown.

## 5. Distribution and updates

### Takeaway

Tauri gives the smallest artifacts and a built-in signed updater (Ed25519 key, static `latest.json`). Handy attaches `.sig` files to every format and ships winget/Homebrew via community packages. Electron (OpenWhispr) uses electron-builder `latest*.yml` + blockmap differential updates at 268-536 MB per install. Per-user Windows installs avoid admin prompts on update.

### Cited Findings

- **Tauri updater:**
  - Updates "must be signed, and this can't be disabled" (key pair via `tauri signer generate`; losing the private key means existing users can't be updated).
  - Endpoints can be a static JSON (e.g., on GitHub Releases) or a dynamic server that returns 204 when there's no update.
  - Windows `installMode` options are `passive` (recommended), `basicUi` and `quiet`. In `quiet` mode the installer can't request admin.
  - On macOS the update artifact is `.app.tar.gz`. The docs document AppImage for Linux.
  - Windows quits the app before installing.
  - — [Tauri updater docs](https://v2.tauri.app/plugin/updater/)
- Handy v0.10.2 publishes `latest.json` plus `.sig` files for setup.exe, msi, AppImage, **deb and rpm**, and `Handy_*.app.tar.gz` for macOS. — [Handy release v0.10.2](https://github.com/cjpais/Handy/releases/tag/v0.10.2)
- Handy issue: "I can't install handy with the .msi file because it asks for admin rights… [setup.exe works but] update… ends up asking for an admin password". This was later fixed (it "successfully updated to v0.7.9"). — [Handy #562](https://github.com/cjpais/Handy/issues/562)
- Handy is available via `brew install --cask handy` and `winget install cjpais.Handy`, both "not maintained by the Handy developers". The Linux .deb should be installed with `sudo apt install ./Handy_*.deb` so dependencies resolve. — [Handy README](https://github.com/cjpais/Handy)
- Murmure is distributed via `winget install Kieirra.Murmure` and a `curl | sh` Debian installer. — [Murmure README](https://github.com/Kieirra/murmure)
- OpenWhispr ships electron-builder update manifests (`latest.yml`, `latest-mac.yml`, `latest-arm64-mac.yml`, `latest-linux.yml`) with `.blockmap` files for differential updates, plus a community Homebrew cask. — [OpenWhispr release v1.12.2](https://github.com/OpenWhispr/openwhispr/releases/tag/v1.12.2); [OpenWhispr README](https://github.com/OpenWhispr/openwhispr)
- OpenWhispr's Intel build on Apple Silicon "detects Rosetta and switches to the Apple Silicon build at the next update". Removing the deb/rpm also removes cached models. — [OpenWhispr macOS guide](https://docs.openwhispr.com/platform/macos.md); [Linux guide](https://docs.openwhispr.com/platform/linux.md)
- Voicetypr offers Stable/Beta update channels; Microsoft Store installs "remain Store-managed". — [Voicetypr README](https://github.com/moinulmoin/voicetypr)

### Inferences

- **Windows:** default to the per-user NSIS `setup.exe` (no UAC) with passive updates. Offer the MSI only for IT deployment, and publish to winget (and optionally the Store) to soften SmartScreen.
- **macOS:** ship a notarized DMG plus Homebrew cask.
- **Linux:** ship AppImage + deb/rpm now, with Flatpak once the portal paths work.
- Keep models out of the app bundle so updates stay at 14-30 MB.

### Gaps

- Not covered in this session: Sparkle (for native Swift apps), Electron's built-in `autoUpdater` vs electron-updater specifics, notarization turnaround times, and Flathub/winget review timelines.

## 6. Best practices for a "2-minute" first run (defaults, deferrals, verification)

### Takeaway

Hitting ~2 minutes means:

- A small signed installer (~15-30 MB, ~5 s download).
- An STT model download (~0.5 GB, ~45-60 s at 100 Mbps) started at app launch and overlapped with permissions.
- Defaults chosen automatically by OS, GPU and VRAM.
- One verification screen covering dictation, with read-aloud added for this app.

Everything else (big TTS, Whisper, CUDA packs, LLM cleanup, settings) is deferred until after first success.

### Cited Findings

- Handy auto-selects an on-disk model if one exists. It resumes interrupted downloads and flags failures. It forces `hold_or_toggle` so the demo can teach both modes, and routes slow takes to a faster model. — [Handy OnboardingFlow.tsx](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/OnboardingFlow.tsx); [TryIt.tsx](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/screens/TryIt.tsx)
- VoiceInk defaults onboarding to Parakeet V3 locally. — [VoiceInk docs](https://tryvoiceink.com/docs/installation)
- Superwhisper's Windows wizard pre-fills defaults for language, model and mic ("you can change them later"). — [Superwhisper quickstart](https://superwhisper.com/docs/get-started/quickstart.md)
- Default hotkeys in the field:

| App          | Defaults                                               |
| ------------ | ------------------------------------------------------ |
| Wispr Flow   | fn / Ctrl+Opt (Mac), Ctrl+Win (Windows)                |
| Superwhisper | Right ⌘ hold, ⌥Space toggle                            |
| OpenWhispr   | Globe (Mac), Ctrl+Super (KDE/Hyprland), F8 (GNOME/X11) |

Sources: [Wispr](https://docs.wisprflow.ai/articles/3152211871-setup-guide); [Superwhisper](https://superwhisper.com/docs/get-started/quickstart.md); [OpenWhispr Linux](https://docs.openwhispr.com/platform/linux.md)

- Mic-test UX: Wispr and Superwhisper show a live level bar or waveform with a "Change microphone" button. Handy offers the mic picker only when the mic is silent. Wispr recommends wired over Bluetooth. — [Wispr](https://docs.wisprflow.ai/articles/3152211871-setup-guide); [Superwhisper](https://superwhisper.com/docs/get-started/quickstart.md); [Handy TryIt.tsx](https://github.com/cjpais/Handy/blob/main/src/components/onboarding/screens/TryIt.tsx)
- CPU on parallel stacks is noticeably slow (2-4 s per sentence for 0.6B sherpa-onnx models). GPU matters for a responsive first impression. — [OpenWhispr #3381](https://github.com/OpenWhispr/openwhispr/issues/3381)

### Inferences (proposed defaults; my synthesis)

- **Auto-pick by hardware:**
  - NVIDIA ≥6 GB VRAM with an R570+ driver: Parakeet v3 GGUF Q8_0 or Q5 on Vulkan, or ONNX int8 via TensorRT-RTX/CUDA. Kokoro on GPU or CPU.
  - Apple Silicon: Parakeet GGUF on Metal, Kokoro on CPU or CoreML.
  - No usable GPU: Parakeet Q4_K_M on CPU.
  - Spanish/English: Parakeet v3 (auto-LID) avoids a language question. Still ask the UI language if needed.
- **Defaults:**
  - Push-to-talk on a single modifier-style key (Right Ctrl/Right ⌘), with hold and tap both supported (Handy's pattern).
  - A separate read-aloud hotkey; the next free combo on GNOME/X11, because modifier-only combos fail there.
- **Order to minimize wall-clock:**
  1. Begin the STT download as soon as the app opens.
  2. Permissions.
  3. Mic level check.
  4. Hotkey shown, not configured.
  5. Try-it note: dictate a sentence, then select it and press read-aloud to verify TTS.
  6. Done to tray.
  - Kokoro (~90 MB) downloads right after STT.
- **Defer:** Qwen3-TTS, Whisper, CUDA packs, LLM post-processing, custom vocabulary, launch-at-login prompts, account/sign-in (none needed for local).
- **Verify:** time the first take. If latency exceeds ~1.5 s, suggest a smaller model or CPU/GPU switch (as Handy does). If the first paste into an external app fails on Linux, surface the exact fix (`input` group, ydotool, portal).

### Gaps

- No public benchmark exists of end-to-end install-to-first-dictation times for any of these apps.
- The 2-minute budget above is arithmetic, not measured.
