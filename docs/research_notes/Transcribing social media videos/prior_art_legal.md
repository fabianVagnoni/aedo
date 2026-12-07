# Prior art, yt-dlp status, legal and privacy position: transcribing social-media/online videos in a fully local Windows app

Research date: 2026-12-07. Not legal advice. Sources are cited inline. Where I could not verify a claim it is in Gaps. A few details come from secondary aggregators; these are flagged.

## 1. How existing products get the media, and where processing happens

### Takeaway

Products fall into three groups. (a) Cloud services and browser extensions (TurboScribe, Notta, NoteGPT, Glasp, Tactiq, Recall, Eightify) read YouTube's existing captions where they can, and otherwise fetch and transcribe the audio on their own servers. The user's URL, and often the content, goes to the vendor. (b) Local desktop apps (Vibe, Buzz, MacWhisper, Whisper-WebUI forks) run yt-dlp on the user's machine and then transcribe locally. They differ mainly in how they ship and update yt-dlp. (c) OS and browser captioners (Windows Live Captions, Chrome/Android Live Caption) never "get" the media at all. They caption whatever audio is playing, on-device. The closest analogue to our app is Vibe: Tauri, Windows, Parakeet TDT v3, link import. It downloads the official yt-dlp.exe on demand, checks it against the checksum, and keeps it updated separately from app releases.

### Cited Findings

**Local apps that use yt-dlp**

