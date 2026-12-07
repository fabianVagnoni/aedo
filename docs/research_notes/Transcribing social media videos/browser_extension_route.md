# Browser-extension companion route: getting the audio of the video the user is watching (Chrome/Edge/Firefox, MV3) to a local Tauri/Parakeet app

Researched 2026-12-07. Scope: Windows 11, Chrome/Edge (Chromium MV3) and Firefox. Tool budget was limited (about 23 calls), so per-site delivery details below rest on fewer primary sources than the browser-API sections. The Gaps sections say which points are unverified.

## 1. Can a content script tap the page's `<video>` element (captureStream / Web Audio)? Muted, high playbackRate, CORS tainting, MSE/blob sources

### Takeaway

On paper, `HTMLMediaElement.captureStream()` keeps capturing when the element is muted or not rendering, and time-stretches audio at rates other than 1x. In practice, Chromium has a history of bugs where a muted element gives silent captured audio. Cross-origin, non-CORS media produces silence through both captureStream and `MediaElementAudioSourceNode`. Chrome accepts playbackRate from 0.0625 to 16 and stopped muting audio at extreme rates in Chrome 64. Firefox mutes audio outside about 0.25 to 4x; a pref raised the threshold to 8x, but the release that shipped it is unconfirmed. Element capture is always real time relative to playback, so "faster than playback" means raising playbackRate, which time-compresses the audio. That hurts STT. The route is workable but fragile.

### Cited Findings

