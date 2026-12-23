# Installer and sharing — design

**Goal.** The owner sends a friend a web page. The friend clicks Download, runs what downloads, and Local Voice works, with nothing else to do. The friend knows nothing about computers. The bar is Mullvad's Windows download: one button, no warnings, no choices to make, and it is gone when uninstalled.

**Lead.** Claude, delegated by the owner on 2026-12-11. Decisions are recorded here with their reasons.

## What a fresh install does today (measured 2026-12-11)

The first production build of the installer was installed on the owner's laptop. The owner's data was moved aside and restored afterwards.

| Step       | Today                                                                                                                                                                                          | For the friend                                                                                                           |
| ---------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| Download   | 18.6 MB NSIS installer, unsigned                                                                                                                                                               | SmartScreen: "Windows protected your PC", then _More info_, then _Run anyway_. A friend stops here.                      |
| Installer  | 5 pages: Welcome, Normal or Portable, folder, progress, Finish (Run, desktop shortcut)                                                                                                         | Two choices the friend can't make. Per-user, no admin rights needed. Installs 94.5 MB.                                   |
| First run  | Tray panel opens by itself, in the Windows language. Spanish and English are already picked. Then "Try it" with the speech model download (705 MB).                                            | Good. It took 6 min the first time and 17 s on a later run. The slow run was the network: hf-hub alone measured 43 MB/s. |
| Dictation  | Ctrl+Win works. The model loads on the RTX 5070 through Vulkan.                                                                                                                                | Good.                                                                                                                    |
| Read aloud | Its voice (394 MB) downloads in the background at first run.                                                                                                                                   | Good.                                                                                                                    |
| Finish     | "All set": languages, shortcut, _Start at sign-in_ (on). Start at sign-in is written to the Run key when _Done_ is pressed.                                                                    | Good.                                                                                                                    |
| Uninstall  | The prompt reads "Local Voice is running! Click OK to kill it". Uninstalling leaves 1.15 GB behind: 442 MB in AppData, plus the speech model in the shared `%USERPROFILE%\.cache\huggingface`. | Wording a friend won't understand, and gigabytes left on the disk.                                                       |

## How it is shared

[Research](../../reports/Distributing to non-technical users.md), summarized:

- An unsigned installer always shows the SmartScreen warning.
- A signed installer still shows "unrecognized app" until it builds reputation. That takes hundreds of installs, which a friends-only app never reaches.
- EV certificates lost their instant reputation in 2024.
- Azure Artifact Signing is not open to individuals in the EU.
- A Microsoft Store install shows no warning.
- The individual Store account is free, with ID verification.
- The Store signs an MSIX itself, and Windows updates it with no help from the app, so the privacy rule (no update checks) holds.
- A "Get it from Microsoft" badge in _direct_ mode downloads a small Microsoft-signed installer. That installer installs and launches the app without opening the Store.

**Decision: the Microsoft Store (MSIX) is the main channel.**

- **The page:** one button, the Store badge in direct mode.
- **Fallback:** the NSIS installer on GitHub Releases, for PCs without the Store. Signing it is the owner's call: Certum Open Source (€49/yr) or SignPath (free, but shows SignPath as publisher).
- **Rejected:**
  - an unsigned or OV-signed download as the main channel: it always warns;
  - WinGet: command line only.

**Owner's decision for the first version (2026-12-11): no Store yet.** The simplest way out comes first; the Store follows if Local Voice gets traction. So:

- **The channel:** the NSIS installer, unsigned, on GitHub Releases as `LocalVoice-Setup.exe`. The page's button links to `releases/latest/download/LocalVoice-Setup.exe`, so it never needs editing for a new version.
- **The warning:** the page shows the SmartScreen window, drawn, with the two clicks that get past it (_More info_, _Run anyway_).
- **Where:** a small public repository, `fabianVagnoni/local-voice-app`, holding the page (GitHub Pages) and the releases. This repository stays private.
- **Updates:** none automatic (the privacy rule). The page says to download again; an install over the old one keeps History and settings.
- **What stays for later:** the MSIX work (`packaging/msix/`, `install/packaged.rs`, `store-listing.md`). `build-release.ps1` builds the MSIX only with `-Msix`.

## Work, in order

Each item is one commit with its tests and docs.

1. **Models live in the app's own folder.** Outside portable mode, the app sets `HF_HOME` to `<app data>\huggingface` at startup, unless the user set it. That is what portable mode already does. The old shared cache stays a place where models are _found_, so nobody re-downloads. Why: uninstalling (NSIS with its box, MSIX always) removes everything, and a model is never left in a folder the friend doesn't know about. Hook: `hf_caches()` keeps the legacy cache in this mode as well. Code: a new `src-tauri/src/install/` module.
2. **MSIX package.** `scripts/msix/` builds an MSIX from the Tauri release build with the Windows SDK's `makeappx`, from a manifest template:
   - full trust;
   - `microphone` capability;
   - a `StartupTask` for start at sign-in;
   - the app's icons.

   In a packaged process, start at sign-in uses the `StartupTask` API, not the Run key, which Windows ignores for packages.

   Tested installed on this PC:
   - dictation and read aloud;
   - Win+Alt+V, including process loopback and the Chrome cache read;
   - `llama-server` started from the package's AppData;
   - espeak-ng's unpack, which runs `msiexec`;
   - start at sign-in;
   - uninstall leaves nothing behind;
   - _Open folder_ buttons (recordings, app data, logs). They hand Explorer the real `%APPDATA%` path, but a package's writes there go to its private folder, so Explorer may open an empty or missing folder. If it does, open `ApplicationData.Current.LocalCacheFolder`'s path instead;
   - whether espeak-ng's `msiexec /a` writes into the package's folder or the real `%APPDATA%`. The Windows Installer service runs outside the package, so its files might survive an uninstall;
   - WebView2: the package doesn't carry it. Windows 11 has it built in, and Windows 10 almost always has it through Edge.

   Needs Developer Mode on this PC, one admin toggle by the owner.

3. **NSIS installer in one click** (fallback channel):
   - **Install:** Welcome with _Install_, then progress, then Local Voice starts by itself.
   - **No choices:** no Normal/Portable page and no folder page. Portable stays available with `/PORTABLE` for people who want it.
   - **Uninstall:** closes Local Voice quietly instead of asking to "kill it". It always deletes downloaded models and runtimes (they can be downloaded again), and keeps History and settings unless the box is ticked.
4. **Download page and privacy page** on GitHub Pages. The Store requires a privacy policy, because the app uses the microphone. Content:
   - what Local Voice does;
   - the one button;
   - system requirements;
   - "nothing leaves your computer" with the exact list of downloads.
5. **Store listing**, by the owner, once the account is verified: name reservation and the listing text (drafted here). It must mention the model and `llama-server` downloads, which Store policy requires.

## Not in scope now

- **macOS and Linux.**
- **Smaller or quantized speech models.** The download was fast once the network was free.
- **A self-updater for the NSIS build.** The privacy rule forbids update checks, and Store installs update through Windows.

## Open questions (owner), for when the Store is back

- **Store developer account:** at partner.microsoft.com, with ID and selfie. Needed for step 5 only.
- **Developer Mode on this PC:** Settings → System → For developers. Needed to test step 2.
- **Signing the installer:** Certum or SignPath, if the SmartScreen warning turns out to stop friends.
