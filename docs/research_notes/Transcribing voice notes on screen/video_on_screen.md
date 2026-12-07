# Transcribing a video visible on screen (YouTube and others) without playing it through: routes for a fully local Windows app

Context: Rust/Tauri desktop app, Parakeet TDT 0.6B v3 on an RTX 5070 laptop GPU, English and Spanish, no user data to cloud services. Research date 2026-12-07; older items are marked with their date. Source quality: Microsoft, Google, NVIDIA and yt-dlp maintainer pages are primary. Many 2026 "YouTube transcript" posts are vendor blogs, flagged where used.

## 1. Can a local app read YouTube's existing captions / "Show transcript" panel?

### Takeaway

Yes, but the reliable routes are the ones that ride on the user's own logged-in player: reading the transcript panel through the DOM or UI Automation, or catching the caption track the player already fetched. Fetching captions yourself from a desktop process now often fails. Since mid-2025, many caption URLs need a proof-of-origin (PO) token that only YouTube's player JavaScript (BotGuard) produces. The official Data API cannot download captions for videos you do not own. Captions are a cheap first source, but Spanish auto-captions are clearly worse than Parakeet, so ASR stays the quality path.

### Cited Findings

- **Official API is closed to third parties.** `captions.download` needs OAuth scopes `youtube.force-ssl` or `youtubepartner`, and "calling this method requires permission to edit the video's captions". You cannot pull captions of an arbitrary public video this way. — [YouTube Data API: captions.download](https://developers.google.com/youtube/v3/docs/captions/download)
- **PO token on timedtext (since 2025).** Caption-track `baseUrl`s carrying `exp=xpe` (or `xpv`) return an empty body unless a `pot=` token is added. yt-dlp added PO-token handling for subtitles in May 2025 and treats `xpe`/`xpv` as the signal. — [yt-dlp issue #13075 "Some subtitles require POT now?"](https://github.com/yt-dlp/yt-dlp/issues/13075); [youtube-transcript-api issue #592 (PoTokenRequired, v1.2.4, "no workaround available")](https://github.com/jdepoix/youtube-transcript-api/issues/592)
- youtube-transcript-api 1.1.0 (June 2025) added a `PoTokenRequired` exception, and Microsoft's markitdown had to upgrade to it after YouTube transcript access broke. — [microsoft/markitdown issue #1291](https://github.com/microsoft/markitdown/issues/1291); [transcriptfetch.com explainer (vendor)](https://transcriptfetch.com/youtube-transcript-api/errors/po-token-required)
- The token is generated at run time by YouTube's player code (BotGuard), not stored in a cookie. Requests then need `&pot=<token>&c=WEB&fmt=json3`. Rotating proxies or cookies on the same client request do not clear the gate. The suggested fallback is the transcript-panel (InnerTube "get_transcript"/browse) endpoint. — [DEV: why your transcript scraper returns empty strings (2026, community)](https://dev.to/jamhimself/why-your-youtube-transcript-scraper-started-returning-empty-strings-and-how-to-fix-it-in-2026-20ed); [youtube-transcript-api #592](https://github.com/jdepoix/youtube-transcript-api/issues/592)
- **What extensions actually do.** Open-source summarizer extensions read the YouTube DOM transcript panel first, then the transcript-panel endpoint, then caption tracks (json3/vtt), with retries. Another project intercepts the page's own `/api/timedtext` calls to get the transcript JSON. Because these run inside the page, the player's PO token is already attached. — [Mark7888/youtube-summarizer](https://github.com/Mark7888/youtube-summarizer); [avdan/youtube-transcript-summarizer](https://github.com/avdan/youtube-transcript-summarizer); [deepwiki: fimtestxyz extension](https://deepwiki.com/fimtestxyz/youtube-transcript_summariser_extension)
- Glasp markets a YouTube summary and transcript tool, but its page does not say how it extracts transcripts. I found nothing on Eightify's method. — [Glasp YouTube Summary](https://glasp.co/youtube-summary)
- **Spanish auto-caption quality.** A 2026 arXiv preprint measured YouTube's Spanish auto-captions across Latin American dialects: Mexican 18% WER; Chilean, Colombian, Peruvian and Venezuelan 20-22%; Argentinian 24%. The spread between dialects is up to 8 points. — [Dialect and Gender Bias in YouTube's Spanish Captioning System (arXiv 2602.24002)](https://arxiv.org/html/2602.24002v1)
- For comparison, Parakeet TDT 0.6B v3 reports Spanish WER of 3.45% (FLEURS), 4.39% (MLS) and 3.41% (CoVoST), and English 4.85% (FLEURS) and 6.34% (Open ASR average). — [HF model card nvidia/parakeet-tdt-0.6b-v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3)
- On mostly-English NPTEL lectures (2023), 75.6% of videos had YouTube ASR WER under 20%, against 84.0% for Whisper. — [arXiv 2307.10587](https://arxiv.org/pdf/2307.10587)
- **Terms of Service.** "Not permitted: access, reproduce, download, distribute… any Content except as expressly authorized by the Service…" and "access the Service using any automated means (such as robots, botnets or scrapers)". Effective 29 Nov 2023. Read from the Spanish-locale page. — [YouTube Terms of Service](https://www.youtube.com/static?template=terms)

### Inferences

- **Benchmark caveat.** The Spanish numbers are not same-audio comparisons: YouTube was measured on dialect speech, Parakeet on read and benchmark speech. Still, about 18-24% against about 3-5% is a large enough gap to say Parakeet will be clearly better on Spanish auto-caption videos. Manual (creator-uploaded) captions are usually better than either and are worth using when present.
- **Privacy split:**
  - _Downloads public content_: the app's own fetch of caption or audio data from YouTube. YouTube sees the video ID, the IP and possibly cookies; no transcript or other user data goes to our servers.
  - _Sends user data to a third party_: nothing, as long as the app only reads what the browser already received. Reading the transcript panel through UI Automation or a page script adds no new network traffic, because the panel is fetched by YouTube's own UI when the user opens it.
- **Best captions route: read the transcript panel.** Use UI Automation from the desktop app, or a small companion extension or content script. The panel exposes timestamped segments as text nodes. UIA needs the panel to be open, and the app could invoke the "Show transcript" button through UIA InvokePattern. Expect breakage when YouTube changes the DOM, and Chromium's accessibility tree for long panels may need scrolling or virtualization handling.
- **Self-fetching timedtext from Rust is not viable** without a JS runtime to produce PO tokens. That is the yt-dlp burden (section 2).
- **ToS.** Reading the visible page for the user's personal use is the lowest-risk interpretation. Automated fetching from a separate process arguably falls under the "automated means" clause. This is not legal advice.

### Gaps

- No primary source says what share of caption tracks carry `exp=xpe` as of Dec 2026. Reports range from "some subtitles" (2025) to broad (2026 blogs).
- No source on whether Chrome or Edge virtualize the transcript panel's accessibility tree. Needs a hands-on test with Accessibility Insights.
- No same-audio comparison of YouTube Spanish auto-captions against Parakeet v3.
- How Glasp, Eightify and NoteGPT extract transcripts is not publicly documented.

## 2. Getting the audio without playback (yt-dlp, browser cache, extensions, DRM)

### Takeaway

Downloading with yt-dlp is the only practical way to get YouTube audio without playing it, but it is fragile and heavy. It is fragile because YouTube needs JS challenge solving and is extending PO tokens to all clients. It is heavy because it needs an external JS runtime: Deno, which is itself entering end-of-support by about Oct 2027. It also explicitly conflicts with YouTube's ToS. Browser-side routes (media cache, `captureStream`, tab capture) all depend on playback, and DRM sites such as Netflix are closed.

### Cited Findings

- **External JS runtime required (since 2025.11.12).** Supported runtimes: Deno (the default; only Deno is enabled by default), Node, Bun, QuickJS and QuickJS-ng. The announcement (23 Sep 2025) gave minimums of Deno 2.0.0, Node 20, Bun 1.0.31 and QuickJS 2023-12-9; the current wiki lists Deno ≥2.3.0 and Node ≥22. The reason is that YouTube's player JS changed, so yt-dlp moved to an AST-based solver (the `yt-dlp/ejs` repo). Official PyInstaller `yt-dlp.exe` builds bundle the JS components but still need a runtime installed. — [yt-dlp announcement #14404](https://github.com/yt-dlp/yt-dlp/issues/14404); [yt-dlp wiki: EJS](https://github.com/yt-dlp/yt-dlp/wiki/ejs)
- **PO tokens.** "YouTube plans to enforce PO token requirements for all player clients." `web_safari` m3u8 formats might work without a runtime "for at least a little while longer", with no guarantee. — [yt-dlp #14404](https://github.com/yt-dlp/yt-dlp/issues/14404)
- PO-token provider plugins (e.g. bgutil, an HTTP sidecar) help. Their README says they don't get past IP-based sign-in checks on datacenter IPs; residential desktop IPs are less affected. — [AckermannM/acoustic-bot issue #7 (yt-dlp in 2026)](https://github.com/AckermannM/acoustic-bot/issues/7)
- **Deno end of support.** Deno's maintainers announced the runtime will get bug-fix and security releases for one more year (issue opened 9 Oct 2026). On 6 Dec 2026 maintainer bashonly said defaults likely won't change until near Oct 2027. Node and QuickJS stay supported. Any replacement must match Deno's permission model and handle PO-token generation, "which only Node and Deno have handled easily so far". — [yt-dlp issue #17799](https://github.com/yt-dlp/yt-dlp/issues/17799)
- Breakage is routine: 2026 troubleshooting guides list YouTube errors such as a missing runtime, "Sign in to confirm you're not a bot" and missing formats. — [vidkraken: yt-dlp not working (2026, vendor)](https://vidkraken.com/blog/yt-dlp-not-working)
- **ToS.** Downloading content outside what the Service authorizes, and automated access, are prohibited. — [YouTube ToS](https://www.youtube.com/static?template=terms)

### Inferences

- **Bundling cost (no source found for exact sizes).** yt-dlp.exe is tens of MB, a Deno or Node runtime is tens of MB more, and ffmpeg is needed for remuxing (though yt-dlp `-f bestaudio` gives m4a/webm that symphonia or ffmpeg can decode directly). Expect weekly updates. In practice the app needs a self-updater for yt-dlp, or must tell the user to install it. Shipping an auto-updating downloader also makes "local app" more complex to describe to users.
- **Rate of breakage.** YouTube-side changes have historically forced yt-dlp releases every few weeks. A bundled frozen copy will rot quickly.
- **Browser media cache (MSE/DASH): not usable.** YouTube streams fragmented audio and video via Media Source Extensions. Segments are appended in memory, are generally not persisted as a playable file in the HTTP cache, and only exist for ranges already buffered, which needs playback. (General knowledge; no source fetched.)
- **Extension with access to the media element.** `HTMLMediaElement.captureStream()`, `chrome.tabCapture` and `getDisplayMedia` produce a real-time stream of what is playing, so playback is still required (possibly at higher speed, see section 4). (No source fetched this session.)
- **DRM (Netflix, Disney+, Prime Video).** These use Widevine/PlayReady via EME. Decrypted audio is not exposed to page script, and capturing it is contrary to those services' terms and to anti-circumvention law in many places. Treat as out of scope; use a site's own subtitles if offered. (No source fetched this session.)
- **Other sites (Vimeo, news sites, social).** yt-dlp supports many extractors without the YouTube JS-runtime requirement; the announcement says "other sites are unaffected". The same legal caveats apply per site ToS.

### Gaps

- Exact current sizes of yt-dlp.exe, Deno and Node binaries were not verified.
- No public legal analysis was found for a desktop app invoking yt-dlp on the user's behalf in 2026 (e.g. the RIAA 2020 DMCA takedown and later GitHub reinstatement are older history and were not re-checked).
- No primary source was found on Widevine audio capture restrictions on Windows.

## 3. Determining which video the user means

### Takeaway

Combine three cheap local signals:

- **The foreground browser window's address bar**, via UI Automation (Chrome and Edge expose "Address and search bar" with a ValuePattern).
- **The Windows media session**, via GlobalSystemMediaTransportControlsSessionManager. It gives the source app and the title/artist that YouTube publishes through the Media Session API, and works for VLC and the Media Player app too.
- **Window title, and the element under the cursor or focus**, for disambiguation.

A companion browser extension (`chrome.tabs`) is the most robust option, but adds install friction.

### Cited Findings

- **Chrome and Edge address bar.** It can be found through UIA by the accessibility name "Address and search bar"; reading its value gives the URL. Edge uses the same name. The name may change between versions. — [AutoHotkey forum (UIA URL bar)](https://www.autohotkey.com/boards/viewtopic.php?p=526151); [AutoIt forum: URL from active tab regardless of browser](https://www.autoitscript.com/forum/topic/180432-getting-url-from-active-tab-regardless-of-browser)
- There is a Rust crate (`browser-info`) for reading the active browser URL. — [docs.rs browser-info 1.1.0](https://docs.rs/crate/browser-info/1.1.0)
- **Firefox is harder.** A Mozilla support thread notes that active-URL APIs are not exposed via scripting, and the extension alternative writes URLs on tab activation and update. Some tools fall back to an F6 + copy clipboard hack. — [Mozilla support 1067164](https://support.mozilla.org/af/questions/1067164); [Recent URL Firefox add-on](https://addons.mozilla.org/pl/firefox/addon/recent-url/)
- **Media sessions.** GlobalSystemMediaTransportControlsSessionManager gives access to playback sessions system-wide that integrate with SystemMediaTransportControls. Per session it exposes `SourceAppUserModelId` and `TryGetMediaPropertiesAsync` (title, artist…). The API is available in the Rust `windows` crate. — [Microsoft Learn: GSMTC SessionManager](https://learn.microsoft.com/en-us/uwp/api/windows.media.control.globalsystemmediatransportcontrolssessionmanager); [windows-docs-rs GSMTC Session](https://microsoft.github.io/windows-docs-rs/doc/windows/Media/Control/struct.GlobalSystemMediaTransportControlsSession.html); [Old New Thing, 8 Nov 2023](https://devblogs.microsoft.com/oldnewthing/20231108-00/?p=108980)
- Chrome reports artist and title to Windows for YouTube Music, but most other fields are empty. Chrome uses one System Media Controls instance shared by all tabs. — [Chromium issue 349310439](https://issues.chromium.org/issues/349310439); [chromium system_media_controls](https://chromium.googlesource.com/chromium/src/+/lkgr/content/browser/media/system_media_controls)
- YouTube uses the Media Session API, which is the likely source of the title passed to the OS. — [Mozilla bug 1461611](https://bugzilla.mozilla.org/show_bug.cgi?id=1461611)

### Inferences

- **Recommended resolution order:**
  1. Foreground window is a browser: read the address bar via UIA. If it matches `youtube.com/watch?v=`, `youtu.be/` or `/shorts/`, take the ID. If the URL is not YouTube, use the URL as is (for yt-dlp-supported sites) or fall back to playback capture.
  2. Otherwise, or as a cross-check: GSMTC sessions. If the source app is chrome/msedge/firefox, the title can be matched against the YouTube tab title. VLC and Media Player sessions point to a local file, but GSMTC usually does not expose the file path.
  3. Local players: get the file path from the window title (VLC shows the file name), from the process's open handles, or from Explorer selection (Shell `IShellWindows` / UIA for the selected item).
- Embedded YouTube players on other sites (news, blogs) won't show a youtube.com URL in the address bar. UIA can find the iframe, or a companion extension can read `iframe[src*="youtube.com/embed/"]`.
- **Element under the cursor.** `IUIAutomation::ElementFromPoint` returns the video element region in Chromium's accessibility tree, but usually not its source URL. It helps choose between several visible videos, but rarely gives the ID by itself.
- Windows 11 system Live Captions (the OS feature) captures system audio output, but it neither identifies nor fetches the video. (Not sourced this session.)

### Gaps

- Not verified: whether Firefox 13x exposes the urlbar value through UIA ValuePattern on Windows 11. Needs a test with Accessibility Insights.
- Not verified: whether Chrome's GSMTC session title for a regular YouTube video equals the page title, or includes the channel name as artist.
- How commercial summarizer extensions identify the video is not documented; they very likely use the tab URL via the extension API.

## 4. Faster-than-real-time if playback is needed: muted 2x play, process loopback, how Chrome Live Caption works muted

### Takeaway

Chrome Live Caption works on muted media because it taps decoded audio inside Chromium's renderer (`AudioRendererImpl` → `SpeechRecognitionClient::AddAudio`), before the OS mixer. External apps can't use that tap. WASAPI process loopback (Windows 10 build 20348+, i.e. Windows 11) captures one process tree's rendered audio. If the tab is muted in Chrome, Chrome likely renders no audio at all, so loopback gets silence. If the session is muted in the Windows volume mixer, behavior is undocumented and must be tested. The practical "fast" pattern is to play at up to 2x (YouTube's player max is 2x) with audio audible but captured per process, which gives about 30 minutes of capture for a 60-minute video. Download (section 2) or captions (section 1) are the only real "instant" routes.

### Cited Findings

- **Process loopback.** `AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK` includes or excludes audio rendered by a specified process and its child processes. Minimum client: Windows 10 build 20348. — [Microsoft Learn: AUDIOCLIENT_ACTIVATION_TYPE](https://learn.microsoft.com/en-us/windows/win32/api/audioclientactivationparams/ne-audioclientactivationparams-audioclient_activation_type)
- Microsoft's Application Loopback sample: if the target process has no audio rendering streams, the capturing process receives silence. — [Microsoft sample: Application loopback audio capture](https://learn.microsoft.com/en-us/samples/microsoft/windows-classic-samples/applicationloopbackaudio-sample/)
- Process loopback reportedly works for Chrome, Slack and Zoom, but returns zeros for the new Teams client (one user report). — [Windows-classic-samples issue #414](https://github.com/microsoft/Windows-classic-samples/issues/414)
- **Endpoint mute and loopback.** One report says muting the render endpoint silenced loopback, and whether endpoint mute sits before or after the loopback tap is driver-dependent (anecdotal). — [RoomRelay issue #27](https://github.com/guicn555/RoomRelay/issues/27); [Recall.ai WASAPI deep dive](https://www.recall.ai/blog/windows-wasapi)
- Chromium's own Windows loopback code mutes system audio during one capture mode and unmutes when capture stops. — [chromium audio_low_latency_input_win.cc](https://chromium.googlesource.com/chromium/src/media/+/master/audio/win/audio_low_latency_input_win.cc)
- **Chrome Live Caption internals.** `AudioRendererImpl` holds a `SpeechRecognitionClient` "used to send audio to the speech recognition service for caption transcription" (non-Android). The unit tests mock `AddAudio`. The commit log includes live caption support for muted streams, including autoplay-initiated ones. — [audio_renderer_impl.h (Debian mirror)](https://sources.debian.org/src/chromium/104.0.5112.79-1~deb11u1/media/renderers/audio_renderer_impl.h/); [renderer_impl_factory.cc](https://github.com/chromium/chromium/blob/main/media/renderers/renderer_impl_factory.cc); [audio_renderer_impl.cc git log](https://chromium.googlesource.com/chromium/src/+log/master/media/renderers/audio_renderer_impl.cc)
- Live Caption processes audio on-device with SODA, a closed-source library downloaded on demand (`libsoda` is not part of Chromium). — [Google support: captions in Chrome](https://support.google.com/chrome/answer/10538231?hl=en); [Arch bug FS#71495](https://bugs.archlinux.org/task/71495?dev=3741); [Google blog: Live Caption in Chrome (2021)](https://blog.google/products/chrome/live-caption-chrome)
- Press reports (2021) said Live Caption works "even if the audio is muted". One reviewer found muting the YouTube player itself stopped captions until unmuted. Google's help page tells users to turn on video volume for autoplaying videos. — [MakeUseOf](https://www.makeuseof.com/live-captions-chrome-desktop/); [ghacks (2021)](https://www.ghacks.net/?p=169138); [Google support](https://support.google.com/chrome/answer/10538231?hl=en)

### Inferences

- **Why Live Caption sees muted audio.** It sits in Chromium's renderer and gets decoded PCM before volume or mute is applied at the sink. Player-level mute in YouTube (`video.muted`) may stop the renderer path, which explains the ghacks bug. Chrome's tab mute is applied at the audio-output level, so the renderer still has PCM. An outside process cannot reach any of this.
- **Process loopback and mute:**
  - Chrome tab mute: Chrome most likely still opens the audio stream but writes silence, or does not render at all, so process loopback would capture zeros. Treat as not working until tested.
  - Windows volume mixer mute or volume 0 on Chrome's session: unknown. Windows applies session volume in the audio engine; whether the process-loopback tap is before or after it isn't documented. A quick test on the RTX laptop would settle it. If loopback sits before session volume, "silent fast capture" becomes possible.
- **Workable fallback that does not disturb the user.** Route the browser to a virtual or null audio endpoint and capture from it. Chrome has no per-tab output-device picker, but Windows "App volume and device preferences" can route a process to a different output. This requires a virtual audio driver (e.g. VB-Cable), which is a heavy install. Not recommended as default.
- **Speed.** YouTube's UI caps playback at 2x. Faster rates can be set via `video.playbackRate` from an extension or a devtools script; Chrome supports up to 16x but mutes audio above 4x. Parakeet accuracy degrades on time-compressed speech; 1.5-2x is probably acceptable, but this is unverified.
- **Streaming design.** Capture in chunks as playback progresses and run Parakeet incrementally. The transcript is then ready seconds after playback ends, and per-chunk GPU time is negligible (section 6).

### Gaps

- No authoritative source on whether process loopback captures a session muted in the Windows volume mixer, or a Chrome tab muted via tab mute. Must be tested.
- No source on the exact rate above which Chrome mutes audio for `playbackRate` (my recollection is 4x; unverified this session).
- No measured Parakeet WER on 1.5x/2x time-compressed speech.

## 5. Local files (Explorer, VLC, Media Player): transcribing the file directly

### Takeaway

Local files are the easy case. Once the path is known (Explorer selection, the VLC window title or handle, or drag-and-drop), decode the audio track directly and run Parakeet on the whole file with no playback. Use symphonia for the common audio codecs and ffmpeg for broad coverage. This is far faster than real time.

### Cited Findings

- GSMTC exposes media sessions from Windows apps (e.g. Media Player, VLC if integrated) with app ID and title, but not a file path. — [Microsoft Learn GSMTC](https://learn.microsoft.com/en-us/uwp/api/windows.media.control.globalsystemmediatransportcontrolssessionmanager); [Old New Thing](https://devblogs.microsoft.com/oldnewthing/20231108-00/?p=108980)
- Parakeet v3 accepts 16 kHz mono audio and handles up to about 24 min with full attention, or up to 3 h with local attention, in one pass. — [HF model card](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3)

### Inferences

- **Container and codec coverage (general knowledge; not re-sourced this session):**
  - **symphonia** (pure Rust) demuxes MP4/M4A, MKV/WebM, OGG and WAV, and decodes AAC-LC, MP3, FLAC, Vorbis and PCM.
  - **Opus** (common in WebM/YouTube downloads) is not decoded by symphonia's core decoders and needs libopus or ffmpeg.
  - **AC-3/E-AC-3/DTS** (common in MKV movie rips) need ffmpeg.
  - Pragmatic plan: symphonia first, ffmpeg (bundled `ffmpeg.exe` or the `ffmpeg-next` crate) as fallback. Resample to 16 kHz mono (e.g. `rubato`).
- **Finding the path:**
  - Explorer: `IShellWindows` → `IFolderView::GetSelection`, or UIA on the selected list item.
  - VLC: window title shows the file name. Its recent-files list or the `--extraintf http` interface can give the full path, but that is a config change; better to offer "drag file here".
  - Media Player app: no supported API for the current file path. Fall back to asking the user.
- **DRM-protected local files** (rare; e.g. purchased Movies & TV content) are not decodable. Skip them.

### Gaps

- Symphonia's Opus support status as of Dec 2026 was not verified.
- No verified way to get the current file path from the Windows 11 Media Player app.

## 6. Long-audio throughput: Parakeet TDT 0.6B v3 for 10-60 min on a consumer GPU

### Takeaway

Parakeet v3 is extremely fast: Open ASR Leaderboard RTFx is about 3,333 (batched, datacenter GPU). Even if a laptop RTX 5070 is one or two orders of magnitude slower, a 60-minute file takes seconds to tens of seconds. Memory, not speed, is the constraint. Full attention handles about 24 min per pass (stated on an A100 80 GB). For long files on an 8 GB laptop GPU, either switch to local attention (`rel_pos_local_attn`, [128,128]), which supports up to about 3 h, or chunk at about 2-5 min with overlap and merge using word timestamps. The model gives word, segment and character timestamps.

### Cited Findings

- **Model card:** 25 European languages including en and es, with automatic language detection. RTFx 3,332.74 on the Open ASR Leaderboard. Up to 24 min with full attention (A100 80 GB), or up to 3 h with local attention. Word, segment and character timestamps. At least 2 GB RAM to load. CC-BY-4.0. Released 14 Aug 2025. — [HF model card](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3)
- Technical report for Canary-1B-v2 and Parakeet-TDT-0.6B-v3. — [arXiv 2509.14128](https://arxiv.org/pdf/2509.14128)
- **AWS batch guide:** the 3 h figure is tied to an 80 GB A100, using `rel_pos_local_attn` with a [128,128] context. — [AWS ML blog: Parakeet-TDT and AWS Batch](https://aws.amazon.com/blogs/machine-learning/cost-effective-multilingual-audio-transcription-at-scale-with-parakeet-tdt-and-aws-batch/)
- **Attention kernels (2026 paper):** structure-aware relative-position attention kernels roughly double Parakeet-TDT-0.6B-v3 throughput on whole TED-LIUM talks, use about 1/5 of the memory, and leave WER unchanged (tested on H200). — [arXiv 2611.01182](https://arxiv.org/html/2611.01182)
- **ONNX int8 build:** a SmoothQuant int8 ONNX build reports long-audio WER of 7.5% against 7.8% for fp32, on 8 speeches of about 390 s each. — [Olicorne/parakeet-tdt-0.6b-v3-smoothquant-onnx](https://huggingface.co/Olicorne/parakeet-tdt-0.6b-v3-smoothquant-onnx)
- **Chunking risk (unverified):** one local test reportedly saw v3 drop whole sentences depending on how audio was chunked. — [openvoxai: best local STT 2026 (vendor/unverified)](https://openvoxai.com/blog/best-local-stt-transcription-models-2026)

### Inferences

- **RTX 5070 laptop (8 GB VRAM, Blackwell).** Full-attention memory grows quadratically with length, so 24 min on 80 GB does not transfer to 8 GB. Plan on chunking (e.g. 60-300 s windows, 5-10 s overlap, merge using TDT word timestamps), or local attention if the runtime used (ONNX/sherpa-onnx/onnx-asr vs NeMo) supports it.
- **Chunk boundaries.** Prefer cutting at VAD silences (Silero VAD) over fixed windows, which reduces the reported sentence-dropping risk.
- **Throughput estimate (not measured).** At an assumed effective RTFx of 200-1,000 on a laptop GPU with batch 1, 60 min of audio takes about 4-18 s of GPU time. Decoding and resampling the source file may take comparable time. Benchmark locally.

### Gaps

- No published RTFx or VRAM figures for Parakeet v3 on an RTX 5070 laptop GPU, or any 8 GB consumer GPU, for 10-60 min files. Benchmark in the local-voice repo.
- Whether ONNX exports used from Rust support the local-attention mode was not verified.