- The Media Capture from DOM Elements spec says: "Muting the audio on a media element does not cause the capture to produce silence", and "the audio level or volume of the media element does not affect the volume of captured audio." — [W3C mediacapture-fromelement editor's draft](https://w3c.github.io/mediacapture-fromelement/)
- Same spec: "Whether a media element is actively rendering content (e.g., to a screen or audio device) has no effect on the content of captured streams." — [W3C mediacapture-fromelement](https://w3c.github.io/mediacapture-fromelement/)
- Same spec: "Captured audio from an element with an effective playback rate other than 1.0 MUST be time-stretched", and "An unplayable playback rate causes the captured audio track to become muted." — [W3C mediacapture-fromelement](https://w3c.github.io/mediacapture-fromelement/)
- Same spec on cross-origin content: track contents "might become inaccessible to the current origin due to cross-origin protections". Such a track "MUST have a `muted` attribute set to `true`". In Web Audio, "only silence is transmitted into the audio context". UAs "MUST ensure that a change in the origin of media doesn't result in exposure of cross origin content." The draft calls itself incomplete and "not intended for implementation". — [W3C mediacapture-fromelement](https://w3c.github.io/mediacapture-fromelement/)
- Chromium bug "captureStream on a muted AudioElement is muted as well" (40717757), and bug 40724189, "AudioElement captureStream() audio no longer works for muted audio". In 40724189 a Chromium engineer pointed to spec text saying tracks may be muted, and a later AudioRendererImpl change kept rendering muted audio when it comes from a media stream. Whether the element-capture case was fixed could not be confirmed: the tracker page needs sign-in. — [Chromium 40717757](https://issues.chromium.org/issues/40717757); [Chromium 40724189](https://issues.chromium.org/issues/40724189) (search-snippet summary, not read in full)
- Firefox has an open or recent bug, "Changing original media element volume and mute should not affect audio captured through captureStream()" (Bugzilla 2010427), with a WPT in progress. So Firefox did not match the spec on this when the bug was filed. — [Bugzilla 2010427](https://bugzilla.mozilla.org/show_bug.cgi?id=2010427)
- A common workaround (blog-level, unverified): leave the element unmuted and route captured or Web Audio output through a zero-gain node, so the speakers stay silent and the samples stay non-zero. — [DEV Community](https://dev.to/nareshipme/why-your-browser-video-export-has-no-audio-and-the-fix-using-audiocontext-gain-node-5b80)
- Web Audio: a `MediaElementAudioSourceNode` must output silence when the media is CORS-cross-origin. Chrome logs that the source "outputs zeroes due to CORS access restrictions". Firefox logs "...has a cross-origin resource, the node will output silence." The usual fix is `crossOrigin="anonymous"` plus an ACAO header from the server. A content script cannot add that header to a third-party CDN. — [W3C Web Audio CR](https://www.w3.org/TR/2018/CR-webaudio-20180918/); [wavesurfer.js #2014](https://github.com/katspaugh/wavesurfer.js/issues/2014); [Bugzilla 937718](https://bugzilla.mozilla.org/show_bug.cgi?id=937718)
- Chrome playbackRate: Chrome 63 threw NotSupportedError for rates that were negative, below 0.0625 or above 16. Since Chrome 64, "Audio is not muted anymore for extreme playbackRate" (previously muted below 0.5 or above 4). — [Chrome blog: Media updates in Chrome 63/64](https://developer.chrome.com/blog/media-updates-in-chrome-63-64/) (2017; current bounds assumed unchanged but not re-verified)
- Firefox playbackRate: MDN says "Gecko mutes the sound outside the range 0.25 to 4.0". Bugzilla 1630569 raised the threshold to 8x and made it configurable via `media.audio.playbackrate.muting_threshold`. The search did not confirm which release shipped this, and MDN may be stale. Pitch correction is on by default (`preservesPitch`). — [MDN playbackRate](https://developer.mozilla.org/en-US/docs/Web/API/HTMLMediaElement/playbackRate); [Bugzilla 1630569](https://bugzilla.mozilla.org/show_bug.cgi?id=1630569)

### Inferences

- **MSE/blob sources are probably not tainted.** YouTube, and probably most of these sites, play through Media Source Extensions: the page's own JS fetches segments, which requires CORS read access, then appends bytes to a SourceBuffer under a `blob:` URL. The page script already has those bytes, so origin-clean rules should not silence captureStream or MediaElementSource for MSE playback. Plain `<video src="https://cdn...mp4">` without `crossorigin` is the case that gets tainted and silenced. Progressive-MP4 sites (TikTok and LinkedIn are likely candidates) are the risky ones for the captureStream route. The extension then has to re-fetch the URL itself (section 3). No source confirmed this; it follows from the spec logic above.
- Content scripts run in an isolated world but share the page's origin for DOM and media purposes. A content script calling `video.captureStream()` gets the same taint result as page script.
- **Speed.** Element capture runs at playback speed. At 16x in Chrome, the spec requires time-stretched (pitch-preserved) audio. Parakeet TDT was not trained on 16x-compressed speech, so accuracy would likely collapse. 1.5 to 2x may be tolerable, but that needs measuring. Undoing the time-stretch is impossible without artifacts. The 16x path also depends on the player buffering that fast, so it is network-bound, and players such as YouTube may change behaviour or quality at odd rates.
- Practical recommendation: treat captureStream as a "play-along" fallback at 1x to about 2x, not a fast path. Keep the element unmuted and silence it with a zero-gain node, or accept tabCapture semantics.

### Gaps

- No published measurements were found of captureStream audio fidelity at 4x, 8x or 16x in current Chrome, or of what Parakeet's WER is on time-stretched speech. This needs an in-house test.
- The current (2026) Chromium status of the muted-element captureStream silence bugs is unconfirmed (tracker requires login).
- Which Firefox release ships the 8x muting threshold, and whether Firefox's `mozCaptureStream`/`captureStream` honours mute, is unverified.

## 2. chrome.tabCapture and offscreen documents in MV3

### Takeaway

tabCapture works in MV3: the service worker calls `tabCapture.getMediaStreamId()` and an offscreen document consumes the stream. It needs a user invocation, such as an action click or the `activeTab` grant. It captures in real time while the tab plays, and capturing mutes the tab locally unless you route the audio back out. It cannot be faster than playback, so speed only comes from the page's playbackRate, with the same time-stretch problem. Captured audio is the full tab mix, ads included. Cross-origin tainting does not apply.

### Cited Findings

- Since Chrome 116, a stream ID from `getMediaStreamId` can be used in any frame of the same origin in the same render process, and "a stream ID obtained in a service worker can be used in an offscreen document." Stream IDs are single-use and expire after a few seconds. — [Chrome tabCapture API](https://developer.chrome.com/docs/extensions/reference/api/tabCapture)
- Capture "can only be called after the user invokes an extension", for example by clicking the action, which works like `activeTab`. For `targetTabId`, "Only tabs for which the extension has been granted the activeTab permission can be used." — [Chrome tabCapture API](https://developer.chrome.com/docs/extensions/reference/api/tabCapture)
- Once a tab stream is obtained, "audio in that tab will no longer be played to the user". To keep it audible, connect it via `AudioContext.createMediaStreamSource(stream)` to `destination`. Capture persists across navigations in the tab and ends when the tab closes or the stream stops. — [Chrome tabCapture API](https://developer.chrome.com/docs/extensions/reference/api/tabCapture)

### Inferences

- In this design, "muted" can mean the extension does not route captured audio back to speakers. The user hears nothing and capture still gets audio. That is the cleanest silent-capture mode on Chromium and sidesteps the element-mute bugs.
- The tab capture is a mixed post-render stream, so CORS/MSE origin doesn't matter. It works the same on every site, which makes it the most robust "play-along" route, with no per-site breakage.
- Firefox has no `tabCapture` (Chromium-only API, per general knowledge; not re-verified in this pass). On Firefox the element captureStream route or segment capture (section 3) are the options.

### Gaps

- Documentation does not say how tabCapture behaves when the user mutes the tab from the tab strip. Needs testing.
- No measurements were found of tabCapture at playbackRate above 1, or of the latency or quality of tab-captured Opus/PCM.

## 3. Reassembling the audio from the segments the browser already downloads (MSE hooking, webRequest observation, re-fetching)

### Takeaway

The most promising local route is a MAIN-world content script that hooks `SourceBuffer.appendBuffer()`. It copies the bytes the player already fetched and decrypted-free. It picks the audio SourceBuffer (`audio/mp4; codecs="mp4a..."` or `audio/webm; codecs="opus"`) and streams those segments to the desktop app. That is literally "the browser downloading what it was already going to download", it is bit-exact, and it needs no site URL logic. An open-source project, streamtap (MIT, alpha, 2026), does exactly this, with a native-messaging pairing plus a loopback WebSocket to a desktop sink. Its limit: you only get what the player buffers, so full capture still needs playback or seeking through the video. Re-fetching URLs independently is a new download and breaks often on YouTube (SABR, PO tokens).

### Cited Findings

- streamtap: a browser extension hooks `SourceBuffer.appendBuffer()` and hands the segments to a desktop app that writes them per SourceBuffer and remuxes with `ffmpeg -c copy`, reordering after seeks. Output is bit-exact, with no re-encoding. EME/DRM content is detected and skipped. Transport is a loopback WebSocket. On Windows the extension pairs with the app via a native-messaging host (Chrome/Edge/Brave) after the user approves pairing in the app, then receives the port and token automatically. It is alpha v0.1.0, verified only in Chrome on one hls.js site (ARD Mediathek), with unsigned Windows builds and no published release. A spike was dated 2026-10-31 and the repo has 201 commits. — [GitHub WKDSteve/streamtap](https://github.com/WKDSteve/streamtap)
- MSE players such as hls.js, Shaka and dash.js fetch HLS/DASH segments themselves and push them into a SourceBuffer, so the data is plaintext at that point. EME-encrypted segments stay encrypted in the SourceBuffer. — [Forasoft MSE guide](https://www.forasoft.com/learn/video-streaming/articles-streaming/media-source-extensions-mse); [W3C Media Source Extensions](https://www.w3.org/TR/media-source-2/)
- A hook must respect `updateend` sequencing (wait for updateend before the next `appendBuffer`). The hook should copy bytes and call through, without delaying. — [MDN appendBuffer source](https://github.com/mdn/content/blob/main/files/en-us/web/api/sourcebuffer/appendbuffer/index.md?plain=1)
- YouTube: yt-dlp's PO Token Guide says the `web` client "offers only SABR formats" and needs a PO token for GVS requests and subtitles. Logs show "YouTube is forcing SABR streaming for this client". The GVS PO token is session-bound, and the player token is bound to the video ID. YouTube extraction without a JS runtime is deprecated. — [yt-dlp PO Token Guide](https://github.com/yt-dlp/yt-dlp/wiki/PO-Token-Guide); [yt-dlp issue #16150](https://github.com/yt-dlp/yt-dlp/issues/16150); [yt-dlp issue #15793](https://github.com/yt-dlp/yt-dlp/issues/15793)
- Video DownloadHelper users report that YouTube downloads stopped working after a 4 March 2026 update while Instagram still worked. This is a user forum report. — [Mozilla support 1414995](https://support.mozilla.org/ro/questions/1414995)
- Reddit splits v.redd.it uploads into video-only `DASH_<res>.mp4` and audio-only `DASH_audio.mp4`, and silent posts have no audio file (third-party blog, not yt-dlp docs). — [DEV Community](https://dev.to/hiteshm_devapp/why-your-reddit-video-downloads-have-no-sound-and-how-to-fix-it-1ila)
- Firefox `webRequest.filterResponseData()` lets an extension monitor and modify response bodies. MV3 needs the `webRequestFilterResponse` permission (Firefox 110+). — [MDN filterResponseData](https://developer.mozilla.org/en-US/docs/Mozilla/Add-ons/WebExtensions/API/webRequest/filterResponseData)

### Inferences

- **Chrome vs Firefox body access.** Chromium's `webRequest`/`declarativeNetRequest` expose URLs and headers but not response bodies (general knowledge, not re-verified here). On Chrome the in-page hook, either appendBuffer or a `fetch`/XHR monkey-patch in the MAIN world, is the only non-debugger way to get the bytes. `chrome.debugger` (CDP `Fetch`/`Network.getResponseBody`) works but shows a persistent "is debugging this browser" banner. Firefox can additionally tee bodies via filterResponseData.
- **Why the appendBuffer hook beats URL re-fetching.**
  - YouTube's SABR protocol makes segment URLs non-replayable POST streams tied to session and PO tokens, so URL-based reassembly is a moving target.
  - The appendBuffer hook sees the demuxable fMP4/WebM after the player has done all of that.
  - For "without sitting through playback", the extension can drive the player: mute, then set a high playbackRate (Chrome allows up to 16x), or seek ahead stepwise, so it requests and appends every segment. Throughput is then network-bound, not real-time. The audio comes out bit-exact (not time-stretched), because the hook captures encoded segments, not rendered audio. That is the key advantage over sections 1 and 2.
  - Players may switch to lower audio bitrates or refuse very high rates. YouTube may also issue segments for audio-only. This needs testing per site.
- **Remaining "no-playback" option.** Read the player's manifest or progressive URL from the page (the `performance.getEntriesByType('resource')` URL list, `video.currentSrc`, or page JSON) and `fetch()` it from the content script with the page's cookies. This is a new download, issued by the browser, not the desktop app, so it satisfies "the desktop app itself must not fetch". It is the per-site, breakage-prone approach that downloaders use. It is plausible for progressive MP4 (TikTok, LinkedIn, some X/Instagram variants) and impractical for YouTube SABR.
- **Probable delivery per site** (from general knowledge; mostly not source-verified in this pass):

  | Site               | Delivery                      | Separate audio                                 |
  | ------------------ | ----------------------------- | ---------------------------------------------- |
  | YouTube            | MSE + SABR                    | Separate audio SourceBuffer (Opus/WebM or AAC) |
  | Reddit             | v.redd.it DASH/HLS via MSE    | Separate audio rendition (sourced above)       |
  | X                  | video.twimg.com HLS via MSE   | Separate audio playlists in newer posts        |
  | Instagram/Facebook | fbcdn DASH via MSE            | Separate audio representation                  |
  | TikTok             | Progressive MP4 (`tiktokcdn`) | Muxed audio                                    |
  | LinkedIn           | dms.licdn.com MP4 or HLS      | Unverified                                     |
  | Twitch             | HLS via MSE                   | Muxed TS/fMP4                                  |

- **DRM.** User-generated videos on these sites are not normally Widevine/EME-protected. Paid YouTube movies and some licensed content are. streamtap's approach of detecting EME (`MediaKeys` attached or `encrypted` events) and refusing is the right policy.
- **Muxed streams.** Where audio and video share one SourceBuffer (Twitch, some HLS), the desktop app must demux. In Rust that is pure crates (e.g., `symphonia`/`mp4` for AAC/Opus) or a bundled ffmpeg, not a network fetch.

### Gaps

- No primary sources were checked for current (Dec 2026) delivery formats on X, Instagram, Facebook, TikTok, LinkedIn or Twitch, for example yt-dlp extractor source files. Verify per site with DevTools before committing.
- No data was found on how YouTube's player behaves at 16x muted, for example whether it keeps appending audio or throttles, or whether SABR serves audio fast enough.
- No breakage-frequency statistics were found for appendBuffer-hook extensions. streamtap is too new to have a track record.

## 4. Bridge from extension to desktop app: native messaging vs localhost

### Takeaway

Native messaging is the safer and simpler bridge on Windows. The host is registered per user under HKCU with no admin rights, only listed extension IDs can launch it, and it uses stdio. Limits: Chrome allows 64 MiB per message to the host (Firefox 4 GB) and 1 MB per message from the host. Messages are JSON, so binary audio must be base64'd or chunked. A loopback WebSocket or HTTP server is an alternative for bulk data, but needs its own auth. streamtap uses native messaging to hand over a port and token, then WebSocket for bulk data.

### Cited Findings

- Chrome host manifest registry key: `HKCU\SOFTWARE\Google\Chrome\NativeMessagingHosts\<name>` (or HKLM). The default value is the manifest path. Chrome checks the 32-bit view first, then 64-bit. On Windows `path` may be relative to the manifest. — [Chrome Native Messaging](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging)
- Message limits: "The maximum size of a single message from the native messaging host is 1 MB"; "The maximum size of the message sent to the native messaging host is 64 MiB." — [Chrome Native Messaging](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging)
- A Chromium extensions-group thread notes the to-host limit changed to 64 MB in 2025, while MDN lists 4 GB for Firefox. — [chromium-extensions thread](https://groups.google.com/a/chromium.org/g/chromium-extensions/c/K2sP5eoMdBk)
- Firefox: "The maximum size of a single message from the application is 1 MB. The maximum size of a message sent to the application is 4 GB." `sendNativeMessage` cannot handle large messages; use `connectNative`. — [MDN Native messaging](https://developer.mozilla.org/Add-ons/WebExtensions/Native_messaging); [Bugzilla 1573034](https://bugzilla.mozilla.org/show_bug.cgi?id=1573034)
- Framing: UTF-8 JSON with a 32-bit native-order length prefix. On Windows stdio must be `O_BINARY`, and only stderr may carry logs. `connectNative` keeps one host process alive, while `sendNativeMessage` spawns a new process per message. Chrome passes the caller origin `chrome-extension://<id>` as argv[1] and `--parent-window=<handle>` on Windows (0 from a service worker). — [Chrome Native Messaging](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging)
- Security: `allowed_origins` lists exact extension IDs, with no wildcards. Native messaging is unavailable to content scripts, which must relay via the service worker. The service worker "must validate sender.origin or sender.url and sanitize the payload", because content scripts share a renderer with untrusted pages. — [Chrome Native Messaging](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging)
- Localhost route: Chrome 142 launched the Local Network Access permission prompt. Loopback-to-loopback (`http://localhost` page) does not trigger it. Edge documents that service-worker LNA requests need the origin to have been granted the permission in a window context. No extension-specific guidance was found. — [Chrome blog: Local Network Access](https://developer.chrome.com/blog/local-network-access); [Edge LNA](https://learn.microsoft.com/deployedge/ms-edge-local-network-access)
- VDH's companion app (vdhcoapp) is a native-messaging host. Its common failure is "Specified native messaging host not found", from manifest or registry placement. Snap Chromium doesn't support native messaging. — [vdhcoapp README](https://github.com/ryantig/vdhcoapp/blob/master/README.md); [VDH wiki: CoApp not recognized](https://github.com/aclap-dev/video-downloadhelper/wiki/CoApp-not-recognized/8096c3e44ae00e6ec9522aa0f6fee2b24ad6d0bc)

### Inferences

- **Architecture.** Since the Tauri app is already running, the native-messaging host should be a tiny separate stdio relay exe, not the GUI. It forwards to the running app over a Windows named pipe that has a per-user ACL. Otherwise Chrome launches a second app instance per `connectNative`.
- **Bandwidth.** Option one: decode in the extension (offscreen document, WebCodecs `AudioDecoder` or `decodeAudioData`) to 16 kHz mono PCM. That is 32 KB/s as int16 (about 115 MB/hour), or about 43 KB/s base64'd, sent in roughly 1 MB chunks. Option two: send the compressed AAC/Opus segments (about 16 KB/s at 128 kbps) and decode in Rust. That is about 10x less traffic and keeps decoding out of the browser.
- **Localhost listener risks.** Any local process, and potentially web pages if LNA is granted, can hit the port. If you use one, bind 127.0.0.1, use a random port and a 256-bit token handed over via native messaging (the streamtap pattern), and check the `Origin` header for `chrome-extension://<id>`/`moz-extension://<uuid>`. Native messaging alone avoids all of this.
- **Edge and Firefox registration.** Each browser needs its own registry key, e.g., `HKCU\Software\Microsoft\Edge\NativeMessagingHosts\...` and `HKCU\Software\Mozilla\NativeMessagingHosts\...`. Firefox manifests use `allowed_extensions` instead of `allowed_origins` (general knowledge; verify on MDN).

### Gaps

- Whether Chrome's LNA prompt applies to extension service workers or offscreen documents fetching `http://127.0.0.1` with host permissions was not confirmed.
- Exact Edge registry path and Firefox manifest field names were not re-fetched in this pass.

## 5. Existing open-source and local extensions that do this, and how often they break

### Takeaway

No existing extension was found that does the full job: capture the playing video's audio on social sites and transcribe it locally. The building blocks exist:

- Video DownloadHelper plus its native CoApp, the mature downloader. Per-site, and it breaks on YouTube.
- streamtap, an MSE appendBuffer tap plus a desktop sink. The architectural closest match, but alpha.
- In-browser Parakeet/Whisper runtimes (parakeet.js, browser-whisper, transformers.js).
- WhatsApp Parakeet Transcription, an MV3 extension that runs Parakeet locally on WhatsApp Web voice notes only.

### Cited Findings

- VDH's Chrome listing says the Chrome add-on does not download YouTube videos because of Chrome Web Store restrictions, and recommends the Firefox or Edge versions. — [Chrome Web Store: Video DownloadHelper](https://chrome.google.com/webstore/detail/video-downloadhelper/lmjnegcaeklhafolokijcfjliaokphfk?hl=en)
- VDH Firefox users report YouTube broke after a 4 March 2026 update, while Instagram still worked. Older threads report googlevideo streams detected but refused in Chrome, and crashes. — [Mozilla support 1414995](https://support.mozilla.org/ro/questions/1414995); [VDH Q&A: googlevideo](https://groups.google.com/g/video-downloadhelper-q-and-a/c/Ftw_9tudyhk)
- VDH's companion app (vdhcoapp, open source) runs ffmpeg-based processing and is installed as a native-messaging host for Chrome, Edge and Firefox on Windows, macOS and Linux. — [DeepWiki aclap-dev/vdhcoapp](https://deepwiki.com/aclap-dev/vdhcoapp); [vdhcoapp README](https://github.com/ryantig/vdhcoapp/blob/master/README.md)
- streamtap: an MSE tap to a desktop sink. Details in section 3. — [GitHub streamtap](https://github.com/WKDSteve/streamtap)
- WhatsApp Parakeet Transcription (Chrome Web Store) adds a "Transcribe" button to WhatsApp Web voice messages and "runs entirely on your device using WebGPU acceleration (when available)". — [Chrome Web Store listing](https://chromewebstore.google.com/detail/whatsapp-parakeet-transcr/jclpnlbgonmnhfocgmhjbaoeglooegjj)
- parakeet.js runs NVIDIA Parakeet TDT in the browser via ONNX Runtime Web (WebGPU encoder, WASM decoder). — [GitHub ysdede/parakeet.js](https://github.com/ysdede/parakeet.js); [HF discussion](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v2/discussions/56)
- browser-whisper (MIT) is a local WebGPU/WASM library for Whisper, Moonshine and Parakeet, using WebCodecs plus Mediabunny for decoding. It lists `parakeet-tdt-0.6b-v3 | ~1.26 GB | WebGPU only; 25 languages`. It takes files as input, not live tab capture. — [GitHub browser-whisper](https://github.com/tanpreetjolly/browser-whisper)

### Inferences

- In-browser Parakeet v3 is an option that skips the desktop app, but it duplicates the 1.26 GB model in browser storage and runs on whichever GPU WebGPU picks. That may be the Radeon iGPU rather than the RTX 5070 on a hybrid laptop, which conflicts with the "prefer NVIDIA" goal. Handing audio to the existing Tauri/CUDA pipeline is preferable.
- **Breakage pattern.** Downloaders that reconstruct per-site URLs break with every YouTube anti-bot change: SABR, PO tokens, and the n-parameter. That is the March 2026 VDH YouTube failure and the yt-dlp issue churn. The MSE tap and tabCapture are site-agnostic and should break far less, mainly when a site changes player architecture or adds EME.

### Gaps

- No primary source was read for "WhatSave" or other caption/transcript-extractor extensions. Caption extraction (YouTube timedtext) was outside this pass.
- No quantified breakage frequency was found for VDH per site.

## 6. Store policies and self-distribution on Windows

### Takeaway

The Chrome Web Store prohibits facilitating unauthorized download of copyrighted media and rejects YouTube-related downloaders in practice. A local transcriber that captures YouTube audio risks rejection even though it saves no video. Edge Add-ons and Firefox AMO are more permissive: VDH ships YouTube support there. Off-store options:

- Chrome: "Load unpacked" in developer mode. The `--load-extension` flag was removed in branded Chrome 137. Off-store force-install via policy requires a domain-joined or managed Windows PC.
- Firefox release: signing is mandatory, but AMO "unlisted" self-distribution signing is available. Unlisted add-ons pass automated validation and can be manually reviewed.

### Cited Findings

- CWS program policy: "Do not encourage, facilitate, or enable the unauthorized access, download, or streaming of copyrighted content or media." Video downloaders that don't explicitly violate policy "may be restricted from feature in the store, but will still be available." — [Chrome Web Store Program Policies](https://developer.chrome.com/docs/webstore/program-policies/policies); [CWS Featured Products](https://developer.chrome.google.cn/docs/webstore/program-policies/featured-products)
- In March 2026 a developer reported a CWS rejection for "Facilitating unauthorized access to or download of copyrighted content or media, specifically, YouTube" for an extension with transcript copying and thumbnail download. — [chromium-extensions group thread](https://groups.google.com/a/chromium.org/g/chromium-extensions/c/K17UE-7Bjgs)
- VDH's Chrome version excludes YouTube and points users to its Firefox and Edge versions. — [CWS: Video DownloadHelper](https://chrome.google.com/webstore/detail/video-downloadhelper/lmjnegcaeklhafolokijcfjliaokphfk?hl=en)
- From Chrome 137, `--load-extension` is removed in official branded Chrome builds. It still works in Chromium and Chrome for Testing. Google points developers to chrome://extensions "Load unpacked" in developer mode. — [PSA: Removing --load-extension](https://groups.google.com/a/chromium.org/g/chromium-extensions/c/1-g8EFx2BBY)
- Windows: "to automatically install an app or extension that's not in the Chrome Web Store, computers must be joined to a domain using Microsoft Active Directory". Samsung's equivalent policy doc mentions domain join, Azure AD or management enrollment. External-extension (registry) installs on Windows must have `update_url` pointing to the CWS. — [Google: Set Chrome app and extension policies (Windows)](https://support.google.com/chrome/a/answer/7532015); [Samsung ExtensionInstallForcelist](https://developer.samsung.com/browser/policy/extension-install-forcelist.html); [Chrome alternative distribution](https://developer.chrome.com/docs/extensions/mv2/external-extensions)
- Users of off-store extensions see "This extension is not listed in the Chrome Web Store and may have been added without your knowledge." — [chromium-extensions thread](https://groups.google.com/a/chromium.org/g/chromium-extensions/c/wp4A-6NC2QY)
- Firefox: release and beta builds install only signed extensions. Unsigned installs need Developer Edition, Nightly or ESR with `xpinstall.signatures.required=false`. Unlisted (self-distributed) add-ons are signed via AMO, not publicly visible, go through automated validation, and "are subject to manual review at any time". — [Firefox Extension Workshop: signing and distribution](https://extensionworkshop.com/documentation/publish/signing-and-distribution-overview/)

### Inferences

- **For a personal or single-user tool:**
  - Firefox: AMO unlisted signing is the cleanest; the XPI is permanent and auto-updatable.
  - Chrome/Edge: "Load unpacked" from a folder the Tauri installer drops is the realistic path. Chrome shows a developer-mode nag. The ID is pinned via the manifest `key` field, so the native-messaging `allowed_origins` stays stable.
  - Edge Add-ons is a possible public channel, since VDH distributes YouTube-capable builds there, but its policy text was not checked in this pass.
- **Store wording.** Framing the extension as "send the audio of the current tab to my local dictation app", with no file saving and no YouTube-specific features, is less likely to trip CWS copyright rules than a downloader. The March 2026 rejection shows even transcript features got flagged on YouTube, so CWS listing is a gamble.
- **Outdated info flagged.**
  - The Chrome 63/64 playbackRate notes date from 2017.
  - The MDN Gecko 0.25 to 4 range may predate the 8x pref.
  - VDH Q&A threads from 2018 to 2023 may be stale.
  - The native-messaging 64 MiB limit is a 2025 change, and many third-party docs still say 4 GB for Chrome.

### Gaps

- Microsoft Edge Add-ons policy on YouTube downloaders was not fetched.
- Whether Chrome 137+ also changed developer-mode unpacked loading, for example warnings or periodic disable prompts in 2026, was not checked.
- Firefox AMO's policy text on download/copyright-facilitating extensions (listed channel) was not fetched.
