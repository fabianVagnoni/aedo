# Mullvad VPN desktop app: setup, onboarding, UI and the engineering behind it

Researched 2026-12-02. Primary sources: mullvad.net help pages and blog, the mullvad/mullvadvpn-app GitHub README, CHANGELOG.md and docs/architecture.md. Secondary sources: reviews in search snippets. PCMag refused automated fetch. No Reddit or HN threads came up in search.

## 1. End-to-end install flow (Windows, macOS, Linux)

### Takeaway

On Windows and macOS the default download is a small signed **loader**. It downloads the current installer from a CDN, verifies it and runs it. On Windows the documented flow is about 4 clicks plus 1 UAC prompt, and the app launches automatically at the end. On Linux the recommended path is Mullvad's apt/dnf repository (2 to 5 commands), with a direct .deb/.rpm as fallback. The privileged daemon is installed as a system service in every case.

### Cited Findings

- The desktop targets are Windows, Linux and macOS. The installers are an NSIS installer on Windows, a .pkg on macOS (`dist-assets/pkg-scripts`), and .deb/.rpm on Linux. — [mullvadvpn-app README](https://github.com/mullvad/mullvadvpn-app)
- The Windows download page says "Works on Windows 10 or later (64 bit only)". Each installer has a GPG signature link with a "What is this?" explainer, and the installer is described as "Cryptographically signed". I saw no evidence of OS auto-detection: the page links Windows, macOS, Linux, iOS and Android separately. — [Mullvad download page](https://mullvad.net/en/download/vpn)
- The main Download button delivers the "Mullvad VPN loader". The page adds: "If the default installation method doesn't work, you can download the standalone installer instead". It also offers WireGuard config files for users who can't use the app. — [Mullvad download page](https://mullvad.net/en/download/vpn)
- Windows steps, per the help guide:
  1. Double-click "Install Mullvad VPN.exe".
  2. Accept the UAC prompt, which shows publisher "Mullvad VPN AB".
  3. Click **Download & install**. The loader downloads and verifies the app.
  4. Click **Finish**, which also starts the app.
     — [Install Mullvad app on Windows](https://mullvad.net/en/help/install-mullvad-app-windows)
- The app depends on a "Mullvad VPN Service". If the service can't start, the UI shows "Failed to start the app" with a **Try again** button. The guide's documented pitfalls are third-party antivirus interfering with the installer, Windows 11 Smart App Control blocking the uninstaller, and a warning not to kill the client in Task Manager mid-update or the Internet can stay blocked. — [Install Mullvad app on Windows](https://mullvad.net/en/help/install-mullvad-app-windows)
- The loader launched on 2025-05-19 for Windows and macOS. It downloads the latest installer, verifies its "integrity and authenticity", and is signed with Mullvad's release PGP key. It downloads from "a global network of third-party content delivery networks", where previously files came only from Mullvad's servers in Sweden with GitHub as backup. It "may be re-used for upgrading your app installation". Assured audited it in 2025 and found it "seems to be well thought out and implemented". — [Mullvad blog: Launching Mullvad VPN loader](https://mullvad.net/en/blog/2025/5/19/launching-mullvad-vpn-loader)
- **Setback:** the same blog post has an update saying the loader was _temporarily removed_ from the website because of "difficulties with recovering from situations where the installer failed to upgrade the app". The workaround was to run the cached installer from `%LOCALAPPDATA%\Temp\mullvad-updates`. The current download page again links the loader, so it appears to have been restored. — [Loader blog](https://mullvad.net/en/blog/2025/5/19/launching-mullvad-vpn-loader); [download page](https://mullvad.net/en/download/vpn)
- Tom's Guide notes a privacy trade-off: the CDN can see which IPs download the installer. — [Tom's Guide](https://www.tomsguide.com/computing/vpns/securely-download-mullvad-vpn-with-its-new-loader-application)
- The repository bundles third-party binaries such as Wintun, and there is an `installer-downloader/` directory (the loader). — [README](https://github.com/mullvad/mullvadvpn-app)
- Linux:
  - The recommended path is "via your package manager with our repository". On Ubuntu/Debian that is 5 commands, including fetching the PGP key into `/usr/share/keyrings`. On Fedora it is 2 commands.
  - Manual .deb or .rpm install takes 2 commands.
  - Supported distros: Ubuntu 24.04+, Debian 12+, Fedora 43+. Arch has a community package. No Flatpak is mentioned.
  - Troubleshooting covers `systemctl start mullvad-daemon` and launching the GUI with `--disable-gpu`.
    — [Install Mullvad app on Linux](https://mullvad.net/en/help/install-mullvad-app-linux)
- Linux packaging changes in the changelog:
  - The deb repos gained static "stable" and "beta" codenames (2025.7).
  - The AppArmor profile is installed where ABI 4.0 is supported (2025.13).
  - deb and rpm packages gained a `--daemon-only` option (2026.2).
  - .deb/.rpm timestamps became deterministic (2026.5).
  - Unreleased: dpkg-sig signatures are no longer embedded in .deb packages.
    — [CHANGELOG](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/CHANGELOG.md)
- Recent Windows installer fixes:
  - Detects and kills processes that block updates (2026.1).
  - The installer UI is now DPI-aware and no longer blurry, and the uninstaller and Electron binaries are now signed (2026.5-beta1).
  - Timeouts for device cleanup, and leftover Wintun adapters are no longer removed (2026.5-beta2).
  - Mitigated a boot-loop BSOD caused by the split-tunnel driver (2025.11/2025.12).
    — [CHANGELOG](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/CHANGELOG.md)
- On macOS, updates use architecture-specific installers that are about 50% smaller (2026.4). Since 2026.3 the GUI restarts after an update if it was running. Split tunneling on macOS depends on Full Disk Access: a 2025.5 fix stopped the daemon from entering a blocked state when split tunneling was toggled without it. Split tunneling also tracks `eslogger` format versions across macOS 26 and 27. — [CHANGELOG](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/CHANGELOG.md)

### Inferences

- The "about 2 minutes" comes from a short path: a tiny loader, one elevation prompt, one button, and the app opens itself. There are no EULA screens, component pickers or install-path choices in the documented Windows flow.
- Splitting distribution into a small bootstrapper plus a full payload means a small first download, CDN speed, and verification before anything is installed. The bootstrapper doubles as the updater. This maps directly onto a loader for "app plus ML model" downloads.
- The loader's removal shows that the hard part is **recovering from a failed upgrade**, not the happy path. Design rollback and recovery first.
- The macOS dependency on Full Disk Access is a permission that applies only when the user enables split tunneling. It is requested on demand, not at install.

### Gaps

- Two macOS install-guide URLs returned 404 (`install-mullvad-app-mac`, `install-mullvad-app-macos`). I couldn't verify the exact macOS click count, the admin-password prompt, or Background Items/Login Items prompts.
- Loader size in MB isn't published.
- No source confirms whether the download page auto-detects the OS. The fetched page was the Windows variant with manual OS links.
- I didn't verify the Windows split-tunnel driver name or whether the installer shows any driver-trust dialogs.

## 2. Account model: account number only

### Takeaway

An account is just a randomly generated number plus the time left on it. There is no email, username or password, so "sign up" is one in-app button ("Create a new account") and "login" is pasting one number.

### Cited Findings

- Mullvad asks for "no username, no password, no email address". An account has two properties: account number and time left. The number is generated randomly, and users can create as many accounts as they like. — [No-logging data policy](https://mullvad.net/en/help/no-logging-data-policy)
- The homepage says the account number "is the only thing you need to connect to Mullvad VPN. We ask for no email, no phone number, no personal information whatsoever." The price is a flat €5/month. — [mullvad.net](https://mullvad.net/en/) (via search snippet)
- In the app:
  - **Create a new account** generates a number, and the guide warns to save it.
  - Login means entering the number and pressing Enter or **Login**.
  - A saved account number can appear under the field.
  - When the account is out of time, the view offers **Buy more credit** or **Redeem voucher**.
  - The limit is 5 devices. Logging in on a 6th device prompts you to remove one, using an X icon.
    — [Using the Mullvad VPN app](https://mullvad.net/en/help/using-mullvad-vpn-app)
- Changelog items on login: 2025.10 moved the login button below the account-number field and added warnings when clearing account history. 2025.6 fixed new users not reaching the main view after payment. 2025.13 lets users manage devices from the account view. — [CHANGELOG](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/CHANGELOG.md)
- Reviewers describe installing the Windows client "in a few seconds" and then activating it with the account number, a 16-digit number that acts as both username and password. — [Yahoo/TechRadar, Tom's Guide snippets](https://tech.yahoo.com/vpn/articles/mullvad-vpn-review-093449766.html)
- There is no password reset or account recovery. — [third-party docs mirror (mintlify)](https://mintlify.com/mullvad/mullvadvpn-app/quickstart) (secondary)
- A new account starts with no time, so payment is needed before connecting. — search snippet of mullvad.net (secondary; consistent with the "out of time" view in the help guide)

### Inferences

- Removing identity removes the forms, email verification, password rules and recovery flows. The only friction left is payment.
- For a local STT/TTS app this generalizes to **no account at all** if possible. If a license key is needed, use a single pasteable token with no identity.

### Gaps

- No source gives the measured time or step count for creating an account and paying in-app.

## 3. First-run UI, defaults, progressive disclosure, tray, visual language

### Takeaway

The main screen answers one question, "am I protected, and where do I appear to be?", with a big red/green state and one primary action (**Connect**/**Disconnect**) plus **Switch location**. Defaults are chosen for the user (the nearest server, Sweden as fallback; the kill switch always on). Everything else sits behind a gear icon. The tray or menu-bar padlock icon shows state persistently.

### Cited Findings

- 2017 redesign rationale: "Protecting one's online privacy should be easy for anyone… we have intentionally designed our new VPN app with an intuitive user experience at its core." The app "focuses on showing whether your connection is secure or not" (and where the Internet thinks you are). "A padlock in the menu bar is a helpful, constant reminder of your status." Changing location: "simply choose from the menu and the app will reconnect automatically." — [Mullvad blog, 2017-10-12 (old but still the core design)](https://mullvad.net/en/blog/2017/10/12/announcing-new-mullvadvpn-app)
- Main view:
  - Actions are **Connect**/**Disconnect**, **Switch location** and **Reconnect**.
  - When connected, the padlock and top bar turn green, a green dot appears on the map, and the text reads "Connected".
  - When disconnected, they turn red, a red dot marks the real location, and the text reads "Disconnected".
  - In a blocked state the screen reads "BLOCKING INTERNET".
    — [Using the Mullvad VPN app](https://mullvad.net/en/help/using-mullvad-vpn-app)
- Defaults:
  - Since 2026.2 the app connects to the user's own location if a relay exists there, falling back to Sweden, and remembers later choices.
  - The kill switch is always on and can't be disabled.
  - Screenshots in the guide show Auto-connect, Launch on start-up and Lockdown mode disabled, though the guide doesn't state these defaults explicitly.
  - Critical notifications always show.
    — [Using the Mullvad VPN app](https://mullvad.net/en/help/using-mullvad-vpn-app); [CHANGELOG 2026.2](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/CHANGELOG.md)
- Progressive disclosure:
  - The gear icon opens DAITA, Multihop, VPN settings, User interface settings, Split tunneling, API access, Support, App info and Quit.
  - Technical options (MTU, Server IP override, Quantum-resistant tunnel, Anti-censorship) live a level deeper under VPN settings.
  - 2025.14 merged WireGuard settings into VPN settings and created an Anti-censorship view.
  - 2025.13 made feature indicators on the main screen link to their settings.
    — [help guide](https://mullvad.net/en/help/using-mullvad-vpn-app); [CHANGELOG](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/CHANGELOG.md)
- Tray and menu bar:
  - The padlock icon reflects state.
  - A yellow dot means an update is available or the account expires soon. The expiry warning starts 3 days ahead with a notification.
  - Options include "Start minimized" (Windows/Linux), "Monochromatic tray icon", "Unpin from taskbar" (Windows), "Animate map" and Language.
  - Since 2026.3 the window can be unpinned from the macOS menu bar, which means it is pinned by default.
  - Since 2026.5, clicking the tray icon toggles the window.
    — [help guide](https://mullvad.net/en/help/using-mullvad-vpn-app); [CHANGELOG](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/CHANGELOG.md)
- 2026.3 added recent server selections and a location context menu, which TechRadar describes as quicker access "without adding clutter to the main window". It characterized the release as prioritizing engine work over interface changes. — [CHANGELOG](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/CHANGELOG.md); [TechRadar headline/snippet](https://techradar.com/vpn/vpn-services/mullvad-vpns-new-desktop-build-prioritizes-speed-stability-over-interface-changes)
- Reviewers note the layout is consistent across platforms, so there is nothing to relearn when switching (Tom's Guide, TechRadar). Engadget says some VPN settings are "a bit technical" but don't need touching for a good experience. — [review snippets via search](https://www.tomsguide.com/reviews/mullvad-vpn-review); [Engadget](https://engadget.com/cybersecurity/vpn/mullvad-vpn-review-near-total-privacy-with-a-few-sacrifices-130000056.html)

### Inferences

- The pattern is **one status, one primary button, one secondary choice, and everything else behind a gear**, with a persistent tray icon so the window can stay closed.
- The app removes decisions instead of asking about them: it auto-selects the nearest server and makes the safety feature non-optional.

### Gaps

- I found no official write-up of the exact window size, typography or color tokens. The app is visually a narrow, phone-like window with a dark blue background and a map, but I couldn't source that from a fetched page, so treat it as unverified.
- I found no Mullvad UX or design-process blog post after 2017.

## 4. Architecture: Electron GUI + Rust daemon over gRPC, plus a CLI

### Takeaway

A privileged Rust daemon (`mullvad-daemon`) runs as a system service and owns all security-critical state: the tunnel state machine, firewall and DNS. The unprivileged Electron+React GUI and the `mullvad` CLI are thin clients over a local gRPC management interface. As of the 2025-10 changelog the GUI is still Electron (v37.6.0), and I found no evidence of a move to Tauri or native.

### Cited Findings

- The GUI is "The Electron + React program that is a graphical frontend". The CLI is "The Rust program named `mullvad` that is a terminal based frontend". The daemon is Rust, split into generic `talpid-*` crates and Mullvad-specific `mullvad-*` crates. iOS is "a completely standalone implementation" and Android has its own frontend. — [README](https://github.com/mullvad/mullvadvpn-app)
- The management interface lives at `/var/run/mullvad-vpn` (Linux/macOS socket) and `//./pipe/Mullvad VPN` (Windows named pipe). `MULLVAD_MANAGEMENT_SOCKET_GROUP` can restrict socket access, and `MULLVAD_DISABLE_UPDATE_NOTIFICATION` exists. — [README](https://github.com/mullvad/mullvadvpn-app)
- "The daemon is the process that's responsible for upholding the security guarantees of the client." Frontends talk to it "via GRPC" over a Unix domain socket on desktop and via JNI on Android. One message must never block another, and frontends subscribe to tunnel-state, settings, relay-list and device events. The tunnel state machine runs Disconnected → Connecting → Connected, with an Error state in which the OS "is configured to block all connections". — [docs/architecture.md](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/docs/architecture.md)
- Electron versions: 33.4.0 in 2025.3, then 36.5.0 → 37.6.0 in 2025.13, which also fixed high CPU use on macOS 26. — [CHANGELOG](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/CHANGELOG.md)
- I found no evidence of a Tauri or native GUI rewrite. A search turned up only Electron-based docs and unrelated projects. — [search result summary; README](https://github.com/mullvad/mullvadvpn-app)
- In the engine, GotaTun (Mullvad's Rust fork of Cloudflare's BoringTun) is replacing wireguard-go. On Android, the user-perceived crash rate fell from 0.40% to 0.01%, and wireguard-go accounted for more than 85% of crashes. The announcement planned the rollout on all platforms. — [Mullvad blog, 2025-12-19](https://mullvad.net/en/blog/2025/12/19/announcing-gotatun-the-future-of-wireguard-at-mullvad-vpn)
- TechRadar reports that GotaTun replaced wireguard-go on all desktop platforms in 2026.3. — [TechRadar snippet](https://techradar.com/vpn/vpn-services/mullvad-vpns-new-desktop-build-prioritizes-speed-stability-over-interface-changes) (secondary). An unreleased changelog entry ("Removed iproute2 dependency for GotaTun with IPv6") corroborates desktop/Linux use. — [CHANGELOG](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/CHANGELOG.md)
- OpenVPN was reportedly dropped in January 2026 as part of a more streamlined setup. — [Cyberinsider snippet](https://cyberinsider.com/vpn/reviews/mullvad-vpn/) (secondary, not verified against a primary source)
- The macOS daemon depends on Application Firewall behavior: 2026.1-beta2 reverted a change that allowed incoming connections to the daemon. — [CHANGELOG](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/CHANGELOG.md)

### Inferences

- Splitting into a daemon and UI clients means:
  - Elevation happens once, at install.
  - The UI can crash, restart or update without dropping protection.
  - The CLI gets every feature for free.
  - The GUI stays a thin, replaceable view over a subscribe-to-state API.
  - For STT/TTS, the inference engine and model manager could be a background service or sidecar that the UI and a CLI talk to over local IPC. Speech needs no root, so it could be a per-user process.
- Removing a whole protocol (OpenVPN) and an engine with many crashes (wireguard-go) also simplifies the UX: fewer settings and fewer failure modes.

### Gaps

- The architecture doc's sections on the Electron app, CLI and firewall are empty, so I found no official explanation of how the GUI reconnects or how the firewall persists across boot.
- No official statement on long-term GUI framework plans.

## 5. Updates, signing, reproducible builds

### Takeaway

In-app updates arrived for Windows and macOS in 2025.8. They reuse the loader/updater, with gradual rollouts and hourly version checks. Releases and merge commits are PGP-signed. The team is adding determinism to packages (Nix flake, deterministic deb/rpm timestamps), but I found no primary claim of fully reproducible desktop builds.

### Cited Findings

- 2025.8-beta1 added in-app updates for Windows and macOS. 2025.13 added gradual rollouts and version checks "hourly and on interaction". 2025.14 fixed the updates view getting out of sync after suspend or daemon restart. 2026.4 includes installer-downloader logs in problem reports. — [CHANGELOG](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/CHANGELOG.md)
- The loader is designed to be "re-used for upgrading your app installation", and its failed-upgrade recovery problems caused its temporary removal. — [Loader blog](https://mullvad.net/en/blog/2025/5/19/launching-mullvad-vpn-loader)
- "We sign every merge commit to the `main` branch as well as our release tags." Releases are "built and signed" for each platform. The repo includes `nix/` and `flake.nix`, and there is a `mullvad-update` crate. — [README](https://github.com/mullvad/mullvadvpn-app)
- 2026.5 made .deb/.rpm timestamps deterministic and set a fixed BUILDHOST, which is reproducibility work. — [CHANGELOG](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/CHANGELOG.md)
- Each download has a GPG signature, and there is a help page on verifying signatures. — [download page](https://mullvad.net/en/download/vpn)
- Update availability shows as a yellow dot on the tray icon. — [help guide](https://mullvad.net/en/help/using-mullvad-vpn-app)

### Inferences

- The friction-free update pattern is: check in the background, show a non-modal indicator (a dot), let the user update in-app, verify before running, and use a staged rollout to limit the blast radius.

### Gaps

- I didn't verify whether Linux updates rely solely on the apt/dnf repository. That is implied, since in-app updates are listed only for Windows and macOS.
- No primary statement that desktop builds are byte-for-byte reproducible.

## 6. Design philosophy, accessibility, localization

### Takeaway

The stated philosophy is "privacy should be easy for anyone": show security status first and remove choices. Localization is broad, with Ukrainian added in 2026.4, and accessibility work exists but is not prominent.

### Cited Findings

- "Protecting one's online privacy should be easy for anyone", with an "intuitive user experience at its core". — [2017 blog](https://mullvad.net/en/blog/2017/10/12/announcing-new-mullvadvpn-app)
- Translations are handled per platform, with a desktop locales README. Ukrainian was added in 2026.4. 2025.13-beta2 fixed formatting in some translations. A Language setting is in User interface settings. — [README](https://github.com/mullvad/mullvadvpn-app); [CHANGELOG](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/CHANGELOG.md); [help guide](https://mullvad.net/en/help/using-mullvad-vpn-app)
- Accessibility: Windows high-contrast mode now preserves theme colors so toggles stay visible (2026.5). The monochromatic tray icon option also exists. — [CHANGELOG](https://raw.githubusercontent.com/mullvad/mullvadvpn-app/main/CHANGELOG.md); [help guide](https://mullvad.net/en/help/using-mullvad-vpn-app)
- The help site itself is translated into about 20 languages, judging by the many locale variants of each page in search results. — [e.g. sv/fi/ko/ar help pages](https://mullvad.net/sv/help/using-mullvad-vpn-app)

### Gaps

- No talks or design write-ups since 2017. No accessibility statement or WCAG claim found.

## 7. What reviewers and users praise and criticize

### Takeaway

Praise centers on a fast install, login with just a number, a simple and consistent UI across platforms, and flat pricing. Criticism centers on technical-sounding settings, limited features and streaming, and installer or update failures from antivirus, Smart App Control and failed upgrades.

### Cited Findings

- Praise:
  - Installed the Windows client "in a few seconds" and then activated it with an account number. — [Yahoo/TechRadar snippet](https://tech.yahoo.com/vpn/articles/mullvad-vpn-review-093449766.html)
  - Layout is consistent across devices. — [Tom's Guide](https://www.tomsguide.com/reviews/mullvad-vpn-review)
  - Setup is "built for simplicity" and gets users protected quickly without technical knowledge. — [vpn.com](https://www.vpn.com/vpn/mullvad/)
  - "User-friendly interface" listed as a pro. — [Cloudwards](https://www.cloudwards.net/mullvad-review/)
- Criticism:
  - Some VPN settings are technical. — [Engadget](https://engadget.com/cybersecurity/vpn/mullvad-vpn-review-near-total-privacy-with-a-few-sacrifices-130000056.html)
  - "Simple, flat pricing, minimal features" but possibly too limited. — [Security.org 2026](https://www.security.org/vpn/mullvad/)
  - Weak streaming support and no Fire TV app. — [Gizmodo 2026](https://gizmodo.com/best-vpn/mullvad-vpn)
  - Installer problems: antivirus interference, Smart App Control, "Failed to start the app" when the service doesn't start. — [Windows install guide](https://mullvad.net/en/help/install-mullvad-app-windows)
  - The loader was pulled over failed-upgrade recovery. — [Loader blog](https://mullvad.net/en/blog/2025/5/19/launching-mullvad-vpn-loader)
  - Linux users may need `--disable-gpu` to start the GUI, a common Electron GPU issue. — [Linux install guide](https://mullvad.net/en/help/install-mullvad-app-linux)

### Gaps

- PCMag blocked fetching, and search surfaced no Reddit or HN threads. User-forum sentiment isn't captured here beyond the review snippets, which I did not open in full.
- I found no source for the specific "download to connected in about 2 minutes" claim. It is consistent with the documented 4-click flow but unmeasured.

## 8. Transferable lessons for a local cross-platform STT/TTS app (models plus mic/accessibility permissions)

### Takeaway

Copy the shape: a tiny signed bootstrapper, one elevation or consent moment, the app auto-launches into a single-purpose main screen with sensible defaults, a background service or engine plus a thin UI and a CLI, a tray icon for status, and permissions requested only when a feature needs them. Big model downloads should get the loader treatment: CDN, verification, resume and recovery.

### Inferences (each grounded in findings above)

1. **Bootstrapper plus CDN plus verify-before-run** (loader, §1): ship a few-MB installer that fetches the app and a default small model from a CDN with signature or hash checks. Reuse the same code path for updates and additional model downloads. Invest in **resume, rollback and recovery** first, since that is what broke Mullvad's loader.
2. **No account** (§2): Mullvad's biggest friction cut is zero identity. A local app should need no sign-in at all.
3. **Pick defaults for the user** (§3): Mullvad auto-selects the nearest server and makes the kill switch mandatory. Analogues are auto-picking the default mic, a default STT model sized to detected hardware (CPU/GPU/RAM), a default voice and a default hotkey. Show one primary action, such as "Hold Ctrl+Space to talk" or a test-your-mic button, with a clear state color (idle, listening, processing).
4. **Progressive disclosure** (§3): put model choice, VAD thresholds, compute device and quantization behind a gear, two levels deep, as Mullvad does with MTU and IP overrides. Feature indicators on the main screen can link straight to their setting, as in Mullvad 2025.13.
5. **Defer permissions to first use** (§1, macOS Full Disk Access applies only to split tunneling): request microphone permission when the user first presses talk, and accessibility or input-monitoring permission only when they enable type-into-any-app. The app must keep working if a permission is denied instead of entering a broken state; Mullvad had to fix a daemon "blocked state" bug caused by missing Full Disk Access.
6. **Engine separate from UI** (§4): a background engine process with a subscribe-to-state IPC API (gRPC or similar) lets the UI restart or update without losing state, gives a free CLI, and keeps the GUI thin. Elevate only if truly needed. Mullvad needs root for the firewall; speech likely does not, which avoids the UAC/admin prompt entirely.
7. **Persistent tray status plus a non-modal update dot** (§3, §5): set a launch-at-login default thoughtfully, offer "start minimized", and show updates or model availability as a small badge, not a modal.
8. **Staged rollouts and hourly or on-interaction update checks** (§5) reduce the blast radius of a bad release, which matters when bundling native inference binaries and GPU drivers.
9. **Package for each OS's native path** (§1): NSIS/MSI on Windows, a signed and notarized .pkg/.dmg on macOS (Mullvad also ships per-architecture builds, about 50% smaller), and an apt/dnf repository plus .deb/.rpm on Linux. A Flatpak or AppImage may suit an app without a system daemon better, since Mullvad's system-level daemon is why it does not offer Flatpak. That last point is my inference; no source states the reason.
10. **Remove whole subsystems to simplify** (§4): Mullvad dropped OpenVPN and replaced wireguard-go to cut settings and crashes. Shipping one well-tested inference backend per platform beats exposing a backend picker.
11. **Expect the Windows security ecosystem to fight you** (§1): antivirus, Smart App Control, unsigned binaries and DPI blur are recurring installer bugs. Sign every binary, including the uninstaller and Electron helpers, which Mullvad only completed in 2026.5. Detect and handle locked files during updates.

### Gaps

- These lessons are inferences from Mullvad's VPN-specific design. None of the sources discuss ML model distribution or microphone permissions directly.
