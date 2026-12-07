# System-level audio capture on Windows for transcribing social-media video playback (fast, quiet, accurate)

Scope: OS-level routes for a local Windows 11 Tauri 2/Rust dictation app (Parakeet TDT 0.6B v3 via GGML/Vulkan, RTX 5070 laptop 8 GB, EN+ES, already uses UI Automation) to transcribe a browser/app video when the audio file cannot be obtained. Researched 2026-12-07. Most of the evidence on mute behaviour comes from developer GitHub PRs and issues (2025-2026), not from Microsoft documentation. Treat it as strong anecdotal evidence and confirm it with a 10-minute probe on the target machine.

## 1. WASAPI process loopback: which PID, and what happens under each kind of mute

### Takeaway

Process loopback captures one process tree from every endpoint. It needs Windows 10 build 20348+ (officially Windows 11) and no admin or driver. Mute and volume behave differently depending on the layer. **Session (Volume Mixer) mute or volume 0 makes the capture silent. Endpoint (device) mute or master volume 0 does not**, because the capture is taken after the per-session volume but before the endpoint volume. A muted Chrome tab is almost certainly silent too, because Chromium sends muted streams to a fake output stream that never reaches Windows. The "quiet" option that works without a driver: lower the target's session volume to about -80 dB, capture, then apply +80 dB gain in software.

### Cited Findings