- **Vibe** (thewh1teagle/vibe) runs offline transcription on Whisper, Nemotron and Parakeet TDT v3. It lists "Import from websites such as YouTube, Vimeo, Facebook, and Twitter" and claims "fully offline transcription, no data ever leaves your device". — [Vibe README](https://github.com/thewh1teagle/vibe)
- In Vibe's source, yt-dlp is **not bundled**. The official release binary (`yt-dlp.exe` on Windows x64, `yt-dlp_arm64.exe` on ARM) is downloaded on demand into the app's local-data dir. The latest version is found via `api.github.com/repos/yt-dlp/yt-dlp/releases/latest`. The binary is fetched from `github.com/yt-dlp/yt-dlp/releases/download/{version}/` and checked against that release's `SHA2-256SUMS`: "the binary is never installed unverified". — [vibe/desktop/src-tauri/src/cmd/ytdlp.rs](https://github.com/thewh1teagle/vibe/blob/main/desktop/src-tauri/src/cmd/ytdlp.rs); [vibe/desktop/src/lib/ytdlp.ts](https://github.com/thewh1teagle/vibe/blob/main/desktop/src/lib/ytdlp.ts)
- Vibe calls yt-dlp with `--no-playlist --no-update --ignore-config --audio-format … --ffmpeg-location <bundled> -- <url>`, writes to a temp `.m4a`, and validates the URL first. Only http(s) URLs are allowed, so `--exec=…`, `-a file` and `file://` are blocked. The code passes no cookies option and no JS-runtime option. — [ytdlp.rs](https://github.com/thewh1teagle/vibe/blob/main/desktop/src-tauri/src/cmd/ytdlp.rs)
- Vibe changelogs show the design changing over time:
  - 3.1.2 (2026-08-23): "yt-dlp stops nagging … It is now a dismissible toast at most once a week, and it offers the update when a download actually fails, which is when it helps." — [changelog 3.1.2](https://github.com/thewh1teagle/vibe/blob/main/i18n/changelog/3.1.2.md)
  - 3.1.7 (2026-09-04): added batch link queue, where failed links are skipped and listed at the end. Also fixed a Windows crash when yt-dlp printed non-UTF-8 bytes for non-Latin titles. — [changelog 3.1.7](https://github.com/thewh1teagle/vibe/blob/main/i18n/changelog/3.1.7.md)
  - 3.3.6 (2026-11-14): checksum-verified yt-dlp. Downloads go to a private temp folder and "are removed as soon as they are saved to a project, and anything left over is cleared after a day". Pasted text that is not a URL is no longer passed to the downloader. — [changelog 3.3.6](https://github.com/thewh1teagle/vibe/blob/main/i18n/changelog/3.3.6.md)
- **Buzz** (chidiwilliams/buzz) uses yt-dlp as a **Python library dependency** (`yt-dlp>=2026.8.19` in pyproject, Buzz 1.4.6). It calls `YoutubeDL` with `format: bestaudio/best`, so yt-dlp is frozen into each Buzz build and only updated when Buzz ships a new release. The only cookie support is an env var, `BUZZ_DOWNLOAD_COOKIEFILE`. — [buzz pyproject.toml](https://github.com/chidiwilliams/buzz/blob/main/pyproject.toml); [buzz file_transcriber.py](https://github.com/chidiwilliams/buzz/blob/main/buzz/transcriber/file_transcriber.py)
- Buzz's issue tracker shows YouTube import breaking again and again: #975 "Sign in to confirm you're not a bot" (Nov 2024), #988 cookiefile request, #1247 macOS URL failure (Sep 2025), #1373 403 errors (Feb 2026), #1396 "Youtube download update" (Feb 2026), #1503 (Jun 2026). — [GitHub issue search, chidiwilliams/buzz](https://github.com/chidiwilliams/buzz/issues?q=youtube)
- Buzz #1503 (2026-06-04, Buzz 1.4.4, Windows 11, Deno 2.8.2 installed, cookies set) failed with "Remote component challenge solver script (deno) was skipped" and "n challenge solving failed". The maintainer's answer was to try the dev build with a newer yt-dlp. The issue was closed on "I assume it worked", with no confirmed fix. — [buzz#1503](https://github.com/chidiwilliams/buzz/issues/1503)
- Older Buzz #936 (Oct 2024): the route is File → Import URL. A maintainer acknowledged a bug, and the app closed abruptly on YouTube URLs. — [buzz#936](https://github.com/chidiwilliams/buzz/issues/936)
- **MacWhisper**: you "paste the URL into the text field at the top of the app and press Return". "Age restricted videos, as well as some live or country specific videos will not work due to YouTube limitations." — [MacWhisper docs](https://docs.macwhisper.com/article/51-how-to-transcribe-youtube-videos). A developer notes he usually downloads with yt-dlp and drops the .mp4 into MacWhisper, using the URL field for short clips. — [Simon Willison TIL](https://til.simonwillison.net/macos/quick-whisper-youtube)
- **Whisper-WebUI** (aadnk-style fork on HF): the input can be a URL, and "any site supported by YT-DLP will work". — [whisper-webui options.md](https://huggingface.co/spaces/CultriX/whisper-webui-translate/raw/50167d42ccb9cae5b469f5e12afca0891ca6a3f9/docs/options.md)
- Many small CLIs use the same yt-dlp → ffmpeg → local Whisper pipeline: localcaption (whisper.cpp), ytxt (faster-whisper), transcribe-anything. — [localcaption](https://pypi.org/project/localcaption/); [ytxt](https://pypi.org/project/ytxt/); [youwhisper-cli](https://github.com/FlyingFathead/youwhisper-cli)
- **noScribe** "runs completely locally on your computer". Its README says nothing about URL import; it is aimed at interview recordings. — [noScribe README](https://github.com/kaixxx/noScribe)

**Cloud services and browser extensions**

- **TurboScribe**: "Transcribe Files" → "Link" option → paste the YouTube URL → Import → Transcribe. The import happens server-side. — [TurboScribe YouTube page](https://turboscribe.ai/l/transcribe-youtube-videos). Third-party reviews disagree on whether Drive/Dropbox links are free or paid. — [autogpt.net](https://autogpt.net/ai-tool/turboscribe-ai/)
- **Notta**: "click 'Import Files,' copy and paste a YouTube video link, then click 'Upload.'" You pick the language. The help article warns the link must be "accessible through the supported route". — [Notta guide](https://www.notta.ai/en/explore/article/how-to-transcribe-summarize-youtube-videos)
- **NoteGPT** pulls existing YouTube captions when they exist. — [affine.pro review](https://affine.pro/blog/notegpt-youtube-summarizer). Its Chrome listing says it also transcribes videos "with or without captions … For videos without subtitles, we support up to 2 hours", at 1 quota per 10 minutes. — [NoteGPT Chrome Web Store](https://chromewebstore.google.com/detail/notegpt-youtube-summary-c/baecjmoceaobpnffgnlkloccenkoibbb)
- **Glasp** "scans publicly available captions on YouTube". For videos without captions, an audio icon triggers "Audio Transcription" of the video's audio. These are vendor claims. — [Glasp: no transcript](https://glasp.co/posts/youtube-video-has-no-transcript); [Glasp transcript tool](https://glasp.co/youtube-transcript)
- **Tactiq** is mainly a meeting transcriber. Its YouTube tool takes a pasted URL and returns a timestamped transcript, and it notes transcripts "aren't available for every video", which suggests it reads captions. — [Glasp comparison](https://glasp.co/posts/best-youtube-transcript-generators) (a competitor's blog, so treat with caution)
- **Recall**: works from a pasted link, the browser extension, or the **mobile share sheet** ("tap Share on any YouTube video and choose Recall"). It "fetches the existing transcript, or transcribes the audio automatically". — [Recall YouTube summarizer](https://www.recall.it/youtube-video-summarizer); [Recall docs](https://docs.recall.it/use-cases/content-type/youtube). A Chrome review says it "fails frequently". — [Recall reviews](https://chromewebstore.google.com/detail/recall-summarize-anything/ldbooahljamnocpaahaidnmlgfklbben/reviews)
- **Eightify** is described as powered by the OpenAI API and working from the transcript. I could not confirm how it handles videos with no captions. — [G2 Eightify](https://www.g2.com/products/eightify-eightify/reviews); [affine.pro](https://affine.pro/blog/eightify-youtube-summarizer)
- **YouTube blocks cloud IPs.** The youtube-transcript-api README says YouTube "has started blocking most IPs that are known to belong to cloud providers (like AWS, Google Cloud Platform, Azure, etc.)". yt-dlp downloads from datacenter hosts hit the same "Sign in to confirm you're not a bot" wall. Server-side services fall back to residential proxies or paid STT. — [dev.to (LurkAPI)](https://dev.to/lurkapi/why-youtube-transcript-api-gets-blocked-on-servers-and-what-works-2nkj); [youtube-transcript-ts#1](https://github.com/hallelx2/youtube-transcript-ts/issues/1)

**Social bots**

- Reddit subtitling-bot pattern: the bot watches for a u/ mention, downloads the post's video, and transcribes it server-side. — [Transloadit tutorial](https://transloadit.com/blog/2022/02/reddit-video-subtitler/). The human r/TranscribersOfReddit project and its /u/transcribot helper closed on 2023-06-30. — [tor_ocr](https://github.com/GrafeasGroup/tor_ocr); [r/TranscribersOfReddit](https://lr.sudovanilla.org/r/TranscribersOfReddit)

**OS and browser built-in captioners (capture playing audio, on-device)**

- **Windows Live Captions**: "all audio processing and caption generation happen on the PC … never leave your device". Captions are not stored. It needs a one-time download of language files and then works offline. Translation is limited to Copilot+ PCs on 24H2+. — [Microsoft Support: Live captions](https://support.microsoft.com/windows/use-live-captions-to-better-understand-audio-b52da59c-14b8-4031-aeeb-f6a47e6055df); [Live captions FAQ](https://support.microsoft.com/en-au/windows/live-captions-frequently-asked-questions-faq-690e4fd3-d033-44eb-a735-9939516652a6)
- **Chrome Live Caption**: "Audio and captions are processed locally and never leave the device". Spanish is listed. _Translation_ sends captions to Google. — [Chrome Help](https://support.google.com/chrome/answer/10538231); [Google blog](https://blog.google/products-and-platforms/products/chrome/live-caption-chrome/)
- **Android Live Caption**: "All audio and captions are processed on the device and are never stored or sent to Google". Spanish is supported. — [Android Accessibility Help](https://support.google.com/accessibility/android/answer/9350862)

### Inferences

- Only the local-yt-dlp pattern (Vibe, Buzz, Whisper-WebUI) keeps both the URL and the audio away from third parties, apart from the platform itself. Every cloud product sees the URL and processes the content.
- Vibe's approach matches our constraints best:
  - download the official signed-release binary on first use;
  - verify it against `SHA2-256SUMS`;
  - check for updates separately from app updates, and prompt mainly when a download fails;
  - call it with `--ignore-config --no-update --no-playlist`, a strict URL check and the `--` separator;
  - stage audio in a private temp folder and delete it.
- Buzz shows the main risk of bundling yt-dlp as a frozen library: every YouTube change becomes an app release.
- Vibe passes no JS runtime and no cookies, so its YouTube support is presumably in yt-dlp's degraded "no JS runtime" mode unless Deno happens to be on PATH. That is an inference from the source plus §2 below; I did not test it.
- A "captions first" path (read the platform's own captions/timedtext when they exist) is what most cloud summarizers do, because it is cheap. For a local app with Parakeet on the GPU it matters less, and YouTube's auto-captions are often lower quality. It could still be an optional fast path or a fallback.

### Gaps

- Otter, Descript, Snipd, Captions apps, Apple's built-in transcription: I found no reliable source on whether they import from URLs in 2026.
- MacWhisper's internal mechanism (yt-dlp or not) and its update method are not documented. Eightify's no-caption handling is unconfirmed.
- No reliable source found on X/TikTok "transcribe this" reply bots.
- noScribe: no URL import found (the README is silent, so absence is not confirmed).
- jhj0517/Whisper-WebUI's YouTube tab: not verified directly. The cited docs are from a different Whisper-WebUI lineage.

## 2. yt-dlp support status in 2026, by site; cookies; size and cadence

### Takeaway

yt-dlp still works for public media on all eight target sites. YouTube now needs an **external JavaScript runtime (Deno by default)** plus the bundled `yt-dlp-ejs` component, and keeps changing player clients and PO-token rules. Several sites dropped username/password login in 2026, so anything private needs browser cookies. On Windows, `--cookies-from-browser chrome` has been effectively broken since Chrome 127's app-bound encryption. Firefox or an exported cookies.txt still work. Expect a stable release roughly every 2–6 weeks, more often after a YouTube change. `yt-dlp.exe` is about 22.5 MB.

### Cited Findings

**YouTube**

- yt-dlp **2025.11.12** introduced external JS runtime support. Without a runtime, YouTube support is "deprecated", "format availability will be limited", and maintainers expect "eventually, support for YouTube will not be possible at all without a JS runtime". — [yt-dlp#15012](https://github.com/yt-dlp/yt-dlp/issues/15012); background in [yt-dlp#14404](https://github.com/yt-dlp/yt-dlp/issues/14404)
- Supported runtimes: Deno (recommended), Node, QuickJS / QuickJS-ng, Bun. "Only `deno` is enabled by default; all others are disabled by default for security reasons." The `yt-dlp-ejs` component is "included in all official yt-dlp executables" and each yt-dlp version is pinned to one ejs version. — [yt-dlp#15012](https://github.com/yt-dlp/yt-dlp/issues/15012)
- Minimum runtimes were raised in 2026.06.09 to Node 22+, Deno 2.3.0+, Bun 1.2.11+. — [huntapi roundup, Oct 31 2026](https://www.huntapi.com/blog/yt-dlp-platforms-october-2026) (secondary source)
- 2026 timeline: player-client churn Jan–Mar (2026.01.29–2026.03.17); `visionos` client added Aug 19; `tv_samsung` client added as a default Oct 21; SABR support still pre-release in 2026.10.26. Private or age-restricted videos need cookies. — [huntapi roundup](https://www.huntapi.com/blog/yt-dlp-platforms-october-2026) (secondary)
- Late January 2026: YouTube changes broke yt-dlp, 4K Video Downloader and NewPipe with 403s, until a release fixed it ("cat-and-mouse"). — [PiunikaWeb, 2026-01-30](https://piunikaweb.com/2026/01/30/youtube-blocking-video-downloaders-premium-crackdown/)
- PO tokens: the `web_creator` client requires PO tokens (maintainer comment). Some guides recommend PO-token provider plugins for "GVS PO Token" warnings. — [yt-dlp#15012](https://github.com/yt-dlp/yt-dlp/issues/15012); [yt-dlp.net PO token page](https://yt-dlp.net/errors/po-token-required) (unofficial site)

**Other sites** (all from [huntapi roundup, Oct 31 2026](https://www.huntapi.com/blog/yt-dlp-platforms-october-2026), secondary, checked against stable 2026.10.26)

| Site      | Status                                                                                                                                                                                      |
| --------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| TikTok    | Login removed (Jan). Challenge solving is native Python, so no JS runtime needed. Fixed Mar 13 and Aug 19 (short `vm.tiktok.com` links). Public videos work; private accounts need cookies. |
| X/Twitter | Login removed Jan 29. Video posts and broadcasts work. Text-only posts are no longer extracted.                                                                                             |
| Instagram | Extractor rewritten Jul 4 (2026.07.04). Logged-in extraction fixed Aug 19. Public posts work; private accounts and stories need cookies.                                                    |
| Facebook  | Built-in login removed Jan 29. Public videos only, unless cookies are supplied.                                                                                                             |
| Reddit    | Anonymous extraction fixed Jun 9. Broken login removed Jul 4. Public posts work without an account.                                                                                         |
| Twitch    | Public VODs and clips work. Clip extraction fixed Jun 9 and Oct 21.                                                                                                                         |
| LinkedIn  | Broken login removed Jul 4. No other status detail given.                                                                                                                                   |

- Instagram is still the least reliable even with valid cookies. Open yt-dlp issues report "empty media response" and 404s on reels, and stories failing with cookies. — [yt-dlp#17124](https://github.com/yt-dlp/yt-dlp/issues/17124); [yt-dlp#17903](https://github.com/yt-dlp/yt-dlp/issues/17903); [yt-dlp#17074](https://github.com/yt-dlp/yt-dlp/issues/17074). One third-party downstream reports password login removed and an account-ban risk. — [TuvaVideos#189](https://github.com/IncoherentThoughts/TuvaVideos/issues/189)
- Facebook login removal is also listed in a 2025→2026 changelog digest. — [whatsnew.fyi](https://whatsnew.fyi/product/yt-dlp/compare/2025...2026)
- A March 2026 blog advises planning for extractor breakage "every few weeks", and suggests pip + `curl_cffi` (browser impersonation) for TikTok challenge issues. — [blog.wired.rs](https://blog.wired.rs/posts/yt-dlp-fallbacks)

**Cookies and Chrome app-bound encryption**

- yt-dlp#10927 (opened 2024-09-05): `--cookies-from-browser chrome` fails on Windows ("Failed to decrypt with DPAPI"). It is labeled `external-issue` and is **still open**. Maintainer seproDev: the Chrome change "will likely mean `--cookies-from-browser chrome` will be permanently broken on Windows". bashonly, on the registry or policy workaround: "You will be disabling a security feature that prevents your cookies from being stolen" and "It will wipe all of your cookies". Workarounds in the thread: Firefox (`--cookies-from-browser firefox`, optionally with a dedicated profile), or a cookies.txt exported by an extension and passed with `--cookies`. — [yt-dlp#10927](https://github.com/yt-dlp/yt-dlp/issues/10927)
- App-bound encryption arrived in Chrome 127 (July 2024). The key is bound to the Chrome binary through a SYSTEM-privileged service, so other user-level processes cannot decrypt cookies. — [CyberArk "C4 Bomb"](https://www.cyberark.com/resources/workforce-access/c4-bomb-blowing-up-chromes-appbound-cookie-encryption); [dev.to: 6 ways to get YouTube cookies in 2026](https://dev.to/osovsky/6-ways-to-get-youtube-cookies-for-yt-dlp-in-2026-only-1-works-2cnb)

**Releases, size, update channel**

- Recent stable tags: 2026.12.06, 2026.11.23, 2026.10.26, 2026.10.21, 2026.08.19, 2026.07.04, 2026.06.09, 2026.03.17, 2026.03.13, 2026.03.03 (plus 2026.01.29 and 2026.02.21 per the roundup). Nightly and master channels also exist. `yt-dlp.exe` (2026.12.06) is **22.5 MB**. — [yt-dlp releases](https://github.com/yt-dlp/yt-dlp/releases)
- Security note from 2026.10.21: users at risk of MITM should "avoid using the self-updater (e.g. the `-U`, `--update`, `--update-to` command-line options)" and download manually. — [yt-dlp releases](https://github.com/yt-dlp/yt-dlp/releases)
- 2026.10.26 requires Python 3.11+ (relevant only for pip installs). Official Windows binaries require Windows 10+. — [huntapi roundup](https://www.huntapi.com/blog/yt-dlp-platforms-october-2026) (secondary)

### Inferences

- A Windows app that wants full YouTube support must ship or fetch **both** `yt-dlp.exe` (~22.5 MB) and a Deno binary (tens of MB; size not checked), and pass the runtime path to yt-dlp. Otherwise YouTube quietly degrades. Buzz#1503 shows users hitting EJS/runtime errors even with Deno installed, so the app should own this setup rather than rely on what is on PATH.
- About a dozen stable releases a year, clustered around YouTube changes. A user who has not updated for 4–8 weeks is likely to hit YouTube breakage. An "update yt-dlp now" action on failure, as Vibe does, plus a background check (for example weekly) is the established pattern.
- For private or logged-in content, prefer "import cookies.txt" or "use Firefox profile". Do not build a Chrome cookie reader: it is broken by design, and working around it means defeating a security feature.
- The `--` separator plus URL validation, as Vibe does, prevents argument injection from pasted text.

### Gaps

- Official per-site status pages do not exist. The per-site 2026 timeline relies on one secondary aggregator (huntapi), partly confirmed by yt-dlp issues and the release list.
- Deno Windows binary size and its update cadence: not researched.
- Whether YouTube served from a home IP (as opposed to cloud) currently needs PO tokens for the default clients in 2026.12.06: no authoritative source found.

## 3. Legal position (summary of positions; not legal advice)

### Takeaway

Three separate legal layers apply. First, **platform ToS**: YouTube, X and Meta forbid downloading or automated collection without permission; breach is generally a contract matter. Second, **anti-circumvention**: in the US the question of whether YouTube's "rolling cipher" is a protected technological measure is still unresolved (EFF/GitHub say no; Yout v. RIAA was dismissed and its Second Circuit appeal was argued in Feb 2024 and is reportedly still pending). In Germany the OLG Hamburg held in Nov 2024 that it **is** an effective measure and that youtube-dl users act in "bad faith". Third, the **private-copy exception** (Spain LPI art. 31.2) requires a lawful source _and_ that access conditions not be bypassed, and EU case law excludes copies from unlawful sources. Spain also has a broad disability exception (art. 31 ter) that is not limited to print disability. Transcribing locally without keeping the media lowers practical exposure and helps the "private, non-commercial" framing, but does not obviously remove the ToS or anti-circumvention issues, because a download still happens.

### Cited Findings

**Platform ToS**

- YouTube Terms: you are not allowed to "access, reproduce, download, distribute, transmit, broadcast, display, sell, license, alter, modify or otherwise use any part of the Service or any Content except: (a) as expressly authorized by the Service; or (b) with prior written permission". Users "may view or listen to Content for your personal, non-commercial use". — [YouTube Terms (MX localized)](https://www.youtube.com/static?gl=MX&template=terms); [YouTube Terms](https://www.youtube.com/terms)
- X Terms: "crawling or scraping the Services in any form, for any purpose without our prior written consent is expressly prohibited". The robots.txt allowance was dropped in Sept 2023. — [TechCrunch 2023-09-08](https://techcrunch.com/2023/09/08/x-updates-its-terms-to-ban-crawling-and-scraping); [ConductAtlas provision](https://conductatlas.com/platform/x/x-terms-of-service/provision/CA-P-019425/prohibition-on-unauthorized-automated-access-or-scraping/)
- Meta/Instagram: no collecting data from Meta products "through automated means" without prior permission. — [Meta Automated Data Collection terms](https://developers.facebook.com/docs/development/terms-and-policies/automated-data-collection/); [Instagram Help: scraping](https://help.instagram.com/740480200552298)
- ToS breach is generally contractual. In the US, courts have held ToS violation alone is not a CFAA crime (secondary characterization). — [UT Austin library guide](https://guides.lib.utexas.edu/web-scrapping/scraping-social-media); [thunderbit blog](https://thunderbit.com/blog/is-scraping-instagram-legal)

**US: DMCA §1201 and youtube-dl**

- Oct 2020: the RIAA's notice to GitHub called youtube-dl a "circumvention device" under §1201 and cited test URLs to copyrighted songs. On 2020-11-16 GitHub reinstated the repo after an EFF letter. EFF argued YouTube's "signature" / "rolling cipher" is not a technological measure that prevents copying, and that youtube-dl "uses it as intended", like a browser. GitHub created a $1M developer defense fund and said §1201 claims would get technical and legal review. — [EFF Deeplinks](https://www.eff.org/deeplinks/2020/11/github-reinstates-youtube-dl-after-riaas-abuse-dmca); [EFF letter PDF](https://kittens.eff.org/files/2020/11/17/eff_letter_to_github_re_youtube-dl_11152020.pdf); [GitHub blog](https://github.blog/news-insights/company-news/standing-up-for-developers-youtube-dl-is-back/); [TechCrunch](https://techcrunch.com/2020/11/16/github-defies-riaa-takedown-notice-restoring-youtube-dl-and-starting-1m-defense-fund)
- **Yout LLC v. RIAA** (D. Conn. 2022, 633 F. Supp. 3d 650): Yout's request for a declaration that its stream-ripper does not violate §1201 was dismissed. The court treated the rolling cipher as plausibly a measure that "controls access". Second Circuit appeal No. 22-2760 was argued 2024-02-05. TorrentFreak (2026, after _Cox v. Sony_) reports the appeal still pending, with the key issue being whether the rolling cipher is a TPM. Other district courts have let rolling-cipher §1201 allegations go forward. — [Justia: D. Conn. order](https://law.justia.com/cases/federal/district-courts/connecticut/ctdce/3:2020cv01602/141714/61/); [Digital Music News](https://www.digitalmusicnews.com/2024/02/09/riaa-yout-appeal-oral-argument/); [TorrentFreak](https://torrentfreak.com/yout-com-hopes-supreme-courts-cox-ruling-helps-its-case-riaa-disagrees/); [Chambers article](https://chambers.com/articles/dmca-section-1201-claims-the-new-battleground-for-ai-and-data-scraping-litigation)
- §1201 rulemaking: a long-standing exemption lets disability-services offices circumvent to add captions or audio description. The 2027 cycle has a proposed "Class 1: Audiovisual Works — Accessibility and Captioning" (ACB, AFB, LCA). — [2024 renewal petition](https://www.copyright.gov/1201/2024/petitions/renewal/Renewal%20Pet.%20-%20Captioning%20-%20Association%20of%20Transcribers%20and%20Speech%20to%20Text%20Providers%20and%20Library%20Copyright%20Alliance.pdf); [2027 Class 1 petition](https://www.copyright.gov/1201/2027/petitions/proposed/Accessibility-Petitioners-Class-1-Pet.pdf); [2024 final rule, 89 FR](https://govinfo.gov/content/pkg/FR-2024-10-28/pdf/2024-24563.pdf)

**Germany (EU persuasive authority): Uberspace / youtube-dl**

- LG Hamburg (2023-03-31, 310 O 317/21): host Uberspace was liable as an accessory for hosting youtube-dl.org. — [netzpolitik.org 2023](https://netzpolitik.org/2023/gerichtsurteil-musikindustrie-geht-erfolgreich-gegen-youtube-downloader-vor/); [LTO](https://www.lto.de/recht/hintergruende/h/urheberrecht-youtube-musik-videos-download-haftung-uberspace-youtube-dl)
- **OLG Hamburg, 2024-11-21, 5 U 54/23** dismissed the appeal:
  - YouTube's rolling cipher is an _effective_ protection measure, too complicated for average users to bypass, even though other tools can download;
  - other uses such as journalistic archiving are "not relevant" if the tool is primarily used for circumvention;
  - an average user downloading via multi-step third-party tools acts in "bad faith".
    — [heise (EN)](https://heise.de/-10181247); [heise](https://heise.de/-10179284); [netzpolitik.org 2024](https://netzpolitik.org/2024/entscheidung-des-olg-hamburg-youtube-dl-org-bleibt-gesperrt/)
- GFF (civil-rights NGO) supported Uberspace and argued §95a UrhG was misapplied. — [GFF appeal brief](https://freiheitsrechte.org/uploads/documents/Demokratie/Uberspace/Berufungsbegruendung-2023-Gesellschaft-fuer-Freiheitsrechte-Uberspace-Demokratie.pdf); [EDRi](https://edri.org/our-work/music-industry-against-uberspace-video-downloads-are-not-copyright-infringements/)

**EU and Spain: private copy, TPMs, TDM, disability**

- **Spanish LPI (RDLeg 1/1996, consolidated, BOE-A-1996-8930)**:
  - art. 31.1: no authorization needed for transient or accessory copies that are part of a technological process, have no independent economic significance, and whose sole purpose is network transmission or a _lawful use_.
  - art. 31.2: private copy is allowed if (a) made "por una persona física exclusivamente para su uso privado, no profesional ni empresarial", (b) from works accessed legally from a **lawful source** without violating **access conditions**, and (c) not used collectively or for profit.
  - art. 31.3 excludes (a) works made available on demand (art. 20.2.i) where reproduction is authorized by contract, (b) electronic databases, and (c) software.
    — [BOE consolidated LPI](https://www.boe.es/buscar/act.php?id=BOE-A-1996-8930)
- The Ministry of Culture paraphrase of the condition: "Que la copia se realice a partir de una fuente lícita y que no se vulneren las condiciones de acceso a la obra o prestación". RDL 12/2017 reworked the lawful-source wording and private-copy compensation. — [UPM summary](https://www.upm.es/propiedad_intelectual/categoria/4/usos-permitidos-de-obras-ajenas-sin-autorizacion/); [hacienda.gob.es RDL 12/2017](https://www.hacienda.gob.es/DocLeyes/REPOSITORIO%20NORMATIVA/65529.htm)
- **LPI art. 31 ter (disability)**: no authorization needed for reproduction, distribution or communication of published works for persons with disabilities, if the acts are non-profit, directly related to the disability, use a method adapted to it, and are limited to what the disability requires. Paragraphs 2–5 implement the Marrakesh (print-disability) regime for authorized entities. — [BOE consolidated LPI](https://www.boe.es/buscar/act.php?id=BOE-A-1996-8930)
- **CJEU ACI Adam (C-435/12, 2014-04-10)**: national law may not let private copying cover reproductions from unlawful sources. **VCAST (C-265/16, 2017-11-29)**: a cloud service recording TV for users is not covered by art. 5(2)(b) InfoSoc, and the exception cannot apply where the source is unlawful. — [Kluwer Copyright Blog](https://legalblogs.wolterskluwer.com/copyright-blog/no-more-downloading-from-unlawful-sources/); [Quintais/Rendas on VCAST (UvA)](https://pure.uva.nl/ws/files/26578344/EU_copyright_law_and_the_Cloud.pdf)
- **InfoSoc 2001/29 art. 6(4)**: Member States _must_ ensure some exceptions survive TPMs. For private copying they _may_ intervene, unless rightholders already enable it. — [InfoSoc text (UCL)](https://homepages.ucl.ac.uk/~ucqnmve/laws/infosoc.html); [CoE paper](https://rm.coe.int/16807833db)
- A recent CJEU case, _Stichting de Thuiskopie_ (C-496/24), as reported by IRIS/Merlin, reportedly holds that a copy subject to TPMs that restrict unauthorized acts "cannot, in principle, be classified as 'private copying'". Only a search snippet was available; the Merlin page returned 403. — [IRIS Merlin 10552](https://merlin.obs.coe.int/article/10552) (**unverified**)
- **TDM: DSM Directive 2019/790** has art. 3 (research organisations) and art. 4 (anyone, subject to a rightholder opt-out). Spain transposed it via RDL 24/2021 into LPI art. 67. Rightholders can reserve TDM by opt-out, and the reservation does not apply to scientific research. — [Cuatrecasas](https://www.cuatrecasas.com/es/spain/articulo/ue-transposicion-de-la-directiva-ue-2019-790-i); [FESABID](https://www.fesabid.org/wp-content/uploads/mineria-textos-datos-FESABID-propiedad-intelectual.pdf); [Pérez-Llorca note](https://www.perezllorca.com/wp-content/uploads/2021/11/nota-juridica-principales-novedades-introducidas-en-los-derechos-de-autor-y-derechos-afines-en-el-mercado-unico-digital-por-el-real-decreto-ley-24-2021-de-2-de-noviembre-1.pdf)

### Inferences

- **Private copy in Spain.** A YouTube video uploaded with the rightholder's consent is plausibly a "lawful source". But YouTube's ToS bars downloading except where expressly authorized, so a download via yt-dlp is arguably made while "vulnerando las condiciones de acceso". Add OLG Hamburg's "effective TPM / bad faith" reasoning and the reported C-496/24 line, and a court applying EU law could find art. 31.2 unavailable for yt-dlp downloads. Other social platforms are less clear: they have no comparable cipher, but they are often private, cookie-gated or ToS-restricted. The case law fits ripping _music_; a short spoken clip transcribed for notes is a much weaker enforcement target.
- **Local transcription without keeping the media.** This narrows the act to a transient reproduction plus a text output for private use. That aligns with art. 31.1 (transient, no independent economic value) and 31.2 (private, non-commercial). However, art. 31.1 requires that the purpose be a _lawful use_, and the download itself is still the act the ToS and TPM arguments attack. It reduces exposure and strengthens the equities, but does not clearly change the analysis. Not keeping media, not offering a "save video" feature, and not sharing outputs all help.
- **TDM.** Art. 4 DSM / LPI art. 67 covers automated analysis to generate information, so a transcript could arguably count. But it requires lawful access and respects rightholders' machine-readable opt-outs; platform ToS are a likely reservation. It is a weak primary basis for consumer transcription.
- **Accessibility.** Marrakesh covers print disability only. Spain's art. 31 ter.1 is broader ("personas con discapacidad", non-profit, adapted format). Deaf or hard-of-hearing users transcribing for their own access arguably fit. The US has only a narrow §1201 captioning exemption for educational disability-services offices, with a broader class proposed in the 2027 cycle.
- **Lowest-risk technical route.** Capturing system audio that is already playing in a legitimately accessed browser tab, as Windows and Chrome Live Captions do, involves no download and no TPM interaction. It may be the most defensible "universal" fallback, at the cost of real-time speed and UX friction.
- **Distribution risk for us as a tool author.** The RIAA/GitHub and Uberspace cases targeted the _downloader's distribution and hosting_, not end users. Fetching the official yt-dlp binary from its GitHub releases at the user's request, rather than redistributing it in our installer, keeps us one step removed. This is Vibe's model.

### Gaps

- Exact text of LPI art. 161 (TPM vs. private-copy beneficiaries) and art. 67 (TDM): the BOE page was too long to reach them, and secondary sources do not quote them.
- No Spanish court decision found on stream-ripping or youtube-dl.
- The C-496/24 holding and date are unverified (403 on source).
- European Accessibility Act relevance: not researched. It mainly sets product/service accessibility obligations and is not a copyright exception.
- TikTok, Reddit, LinkedIn and Twitch ToS download wording was not retrieved.
- Whether a second-instance appeal (BGH) was filed in the Uberspace case: not found.

## 4. Privacy: local tool reading the URL/page vs. sending URLs to services

### Takeaway

Cloud products necessarily send the URL, and often the account and full audio, to the vendor. YouTube now blocks their datacenter IPs, which pushes them toward residential proxies or third-party STT, so the data may pass through more parties. A local yt-dlp pipeline exposes the request only to the platform itself (as normal viewing does) plus GitHub for binary updates. The biggest local privacy risk is **cookies**: reading browser session cookies is exactly what Chrome's app-bound encryption was built to stop.

### Cited Findings

- Server-side transcript fetchers are blocked from cloud IPs. Workarounds route requests through residential proxies, and some fall back to "AssemblyAI, Deepgram, or similar", which adds third parties. — [dev.to LurkAPI](https://dev.to/lurkapi/why-youtube-transcript-api-gets-blocked-on-servers-and-what-works-2nkj)
- Cloud transcription services (TurboScribe, Notta) take a pasted link and import it on their servers. — [TurboScribe](https://turboscribe.ai/l/transcribe-youtube-videos); [Notta](https://www.notta.ai/en/explore/article/how-to-transcribe-summarize-youtube-videos)
- Chrome app-bound encryption exists to stop cookie theft by other processes. The yt-dlp maintainer warns that disabling it means "disabling a security feature that prevents your cookies from being stolen". — [yt-dlp#10927](https://github.com/yt-dlp/yt-dlp/issues/10927); [CyberArk](https://www.cyberark.com/resources/workforce-access/c4-bomb-blowing-up-chromes-appbound-cookie-encryption)
- Instagram via cookies carries an account-ban risk. — [TuvaVideos#189](https://github.com/IncoherentThoughts/TuvaVideos/issues/189)
- Vibe's local-first hygiene:
  - its only network calls for yt-dlp are the GitHub API and release download;
  - temp media is deleted after saving and swept after a day;
  - error analytics no longer include file names or paths;
  - `DO_NOT_TRACK=1` disables analytics.
    It still offers an optional Claude-API summary that would send transcript text out. — [Vibe 3.3.6 changelog](https://github.com/thewh1teagle/vibe/blob/main/i18n/changelog/3.3.6.md); [Vibe README](https://github.com/thewh1teagle/vibe)
- Windows Live Captions and Chrome/Android Live Caption process audio on-device and do not store captions. Chrome _translation_ sends text to Google. — [Microsoft Support](https://support.microsoft.com/windows/use-live-captions-to-better-understand-audio-b52da59c-14b8-4031-aeeb-f6a47e6055df); [Chrome Help](https://support.google.com/chrome/answer/10538231)

### Inferences

- Adding link import changes our privacy claim from "fetches nothing" to "contacts the video's site (and GitHub/Deno for helper updates) only when you paste a link". Say so plainly in the UI and docs. Make the helper download an explicit opt-in, as Vibe's on-demand download does.
- A local tool that fetches the URL itself reveals to the platform the same thing a browser view would (IP, and session if cookies are used). Without cookies it is _less_ identifying than viewing while logged in.
- Cookie handling: accept a user-supplied cookies.txt or a Firefox profile. Keep it in memory or the app's private folder, never log it, and allow per-site scoping.
- Logs and error reports must not contain URLs or titles if "nothing leaves the device" is to hold. Vibe strips paths; URLs are similarly sensitive.

### Gaps

- No academic or regulator source found specifically comparing the privacy of local vs. cloud URL transcription. The points above are reasoned inferences.

## 5. UX design patterns and user complaints

### Takeaway

Four patterns are in use:

1. **Paste a link**: TurboScribe, Notta, MacWhisper, Vibe, Buzz (File → Import URL), Recall, Whisper-WebUI. This is the dominant pattern for desktop and web tools.
2. **Act on the current tab** via browser extension: NoteGPT, Glasp, Eightify, Tactiq, Recall. These are caption-first.
3. **Share to app** via mobile share sheet: Recall.
4. **Capture playing audio**: Windows and Chrome Live Captions, Vibe's system-audio recording.

The top complaints are breakage (YouTube 403s, bot checks, runtime/EJS errors), restricted videos (age, region, live, private), quotas on cloud tools, and update nags.

### Cited Findings

- Paste-link flows: MacWhisper URL field + Return. — [MacWhisper docs](https://docs.macwhisper.com/article/51-how-to-transcribe-youtube-videos). TurboScribe Link → Import. — [TurboScribe](https://turboscribe.ai/l/transcribe-youtube-videos). Notta Import Files + choose language. — [Notta](https://notta.ai/en/how-to-transcribe-a-youtube-video). Buzz File → Import URL. — [buzz#936](https://github.com/chidiwilliams/buzz/issues/936)
- Vibe batch paste: multiple links queue, failures are skipped and listed at the end, and non-URL text stays in the box. — [Vibe 3.1.7](https://github.com/thewh1teagle/vibe/blob/main/i18n/changelog/3.1.7.md); [Vibe 3.3.6](https://github.com/thewh1teagle/vibe/blob/main/i18n/changelog/3.3.6.md)
- Share-sheet and extension flows: Recall via mobile Share and the browser extension. — [Recall docs](https://docs.recall.it/use-cases/content-type/youtube). Glasp side panel with an audio-transcription button when captions are missing. — [Glasp](https://glasp.co/posts/youtube-video-has-no-transcript)
- Breakage complaints:
  - Buzz #975 (bot check), #1373 (403), #1503 (EJS / n-challenge). — [Buzz issues](https://github.com/chidiwilliams/buzz/issues?q=youtube); [buzz#1503](https://github.com/chidiwilliams/buzz/issues/1503)
  - January 2026 YouTube 403 wave across downloaders. — [PiunikaWeb](https://piunikaweb.com/2026/01/30/youtube-blocking-video-downloaders-premium-crackdown/)
  - Recall "fails frequently". — [Chrome reviews](https://chromewebstore.google.com/detail/recall-summarize-anything/ldbooahljamnocpaahaidnmlgfklbben/reviews)
- Restricted content: MacWhisper says age-restricted, some live and some country-specific videos "will not work". — [MacWhisper docs](https://docs.macwhisper.com/article/51-how-to-transcribe-youtube-videos)
- Update-prompt fatigue: Vibe's yt-dlp prompt "appeared on every launch and forgot 'Later' each time". It was changed to a weekly toast plus an offer on failure. — [Vibe 3.1.2](https://github.com/thewh1teagle/vibe/blob/main/i18n/changelog/3.1.2.md)
- Encoding bug: non-Latin titles crashed Windows downloads because yt-dlp printed non-UTF-8 output. — [Vibe 3.1.7](https://github.com/thewh1teagle/vibe/blob/main/i18n/changelog/3.1.7.md)
- Quotas on cloud tools: NoteGPT 1 quota per 10 min for no-caption videos. — [NoteGPT listing](https://chromewebstore.google.com/detail/notegpt-youtube-summary-c/baecjmoceaobpnffgnlkloccenkoibbb). Recall "5 summaries a month is a joke". — [App Store](https://apps.apple.com/us/app/recall-summarize-save/id6445893722)

### Inferences

- For our app:
  - make "paste link(s)" the primary entry point;
  - drag-and-drop of a URL or a browser-downloaded file as secondary;
  - optional "capture system audio" as the always-works fallback for any site or DRM'd content.
- A browser extension or "current tab" flow would add a browser component and is unnecessary given paste-link plus system-audio capture.
- Error UX should map yt-dlp errors (403, "Sign in to confirm you're not a bot", login required, "n challenge solving failed", private/age-restricted) to plain messages with one action each: "Update helper", "Use cookies…", "Record playing audio instead".
- Use platform metadata as a language hint (yt-dlp exposes a `language` field for some sites; not verified here) and offer an English/Spanish toggle before running, as Notta asks for a language. That avoids wrong-language runs. Unverified for Parakeet specifically.
- Force UTF-8 when reading yt-dlp output (for example with `--encoding utf-8` or by reading bytes leniently). This prevents the non-Latin-title crash Vibe hit.

### Gaps

- No systematic data found on "wrong language" complaints for URL-transcription tools. The language-selection advice is inferred from Notta's flow and general practice.
- No usage data comparing paste-link vs. extension vs. share-sheet adoption.
