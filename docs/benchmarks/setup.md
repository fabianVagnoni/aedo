# First-run setup

Goal: a new user is set up in about two minutes: languages picked, dictation tried, read aloud tried. Both
downloads (the speech model, about 640 MB, and the read-aloud voice, about 394 MB) start on the first
screen, so most of that time overlaps with reading the screens. See [Onboarding](../architecture.md#onboarding).

**Result: pending.** To be filled from the on-device run below.

## Method

Run on the owner's laptop (RTX 5070 Laptop GPU, the usual network), with a release or debug build of the
branch, as a brand-new user:

1. Quit Local Voice. Move `%APPDATA%\com.localvoice.app` aside (it holds the settings, the downloaded voice
   and the cleanup model) and the speech models with it, so nothing is on disk. Restore it afterwards.
2. Start a stopwatch and launch the app. Record the time each screen first appears, and the time of each
   event below. Screenshot every screen, and every state of Try it and Try read you see (downloading,
   ready, a success, a problem).
3. Go through it as a first-time user would: pick languages on Welcome, allow the microphone if asked,
   dictate once holding the shortcut and once tapping it on Try it, press Alt+Win on Try read, press Done.
4. Also check, once per run:
   - Press Ctrl+Win on Try it before "Getting dictation ready" ends: the overlay says "Still Downloading"
     (`ModelDownloading`), not "No Model Selected".
   - No "Downloading Voice" toast appears during onboarding; the voice's progress is on Try read only.
   - Quit on Try read and relaunch: the app opens on Try read again.
5. Review each screenshot as a first-time user: is it clear what to do, is there one primary action, is
   there any jargon? Note what reads poorly.

"Ready" for a download is when its status line in onboarding says so (Try it's footer for dictation, Try
read for the voice).

## Results

| Event                                     | Time from launch (mm:ss) | Notes |
| ----------------------------------------- | ------------------------ | ----- |
| Welcome on screen                         |                          |       |
| Welcome: Continue pressed                 |                          |       |
| Permissions: Continue pressed (if shown)  |                          |       |
| Try it on screen                          |                          |       |
| Speech model ready ("Dictation is ready") |                          |       |
| First dictation lands in the note (hold)  |                          |       |
| Second dictation lands in the note (tap)  |                          |       |
| Try read on screen                        |                          |       |
| Voice ready (status line gone)            |                          |       |
| First read-aloud audio after Alt+Win      |                          |       |
| All set: Done pressed                     |                          |       |

| Check                                                   | Result |
| ------------------------------------------------------- | ------ |
| Ctrl+Win before the model is ready: "Still Downloading" |        |
| No voice-download toast during onboarding               |        |
| Relaunch on Try read resumes on Try read                |        |
| Read aloud of the selected sentence in our own window   |        |

Screenshot review notes: pending.
