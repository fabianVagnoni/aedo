# Getting a WhatsApp voice note's audio without playing it, for a local Windows app

Scope: a separate user-level Windows 11 desktop program (Rust/Tauri, no admin, fully offline) that needs the bytes of the voice note the user is looking at, so it can transcribe it locally. Research date: 2026-12-07. No real WhatsApp data was accessed. Sources older than the December 2025 platform switch are marked **[pre-WebView2]**.

## 1. WhatsApp Desktop for Windows (2025-2026): platform, on-disk storage, encryption, auto-download

### Takeaway

WhatsApp for Windows is now a WebView2 wrapper around WhatsApp Web. Beta testing started in July 2025, and stable builds have shipped since late 2025; one forensic tool dates the switch to 9 Dec 2025. Under that architecture, decrypted media appears to sit in the WebView2 profile's CacheStorage (the "lru-media-array-buffer-cache" of WhatsApp Web). Messages and keys sit in IndexedDB and in LocalState SQLite databases that are encrypted and DPAPI-NG-protected. The old UWP app's plaintext `LocalState\shared\transfers` media folder is **[pre-WebView2]**. Voice notes are fetched from the CDN and decrypted when downloaded, which happens automatically if audio auto-download is on. They are not decrypted only when played.

### Cited Findings

- July 2025: the WhatsApp Beta for Windows 11 replaced the native UWP app with a WebView2 container that loads web code. Its UI is "nearly identical to web.whatsapp.com". Task Manager shows several WebView2 subprocesses, and it uses about 30% more RAM — [Windows Latest, 21 Jul 2025](https://www.windowslatest.com/2025/07/21/whatsapp-for-windows-11-is-switching-back-to-chromium-web-wrapper-from-uwp-native/)
- The beta move away from UWP started with version 2.2569.0.0 — [Neowin](https://www.neowin.net/news/whatsapp-for-windows-is-ditching-uwp-for-a-web-app/). The stable "major upgrade" loading web.whatsapp.com in a WebView2 container was reported in Nov 2025 — [Daring Fireball, Nov 2025](https://daringfireball.net/2025/11/meta_whatsapp_windows_shitty_web_app); [ghacks](https://www.ghacks.net/2025/07/21/whatsapp-desktop-uwp-app-is-being-replaced-by-a-web-wrapper/)
- Forensic tool ZAPiXDESK: "Since 9th December 2025, Meta changed WhatsApp Desktop platform from UWP to WebView2 (Windows Services + Browser Services)". Its example install path is `C:\Program Files\WindowsApps\5319275A.WhatsAppDesktop_2.2587.9.0_x64__cv1g1gvanyjgm\WhatsApp.Root.exe` — [ZAPiXDESK README](https://github.com/kraftdenker/ZAPiXDESK)
- Encryption under WebView2, per ZAPiXDESK:
  - LocalState holds SQLite databases with WAL files (e.g. `session.db`, a `nativeSettings` db).
  - A static key is protected with **DPAPI-NG**. The client key is recovered from the WAL because of secure-delete PRAGMA. The `nativeSettings` key is derived from the client key plus the device ID, and that db holds the keys for the other dbs.
  - Key derivation needs the OfflineDeviceUniqueID (ODUID), which is tied to the machine (TPM or registry).
  - The README says nothing about where media is stored, or whether it is encrypted.
  - Source: [ZAPiXDESK](https://github.com/kraftdenker/ZAPiXDESK)
- WAren6, a 2026 forensic toolkit, targets the WebView2 builds. It reads "WebView2 IndexedDB/Store" data and decrypts WhatsApp SQLite and WAL files (tagged dpapi). It can "copy/index/hash local media already present on disk", but it "does not magically download missing media" — [WAren6](https://github.com/MayukXT/WAren6)
- WebView2 profile layout for the Store app, from a 2026 cache-cleaner tool:
  - `%LOCALAPPDATA%\Packages\5319275A.WhatsAppDesktop_cv1g1gvanyjgm\LocalCache\EBWebView\Default\` contains `Service Worker\CacheStorage\`, `IndexedDB\`, `Local Storage\` and `Session Storage\`. There is also `LocalState\sessions\`.
  - The author says the login token lives in IndexedDB, and that deleting CacheStorage keeps you logged in.
  - Source: [whatsapp-instantload](https://github.com/DevAnimecx/whatsapp-instantload)
- Another tool issue reports that deleting all of LocalCache logs the user out of the WhatsApp Store app — [dev-cleaner issue #66](https://github.com/jemishavasoya/dev-cleaner/issues/66)
- How the WhatsApp Web client stores data (2021, but the web client is the same codebase the Windows app now wraps):
  - Cleartext metadata (messages, chats, contacts, groups) is in IndexedDB `model-storage`.
  - Message text is encrypted in `msgRowOpaqueData` with a key from `wawc_db_enc`. The HKDF salt arrives over the WebSocket and is not stored on disk.
  - **Decrypted media copies are cached via the CacheStorage API in "lru-media-array-buffer-cache".**
  - Encrypted media lives on the CDN (`https://mmg.whatsapp.net` + `directPath`). It is decrypted with a per-message `mediaKey`: HKDF-SHA256 to 112 bytes, giving the IV (first 16 bytes) and an AES-CBC key (bytes 16-48); the last 10 bytes of the file are a MAC.
  - Expired CDN links (410/404) require a re-upload request to the phone.
  - Source: [mazzo.li, "Backing up WhatsApp data through the multi-device web client", 2021](https://mazzo.li/posts/whatsapp-backup.html)
- A 2026 tool author also describes the cache this way: "The web client caches decrypted media files in the 'lru-media-array-buffer-cache' cache, through the CacheStorage API". Their tool reads that cache first because new downloads evict old files. Another project reports a race where Cache Storage keeps an empty entry, so later plays fail until the file is re-downloaded. Search snippets only; the repo URL returned 404 when fetched — [whatsapp-desktop-backup-tool (search result)](https://github.com/WisdomBusara/whatsapp-desktop-backup-tool); [th3nolo write-up](https://th3nolo.com/articles/whatsapp-desktop-webview2-gpu-hang)
- **[pre-WebView2]** On the UWP app, a 31 May 2024 forensic blog post found `messages.db` and `contacts.db` encrypted. Media, including voice messages, was "completely unencrypted and easily viewable": WhatsApp "stores media artifacts on the local disk in the clear" under `AppData\Local\Packages\5319275A.WhatsAppDesktop_cv1g1gvanyjgm` — [blog-21x, A forensic analysis of WhatsApp](https://blog-21x.pages.dev/posts/a-forensic-analysis-of-whatsapp)
- **[pre-WebView2]** Consumer guides give the UWP media folder as `...\LocalState\shared\transfers`, with year-named subfolders — [search summary of codeitbro/mundobytes guides](https://www.codeitbro.com/blog/where-are-whatsapp-images-and-files-are-stored-in-pc)
- wa-transcriber (PyPI v1.3.5, 8 Apr 2026) is a 100% local Whisper tool that watches WhatsApp Desktop's internal file system for new `.opus` files and transcribes "the moment a voice note is downloaded". It requires the Store version. If "Media Auto-Download" is off, the user must click the download arrow first. Its page does not mention WebView2 — [wa-transcriber on PyPI](https://pypi.org/project/wa-transcriber/)
- **[pre-Electron→UWP, very old]** Belkasoft lists `%AppData%\Roaming\WhatsApp\Cache` and `IndexedDB\https_web.whatsapp.com_0.indexeddb.leveldb` for the old Electron desktop app and for Chrome — [Belkasoft](https://belkasoft.com/whatsapp_forensics_on_computers); [Purdue thesis](https://hammer.purdue.edu/articles/WhatsApp_Forensics_Locating_Artifacts_in_Web_and_Desktop_Clients/8029109/files/14954516.pdf)
- 2020 IndexedDB study of WhatsApp Web in Chrome: IndexedDB records media-load events with timestamps, e.g. "MediaLoad:video.onloadeddata" — [MDPI Future Internet 2020](https://www.mdpi.com/1999-5903/12/11/184)
- Auto-download:
  - Desktop/Web has Settings > Chats > Media auto-download, with per-type checkboxes (photos, audio, videos, documents) — [WhatsApp FAQ (web)](https://faq.whatsapp.com/366146522333492/?cms_platform=web); [WABetaInfo](https://wabetainfo.com/whatsapp-is-releasing-media-auto-download-settings-on-desktop-beta/); [ihaveapc, Jun 2025](https://ihaveapc.com/2025/06/configure-auto-downloads-in-whatsapp-for-windows/)
  - A WhatsApp help page states voice messages are downloaded automatically — [WhatsApp FAQ "How to send voice messages"](https://faq.whatsapp.com/657157755756612/?cms_platform=web) (as summarised in search results; I did not fetch the full page)

### Inferences

- In the current WebView2 app, a voice note's decrypted Ogg/Opus bytes most likely sit in Chromium's on-disk CacheStorage under `LocalCache\EBWebView\Default\Service Worker\CacheStorage\<origin-hash>\<cache-id>\`. Chromium does not encrypt CacheStorage at the application layer; only the user profile's NTFS ACLs protect it. A same-user process can therefore probably read those files. No source found confirms this for the 2026 Windows build specifically, so it must be verified on a test account.
- The cache is an LRU ("lru-...") and has a known empty-entry race. Content can be evicted, and the on-disk format is Chromium's internal simple-cache/BlockFile layout, which is not a stable API. Parsing it from Rust is possible but brittle. Mapping cache entry to the specific bubble on screen also needs metadata (message id → media hash/URL). That metadata lives in IndexedDB `model-storage`, and Chromium's LevelDB/IndexedDB on-disk format is unstable and locked while the app runs.
- The UWP-era plaintext `transfers` folder approach is likely dead for current installs. wa-transcriber's "watch for new .opus files" may only work on older builds or on files the user explicitly saved. Its WebView2 support is unverified.
- "Downloaded on auto-download, not on play" means the audio is usually on disk before the user presses play, as long as audio auto-download is on. The user can also click the download arrow without playing.

### Gaps

- No peer-reviewed or vendor DFIR write-up yet documents media artifacts of the post-Dec-2025 WebView2 Windows app. It is unconfirmed whether voice notes land in CacheStorage, IndexedDB blobs, or a native LocalState folder.
- The 2025 FSI: Digital Investigation paper (vol. 52, Kim, Hur, Kang, Kim) on WhatsApp Web/UWP is cited by ZAPiXDESK but could not be retrieved. The 2026 "Forensic Framework for Deleted Media of WhatsApp on Windows" (ResearchGate 399639978) returned 403.
- The cache key format, and whether a running WebView2 locks the cache files against shared reads, are unverified.
- The current default for audio auto-download on Windows is not confirmed by an official 2026 source.

## 2. User-facing export routes on Windows Desktop / Web (Download, Save as, drag, forward, share, copy)

### Takeaway

The only documented user-facing route is the bubble's dropdown arrow, then "Download", or right-click "Save media". This saves an .ogg/.opus file to the browser/OS Downloads folder. Sources are dated consumer guides, and the option has been reported missing at times. No source confirms drag-out to Explorer, Windows Share-sheet integration, or copy-paste of a voice note. Forward only re-sends inside WhatsApp.

### Cited Findings

- WhatsApp Web/desktop: click the arrow at the top-right of a voice note → Download. You can also select several and use the download button in forward-select mode — [nerdschalk (older guide)](https://nerdschalk.com/?p=297447)
- Right-click the message → "Save media" saves the audio to the Downloads folder. Saved voice notes are Opus by default — [malavida](https://malavida.com/en/faq/how-to-download-and-save-whatsapp-audios); [guidingtech](https://www.guidingtech.com/how-to-save-whatsapp-audio/); [ionos](https://www.ionos.com/digitalguide/online-marketing/social-media/how-to-save-audio-from-whatsapp)
- The WhatsApp desktop FAQ says the save folder is "determined by your computer settings" — [WhatsApp FAQ (web)](https://faq.whatsapp.com/366146522333492/?cms_platform=web)
- Reports of the option disappearing:
  - A Mac user reported that after an update they could no longer download voice notes as audio, though it had worked before — [Apple Community](https://discussions.apple.com/thread/255462974)
  - Screen-reader users report that the context menu opens on reactions first, and that "save" works only inconsistently — [AppleVis](https://applevis.com/comment/169907); [AppleVis forum](https://applevis.com/forum/macos-mac-apps/they-are-ruinning-whatsapp-web-interface)
- Digital Trends complains that file drag-in and other basic tasks feel worse in the current Windows app, without detailing drag-out — [Digital Trends](https://www.digitaltrends.com/social-media/whatsapp-for-windows-feels-worse-than-ever-and-im-tired-of-pretending-otherwise/)
- WhatsApp Desktop added a global voice-note player that keeps playing across chats — [WABetaInfo](https://wabetainfo.com/?p=12260). This is a playback feature, not an export feature.

### Inferences

- The most robust, ToS-clean route is semi-manual:
  1. The user clicks the bubble menu, then Download/Save.
  2. The local app watches `%USERPROFILE%\Downloads` (or the WebView2 app's download folder) for a new `*.ogg`/`*.opus` and transcribes it automatically.
     This costs two or three clicks per note, does not depend on WhatsApp internals beyond the menu existing, and never plays audio. The app could optionally drive those clicks via UI Automation (see section 4).
- In the WebView2 app, downloads are handled by the host's WebView2 download handler. Whether a Save-As dialog appears, or the file goes straight to Downloads, depends on Meta's host code. Verify on a live install.
- Windows Share sheet: there is no evidence WhatsApp exposes voice notes via Share. The app is a Share _target_ for incoming files on Windows (common knowledge, unsourced here), which is the opposite direction.

### Gaps

- No 2026 source confirms that "Download" is still present for PTT voice notes in the WebView2 Windows app, or where it saves files. This needs hands-on verification.
- No source found on dragging a voice-note bubble to Explorer or another app (HTML5 drag of a blob would need explicit DownloadURL support by WhatsApp), or on clipboard copy of audio.

## 3. WhatsApp Web in a browser: blob URLs, in-page decryption, extensions

### Takeaway

In the browser, WhatsApp Web downloads the encrypted file, decrypts it in JS with the message's `mediaKey`, and caches the plaintext in CacheStorage. A browser extension can therefore get the decrypted audio, and many already do (bulk downloaders, transcribe buttons). Most transcription extensions send audio to cloud APIs. A local design would pair an extension with native messaging to the Tauri app. This works only in a regular browser, not inside the WhatsApp Store app's WebView2.

### Cited Findings

- WhatsApp Web media pipeline: CDN download, HKDF from `mediaKey`, AES-CBC decrypt, plaintext cached in "lru-media-array-buffer-cache". A tool can read that cache from page context and fill misses itself — [mazzo.li (wadump)](https://mazzo.li/posts/whatsapp-backup.html)
- Existing extensions:
  - WhatSave: open-source MV3 extension that bulk-downloads voice notes, images, videos and documents from WhatsApp Web chats, as loose files or a ZIP. Permissions: web.whatsapp.com plus downloads — [Firefox Add-ons: WhatSave](https://addons.mozilla.org/firefox/addon/whatsave/)
  - WA Media Downloader: packages audio into a ZIP — [Chrome Web Store](https://chromewebstore.google.com/detail/wa-media-downloader-save/nfakfllhbkknjcoeiinopdpbpgnjnacl)
  - "WhatsApp Voice Transcriber": "decrypts and sends the audio to OpenAI, then shows you the text right below the voice note" — [Chrome Web Store](https://chromewebstore.google.com/detail/whatsapp-voice-transcribe/dghjpiiokjnmjhccmejmoacajjhficpp)
  - Others use OpenAI or ElevenLabs keys — [WA Audio to Text](https://chromewebstore.google.com/detail/lkblcdhccdkhofdbghemdbflainkkphl); [Voice Note Transcriber for WhatsApp](https://chromewebstore.google.com/detail/focfcilphmfahkmknffmoaobomgedicn)
  - "WhatsApp Parakeet Transcription" claims "100% Local & Private"; its mechanism is unverified — [Chrome Web Store](https://chromewebstore.google.com/detail/whatsapp-parakeet-transcr/jclpnlbgonmnhfocgmhjbaoeglooegjj)
- A search summary relayed one user's report of being logged out "for using an unofficial app" after using a WhatsApp Web extension (anecdotal; the original post was not located) — via search results on WhatsApp Web extensions
- Generic technique: the browser DevTools Network tab can capture a voice-note media request, shown for Facebook Messenger. For WhatsApp, the captured response is still encrypted — [ourcodeworld](https://ourcodeworld.com/articles/read/1430/how-to-manually-download-a-voice-note-from-facebook-messenger-in-the-browser-using-google-chrome)
- Open-source WhatsApp Web automation toolkits that hook the page's internal modules exist, e.g. [marcosvrs/WTF](https://github.com/marcosvrs/WTF), alongside the historical [sigalor/whatsapp-web-reveng](https://github.com/sigalor/whatsapp-web-reveng)

### Inferences

- Three ways an extension can get the bytes:
  1. Read `caches.open('lru-media-array-buffer-cache')` from a content script injected in the page's main world.
  2. Hook the internal media-download/decrypt module, which is what wa-js-style tools do.
  3. Grab the `<audio>` element's `blob:` URL after WhatsApp creates it. That may only happen on play; unverified.

  Options 1 and 2 avoid playback. Delivery to the Tauri app would be through Chrome/Edge native messaging, which is fully local.

- Reliability is moderate-to-poor. Internal module names and cache names change with WhatsApp Web releases, so every extension listed here ships frequent updates.
- This route only covers users who run WhatsApp in a browser. The official Windows app (WebView2) cannot load third-party extensions unless the host app enables it.
- An unofficial alternative for the desktop app: WebView2 honours a `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` env var (e.g. `--remote-debugging-port`), which would allow CDP access to the app's page. ZAPiXDESK mentions a "web-layer method using developer tools". This is Microsoft-documented WebView2 behaviour (not fetched here). It amounts to code injection into WhatsApp, has high ToS risk, and is a local security hole while the debug port is open. Not recommended.

### Gaps

- Not verified whether WhatsApp Web creates the `blob:` URL / `<audio src>` before play, or only on play.
- No source-code review of WhatSave or Parakeet was possible (the AMO page failed to render).

## 4. UI Automation (UIA) on WhatsApp Desktop (WebView2)

### Takeaway

WebView2 is Chromium, which projects the web DOM's ARIA roles and names into the UIA tree. A UIA client can probably find voice-note bubbles and their play/download buttons, and read labels such as duration. UIA exposes names, roles, values and patterns only, never a file path or audio bytes. Use it to _locate and drive_ the UI (e.g. invoke "Download"), not to get audio.

### Cited Findings

- `aria-label` maps to the UIA Name property and takes precedence over other name sources. HTML elements without a role that are not in the UIA tree stay absent even if they carry ARIA attributes — [Microsoft, Mapping ARIA properties to UI Automation (archived)](<https://msdn.microsoft.com/library/hh452704(v=win.10)>)
- Edge/Chromium maps HTML/ARIA to UIA following the HTML-AAM spec — [Microsoft Edge: ARIA and UI automation](https://learn.microsoft.com/en-gb/microsoft-edge/accessibility/build/aria-and-ui-automation)
- Community answer: ARIA labels in web content hosted in WebView2 surface via UIA and can be consumed by automation tools — [Microsoft Q&A](https://learn.microsoft.com/en-us/answers/a/12751458)
- Inspect.exe is legacy; Microsoft recommends Accessibility Insights for Windows — [Microsoft Learn: Inspect](https://learn.microsoft.com/en-us/windows/win32/winauto/inspect-objects); [Accessibility Insights](https://accessibilityinsights.io/docs/windows/getstarted/inspect/)
- WhatsApp Web is used with screen readers (VoiceOver) to reach voice messages and context-menu items such as Reply, Forward and save, inconsistently — [AppleVis](https://applevis.com/forum/macos-mac-apps/they-are-ruinning-whatsapp-web-interface); [AppleVis comment](https://applevis.com/comment/169907)

### Inferences

- A Rust `windows`-crate UIA client could do the following, with no injection and no ToS-relevant protocol use:
  - Find the focused or hovered voice-note bubble.
  - Read its accessible name (likely "Voice message, 0:23", unverified).
  - Invoke the menu, then "Download".
  - Combine this with a Downloads-folder watcher.
- Chromium builds its accessibility tree lazily when an AT client connects, so there is a first-query cost. Localized labels change with the UI language. Selectors must be heuristic and will break on UI redesigns.
- UIA cannot provide message ids, media keys or file paths.

### Gaps

- No source documents the actual UIA tree (names, roles) of voice-note bubbles in the 2026 WhatsApp Windows app. Verify with Accessibility Insights on a test account.

## 5. Protocol libraries (Baileys, whatsmeow, whatsapp-web.js) as a linked device

### Takeaway

These would work technically: a linked companion device receives `mediaKey`/`directPath` and can decrypt voice notes. But they require linking an unofficial client, which WhatsApp explicitly says violates its Terms and can get the account temporarily or permanently banned or blocked from linking devices. That makes them unacceptable for a consumer tool acting on the user's main account.

### Cited Findings

- WhatsApp FAQ: using unofficial apps or "linking your WhatsApp account to unofficial versions of WhatsApp violates our Terms of Service". The account "might also be temporarily or permanently banned, or it could lead to restrictions on your account, including the ability to link devices" — [WhatsApp FAQ: About unofficial WhatsApp apps](https://faq.whatsapp.com/1217634902127718) (quoted via search summary; the direct fetch returned a truncated page)
- WhatsApp messaging guidelines list unofficial clients and auto-messaging as prohibited, with suspension as a possible outcome — [WhatsApp Messaging Guidelines](https://www.whatsapp.com/legal/messaging-guidelines?lang=en)
- Baileys speaks the WhatsApp Web WebSocket protocol directly, and both it and similar libraries carry "may be blocked" disclaimers. A vendor blog says enforcement is heuristic/ML and unpredictable. That source sells an alternative, and its stats are unverified — [checkleaked.cc developer guide](https://whatsapp.checkleaked.cc/blog/avoid-whatsapp-ban)
- Historical precedent: WhatsApp blocked WhatsApp+ users while they kept using the third-party client — [TechCrunch](https://techcrunch.com/?p=1128480)

### Inferences

- Further drawbacks:
  - It uses one of the limited linked-device slots.
  - It keeps a second session with full message access running.
  - It duplicates what the official client already has on disk.
  - It requires the user to scan a QR code with an unofficial client.
- Any ban would hit the user's primary phone number. Rating: feasibility high, reliability medium (protocol churn), ToS risk very high. Reject.

### Gaps

- No 2025-2026 primary-source ban statistics for Baileys or whatsmeow were found.

## 6. Meta Terms of Service and enforcement; legal and privacy aspects of local transcription

### Takeaway

The WhatsApp Terms (US version, effective 4 Jan 2021 as served) forbid accessing or copying the Services "through automated or other means", reverse engineering, extracting code, unauthorized access, and collecting user information in unauthorized ways. Unofficial clients are explicitly bannable. A user saving media they legitimately received through the official UI and processing it with their own local software is not singled out. Reading WhatsApp's encrypted stores, injecting into the client, or using protocol libraries moves toward the prohibited categories.

### Cited Findings

- WhatsApp Terms of Service ("Harm to WhatsApp or our users"), effective 4 Jan 2021 as served to this fetch. You must not:
  - "directly, indirectly, through automated or other means, access, use, copy, adapt, modify" the Services
  - "(a) reverse engineer, alter, modify, create derivative works from, decompile, or extract code from our Services"
  - "(c) gain or attempt to gain unauthorized access to our Services or systems"
  - "(f) collect information of or about our users in any impermissible or unauthorized manner"
  - "(i) create software or APIs that function substantially the same as our Services" and offer them in an unauthorized manner

  Source: [WhatsApp Terms of Service](https://www.whatsapp.com/legal/terms-of-service)

- WhatsApp disclaims responsibility for users' content. Users must have the rights to information they submit — [WhatsApp Terms of Service](https://www.whatsapp.com/legal/terms-of-service)
- WhatsApp itself offers voice message transcripts, "generated on your device", with E2EE preserved; only the recipient sees them. Launched 21 Nov 2024. The help page lists Android, iOS, **Web, Windows** and Mac, with limited languages (English, Portuguese, Spanish and Russian at the time) — [WhatsApp blog](https://blog.whatsapp.com/introducing-voice-message-transcripts); [WhatsApp FAQ](https://faq.whatsapp.com/241617298315321/?cms_platform=android); [TechCrunch](https://techcrunch.com/2024/11/21/whatsapp-rolls-out-voice-message-transcripts)
- The 2026 CSDP paper notes lawsuits (as of Feb 2026) alleging WhatsApp can access E2EE messages internally. This is context on the privacy climate, not relevant to local tools — [CEUR-WS Vol-4223 paper1, 2026](https://ceur-ws.org/Vol-4223/paper1.pdf)

### Inferences

- WhatsApp's own Windows/Web transcripts are a zero-risk alternative where they cover the user's language: the app could read the transcript text via UIA. Language coverage is the limiter, and the user wants local Whisper-class quality and their own languages.
- Risk ranking, low to high:
  1. User clicks Download, app watches the folder.
  2. UIA-driven clicks of the same menu.
  3. Read-only parsing of the WebView2 CacheStorage files. Arguably "accessing/copying the Services by other means", though passive and undetectable by the server.
  4. Browser extension hooking WhatsApp Web internals.
  5. CDP/debug-port injection into the desktop app.
  6. Protocol libraries / linked unofficial device.

  Only route 6 (and possibly 4 and 5, via client integrity checks) is server-detectable.

- Privacy/legal (not legal advice; no source fetched): voice notes contain third parties' personal data. Local, purely personal transcription by the recipient generally falls under the GDPR household exemption (Art. 2(2)(c)). Keeping everything on-device, never uploading, and not retaining audio/transcripts longer than needed minimizes exposure. Recording-consent laws target interception of communications, not a recipient processing a message already delivered to them. Verify for target jurisdictions.

### Gaps

- No public enforcement case was found against users of local, read-only tools (cache readers, Downloads watchers) or browser extensions specifically. The EEA ToS text was not compared.

## 7. Equivalents: Telegram Desktop, Signal Desktop, email/Slack/Teams/Discord

### Takeaway

Telegram Desktop has a first-class right-click "Save voice message as" that writes an .ogg file. That is the easiest of all and ToS-clean. Signal Desktop since v7.18 encrypts attachments individually on disk, so cache-reading is out; use its "Save" / download action. Email and web-based work chat generally expose audio attachments as normal downloadable files.

### Cited Findings

- Telegram Desktop: right-click a voice message → "Save message as" / "Save Voice Message As", then choose a location. The file is saved as OGG — [itgeared](https://www.itgeared.com/how-to-save-telegram-voice-message/); [MiniTool](https://moviemaker.minitool.com/news/download-telegram-voice-message.html)
- Telegram's default download location is reportedly `Downloads\Telegram Desktop`, and some users report the custom download path being ignored — [Telegram bug tracker #62609](https://bugs.telegram.org/c/62609)
- **[old, 2018]** Telegram Desktop was reported to store some local data and opened files in cleartext. This was disputed, and current tdata encryption is unverified — [BleepingComputer 2018](https://www.bleepingcomputer.com/news/security/telegram-desktop-saves-conversations-locally-in-plain-text/); [Next.ink](https://next.ink/brief-article/la-version-desktop-de-telegram-ne-chiffre-pas-non-plus-les-donnees-locales/)
- Signal Desktop:
  - It moved database-key storage to OS-protected storage in 2024, after criticism of plaintext key storage — [BleepingComputer](https://www.bleepingcomputer.com/news/security/signal-downplays-encryption-key-flaw-fixes-it-after-x-drama/?web_view=true); [mjtsai](https://mjtsai.com/blog/2024/07/08/signal-for-macs-encrypted-database)
  - Since v7.18.0, attachments, avatars, stickers and other media are individually encrypted on disk, with keys in the SQLCipher db — [CyberInsider](https://cyberinsider.com/signal-for-desktop-is-vulnerable-to-attachments-exposure/) (citing Signal's engineering post)

### Inferences

- Generic design: one "watch a drop folder / Downloads for new audio files" pipeline covers:
  - Telegram (Save As)
  - WhatsApp (Download / Save media)
  - Signal (Save attachment)
  - Email clients (save attachment)
  - Slack/Teams/Discord (audio clips and attachments have download actions)

  Optionally add UIA to automate the per-app click path, and "Open with" / a Send-To shortcut / a drag-and-drop target on the Tauri window as alternative entry points.

- Teams and Slack voice clips are stored server-side and cached in Electron/WebView2 caches. Reading those caches has the same brittleness as WhatsApp's.

### Gaps

- No sources were gathered on Slack/Teams/Discord voice-clip download menus or desktop cache formats in 2026.
- Telegram Desktop's current local cache encryption (tdata, media cache) is unverified.

---

### Route rating summary (synthesised from the findings above; ratings are inferences)

| Route                                                                             | Feasibility                                          | Reliability across updates               | User effort              | Privacy                  | ToS risk                                               |
| --------------------------------------------------------------------------------- | ---------------------------------------------------- | ---------------------------------------- | ------------------------ | ------------------------ | ------------------------------------------------------ |
| A. User clicks Download/Save media; app watches Downloads for .ogg/.opus          | High (menu existence in 2026 WebView2 app to verify) | High                                     | 2-3 clicks/note          | Local only               | Very low                                               |
| B. A + UIA automation of the click path (hotkey: "transcribe focused voice note") | Medium-High (UIA tree unverified)                    | Medium (labels/layout change)            | 1 hotkey                 | Local only               | Low                                                    |
| C. WhatsApp built-in transcript, read text via UIA                                | Medium (languages limited)                           | Medium                                   | 1 click                  | On-device per Meta       | None                                                   |
| D. Read WebView2 CacheStorage `lru-media-array-buffer-cache` files directly       | Medium (format parse, mapping bubble→entry hard)     | Low-Medium (Chromium/WhatsApp internals) | None if auto-download on | Touches all cached media | Medium (passive, undetectable, arguably "other means") |
| E. Old UWP `LocalState\shared\transfers` watcher                                  | Low on current installs [pre-WebView2]               | Dead after Dec 2025                      | None                     | Local                    | Low-Medium                                             |
| F. Browser extension on web.whatsapp.com + native messaging                       | High (browser users only)                            | Low-Medium                               | One-time install         | Local if self-built      | Medium (client hooking; logout anecdotes)              |
| G. CDP/remote-debugging injection into WhatsApp Desktop WebView2                  | Medium                                               | Low                                      | Setup                    | Opens local debug port   | High                                                   |
| H. Baileys/whatsmeow/whatsapp-web.js linked device                                | High                                                 | Medium                                   | QR link                  | Full account mirror      | Very high (explicit ban)                               |
| I. Mute and loopback-capture playback (not "without playback" strictly)           | High                                                 | High                                     | Real-time wait           | Local                    | Very low                                               |
