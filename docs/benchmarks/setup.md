# First-run setup

Goal: a new user is set up in about two minutes, from launching the installer to a first dictation that
lands: languages picked, dictation tried, read aloud tried. Both downloads (the speech model, 739,508,576
bytes, shown as 705 MB, and the read-aloud voice, 393,740,973 bytes, shown as 375 MB) start on the first
screen, so most of that time overlaps with reading the screens. The clean-up model (2,535,376,666 bytes,
shown as 2.4 GB) starts only after the first dictation and isn't part of this goal. See
[Onboarding](../architecture.md#onboarding).

**Result: pending.** To be filled from the on-device runs below.

## Method

Three runs on the owner's laptop (RTX 5070 Laptop GPU, the usual network), with the release installer
built from the branch (`src-tauri/target/release/bundle/nsis/Local Voice_<version>_x64-setup.exe`), as a
brand-new user each time.

Before each run:

1. Quit Local Voice. Uninstall it (Windows Settings → Apps).
2. Move `%APPDATA%\com.localvoice.app` aside (settings, history, the speech models in `models\`, the voice
   in `tts\`, the clean-up model in `cleanup\`), so nothing is on disk. Restore it after the last run.
   Also move aside `%LOCALAPPDATA%\com.localvoice.app` if it exists (the WebView's storage, which holds
   onboarding progress).
3. Measure the connection right before the run (for example speed.cloudflare.com or `speedtest`) and note
   the download speed. The two downloads take at least their size over that speed: about 1.13 GB, so 18 s
   at 500 Mbit/s, 90 s at 100 Mbit/s.

During each run:

1. Start a stopwatch and launch the installer. Record the time of each event below. Screenshot every
   screen, and every state of Try it and Try read you see (downloading, ready, a success, a problem).
2. Install with the defaults; note whether any UAC prompt appears (there should be none, the install is
   per user) and whether SmartScreen shows "More info → Run anyway" (unsigned build).
3. Go through setup as a first-time user would: pick languages on Welcome, allow the microphone if asked,
   dictate once holding the shortcut and once tapping it on Try it, press Alt+Win on Try read, press Done.
4. Also check, in the first run:
   - Press Ctrl+Win on Try it before "Getting dictation ready" ends: the overlay says "Still downloading"
     (`ModelDownloading`), not "No model selected".
   - No "Downloading Voice" toast appears during onboarding; the voice's progress is on Try read only.
   - Quit on Try read and relaunch: the app opens on Try read again.
5. Review each screenshot as a first-time user: is it clear what to do, is there one primary action, is
   there any jargon? Note what reads poorly.

"Ready" for a download is when its status line in onboarding says so (Try it's card for dictation, Try
read for the voice). The headline number is installer launch to the first dictation landing in Try it's
note.

## Results

Connection speed per run (down, Mbit/s): run 1 \_\_\_, run 2 \_\_\_, run 3 \_\_\_.

| Event (time from installer launch, mm:ss) | Run 1 | Run 2 | Run 3 | Notes |
| ----------------------------------------- | ----- | ----- | ----- | ----- |
| Installer finished, app launched          |       |       |       |       |
| Welcome on screen                         |       |       |       |       |
| Welcome: Continue pressed                 |       |       |       |       |
| Permissions: Continue pressed (if shown)  |       |       |       |       |
| Try it on screen                          |       |       |       |       |
| Speech model ready ("Dictation is ready") |       |       |       |       |
| First dictation lands in the note (hold)  |       |       |       |       |
| Second dictation lands in the note (tap)  |       |       |       |       |
| Try read on screen                        |       |       |       |       |
| Voice ready (status line gone)            |       |       |       |       |
| First read-aloud audio after Alt+Win      |       |       |       |       |
| All set: Done pressed                     |       |       |       |       |

| Check                                                   | Result |
| ------------------------------------------------------- | ------ |
| No UAC prompt during install                            |        |
| SmartScreen: "More info → Run anyway" (unsigned)        |        |
| Ctrl+Win before the model is ready: "Still downloading" |        |
| No voice-download toast during onboarding               |        |
| Relaunch on Try read resumes on Try read                |        |
| Read aloud of the selected sentence in our own window   |        |

Screenshot review notes: pending.