- The new `ActivateAudioInterfaceAsync` initialization structure "makes it possible to restrict captured audio data to that rendered by a specific process and any of its child processes". An exclude flag captures everything _except_ that tree. "The capture is not tied to a specific audio endpoint." If the target has no render streams, "the capturing process receives silence". Usage: `ApplicationLoopback 1234 includetree Captured.wav`. The sample "requires Windows 10 build 20348 or later." — [Microsoft Learn, ApplicationLoopback sample (updated 2026-02)](https://learn.microsoft.com/en-us/samples/microsoft/windows-classic-samples/applicationloopbackaudio-sample/)
- OBS's win-capture-audio plugin "uses ActivateAudioInterfaceAsync with AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS". The structure is "only officially available on Windows 11", though "an updated version of Windows 10 2004 … or later" works. — [bozbez/win-capture-audio README](https://github.com/bozbez/win-capture-audio)
- OBS 28+ ships a built-in "Application Audio Capture (BETA)" source that captures a specific process instead of an endpoint (Windows 10 2004+ / 11). Users select Chrome etc. from a dropdown. — [StreamNeo guide (secondary)](https://streamneo.com/blog/how-to-capture-application-audio-in-obs)
- **Session mute or volume 0 gives silence.** A CI probe on windows-2022 with a virtual output produced these figures: unmuted -9.1 dBFS RMS; "muted before capture: -inf"; muted during capture went to -inf within about 1 s; session volume 0.5 gave -15.1 dBFS (peak halved, so linear scaling). Quote: "A muted session records digital silence, whether the mute comes before the capture or during it." "The capture follows the session's mute and volume within 0.5 s, both ways." "Windows has no per-app mute that leaves process loopback a signal." The session's own peak meter keeps showing signal while muted. Session mute/volume persists per app and device in the registry and survives process exit. — [spytify PR #641 (closed 2026-11-08)](https://github.com/spytify/spytify/pull/641)
- An independent probe agrees: "Process-loopback capture (exclude our pid) is taken AFTER the per-session mute". Muting dropped the capture from -14.0 dBFS to -inf within about 1 s. **Workaround that works:** session volume is applied linearly before capture, so "scaling by 1e-4 (-80 dB) and multiplying the capture back by 1e4 recovers the original signal". The speakers get only a -80 dB leak. Measured on a dev box: a tone dropped about 68 dB at the endpoint during the trick. Other details from the same PR:
  - "Process loopback captures a process's audio from EVERY endpoint", so the author used include mode per process.
  - Process loopback refuses the NOPERSIST flag.
  - Use a private session GUID for your own capture client so you don't inherit your own default session's volume (theirs was at 0.5, making the capture 6.5 dB low).
  - On builds older than 20348, or if activation fails, they fall back to muting output.
  - Side effect: OBS-style endpoint-loopback recorders would record near-silence during the trick.
    — [hyperwhisper-app PR #1895](https://github.com/ray-amjad/hyperwhisper-app/pull/1895)
- **Endpoint mute or master volume does not affect the capture.** The ALVR PR (exclude mode) reports capture "taken before the output device's volume, mute and format are applied". "The captured level is identical with the output muted, at 10 % and at 100 %". The PC speakers "can be muted separately". Windows delivered "48 kHz stereo 16-bit PCM". — [ALVR PR #3432](https://github.com/alvr-org/ALVR/pull/3432). EarPair saw the same thing: the level stayed at -43.0 dBFS when the default device was muted mid-stream. — [EarPair PR #3 (search summary)](https://github.com/milkman-wang/EarPair/pull/3). One project reported the opposite ("Mute silences loopback capture"); its mute type is unclear. — [RoomRelay issue #27 (search snippet only)](https://github.com/guicn555/RoomRelay/issues/27)
- Process loopback returns silence for streams tagged as call/communications audio (this hit Teams desktop). It doesn't matter for browser video. — [Glimpse PR #221 (search summary)](https://github.com/glimpse-hq/Glimpse/pull/221)
- **Chrome tab/site mute:** Chromium's audio service `OutputController` says that when local output is muted, audio is "diverted to |diverting*to_stream*|, or a fake AudioOutputStream". With the LOCAL_OUTPUT_TOGGLE path, "the new stream will be a fake one". `LocalMuter` "mutes a group of streams … ensures new group members are also muted." — [chromium services/audio/output_controller.h](https://chromium.googlesource.com/chromium/src/+/main/services/audio/output_controller.h), [local_muter.h](https://chromium.googlesource.com/chromium/src/+/main/services/audio/local_muter.h)
- Chrome's built-in mute now works per site ("Mute site"). Per-tab muting needs an extension. — [ghacks](https://www.ghacks.net/2019/04/27/mute-individual-tabs-in-google-chrome/)
- Chrome `tabCapture` extensions mute the tab by default while capturing (they can re-route it as audible). — [teamplanes/audio-capture-extension](https://github.com/teamplanes/audio-capture-extension)
- Rust: the `wasapi` crate (v0.28.0) lists "Loopback capture" and a `record_application` example ("Records audio from a single application"). It exposes `AudioClient::from_iaudioclient` for clients activated through `ActivateAudioInterfaceAsync` with the `windows` crate. The docs page doesn't explicitly name process-loopback activation. — [docs.rs/wasapi](https://docs.rs/wasapi/latest/wasapi/)

### Inferences

- **Which PID:** Chrome/Edge render audio from the audio-service _utility_ process, which is a child of the browser root process. Target the **browser root PID** (the parent of all chrome.exe processes, usually the process that owns the top-level window) with `PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE`. Targeting a renderer or tab PID would capture nothing. The app already uses UIA, so it can get the foreground window, then the PID, then walk up to the root (the process whose parent isn't the same exe). That covers Edge, Brave, Electron-based players and the Store apps of the social platforms. I didn't find a primary source naming the PID OBS resolves for Chrome. Include-tree on the root is the safe choice either way.
- **Silence ladder (no admin, no driver), best first:**
  1. Session-volume trick: set the browser's `ISimpleAudioVolume`/`IAudioSessionControl` to 1e-4, capture, multiply by 1e4. The capture is float internally, so precision loss at -80 dB is negligible. Restore the original volume on exit and crash, because the setting persists in the registry.
  2. Mute the output endpoint or set master volume to 0 (`IAudioEndpointVolume`). The capture keeps working, but every app goes silent and it changes user state.
  3. Route the browser to an unused endpoint through the undocumented per-app routing (section 2).
     Never use Volume Mixer mute, tab mute or site mute. All three silence the capture.
- The capture runs at the device mix rate (48 kHz float or 16-bit stereo). Downmix and resample to 16 kHz mono for Parakeet.
- Because process loopback is endpoint-independent, it also works when output goes to Bluetooth headphones. It keeps capturing when the user switches devices mid-video, which endpoint loopback (cpal's default-device loopback) does not.

### Gaps

- No Microsoft documentation states the session-vs-endpoint ordering. It rests on 3-4 independent developer probes, which agree with each other.
- I found no primary test of Discord/Teams screen-share audio or SoundVolumeView behaviour.
- I did not confirm whether cpal exposes process loopback. Treat it as no, and use `windows`/`wasapi` crates directly.
- I found no direct test of process loopback against a muted Chrome tab. The "silent" conclusion comes from Chromium source comments.

## 2. Silent capture: per-app routing to a virtual/null device, VB-CABLE-style drivers

### Takeaway

Windows' per-app output device ("App volume and device preferences" / Volume Mixer) is set through the undocumented `Windows.Media.Internal.AudioPolicyConfig` WinRT class (`IAudioPolicyConfigFactory::SetPersistedDefaultAudioEndpoint`). EarTrumpet and SoundVolumeView use the same class. It needs no admin, but Windows ships no null or virtual render endpoint, so you would need a real unused endpoint or a driver such as VB-CABLE, which needs admin to install. The session-volume trick in section 1 makes this mostly unnecessary.

### Cited Findings

- `winappaudiorouter` changes per-app output devices "by using the same path used by EarTrumpet/SoundVolumeView: Windows.Media.Internal.AudioPolicyConfig::SetPersistedDefaultAudioEndpoint". It can also read and clear these settings. — [PyPI winappaudiorouter](https://pypi.org/project/winappaudiorouter/1.1.0/)
- Earmark: per-app routing goes through IAudioPolicyConfigFactory, "an undocumented WinRT interface activated against Windows.Media.Internal.AudioPolicyConfig". It describes this as the same mechanism Windows' Volume Mixer device picker uses. The system default is set separately through `IPolicyConfigVista::SetDefaultEndpoint`. — [hoobio/earmark](https://github.com/hoobio/earmark)
- Microsoft documents that since Windows 10 users can "target a different endpoint for these roles to different applications using the App volume and device preferences page". — [Microsoft Learn, default audio endpoint selection](https://learn.microsoft.com/en-us/windows-hardware/drivers/audio/default-audio-endpoint-selection)

### Inferences

- Routing Chrome to a disconnected HDMI/DisplayPort audio endpoint, if the laptop exposes an "active" one, would give true silence without a driver. Disconnected endpoints usually report as unplugged and can't be selected, so this is unreliable.
- The IAudioPolicyConfig interface GUID has changed between Windows builds (EarTrumpet ships per-build GUIDs). Treat it as fragile, version-gate it, and keep the session-volume trick as the default.
- The undocumented routing has no advantage over the volume trick, and it persists per app. If the app crashes, Chrome stays routed to the wrong device, which is a worse failure than a volume left at -80 dB.
- VB-CABLE or a custom virtual audio driver gives the cleanest silence but needs an admin install and a signed driver. That conflicts with the "no admin/no driver" preference. Offer it only as an optional power-user path.

### Gaps

- I didn't find documented `SetPersistedDefaultAudioEndpoint` signatures and per-build GUIDs. They would come from the EarTrumpet source.
- No source confirms whether Windows 11 25H2/26H1 provides any built-in silent or null render endpoint. I assume it does not.

## 3. Speed: playbackRate limits, pitch, and ASR accuracy on time-compressed speech

### Takeaway

Chrome accepts `playbackRate` from 0.0625 to 16 and has used time-stretching (not muting) above 4x since Chrome 64. So a page script, extension or DevTools can push a YouTube/Reddit/X video well beyond the UI's 2x cap. Published ASR measurements on accelerated speech are thin. The only numeric Whisper data (one forum benchmark) shows **WER roughly flat up to 2x and degrading sharply at 3x (+15-25 pts) and 4x (unusable)**. Practical ceiling: about 2x with pitch-preserved playback. Rates up to about 3x are plausible if the app captures with pitch preservation _off_ and resamples back (see Inferences).

### Cited Findings

- Chrome 63+ throws `NotSupportedError` for playbackRate "either negative, less than 0.0625, or more than 16". Before Chrome 64, sound was muted below 0.5 or above 4x "as the quality degraded significantly". Chrome then moved to a time-stretch approach, so "sound doesn't need to be muted anymore". — [Chrome Developers, Media updates in Chrome 63/64](https://developer.chrome.com/blog/media-updates-in-chrome-63-64/)
- Firefox mutes outside 0.25-4.0 according to MDN. A Mozilla bug later made the threshold configurable (default 8). These sources conflict, so check current Gecko. — [MDN playbackRate](https://developer.mozilla.org/en-US/docs/Web/API/HTMLMediaElement/playbackRate)
- OpenAI-forum benchmark using the Whisper API with ffmpeg speed-up on 18-min English and 20-min Dutch Wikipedia readings, 3 runs each. WER (%):

  | Speed | English   | Dutch     |
  | ----- | --------- | --------- |
  | 1.1x  | 5.2-5.8   | 9.5       |
  | 1.5x  | 6.5-8.7   | 9.2       |
  | 2.0x  | 5.1-5.8   | 12.5-13.2 |
  | 3.0x  | 22.8-30.3 | 19.6      |
  | 4.0x  | 59-66     | 49-53     |

  Results were "inconsistent" at 3.1-3.2x (some runs about 98%). It's unclear whether atempo was used. — [OpenAI Community, "How Audio Speed Affects Transcription Accuracy"](https://community.openai.com/t/how-audio-speed-affects-transcription-accuracy-benchmark-insights/736920)

- gpt-4o-transcribe with ffmpeg `atempo=2.0` / `atempo=3.0` on one 40-min talk: "spot checks on the 2x and 3x versions looked solid". 4x was "comically unusable" (repetition). No WER was measured. — [George Mandis, dev.to](https://dev.to/georgemandis/openai-charges-by-the-minute-so-make-the-minutes-shorter-3e2l)
- A forum poster recommends 120-150% "if transcription accuracy is very important". — [OpenAI Community thread (search summary)](https://community.openai.com/t/a-crazy-idea-or-its-feasible-technique-that-saves-30-on-transcribe-costs/721722)
- A 2026 eight-model robustness study (EURASIP JASMP) found Conformer systems had the lowest WER on clean speech and "particularly stable behavior under moderate noise and accelerated speech". The Conformer-Transducer shows gains within time-stretch of about 0.7-1.7. Fast-Conformer was evaluated too. I couldn't get the per-factor numbers (paywall redirect). — [Springer, s13636-026-00458-1 (snippet)](https://link.springer.com/article/10.1186/s13636-026-00458-1)
- End-to-end models show a convex WER curve versus speed ("speech that is sped up or slowed down is harder to predict"). — [arXiv 2208.08509](https://arxiv.org/pdf/2208.08509)
- Human listeners: connected speech remains comprehensible at about 2x, and the limiting factor is word rate rather than compression ratio. — [Arons 1992, MIT Media Lab](https://www.media.mit.edu/speech/papers/1992/arons_AVIOS92_timecompressed_speech.pdf). At about 3x, normal-style speech produced 20.5% word errors for listeners. — [arXiv 1901.07239](https://arxiv.org/html/1901.07239v1)
- The Parakeet TDT 0.6B v3 model card doesn't mention speed-perturbation augmentation. — [HF model card](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3)

### Inferences

- **Pitch-off plus resample-back looks like the best route (needs testing).** With `video.preservesPitch = false`, the element should play the stream resampled, chipmunk-style, instead of WSOLA time-stretched. Capturing it at 48 kHz and resampling by the factor k restores the _original_ waveform at an effective 48/k kHz:
  - k = 2 gives 24 kHz and k = 3 gives 16 kHz. Both keep full bandwidth for a 16 kHz ASR model (8 kHz Nyquist), so there's in principle no information loss and the speaking rate is normal.
  - k = 4 gives 12 kHz (6 kHz bandwidth, mild loss). k = 6 gives 8 kHz (telephone band).

  By contrast, pitch-preserved WSOLA at 2-3x discards pitch-period segments. Time-stretching it back (rubberband/WSOLA) restores the rate, not the lost segments, and stacks a second set of artifacts. **Recommendation:** pitch off, k ≤ 3, exact resample by k. Fall back to pitch-preserved ≤ 2x if a site resets `preservesPitch`. I haven't verified that Chromium uses a plain resampler when preservesPitch=false. Test it with a known clip and compare WER at 1x, 2x and 3x.

- Throughput ceiling for playback routes is about 2-3x real time. A 10-min video takes 3.5-5 min plus seeks. Higher rates are limited by ASR accuracy, network buffering (MSE players may stall at high rates on slow links) and site players that clamp or reset the rate (YouTube's player API only offers ≤2x, but the underlying `<video>` element accepts more).
- Setting the rate requires the app to run JS in the page: an extension, a CDP `--remote-debugging-port` connection, or a bookmarklet. UIA alone can't set an arbitrary rate (it can only click the site's 2x control).
- Spanish has a higher syllable rate than English, so the usable speed factor for Spanish is probably lower (the forum's Dutch data degraded earlier at 2x). Default ES to about 1.5-2x.

### Gaps

- I found no published Parakeet/FastConformer WER-versus-playback-rate curve. I couldn't access the 2026 JASMP numbers.
- I found no measurement comparing WSOLA-restored with raw time-compressed input for ASR.

## 4. Windows 11 Live Captions and Chrome Live Caption as text sources (via UIA)

### Takeaway

Windows Live Captions (Windows 11 22H2+, on-device, works on any PC) exposes its text to UI Automation. The 4.2k-star LiveCaptions-Translator reads the `CaptionsTextBlock` element by polling and can hide the LiveCaptions window. Live Captions recognizes Spanish (es-ES, es-MX). Only _translation_ needs a Copilot+ PC. It's a useful zero-GPU fallback, but its accuracy is likely below Parakeet, and it's real-time only (1x). Chrome Live Caption is also on-device and supports Spanish. The early claim that it works when the tab is muted is unconfirmed, and the current help page suggests the volume must be on.

### Cited Findings

- LiveCaptions-Translator uses UI Automation: `GetCaptions` reads the element with AutomationId "CaptionsTextBlock", and a polling loop rereads it. — [DeepWiki on LiveCaptions-Translator](https://deepwiki.com/SakiRinn/LiveCaptions-Translator/8.1-windows-livecaptions-integration). A Python gist does the same with pywinauto: `child_window(auto_id="CaptionsTextBlock", control_type="Text")` on LiveCaptions.exe. — [gist](https://gist.github.com/ifree/ba6e4bbd4628a315de9096d4487b79bd)
- From the LiveCaptions-Translator README:
  - "After your first use, Windows LiveCaptions will be hidden by default." You must set its position to overlay, or "a display bug will occur … after hiding".
  - Requires Windows 11 22H2 and .NET 8. Works "without requiring a Copilot+ PC". "You must change the source language in Windows LiveCaptions!"
  - 4.2k stars.
    — [GitHub SakiRinn/LiveCaptions-Translator](https://github.com/SakiRinn/LiveCaptions-Translator)
- From the Microsoft Live Captions FAQ:
  - "All processing of audio and generation of captions … occurs on-device". It works offline.
  - "Live captions pays attention to the default sound output device configured in Settings > System > Sound". It captions "any audio that passes through your PC".
  - Speech recognition covers 22 locales, including Spanish variants. Translation needs Copilot+ PCs on 24H2+.
  - "Only speech detected in audio will be captioned". Resource-intensive apps "might impact the real-time behavior".
    — [Microsoft Support, Live captions FAQ](https://support.microsoft.com/en-au/windows/live-captions-frequently-asked-questions-faq-690e4fd3-d033-44eb-a735-9939516652a6); Spanish (Mexico) and Spanish (Spain) are listed — [Use live captions](https://support.microsoft.com/windows/use-live-captions-to-better-understand-audio-b52da59c-14b8-4031-aeeb-f6a47e6055df)
- Chrome Live Caption: "All audio and captions are processed locally, are never stored, and never leave your device." Extra languages download as language packs. The page says "To use live captions for videos that autoplay, turn on the video volume." — [Google Chrome Help](https://support.google.com/chrome/answer/10538231?hl=en). Launch-era (2021) coverage claimed captions work "even if the sound is muted". That may be outdated, or may refer to system mute rather than site mute. — [search summary of Chrome Live Caption coverage](https://blog.google/products/chrome/live-caption-chrome)

### Inferences

- Live Captions follows the default output device, which suggests endpoint-style loopback. It would then likely keep working with the endpoint muted or at master volume 0, but not with the browser's session muted or the tab muted. This is unverified. If it holds, the session-volume trick would also starve Live Captions, while master-volume-0 would not.
- As a source, Live Captions gives rolling, self-revising text (the caption block rewrites itself), so a reader must diff and stabilize lines. It's limited to 1x playback, because the model is tuned for natural rate. It's a good no-GPU fallback when VRAM is taken by the LLM.
- Chrome's caption bubble is a Views widget exposed to accessibility, so UIA can probably read it. I found no tool or documentation confirming this.
- Accuracy: no published WER for Windows Live Captions or Chrome Live Caption. Parakeet TDT v3 (EN LibriSpeech-clean 1.93%, ES FLEURS 3.45%) is likely better on social-media audio.

### Gaps

- No source confirms Windows Live Captions behaviour with the output muted.
- No source on reading Chrome's Live Caption bubble via UIA.
- No accuracy benchmarks for either captioner.
- Whether Live Captions still works on 25H2/26H1 at 2x playback is untested.

## 5. Real-time streaming transcription of loopback audio with Parakeet, and the 8 GB VRAM budget

### Takeaway

Parakeet TDT 0.6B v3 isn't a native streaming model, but NeMo supports chunked or buffered streaming with left and right context. Because video playback is not latency-critical, the simplest robust approach is VAD-segmented offline decoding of 10-30 s chunks, which keeps full v3 accuracy. If live captions are wanted, NVIDIA's cache-aware **Nemotron 3.5 ASR Streaming 0.6B** (June 2026) is multilingual, handles Spanish, has chunks from 80 ms to 1.12 s, and has an official q8_0 GGUF.

### Cited Findings

- Parakeet TDT 0.6B v3 covers 25 languages including Spanish (FLEURS 3.45%, MLS 4.39%). English LibriSpeech clean/other is 1.93/3.59, and the Open ASR average is 6.34. It handles up to 24 min with full attention (on an A100 80 GB) or 3 h with local attention. "To use parakeet models in streaming mode use this script" (chunk, left- and right-context parameters). It needs "at least 2GB RAM for model to load". — [HF nvidia/parakeet-tdt-0.6b-v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3)
- Nemotron 3.5 ASR Streaming 0.6B (released 2026-06-04, OpenMDW-1.1, commercial use OK):
  - Cache-aware FastConformer-RNNT, 24 layers, 40 locales.
  - Chunk sizes 80, 160, 320, 560 and 1120 ms. Spanish FLEURS WER by chunk: 4.87, 4.64, 4.39, 4.26, 4.11 (LangID).
  - Built-in punctuation and capitalization.
  - An official `q8_0.gguf` runs with NeMo-Speech.cpp.
  - About 240 concurrent streams at 80 ms versus 14 for buffered Parakeet RNNT 1.1B (H100).
    — [HF nvidia/nemotron-3.5-asr-streaming-0.6b](https://huggingface.co/nvidia/nemotron-3.5-asr-streaming-0.6b)
- The English-only nemotron-speech-streaming-en-0.6b offers 80/160/560/1120 ms chunks and reportedly beats Parakeet CTC 1.1B across chunk sizes. — [HF nvidia/nemotron-speech-streaming-en-0.6b](https://huggingface.co/nvidia/nemotron-speech-streaming-en-0.6b)
- NVIDIA FAQ latency figures (0.04 s and so on) come from a pipeline benchmark using Parakeet CTC 1.1B on 3×H100, not from these models. Don't quote them. — [NVIDIA perspectives FAQ](https://perspectives.nvidia.com/nemotron-speech/task/faq/open-asr-models-throughput-benchmarks/)

### Inferences

- For playback capture, pipe 16 kHz mono through a VAD (Silero) that cuts at pauses, with a 30 s maximum. Decode each segment offline with Parakeet TDT v3 through the existing GGML/Vulkan path. On an RTX 5070 a 30 s chunk decodes in far less than 1 s, so even 3x playback (90 s of audio per 30 s of wall time) has a lot of headroom. This keeps v3's offline accuracy without new models.
- Use Nemotron 3.5 streaming at 560 ms or 1.12 s only if live on-screen text matters. Its WER is near-offline at those chunk sizes, but it adds a second model and a new runtime (NeMo-Speech.cpp, not the current GGML/Vulkan port).
- VRAM estimate (no primary measurement found):
  - Parakeet 0.6B: about 0.7 GB weights at q8, about 1.2 GB at fp16, plus activations of a few hundred MB for 30 s chunks.
  - A 4B LLM at Q4_K_M: about 2.5 GB weights plus about 0.5-1 GB KV cache at 8k context.
  - Total about 4-5 GB, which fits in 8 GB alongside the Windows desktop's usage (about 0.5-1 GB). Running a streaming and an offline ASR model together adds about 0.7 GB more.
- Laptop RTX 5070 8 GB with the Radeon iGPU: keep both models on the NVIDIA GPU. Live Captions runs on the CPU/NPU and needs no VRAM.

### Gaps

- I found no measured VRAM or RTF figures for Parakeet TDT v3 GGML on Vulkan, or for Nemotron 3.5 GGUF on consumer GPUs.
- I found no WER for Parakeet v3 under NeMo's buffered streaming against offline decoding.
