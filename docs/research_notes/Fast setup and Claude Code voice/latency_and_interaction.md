# Latency and interaction design for a local push-to-talk dictation + read-aloud tool

Scope note: model accuracy/VRAM, the Windows hotkey hook and clipboard-insertion details, Handy's engine supervisor, and Parrot's copy-probe are already covered in `docs/reports/Local system wide voice tools.md` and are not repeated here, except where a latency or UX point depends on them. Research date: 2026-12-02.

## 1. Latency budget for push-to-talk dictation, and the "instant" threshold

### Takeaway

The only first-party budget from a leading product is Wispr Flow's: text inserted **within 700 ms of the user stopping speaking**, split as <200 ms ASR, <200 ms LLM cleanup, <200 ms network. A local tool removes the network leg, and Parakeet-class models on an RTX GPU take tens of ms, so a **local target of about 150-300 ms from key release to text** is realistic. The bigger perceived-latency failure is at the _start_: lost first words caused by slow mic or stream open, Bluetooth wake-up, or hold-detection warmup. Those are fixed with a warm stream plus a pre-roll buffer, not with faster models.

### Cited Findings

**Human perception thresholds**

- Nielsen's three limits: **0.1 s** feels like direct manipulation, **1 s** keeps the user's flow of thought uninterrupted, and **10 s** is the limit of attention. They derive from Miller (1968), and Nielsen says they are unchanged since 1993 — [NN/g response times](https://www.nngroup.com/articles/response-times-3-important-limits/) (via [NN/g video](https://www.nngroup.com/videos/3-response-time-limits-interaction-design/); [NN/g alertbox](https://www.nngroup.com/alertbox/response-times.html))
- I found no study that validates the 0.1/1/10 limits specifically for dictation-to-text. Voice-assistant studies tolerate far longer delays: a VR LLM-agent study found delays "less bearable beyond 4 seconds", and a 6-expert in-vehicle study suggested ≤5 s. Neither is a dictation context — [arXiv 2507.22352](https://arxiv.org/html/2507.22352v1); [TRID 2754236](https://trid.trb.org/View/2754236)
- A vendor blog (Deepgram) says half of human conversational turn-taking gaps are under 350 ms. This is secondhand, citing a 2023 cross-linguistic study — [Deepgram](https://deepgram.com/learn/voice-ai-latency-why-pauses-read-as-hesitation)

**Product numbers**

- **Wispr Flow (first-party):** users expect transcription and LLM formatting "within 700ms of when they stop speaking". The targets are "E2E ASR inference in <200ms", "E2E LLM inference in <200ms", and a "maximum networking budget of 200ms" worldwide. Wispr keeps deploying larger models inside the same budget, and calls post-hoc user edits the largest latency cost of all ("get it right first time") — [Wispr: Technical challenges](https://wisprflow.ai/post/technical-challenges)
- Third-party figures for Wispr Flow come mostly from competitor Willow and conflict. A September 2026 Willow benchmark reports ~400 ms on short clips, ~900 ms at average length and ~700 ms on long dictations; other Willow posts quote a flat ~700 ms. A pricing blog says "700ms or more". Treat all of these as biased — [Willow Typeless vs Wispr](https://willowvoice.com/blog/typeless-wispr-flow-review); [Blazing Transcribe](https://blazingfasttranscription.com/blog/wispr-flow-pricing)
- A secondary article cites Wispr release notes claiming a 30% dictation-latency reduction between Jan and Jul 2026, with no absolute figure — [Fora Soft walkthrough](https://www.forasoft.com/learn/ai-for-video-engineering/articles-ai/whisper-flow-app-engineering-walkthrough)
- A third-party "Wispr Flow UX reference" (researched 2026-05-03) says Wispr publishes no official latency numbers. It _assumes_ a <500 ms end-to-end target for short utterances — [Wispr UX reference (agent-native corpus)](https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md)
- **AssemblyAI Dictation API:** "typically under 1s" to final text. Streaming WebSocket returns text "hundreds of ms after speech ends" — [HackerNoon/AssemblyAI](https://hackernoon.com/designing-a-low-latency-speech-to-text-pipeline-for-dictation)
- **Claude Code voice:** no official latency figures. Audio streams to Anthropic servers and partial text appears live, dimmed until finalized — [Claude Code docs](https://code.claude.com/docs/en/voice-dictation)
- **Apple Dictation:** no published latency. It runs on-device on Apple Silicon for supported languages. macOS 27 adds an on-device model for spelling, punctuation and capitalization (English, M3+ with ≥12 GB) — [Apple Support](https://support.apple.com/guide/mac-help/mh40584)
- **Handy, OpenWhispr, Superwhisper:** I found no published end-to-end latency numbers in their docs or READMEs — [Handy README](https://raw.githubusercontent.com/cjpais/Handy/main/README.md)

**Budget breakdowns**

- An illustrative (assumed, not measured) 1,000 ms cloud budget: VAD end-of-turn 120 ms + network 150 ms + ASR 400 ms + LLM cleanup 250 ms + paste 80 ms. It also cites Silero VAD at "well under a millisecond per slice" and audio slices of 20-100 ms — [Fora Soft](https://www.forasoft.com/learn/ai-for-video-engineering/articles-ai/whisper-flow-app-engineering-walkthrough)

**Start-of-utterance losses (the most-reported latency bug)**

- **Claude Code issue #40528 (Windows 11, USB mic):** "First ~4 seconds of speech are lost", 100% reproducible. The audio stream opens only after the key press, and audio during initialization is dropped rather than buffered. The reporter proposed a pre-roll buffer or a stream kept warm from app start. The issue was closed as a duplicate of #40345, "Voice mode: recording failures, delays, and random cutoffs" — [GitHub #40528](https://github.com/anthropics/claude-code/issues/40528)
- **Claude Code hold-to-talk on Space:** the CLI detects a held key from terminal key-repeat events, so there is "a brief warmup". The footer shows `keep holding…` and then `listening…`, and the repeated spaces typed during warmup are removed automatically. Modifier combos (e.g. `meta+k`) "start recording on the first keypress with no warmup" — [Claude Code docs](https://code.claude.com/docs/en/voice-dictation)
- A user-reported issue says Claude Code's hold-detection delay "swallows first words" (1-2 words). It is closed — [claudeissues #44194](https://claudeissues.com/issue/44194-voice-push-to-talk-hold-detection-delay-swallows-first-words-keybindings-broken)
- **Wispr Flow's support doc on missing first words:** the causes it lists are speaking immediately after the hotkey ("Wait a moment after pressing the hotkey, especially on wireless mics"), "AirPods may start slowly", and auto-detect mic selection. A very short press-and-release "counts as an accidental tap and submits nothing" — [Wispr docs](https://docs.wisprflow.ai/articles/3566082841-fix-missing-first-words-in-transcriptions)
- **Handy:** a GitHub discussion (#456) acknowledges "some latency to start the microphone subsystem" on some systems. The fix is an "Always on Microphone" mode in the debug settings (Ctrl/Cmd+Shift+D) that keeps the audio subsystem running without recording until the shortcut is pressed. The source is a mirror of the discussion — [Handy discussion #456 mirror](https://github-users.yhajoa.workers.dev/cjpais/Handy/discussions/456)

### Inferences

- A local tool should budget about: **0 ms** hotkey-to-capture (warm stream plus pre-roll), **≤20-30 ms** audio tail flush after release, **~20-70 ms** Parakeet batch inference for a typical 5-15 s utterance on an RTX 50xx (the prior report measured ~67 ms for 30 s on an RTX 5090), **0-250 ms** optional LLM cleanup, and **~30-80 ms** paste. That puts release-to-text at **~100 ms without cleanup and ~350 ms with it**. Without cleanup this sits near Nielsen's 0.1 s "instant" limit; with cleanup it stays well under 1 s. Both beat Wispr's 700 ms cloud target.
- Because ASR is so cheap locally, the user-perceived bottlenecks are (1) start-of-recording loss, (2) LLM cleanup if enabled, and (3) paste mechanics (clipboard delays and restore), not the model.

### Gaps

- I found no independent, measured end-to-end (release-to-text) numbers for Handy, OpenWhispr, Superwhisper, Apple Dictation or Claude Code voice. No vendor publishes a breakdown beyond Wispr's.
- I found no HCI study specific to dictation insertion latency, for example whether 100 ms and 300 ms feel different after speaking a 10 s sentence.

## 2. Techniques: warm models, warm mic and pre-roll, streaming vs batch, Bluetooth

### Takeaway

Keep the mic stream open (or start it on hotkey-down with a ring buffer that is always running) and prepend **~200-300 ms of pre-roll**. Keep the ASR model resident and warmed up. For push-to-talk, **batch-on-release** with a transducer is already fast enough. Streaming is worth it mainly to show live partial text, which users say builds trust, or to transcribe incrementally during long dictations so the tail is short. Bluetooth headsets are best handled by steering users to the built-in or wired mic and by not holding the BT mic open while idle.

### Cited Findings

**Pre-roll and warm stream**

- **murmur-core (Rust):** keeps a 200 ms ring buffer while idle (`const PRE_ROLL_MS: u32 = 200`), drops the oldest sample when full, and moves those samples into the recording on start so "the first word isn't clipped" — [murmur-core capture.rs](https://docs.rs/murmur-core/0.1.3/src/murmur_core/audio/capture.rs.html)
- **VoiceNative (macOS):** a lock-free ring buffer fed continuously by the audio tap, with resampling done off the audio thread — [VoiceNative](https://triggeredcode.github.io/voicenative)
- **omega-13:** a 13 s rolling buffer for "retroactive" capture of audio spoken before the trigger — [omega-13 wiki](https://b08x.github.io/wikis/omega-13/06-retroactive-recording)
- A Handy fork added an always-on mode. The author's concern was CPU, mitigated by running Silero VAD on the CPU so only speech enters the buffer — search result summary of [Handy discussion #456 mirror](https://github-users.yhajoa.workers.dev/cjpais/Handy/discussions/456) (secondary)

**Warm connection or model at key-down**

- AssemblyAI recommends warming the connection "when the user reaches for the record button" (`GET /warm`), not at app startup, and uploading audio _during_ recording. The wait after release is then only the final fragment. Raw PCM is preferred because there is no container to finalize — [HackerNoon/AssemblyAI](https://hackernoon.com/designing-a-low-latency-speech-to-text-pipeline-for-dictation)
- The cost of cold-loading is large. Kokoro-FastAPI reports **~4.9-5.1 s** to reload the model after an unload — [Kokoro-FastAPI](https://github.com/remsky/Kokoro-FastAPI). Handy's idle-unload timeout (prior report) frees VRAM for games but trades that for this cold-start penalty.

**CUDA graphs / TensorRT**

- faster-qwen3-tts uses manual CUDA-graph capture. On an RTX 4090 it cut time to first audio (TTFA) from ~462-468 ms to **~152-159 ms**, with real-time factor (RTF) ~4.8-5.6× — [faster-qwen3-tts PyPI 0.1.2](https://pypi.org/project/faster-qwen3-tts/0.1.2/); [0.3.1](https://pypi.org/project/faster-qwen3-tts/0.3.1/)
- fastkokoro (ONNX Runtime) reports per-request latencies of 58.7 ms and 46.1 ms on the CUDA and TensorRT execution providers for medium/long adaptive streaming — [fastkokoro PyPI](https://pypi.org/project/fastkokoro/0.6.1/) (search snippet; hardware unspecified)

**Streaming ASR options**

- **Nemotron 3.5 ASR Streaming 0.6B:** cache-aware FastConformer-RNNT with runtime-selectable chunk sizes of **80 / 160 / 320 / 560 / 1120 ms** (`att_context_size [56,0..13]`, in 80 ms frames). Average FLEURS WER on 19 "transcription-ready" locales improves from **10.38% at 80 ms to 8.84% at 1.12 s** (LangID given). Runtimes: NeMo, HF Transformers ≥5.13, and **NeMo-Speech.cpp with a q8_0 GGUF** for local use. H100 throughput claims only; no consumer-GPU latency in ms — [Nemotron 3.5 card](https://huggingface.co/nvidia/nemotron-3.5-asr-streaming-0.6b)
- An HN thread (late 2026) reports Handy now offers Nemotron streaming. A commenter: "I find the preview to be really important for building trust that it actually understands what I'm saying." — [HN 50009740](https://news.ycombinator.com/item?id=50009740)
- Whisper-Streaming measured ~3.3 s latency on long continuous speech. WhisperFlow claims "mostly sub-500 ms" on an M1 Air (README, unverified) — [Fora Soft](https://www.forasoft.com/learn/ai-for-video-engineering/articles-ai/whisper-flow-app-engineering-walkthrough)
- Fora Soft recommends a hybrid pattern: a small fast model gives rough text immediately, and a stronger model sharpens it "a beat later" — [Fora Soft](https://www.forasoft.com/learn/ai-for-video-engineering/articles-ai/whisper-flow-app-engineering-walkthrough)
- Claude Code shows streamed partial text "dimmed until the transcript is finalized", then inserts the final text on release — [Claude Code docs](https://code.claude.com/docs/en/voice-dictation)

**Bluetooth HFP/A2DP**

- Apple: Bluetooth has a high-quality listening mode and a mode for "speaking through the microphone and listening", and audio quality is reduced until the mic is no longer in use. Apple's first fix is to quit apps that use the headset mic — [Apple Support 102217](https://support.apple.com/102217)
- On Windows, dictation and voice features switch a headset from A2DP to HFP/HSP, which reduces quality — [Parallels KB 124349](https://kb.parallels.com/en/124349)
- Wispr Flow's mic picker warns: "AirPods may be slow to start and have more errors in dictation. We recommend the built in microphone." Mic selection follows a user-ranked device list, then built-in, then auto-detect. Wispr also:
  - has a "Mute all audio while dictating" option;
  - detects when a BT headset keeps playback muted for "several seconds" after dictation and restores playback itself;
  - skips the stop cue if the headset changed audio modes during dictation;
  - notes that "AirPods returning from music mode can lose the first cue".

  — [Wispr AirPods doc](https://docs.wisprflow.ai/articles/8533503284-knwon-audio-playback-airpod-issues-ios-macos); [Wispr first-words doc](https://docs.wisprflow.ai/articles/3566082841-fix-missing-first-words-in-transcriptions)

- Handy's README warns that recording with a BT headset mic on macOS "may temporarily reduce playback quality or volume" — [Handy README](https://raw.githubusercontent.com/cjpais/Handy/main/README.md)

### Inferences

- **The always-on mic conflicts with Bluetooth.** Holding a BT headset mic open keeps the headset in HFP, which degrades music and calls the whole time. Recommended design:
  - Keep an always-on stream plus pre-roll only for built-in, USB or wired mics.
  - For BT inputs, open the stream on key-down and prefer the built-in mic as the _input_ while keeping BT as the output (Wispr's default advice).
  - Show a "mic is waking…" state until the first non-zero samples arrive, and buffer everything from that moment.
- Also note: an always-on mic lights the OS privacy indicator (the macOS orange dot, the Windows mic tray icon) continuously, which may alarm users. Offer "warm" as an option with "on key-down plus pre-roll" as a fallback. This is inference: I found no source discussing indicator UX for always-on dictation apps.
- **Streaming vs batch:**
  - Batch-on-release with Parakeet is simpler and more accurate (full context).
  - Streaming with Nemotron at 560 ms-1.12 s chunks costs ~0.4-1.5 WER points versus its own best setting, but enables live preview and near-zero tail latency for long dictations.
  - A good compromise is to stream for preview and re-decode the full clip with Parakeet on release, the "sharpen" pattern. Locally the extra decode is only tens of ms.
- **Speculative cleanup:** run an LLM cleanup pass on the stable prefix while the user is still speaking, so only the last segment needs cleanup after release. This is inference; I found no product documenting it.

### Gaps

- No measured Nemotron streaming latency on consumer RTX GPUs or Apple Silicon, and no ms-level time-to-final figure.
- No source on how Handy, OpenWhispr or Superwhisper size their pre-roll, or whether they have one at all. murmur-core's 200 ms is the only concrete value found.
- No measured data on BT HFP switch time (how long AirPods take to start delivering mic audio); Wispr says only "a moment".
- No published TensorRT or CUDA-graph numbers for Parakeet batch inference on RTX 50xx.

## 3. TTS time-to-first-audio, chunking, interruption and speed

### Takeaway

On a modern GPU, small TTS models reach first audio in **~50-300 ms**: Chatterbox Turbo ~75-150 ms (vendor claim), Qwen3-TTS ~150-170 ms with CUDA graphs on an RTX 4090 (measured by a community project) or 97 ms per the paper, and Kokoro roughly 50-300 ms depending on the server. On Apple Silicon, Kokoro runs at 11-79× real time, but first-chunk numbers are sparse. Perceived speed comes from synthesizing a **short first chunk** (first clause or sentence) immediately, streaming later chunks behind playback, and keeping the audio output device open.

### Cited Findings

- **Kokoro-FastAPI:**
  - first-token latency ~300 ms on GPU at chunk size 400 (GPU unnamed); ~3,500 ms on an old i7 CPU and **<1 s on an Apple M3 Pro** at chunk size 200;
  - 35-100× real time overall (benchmarks on an RTX 4060 Ti 16 GB);
  - splits and stitches at sentence boundaries, with default chunk targets of 175 min / 250 max / 450 absolute-max tokens (the model accepts up to 510);
  - "Artifacts in intonation can increase with smaller chunks";
  - reload after unload ~5 s.

  — [Kokoro-FastAPI](https://github.com/remsky/Kokoro-FastAPI)

- **Kokoros (Rust Kokoro):** README claims 0.5-2 s time to first audio in streaming mode, hardware unspecified — [Kokoros](https://github.com/cybernagle/Kokoros) (search snippet)
- **Kokoro on Apple Silicon:**
  - A Core ML port beat mlx-audio 0.4.3 on M2 Studio, M2 Air and M1 Mini, reporting **12-79× real time** for warm calls. These are full-call times, not first-chunk — [kokoro-coreml](https://huggingface.co/mattmireles/kokoro-coreml)
  - vllm-mlx measured Kokoro-82M bf16 at ~22× RTF on an M4 Max and ~11.9× on an M1 Max — [vllm-mlx audio benchmarks](https://vllm-mlx.is-a.dev/benchmarks/audio/)
  - An M3 Max user reported NaN/silent output with mlx-audio 0.4.4; PyTorch ran at ~11× — [HF discussion](https://huggingface.co/mlx-community/Kokoro-82M-bf16/discussions/5)
- **Qwen3-TTS:**
  - The paper reports first-packet latency of **97 ms (0.6B) and 101 ms (1.7B)**; conditions unclear — [arXiv 2601.15621](https://arxiv.org/html/2601.15621)
  - faster-qwen3-tts on an RTX 4090 with CUDA graphs: TTFA **152 ms (0.6B), 170 ms (1.7B)**; later versions ~156-159 ms with chunk_size=8. The project notes the official repo does not support streaming, so its baselines come from a community fork — [faster-qwen3-tts 0.1.2](https://pypi.org/project/faster-qwen3-tts/0.1.2/); [0.3.1](https://pypi.org/project/faster-qwen3-tts/0.3.1/)
  - A DEV post claims streaming Qwen3-TTS at ~50 ms latency on an RTX 5090 with a single fused CUDA kernel (not verified) — [DEV](https://dev.to/jayanthkumarmorem/i-made-a-single-cuda-kernel-speak-streaming-qwen3-tts-at-50ms-latency-on-an-rtx-5090-53if)
- **Chatterbox Turbo:** Resemble claims "roughly 75ms latency" and up to 6× real time on a modern GPU; fal claims sub-150 ms time to first sound. These are vendor and host claims, not independent — [Resemble](https://resemble.ai/chatterbox-turbo); [fal](https://blog.fal.ai/chatterbox-turbo-is-now-available-on-fal)
- **Parrot (prior report):** a "shorten first chunk" option to cut TTFA, 10 ms crossfades between chunks, request IDs so stale chunks are dropped, and pressing the hotkey again stops playback — [Parrot tts.rs](https://github.com/rishiskhare/parrot/blob/main/src-tauri/src/managers/tts.rs)
- **macOS Speak Selection controller:** change speaking rate, skip one sentence back or forward, pause/resume, and stop. It can show automatically while speaking, always, or never. Highlighting covers words, sentences or both, with configurable colors. The default hotkey is **Option-Esc**, which toggles start/stop — [Apple Support mh27448](https://support.apple.com/guide/mac-help/mh27448); [MacMost](https://macmost.com/how-to-have-your-mac-speak-text-to-you.html)

### Inferences

- **Recommended TTS pipeline:**
  - Split at sentence boundaries. Make the first chunk deliberately short (first clause, ~5-12 words) to minimize TTFA, then use larger chunks (~1-3 sentences) for prosody quality.
  - Synthesize chunk N+1 while chunk N plays.
  - Keep the output device stream open, or at least pre-open it on hotkey-down, so the device wake-up of BT headphones and some USB DACs doesn't clip the first syllable. Wispr's "AirPods returning from music mode can lose the first cue" is evidence of this effect.
- **Expected TTFA on RTX 50xx:** Kokoro <100 ms and Qwen3-TTS ~150 ms with CUDA graphs. On Apple Silicon, a short first chunk with Kokoro (Core ML or MLX) should land well under 300 ms given 12-79× RTF. That is an estimate; there is no first-chunk measurement.
- **Speed control:** changing the model's speed parameter (Kokoro exposes `speed`) beats time-stretching the output for quality, but the change applies only from the next chunk. For instant response mid-sentence, a pitch-preserving time-stretch of the playback buffer is the fallback. I found no source comparing the two.
- **Interruption:**
  - Stop must be instant: cancel the playback buffer first, then cancel the synthesis job (request IDs, as in Parrot).
  - Same hotkey or Esc to stop; ideally the same key pressed while speaking.
  - Skip forward/back by sentence (macOS precedent) falls out naturally from sentence chunking.

### Gaps

- No independent first-chunk latency for Kokoro on RTX 50xx or on any M-series Mac.
- No measured Chatterbox Turbo TTFA from a neutral party.
- No data on word-level highlight timing (Kokoro emits phoneme timestamps in some ports, but I did not verify this).

## 4. Interaction and UI patterns: hotkeys, indicators, sounds, partial text, cancel, undo, read-aloud controls

### Takeaway

The leaders converge on these patterns:

- A **modifier-only chord held for push-to-talk**: Fn/Globe on Mac, **Ctrl+Win** on Windows, Ctrl+Super or F8 on Linux.
- **Double-tap (within 0.5 s) to latch hands-free**, with **Esc to cancel**.
- A **tiny always-on-top pill/bar** with a live level meter at the bottom center, a **start ping**, and **no stop sound** (the pasted text is the confirmation).
- A **"paste last" / history** safety net, and a minimum duration that treats very short taps as accidental.

Live partial text is the main split: Wispr and Handy-batch insert once on release, while Claude Code and Superwhisper's realtime models preview text live.

### Cited Findings

**Default hotkeys**

- **Wispr Flow:**
  - Push-to-talk is **Fn** on Mac (Ctrl+Opt without Fn) and **Ctrl+Win** on Windows; hands-free is Fn+Space or Ctrl+Win+Space.
  - Double-pressing push-to-talk within half a second starts hands-free, and a third quick press cancels.
  - Ctrl+Win suppresses the Start/Search action while held.
  - Windows may not recognize Fn.
  - Setup offers Caps Lock or Ctrl+Win as the default.

  — [Wispr hands-free doc](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free); [Wispr supported shortcuts](https://docs.wisprflow.ai/articles/2612050838-supported-unsupported-keyboard-hotkey-shortcuts)

  The third-party UX reference says Caps Lock is _unsupported_ for custom shortcuts, which conflicts with the "Caps Lock offered at setup" statement in the search summary — [Wispr UX reference](https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md)

- The same reference lists Wispr's other shortcuts:

  | Action                     | Mac        | Windows      |
  | -------------------------- | ---------- | ------------ |
  | Command Mode               | Fn+Ctrl    | Ctrl+Win+Alt |
  | Paste last                 | Cmd+Ctrl+V | Shift+Alt+Z  |
  | View Diff (raw vs cleaned) | Fn+D       | —            |
  | Cancel                     | Esc        | Esc          |

  It also says recordings under ~0.5 s are not saved, and that onboarding has users practice the hotkey in simulated Gmail and Notion — [Wispr UX reference](https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md)

- **OpenWhispr:** the default is Globe/Fn on macOS, **Ctrl+Win** on Windows, Ctrl+Super on Wayland desktops (KDE, Hyprland), and F8 on GNOME and X11. Activation mode Tap or Hold, with **Tap the default**. The app explains conflicts ("already registered by another application", "may be reserved by your desktop environment") — [OpenWhispr hotkeys](https://docs.openwhispr.com/help/dictation/hotkeys.md)
- **Handy:** hold to record and release to stop, _or_ tap to toggle, with hold-only and toggle-only modes available. fn/Globe shortcuts work only on Apple keyboards. On Wayland, global shortcuts must be set through the desktop environment — [Handy README](https://raw.githubusercontent.com/cjpais/Handy/main/README.md)
- **Apple Dictation:** press **Fn twice** to start/stop (customizable). A mic icon appears by the cursor, or a tone plays when ready. Auto-stops after 30 s of no speech — [Apple Support](https://support.apple.com/guide/mac-help/mh40584)
- **Claude Code:** Space in hold mode (key-repeat warmup) or tap mode, rebindable. Bare letter keys are discouraged for hold. Modifier combos have no warmup. Caps Lock can't be bound in terminals — [Claude Code docs](https://code.claude.com/docs/en/voice-dictation)
- **Right Alt / AltGr:** OpenWhispr's key listener handles layouts where Windows sends a synthetic Left Ctrl before Right Alt (prior report). This makes Right Alt a risky default on Spanish and other AltGr layouts — [OpenWhispr key listener](https://github.com/OpenWhispr/openwhispr/blob/main/resources/windows-key-listener.c)

**Indicators and sounds**

- **Wispr Flow bar** (per the third-party UX reference):
  - bottom-center narrow pill, shown by default and hideable;
  - while listening, white vertical bars move with input level;
  - on release the bars freeze, with **no separate "thinking" state** — the pasted text is the success state;
  - a short start ping, no documented stop sound, no haptics.

  — [Wispr UX reference](https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md). Clicking the bar starts hands-free dictation — [Wispr hands-free doc](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free)

- **Superwhisper recording window:** resize toggle, **live waveform** ("a moving waveform means your mic is working"), mode display, Stop (same shortcut) and **Cancel (Esc)**. Cancelling a recording **under 30 s is immediate; longer ones ask for confirmation**. With realtime-capable models, words show as you speak, and an indicator lights when clipboard or selected text is captured as context. The **mini window** can stay on screen as an idle indicator, reveals stop on hover, and offers Expand / Settings / History on right-click — [Superwhisper rec window](https://superwhisper.com/docs/get-started/interface-rec-window)
- Superwhisper users have asked for the selected mic to be shown in the recording window — [Superwhisper feedback](https://superwhisper.userjot.com/board/p/easierautomatic-way-to-change-mic-input) — and for a "minimal small recording indicator next to cursor" — [Superwhisper feedback](https://superwhisper.userjot.com/board/p/minimal-small-recording-indicator-next-to-cursor)
- **Claude Code:** the prompt cursor becomes a bar that rises and falls with mic level, disabled under `prefersReducedMotion`. Footer states: `keep holding…`, `listening…`, `● REC · tap to send`. Explicit stop-reason messages include "dictation stopped after 1m with no new words" and "lost the microphone" — [Claude Code docs](https://code.claude.com/docs/en/voice-dictation)
- **Handy:** optional "Audio Feedback" sounds; overlay position configurable including "None" (disabled by default on Linux). The overlay must be non-focusable (prior report) — [Handy README](https://raw.githubusercontent.com/cjpais/Handy/main/README.md)

**Cancel, undo and error feedback**

- **Claude Code:** Esc or Ctrl+C cancels, discards the transcript and **restores the prompt to its pre-recording state**, and also works while a finished recording is still processing. The cancel press has no other side effect. After three failures in 10 s, voice pauses with a clear message. A "No audio detected from microphone" message is kept separate from "connection failed", because the earlier conflation misled users — [Claude Code docs](https://code.claude.com/docs/en/voice-dictation)
- **Accidental-tap guards:** Claude Code tap mode auto-submits only if the transcript has ≥3 words. Wispr treats a very short press as an accidental tap that submits nothing, and pressing again within 0.5 s of starting cancels rather than pasting — [Claude Code docs](https://code.claude.com/docs/en/voice-dictation); [Wispr docs](https://docs.wisprflow.ai/articles/3566082841-fix-missing-first-words-in-transcriptions); [Wispr hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free)
- **Recovery:** Wispr's Flow Hub lets you play the audio of each dictation and retry (needs ≥5 s; kept 14 days). Handy saves transcripts to History when paste fails, e.g. into admin apps — [Wispr docs](https://docs.wisprflow.ai/articles/3566082841-fix-missing-first-words-in-transcriptions); [Handy README](https://raw.githubusercontent.com/cjpais/Handy/main/README.md)

**Live partial text**

- Wispr does not stream partials into the field; cleaned text is inserted once — [Wispr UX reference](https://cdn.jsdelivr.net/npm/@agent-native/core@0.124.6/corpus/templates/clips/desktop/design-refs/wispr-ux.md)
- Claude Code streams dimmed partials into its own input box — [Claude Code docs](https://code.claude.com/docs/en/voice-dictation)
- Superwhisper shows them in its window with realtime models — [Superwhisper](https://superwhisper.com/docs/get-started/interface-rec-window)
- HN users call the preview important for trust and ask for "unfocused floating previews" — [HN 50009740](https://news.ycombinator.com/item?id=50009740)

**Philosophy**

- Wispr calls Flow "an invisible user interface". The value is not needing to check output before using it, and the goal is a "habit forming, easy to learn interaction", plus calibrated-uncertainty cues telling users _when and what to review_ — [Wispr technical challenges](https://wisprflow.ai/post/technical-challenges)

### Inferences

- **Default hotkeys for this tool:**
  - Windows: **Ctrl+Win held** (industry convention, no typing side effects, Start menu suppressed).
  - macOS: **Fn/Globe held** (needs the Fn listener; Apple keyboards only), with Ctrl+Opt as the fallback.
  - Linux: Ctrl+Super (Wayland, registered via the desktop environment) or F8 (GNOME/X11).
  - Avoid Right Alt on AltGr layouts (Spanish) and bare letter or Space keys for global use.
  - Read-aloud: a separate chord, e.g. Ctrl+Win+Shift or the macOS-like Option-Esc / Alt+Esc. Pressing it again during playback stops (Apple's and Parrot's precedent).
- **Modes:** hold-to-talk as the primary mode; double-tap within 500 ms latches hands-free; Esc cancels; ignore recordings under ~300-500 ms (accidental taps).
- **Live text:** show it in the floating pill, not in the target field. Inserting partials into arbitrary apps via clipboard would be fragile and would pollute undo. The pill gives the trust benefit without touching the target app.
- **Undo:** insert the final text with a single paste so the app's own Ctrl+Z removes it in one step. Offer "paste last" and a history in the tray as recovery. I found no product that implements a global "undo last dictation"; Wispr has "View Diff" and "Paste last" instead.
- **Feedback:** a start sound plays only when capture is truly live (after BT wake). Show the level meter so users see the mic works, and say _why_ recording stopped. Make the "processing" state invisible when it is under ~150 ms; show a spinner only after ~300 ms to avoid flicker. The 300 ms threshold is inference, not sourced.

### Gaps

- No quantitative review or survey data on which specific design decisions users praise most. Evidence is docs, design references and scattered HN comments.
- No first-party Wispr spec of the Flow bar; the visual details come from a third-party reference.
- No source documents a global undo-last-insertion feature in any dictation app.
- No source on Linux keyboard conflicts beyond OpenWhispr's defaults.

## 5. Accessibility and "calm" design principles

### Takeaway

The best tools are tray/menu-bar apps that stay out of sight. They use a tiny optional indicator, honor reduced-motion, stop automatically on silence or time limits with an explanation, keep history and audio for recovery, and default to safe behavior (no auto-submit for short transcripts, cancel that restores state).

### Cited Findings

- Claude Code:
  - honors `prefersReducedMotion` for its mic-level animation;
  - shows its "hold space to speak" hint only during the first three sessions;
  - auto-stops after 60 s with no new words or 10 min total, explaining why;
  - keeps unsent text rather than discarding it.

  — [Claude Code docs](https://code.claude.com/docs/en/voice-dictation)

- Apple Dictation auto-stops after 30 s of no speech. Speak Selection's controller defaults to appearing only while speaking — [Apple Dictation](https://support.apple.com/guide/mac-help/mh40584); [Apple Speak Selection](https://support.apple.com/guide/mac-help/mh27448)
- Superwhisper's mini window can persist as a small idle indicator or be expanded on demand — [Superwhisper](https://superwhisper.com/docs/get-started/interface-rec-window)
- Wispr's Flow bar is visible by default but hideable. Wispr frames the product as an "invisible user interface" and designs onboarding around habit formation — [Wispr hands-free](https://docs.wisprflow.ai/articles/6391241694-use-flow-hands-free); [Wispr technical challenges](https://wisprflow.ai/post/technical-challenges)
- Wispr offers a "Mute all audio while dictating" option and leaves an existing mute untouched — [Wispr AirPods doc](https://docs.wisprflow.ai/articles/8533503284-knwon-audio-playback-airpod-issues-ios-macos)
- Superwhisper's "Automatically increase microphone volume" works only with the system default device — [Superwhisper essential settings](https://superwhisper.com/docs/get-started/essential-settings) (search summary)

### Inferences

- **Calm defaults:**
  - tray-only, with no main window after onboarding;
  - pill shown only while active (optionally a tiny idle dot);
  - start ping on, stop sound off;
  - reduced motion respected;
  - auto-mute or duck media while dictating as opt-in, never on by default;
  - history kept locally with an easy "paste last";
  - models kept warm while the machine is plugged in, with an opt-in idle-unload for gamers;
  - clear plain-language error toasts ("Mic is silent — check input device") instead of silent failures.
- **Accessibility:** support both hold and toggle (holding a key is hard for some motor impairments). Make every hotkey rebindable. Give the read-aloud controller keyboard shortcuts for pause, skip sentence and speed, following Apple's Speak Selection precedent. Highlight words or sentences in a floating reader view when the source app can't be highlighted in place.

### Gaps

- I found no formal accessibility guidance (e.g. WCAG-derived) specific to system-wide dictation overlays, and no user research comparing hold and toggle for accessibility.
