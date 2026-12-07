# Existing products and UX for transcribing received voice notes and on-screen media

Research date: 2026-12-07. Many sources are vendor blogs selling competing tools; they are flagged as such. The WhatsApp Help Center pages (faq.whatsapp.com) would not render for the fetch tool, so the official FAQ wording is known only through secondary quotes. Older items carry their date.

## 1. WhatsApp's built-in voice message transcripts (platforms, languages, on-device, trigger, placement, status)

### Takeaway

WhatsApp launched on-device voice message transcripts on 21 Nov 2024. You turn them on in Settings > Chats > Voice message transcripts, then long-press a voice note and tap "Transcribe", and the text appears under the bubble. Spanish was supported from launch. Android and iOS have it fully. For Web, Windows and Mac, the FAQ (as quoted in Sept 2026) says it has "rolled out only to some devices". Sources disagree on whether it works on WhatsApp Web, and I found no confirmation for the native Windows app. A user on Windows desktop who can't use it today is the gap our feature would fill.

### Cited Findings

- **Launch and how to use it:** announced 21 Nov 2024. You enable it via Settings > Chats > Voice message transcripts, where you also pick the transcript language, then long-press a voice message and tap "transcribe". Transcripts are "generated on your device", so WhatsApp cannot access them. The rollout was global "over the coming weeks", starting with "a few select languages". — [WhatsApp blog](https://blog.whatsapp.com/introducing-voice-message-transcripts?lang=en)
- **Languages at launch (Nov 2024):** on Android, English, Portuguese, Spanish and Russian. On iOS 16+, English, Spanish, French, German, Italian, Japanese, Korean, Portuguese, Russian, Turkish, Chinese and Arabic, because iOS uses Apple's speech recognition. — [TechCrunch](https://techcrunch.com/2024/11/21/whatsapp-rolls-out-voice-message-transcripts) (via search summary)
- **Official FAQ (secondary reading):** it lists English, Portuguese, Spanish and Russian, says transcripts are generated on-device and protected by E2EE, and lists Windows among the platforms. — [WhatsApp FAQ](https://faq.whatsapp.com/241617298315321/?cms_platform=android) (page body would not render; content via search summary, so treat as unverified)
- **Android beta (July 2024, 2.24.15.5):** the feature first appeared here. It used downloadable language packs for English, Spanish, Portuguese (Brazil), Russian and Hindi, with on-device processing. — [WABetaInfo](https://wabetainfo.com/whatsapp-beta-for-android-2-25-4-15-whats-new/); [alternativeto](https://alternativeto.net/news/2024/7/whatsapp-beta-to-introduce-on-device-voice-message-transcriptions)
- **Automatic vs manual (beta, 2025):** Android beta 2.25.4.15 was building three modes. "Automatic" transcribes every incoming voice note, "Manual" (the current default) needs a tap on Transcribe, and "Opt out" gives none. iOS beta 25.12.10.70 showed a similar "choose how voice messages are transcribed" option. — [WABetaInfo Android 2.25.4.15](https://wabetainfo.com/whatsapp-beta-for-android-2-25-4-15-whats-new/); [WABetaInfo iOS 25.12.10.70](https://wabetainfo.com/whatsapp-beta-for-ios-25-12-10-70-whats-new/)
- **Web, Windows, Mac status (Sept 2026):** one vendor blog quotes the official FAQ, checked 24 Sept 2026, as saying transcripts on Web, Windows and Mac "have rolled out only to some devices and may not be available to you yet", with "no date for everyone". Where available, it is manual, one note at a time, in few languages. On Android it is off by default with 4 languages. — [ZapVox blog (vendor)](https://zapvoxia.com.br/en/blog/whatsapp-web-transcribe-audio)
- **Conflicting claim (June 2026):** a WhatsApp Web customization vendor says you can right-click a voice note on WhatsApp Web (or use the hover three-dot menu) and choose "Transcribe". The transcript "appears below the voice message within a few seconds", and a chevron icon expands or collapses it. Per this source, you must first enable the feature on the phone, which downloads a language pack of a few hundred MB, and transcripts sync to linked devices. It lists the languages as EN, ES, PT, RU, HI, FR, DE, IT, AR and JA. — [WWeb Customizer blog (vendor)](https://www.wwebcustomizer.com/blog/how-to-use-voice-message-transcripts-on-whatsapp-web-2026)
- **Contradicting claim:** another vendor's 2026 comparison says built-in transcripts are documented only for the Android and iPhone apps, with "no public source found for WhatsApp Web or Desktop". — [Kaption blog (vendor)](https://kaptionai.com/blog/en/best-whatsapp-voice-note-transcription-pc-compared/)
- **Offline use and new languages:** a later Android beta report says language support was expanded and that no internet connection is needed. The date and platform scope are unclear. — [The News PK](https://www.thenews.com.pk/latest/1416554-whatsapp-adds-more-languages-to-voice-transcriptions) (via search summary)

### Inferences

- WhatsApp's UX is the reference pattern: per message, a context-menu "Transcribe", the result inline under the bubble, collapsible, with an optional automatic mode. Users of WhatsApp on phones already expect "text under the bubble".
- On Windows, the native app's transcript (if it exists) depends on a phone-side setting and a staged rollout. A local tool that works on any voice note regardless of WhatsApp's rollout or language choice still has value. Spanish and English are both covered natively where the feature exists, so our advantage is availability on desktop, plus speed and accuracy with Parakeet, not language coverage.
- Because WhatsApp transcribes on-device, it sets a privacy bar. Users will compare any cloud extension unfavourably. Our fully local approach matches it.

### Gaps

- I could not read the official FAQ text directly. The exact current platform list (does the native Windows app have it in Dec 2026?) is unconfirmed. Secondary sources conflict.
- I found no first-party statement on transcript accuracy, maximum note length, or whether the automatic mode shipped to stable.

## 2. Other messengers and OS features: Telegram, iMessage, Signal, Google Messages, Samsung, Pixel, Live Caption, Windows Live Captions, Chrome Live Caption

### Takeaway

Messenger transcription is per bubble with a button or menu, and the text appears inline under the bubble or expanded from it. Telegram has a →A button and does the work in the cloud, with Premium-only unlimited use. Google Messages and iOS can transcribe automatically. OS-level caption tools like Windows Live Captions and Chrome Live Caption take the opposite approach. They caption whatever audio is playing, in a docked or floating band, entirely on-device, but you must play the media, and Windows does not save the text.

### Cited Findings

- **Telegram (June 2022):** Voice-to-Text launched as a Premium feature ("Voice messages can be converted to text"), with the ability to "rate transcriptions to help improve them". — [Telegram blog](https://telegram.org/blog/700-million-and-premium)
- **Telegram free tier (late 2023):** free users got limited transcriptions, reported as 2 per week. You tap the →A icon on a voice message to get the text. Premium stays unlimited. — [Engadget](https://www.engadget.com/telegram-now-offers-all-users-limited-transcriptions-of-voice-messages-185114448.html?src=rss); [PhoneArena](https://www.phonearena.com/news/Telegram-expands-voice-transcription-to-free-users-and-adds-new-features_id153129)
- **Telegram API:** the API exposes a free-trial counter, configured server-side as `transcribe_audio_trial_weekly_number`, with a weekly reset. Transcription is a server call (`messages.transcribeAudio`), so it runs in the cloud. — [Telegram API docs](https://core.telegram.org/constructor/messages.transcribedAudio?layer=1)
- **iOS 17 (June 2023):** "audio messages are transcribed automatically", so the recipient can read them right away. Apple says Live Voicemail transcription is on-device. — [Apple Newsroom](https://www.apple.com/ca/newsroom/2023/06/ios-17-makes-iphone-more-personal-and-intuitive/)
- **Google Messages (Pixel 7 launch, 2022, then some Samsung phones such as S22 and Z Fold 4):** voice message transcription is on by default on supported devices. The transcript sits above the audio clip and is hidden until expanded. It runs on-device ("transcript contents aren't sent to Google"). Languages started as EN, JA, DE and FR, with Spanish added later. — [Android Central](https://androidcentral.com/apps-software/how-set-up-voice-message-transcription); [Google blog](https://blog.google/products/pixel/calling-messaging-pixel-7/); [Android Authority](https://androidauthority.com/audio-message-transcription-pixel-3225866)
- **Windows 11 Live Captions:**
  - **Trigger:** Win+Ctrl+L, Quick Settings, or Settings > Accessibility > Captions.
  - **Placement:** the window docks at the top or bottom of the screen, reserving space so other apps are not covered, or floats anywhere.
  - **Microphone:** mic audio is optional and off by default each session.
  - **Privacy:** "Audio, voice data, and captions never leave your device." Generated captions are not stored, and the support page describes no save or copy feature.
  - **Requirements and languages:** Windows 11 22H2+. Spanish (Mexico and Spain) is supported. Translation from 40+ languages into English, and from 27 into Simplified Chinese, needs a Copilot+ PC on 24H2+.
  - **Limits:** it follows the default output device and only captions speech. — [Microsoft Support](https://support.microsoft.com/en-us/windows/use-live-captions-to-better-understand-audio-b52da59c-14b8-4031-aeeb-f6a47e6055df)
- **Live Captions translation rollout:** early Dev Channel builds limited translation on AMD and Intel Copilot+ PCs to systems with English as the primary language (Dec 2024 to 2025). This may be outdated. — [Windows Insider blog](https://blogs.windows.com/windows-insider/2024/12/18/releasing-real-time-translation-in-live-captions-to-more-copilot-pcs-in-the-dev-channel/)
- **Chrome Live Caption (desktop):** you turn it on in Chrome Settings > Accessibility. Language packs are downloaded via "Manage languages", Spanish is supported, and "Live Translate" can translate captions. Audio and captions are processed locally. It captions media playing in Chrome, including WhatsApp Web voice notes, but only while they play. — [Google Chrome Help](https://support.google.com/chrome/answer/10538231?hl=en)

### Inferences

- There are two archetypes:
  - Item-centric: pick a message, get text inline. Used by WhatsApp, Telegram, Google Messages and iOS.
  - Stream-centric: caption whatever is playing in a separate band. Used by Windows Live Captions and Chrome Live Caption.
- Our "point at it without playing it" request is item-centric, but on desktop no OS feature offers that across apps. Live Captions needs playback, which defeats the "without playing it" goal, and it keeps no history.
- Inline or expandable placement next to the bubble is the universal messenger convention. A desktop tool that cannot write into WhatsApp's UI will need a nearby popup or tooltip anchored to the pointed item, which is the closest substitute.

### Gaps

- Signal, Samsung's own Messages and Pixel Recorder, Android/iOS Live Caption: not researched in this pass because of the tool budget. I found no source on Signal voice note transcription.
- iOS audio message transcription languages: not found.
- Telegram Desktop specifics (whether the →A button exists on Windows desktop, exact text placement): not confirmed by a primary source.

## 3. Desktop transcription apps: file, drag-and-drop, system audio, "under cursor", WhatsApp handling

### Takeaway

No surveyed desktop dictation or transcription app offers "transcribe the voice note under my cursor". The common pattern is file-based: drag a file in, pick "Transcribe File", or right-click it in Explorer or Finder. For WhatsApp, that means first downloading the voice note as .ogg or .opus. Push-to-talk dictation apps (Wispr Flow, and Handy in its current README) don't do files at all. Superwhisper is the only one with explicit Windows Explorer integration.

### Cited Findings

- **MacWhisper (macOS only):** you drag and drop audio or video files, including OGG and OPUS (WhatsApp's voice note formats), and transcription starts immediately on-device. A third-party guide's WhatsApp workflow is to download the voice note from WhatsApp for Mac or Web (it saves as .opus or .ogg) and then drag it in. It works on files only, not live audio. — [App Store](https://apps.apple.com/us/app/whisper-transcription/id1668083311?platform=mac); [whisper.cpp discussion #420](https://github.com/ggml-org/whisper.cpp/discussions/420) (2023 request for OGG for WhatsApp and Telegram notes, plus a stereo-file bug report, possibly fixed since)
- **Superwhisper (macOS and Windows):** the Windows tray icon has "Transcribe File". In Windows File Explorer you right-click and choose "Transcribe with Superwhisper" (under "Show more options" on Win11) or "Open with". On macOS there is a menu bar item, Finder "Open With", and a CLI (`superwhisper transcribe file.mp3`). Opus is recommended on Windows. Files go through the active "mode" (model plus AI formatting). It is a Pro feature. — [Superwhisper docs](https://superwhisper.com/docs/get-started/transcribe-files)
- **Wispr Flow:** "You can't upload, attach or import an existing audio or video file for transcription on any platform or plan." It handles live mic only. — [Wispr Flow help](https://docs.wisprflow.ai/articles/7689167034-can-i-upload-audio-files-to-wispr-flow-for-transcription)
- **Handy (cjpais/Handy, Windows, macOS, Linux):** the README scope is "Press a shortcut, speak, and have your words appear in any text field… One tool, one job." Models are Whisper (S/M/Turbo/Large, GPU), Parakeet V3 (CPU-optimized, auto language detection) and "Parakeet Unified EN 0.6B". The README mentions no file or system-audio transcription. — [Handy README](https://raw.githubusercontent.com/cjpais/Handy/main/README.md)
- **Handy file transcription in progress:** Discussion #299 requests file upload for local transcription. Proof-of-concept PR #371 was tested only on Windows. PR #1183 "Studio" adds file transcription with drag-and-drop, job management and export, and notes it needs hardening before merge. Merge status is unconfirmed; this was seen via mirror domains. — [Discussion #299 (mirror)](https://github-users.yhajoa.workers.dev/cjpais/Handy/discussions/299); [PR #1183 (mirror)](https://github.gg22.workers.dev/cjpais/Handy/pull/1183)
- **VoiceInk (macOS 14.4+, GPL-3.0):** local Whisper or Parakeet. It can transcribe whole audio files, and its changelog adds AMR, OGG, OGA, Opus and 3GP support. Drag-and-drop was not confirmed. — [Softpedia](https://mac.softpedia.com/get/Generative-AI-Tools/VoiceInk.shtml); [Softpedia changelog](https://mac.softpedia.com/progChangelog/VoiceInk-Changelog-143531.html); [README](https://raw.githubusercontent.com/Beingpax/VoiceInk/main/README.md)
- **Buzz (Windows, offline Whisper):** imports audio and video files and exports TXT, SRT or VTT. Live system-audio recording needs a virtual audio device such as VB-CABLE. — [Temple University guide](https://sites.temple.edu/hbghelp/docs/transcribe-audio-with-free-and-open-source-software-on-windows/); [Buzz live recording docs](https://chidiwilliams.github.io/buzz/docs/usage/live_recording)
- **Vibe (thewh1teagle/vibe, Windows-compatible, local Whisper):** a "Select file" then "Transcribe" flow, diarization, GPU, and translate-to-English. System audio is listed as a feature, but this was not confirmed on Windows. — [MajorGeeks](https://www.majorgeeks.com/files/details/vibe.html); [Vibe docs](https://docsearch.algolia.com/mcp/docs/repo/thewh1teagle/vibe)
- **Kaption (vendor):** sells a Chrome/Edge extension for WhatsApp Web plus a desktop app for Windows 10/11 and Apple silicon Macs. It adds a transcribe button on each voice note. Free and Lifetime tiers use smaller local models; Pro uses cloud "Turbo". — [Kaption blog (vendor)](https://kaptionai.com/blog/en/best-whatsapp-voice-note-transcription-pc-compared/)

### Inferences

- The current best desktop practice for WhatsApp notes is three steps: download the .opus, drag it or right-click it, read the text in the app window. That is high friction. A one-gesture "point and transcribe" would be novel among these tools.
- Superwhisper's Explorer context menu and Opus support show demand for Windows file flows. A cheap first step for us is an "Open with / Transcribe with local-voice" shell entry plus .ogg/.opus decoding.
- Handy shares our stack (Parakeet, push-to-talk, cross-platform) and is moving toward file transcription (Studio PR). Watch it as the nearest open-source analogue.

### Gaps

- Aqua Voice: not researched; no source found on file or system-audio support.
- I found no app documenting drag-and-drop directly out of the WhatsApp Windows desktop app. Whether WhatsApp Desktop allows dragging a voice bubble out as a file is unverified.
- I found no desktop app with "transcribe what's under my cursor" or UI-Automation-based item picking.

## 4. Third-party "transcribe WhatsApp audio" bots, services and extensions: how they get audio, privacy, Meta enforcement

### Takeaway

There are two families. Forward-to-a-bot services send audio to the operator's server. Chrome extensions for WhatsApp Web inject into the page, take the voice-note audio from the web client, and add a "Transcribe" button or auto-transcribe, showing text under the bubble. Most send audio to OpenAI, ElevenLabs or Cloudflare. A few claim fully local processing, including "WhatsApp Parakeet Transcription", which runs in the browser with WebGPU. Extensions don't work in the native Windows desktop app. Meta enforces its ToS with ML-based bans, and its documented crackdowns target spam and automation extensions, not transcription ones.

### Cited Findings

- **WhatsApp Parakeet Transcription (Chrome):** adds a "Transcribe" button to voice messages in WhatsApp Web. It claims "no external servers, no cloud APIs, and no accounts", local Parakeet in the browser, and WebGPU acceleration when supported. — [Chrome Web Store](https://chromewebstore.google.com/detail/whatsapp-parakeet-transcr/jclpnlbgonmnhfocgmhjbaoeglooegjj) (listing reached only via search snippet; the store redirected to a consent page)
- **AudioBriefs (Chrome):** claims voice-to-text "performed locally on your computer". — [Chrome Web Store](https://chrome.google.com/webstore/detail/audiobriefs/jakgnpmmkegcbpkmmmegglchpmepkjlj) (search snippet)
- **Cloud extensions:**
  - **WhatsApp Voice Transcriber:** "decrypts and sends the audio to OpenAI", but only when you click. — [listing](https://chromewebstore.google.com/detail/whatsapp-voice-transcribe/dghjpiiokjnmjhccmejmoacajjhficpp)
  - **Unnamed extension:** another listing auto-"detects new incoming or outgoing audio messages on your Whatsapp Web, downloads the content, sends it to OpenAI's Whisper API". — [listing](https://chrome.google.com/webstore/detail/whatsapp-audio-to-text/mbbdfmjccccamhfofgjenolimhjmiina)
  - **Voice Note Transcriber:** uses ElevenLabs. — [listing](https://chromewebstore.google.com/detail/focfcilphmfahkmknffmoaobomgedicn)
  - **Cloudflare-hosted extension:** one privacy policy says audio goes to a Cloudflare Worker running Whisper v3 Turbo. — [privacy policy](https://nicoliendro14.github.io/whatsapp-transcriber-privacy.html) (all via search snippets)
- **Inconsistent privacy policy:** one "WhatsApp Transcriber" extension's policy still contains placeholders ("[Current Date]") and says audio goes to OpenAI with the user's key, while also claiming "data never leaves your device". — [privacy policy](https://sites.google.com/view/realtime-translator/whatsapp-transcriber-privacy-policy)
- **ZapVox (vendor, Chrome/Firefox):** works inside the open chat, so there is no download or upload. It auto-transcribes new voice notes in the open chat (can be turned off) or adds a ✍️ button per note. Audio goes to a cloud service. — [ZapVox blog](https://zapvoxia.com.br/en/blog/whatsapp-web-transcribe-audio); [Firefox add-on](https://addons.mozilla.org/firefox/addon/zapvox/)
- **Other Web extensions:** "Transcribe WhatsApp Audio with AI" shows an automatic transcript under each voice note. WASBB offers automatic or one-click transcription, with searchable transcripts stored locally. Extensions only work in a browser, not the standalone desktop app. — [Kaption comparison (vendor)](https://kaptionai.com/blog/en/best-whatsapp-voice-note-transcription-pc-compared/); [Kaption PC guide](https://kaptionai.com/whatsapp-voice-notes-to-text/)
- **Forward-to-bot services:**
  - **Transcribbit:** claims auto-delete within 1 minute and no training use. — [Peerlist](https://peerlist.io/kaibuildsstuff/project/transcribbit)
  - **Voice-2-Text WhatsApp bot (2022):** you forward the note to its account and get text back. — [Product Hunt](https://www.producthunt.com/products/whatsapp-bot-voice-2-text-transcription/launches)
  - **"Transcriber for WhatsApp AI" (iOS app):** uses OpenAI, via the share sheet. — [App Store](https://apps.apple.com/us/app/transcriber-for-whatsapp-ai/id6692634616)
- **Server-side open source:** hoehermann/whatsmeow-transcribe is a service built on the unofficial whatsmeow library plus the OpenAI Whisper API. — [GitHub](https://github.com/hoehermann/whatsmeow-transcribe)
- **Meta enforcement:** WhatsApp enforces its Terms with automated tools, including ML-classifier bans. — [WhatsApp FAQ](https://faq.whatsapp.com/5957850900902049/?locale=en_US) (via snippet)
- **Spam-extension campaign (Oct 2025):** Socket found 131 near-identical Chrome extensions that inject code into WhatsApp Web to automate bulk messaging and evade anti-spam controls. — [Malwarebytes](https://www.malwarebytes.com/blog/news/2025/10/over-100-chrome-extensions-break-whatsapps-anti-spam-rules); [SC World](https://www.scworld.com/brief/whatsapp-targeted-by-chrome-spamware-extensions)
- **Unofficial libraries:** whatsapp-web.js and Baileys acknowledge in their READMEs that they violate the ToS. Ban risk is unpredictable. — [developer guide (secondary)](https://whatsapp.checkleaked.cc/es/blog/avoid-whatsapp-ban)

### Inferences

- **Audio access:** extensions get audio from the WhatsApp Web DOM and its media (the decrypted blob the player uses), which only works in a browser tab. Bots need the user to forward the message, which sends the audio to a third party and breaks E2EE privacy. Our "nothing leaves the machine" rule rules out bots and cloud extensions. A local approach must either read the audio WhatsApp has already decrypted on the PC or capture it during playback.
- **ToS risk:** I found no evidence of Meta acting against read-only transcription extensions. Documented enforcement targets automated sending and spam. A passive local tool that never automates sending carries much less risk than session-hijacking libraries like whatsmeow or Baileys. That is an inference, not a Meta statement.
- **Prior art:** the Parakeet in-browser extension shows that local Parakeet on WhatsApp Web voice notes already exists on Chrome. Our point of difference would be native Windows desktop app support, GPU speed, and integration with dictation.

### Gaps

- I could not open Chrome Web Store listings (consent redirect), so user counts, ratings, review complaints and last-updated dates for these extensions are missing.
- I found no technical write-up showing exactly how extensions pull audio (blob URL vs. intercepting media fetch plus decryption). That remains inferred.
- I found no reports of Meta banning users specifically for transcription extensions or bots.

## 5. UX lessons: inline vs popup vs side panel, one click vs hotkey, complaints

### Takeaway

The dominant, expected pattern is per item and inline: a context-menu or button "Transcribe" on the bubble, with the text right under it, collapsible. An optional "auto-transcribe all" setting has been added over time by WhatsApp (beta), Google Messages (default on), iOS (automatic) and several extensions. Separate panels and app windows belong to file-based tools and to caption bands, which require playback.

### Cited Findings

- **WhatsApp:** long-press, "Transcribe", text below the bubble. On Web (per a vendor) it is right-click or the hover menu, with the text below the bubble and a chevron to expand or collapse. — [WhatsApp blog](https://blog.whatsapp.com/introducing-voice-message-transcripts?lang=en); [WWeb Customizer (vendor)](https://www.wwebcustomizer.com/blog/how-to-use-voice-message-transcripts-on-whatsapp-web-2026)
- **WhatsApp modes:** WhatsApp added Automatic, Manual and Off modes because users want the choice. Manual is the default. — [WABetaInfo](https://wabetainfo.com/whatsapp-beta-for-android-2-25-4-15-whats-new/)
- **Google Messages:** auto-transcribes by default, with the transcript hidden above the clip until expanded. A reviewer found "punctuation was a little off" but it "got the basic gist before I could listen". — [Android Central](https://androidcentral.com/apps-software/how-set-up-voice-message-transcription); [Gizmodo](https://gizmodo.com/how-useful-are-the-pixel-7s-exclusive-new-features-1849688259/9)
- **Telegram:** a single →A button on the bubble, plus a feedback (rating) affordance. — [Engadget](https://www.engadget.com/telegram-now-offers-all-users-limited-transcriptions-of-voice-messages-185114448.html?src=rss); [Telegram blog](https://telegram.org/blog/700-million-and-premium)
- **Extensions:** they split between a per-note button (WhatsApp Voice Transcriber, ZapVox ✍️, Parakeet "Transcribe") and auto-transcribe-all (ZapVox optional, "Transcribe WhatsApp Audio with AI"). Click-to-send is marketed as the privacy-conscious choice. — [ZapVox blog](https://zapvoxia.com.br/en/blog/whatsapp-web-transcribe-audio); [Kaption comparison](https://kaptionai.com/blog/en/best-whatsapp-voice-note-transcription-pc-compared/)
- **Windows Live Captions:** a docked or floating band, with a hotkey toggle (Win+Ctrl+L). There is no transcript history. — [Microsoft Support](https://support.microsoft.com/en-us/windows/use-live-captions-to-better-understand-audio-b52da59c-14b8-4031-aeeb-f6a47e6055df)
- **Desktop file tools:** results appear in their own app window. Entry points are the tray menu, the Explorer context menu or drag-and-drop. — [Superwhisper docs](https://superwhisper.com/docs/get-started/transcribe-files); [App Store MacWhisper](https://apps.apple.com/us/app/whisper-transcription/id1668083311?platform=mac)
- **MacWhisper complaints (2023-24, possibly fixed):** language auto-detection sometimes picked the wrong language or translated, and stereo files transcribed only the first track. — [whisper.cpp discussion #420](https://github.com/ggml-org/whisper.cpp/discussions/420)

### Inferences

- **Trigger:** for a desktop app that can't inject UI into WhatsApp Desktop, the closest match to user expectations is a hotkey or right-click-style gesture on the hovered bubble. Show a small popup anchored next to the bubble, which mimics "below the bubble", with Copy and Insert actions. Offer a side or history panel for longer media and past items.
- **Language handling:** for EN/ES code-switching users, language auto-detection mistakes are a known pain point. Expose a quick language override, or detect per note.
- **Feedback during processing:** show progress or "transcribing…" instantly. Users of Google Messages and WhatsApp expect text within seconds.
- **Automatic mode:** consider offering it later (for example, auto-transcribe new voice notes in the focused chat), but keep manual as the default for control. This mirrors WhatsApp's default.

### Gaps

- I collected no Reddit or forum complaints specifically about WhatsApp transcript accuracy or about extension UX, because of the tool budget and the inaccessible store reviews.
- I found no published UX studies comparing inline, popup and side-panel placement for transcripts.
