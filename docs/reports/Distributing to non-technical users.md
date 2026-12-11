# Distributing a free Tauri 2 Windows app to non-technical users (research as of 2026-12-11)

## 1. SmartScreen today

Source: Microsoft Learn, "SmartScreen reputation" (updated 2026-08-17), https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation

- **Unsigned (or self-signed):** the user sees "Windows protected your PC" and must click More info → Run anyway. Enterprise policy can block it entirely. Reputation starts from zero for every new version.
- **OV or EV signed:** the user still sees an "unrecognized app" warning on first downloads, but with a verified publisher name, until the file hash or the certificate builds reputation.
- **Store-distributed:** "No warning". Microsoft calls the Store "the simplest way to avoid SmartScreen warnings".
- **EV's instant reputation was removed in 2024.** Microsoft now says that "EV-signed files now go through the same reputation-building process as OV" and that paying for EV to avoid SmartScreen "is no longer justified". See https://learn.microsoft.com/windows/apps/package-and-deploy/code-signing-options (updated 2026-11-10) and ToDesktop's write-up (2026-05-10): https://www.todesktop.com/blog/posts/windows-apps-psa-ev-certs-do-not-grant-immediate-reputation-anymore
- **How reputation builds:** organically, from download volume, with no submission process. Microsoft says it "can take several weeks and hundreds of clean installs from a wide audience". Signing every release with the same identity lets later versions inherit the certificate's reputation.
- **What this means for you:** a friends-only audience will probably never reach that threshold. Mullvad's clean download most likely reflects years of volume on a company certificate (my inference).
- **Two 2026 changes to know about:**
  - **Smart App Control (SAC)** blocks unsigned or unknown-reputation code, including DLLs and helper EXEs, with no per-app override. Since Windows 11 25H2 it can be turned back on after being disabled (https://textslashplain.com/2026/04/28/smart-app-control/). This matters for the `llama-server.exe` the app downloads: unsigned upstream binaries can be blocked on SAC machines, whatever channel installed the app.
  - **"Choose where to get apps"** can be set to warn on, or block, any app not from the Store. Microsoft's Store installer (`StoreInstaller.exe`) is allow-listed for this setting (https://textslashplain.com/2026/03/24/windows-choose-where-to-get-apps/).

## 2. Code signing options for an EU individual

Since 2023, private keys must be held in a hardware token or cloud HSM. Since about March 2026, certificate validity is capped at roughly 459 days (Certum and SSL.com shop notes), so expect a yearly renewal.

| Option | Price | Key storage | GitHub Actions | Notes |
|---|---|---|---|---|
| **Azure Artifact Signing** (formerly Trusted Signing) | ~$9.99/mo | Cloud | Yes, native | **Not open to EU individuals.** It went GA in January 2026 (https://www.devclass.com/security/2026/01/14/code-signing-windows-apps-may-be-easier-and-more-secure-with-new-azure-artifact-service/4079554). Organizations are accepted in the US, CA, EU, UK, AU, NZ, JP, KR, SG, CH, NO and IL, but "Individual developers must be located in the United States or Canada" (quickstart updated 2026-11-20, https://learn.microsoft.com/azure/artifact-signing/quickstart). An EU individual would need a registered legal entity. |
| **Certum Open Source Code Signing (SimplySign cloud)** | €49 (https://shop.certum.eu/open-source-code-signing-on-simplysign.html); token "set" version €359 | Cloud HSM, with OTP from a phone app | Not officially. The unofficial `ssign` Rust CLI signs PE files headlessly from GitHub Actions using a TOTP secret (https://docs.rs/ssign). | Issued to the natural person, with the subject prefixed "Open Source Developer". Requires ID documents. Limit of 5,000 signatures per month. Cheapest certificate in your own name. |
| **SignPath Foundation** | Free | SignPath's HSM | Yes. Signing is tied to verified CI builds of the repository. | The publisher shown to users is **"SignPath Foundation"**, not you. Requirements (https://signpath.org/terms, still marked draft): an OSI license with no proprietary parts, an existing release, MFA for the team, manual approval of each release, and a "Code signing policy" section on the home and download pages. You may sign only your own builds; unsigned upstream binaries may be bundled. Microsoft's own docs point open-source projects here. Approval time is not published. |
| **SSL.com IV (Individual Validation)** | $129/yr, plus a $379 YubiKey **or** eSigner cloud signing at $20/mo for 20 signings | Token or eSigner cloud | Yes, with official GitHub Actions guides (https://ssl.com/how-to/cloud-code-signing-integration-with-github-actions) | eSigner pricing page updated 2026-03-25: https://ssl.com/guide/esigner-pricing-for-code-signing/ |
| OV (DigiCert, Sectigo…) / EV | $150–300/yr / $400+/yr | Token or cloud | Varies | OV mostly organization-only; EV has no SmartScreen advantage any more. |

## 3. Microsoft Store

- **The account is free for individuals.** This changed on 2025-09-10: no fee and no card, with ID and selfie verification, in about 200 markets (https://blogs.windows.com/windowsdeveloper/2025/09/10/free-developer-registration-for-individual-developers-on-microsoft-store/).
- **The existing Win32 NSIS installer can be submitted as-is** (allowed since 2021). Store Policies v7.20 §10.2.9, effective 2026-10-22 (https://learn.microsoft.com/windows/apps/publish/store-policies), and https://learn.microsoft.com/windows/apps/publish/publish-your-app/msi/app-package-requirements set these rules:
  - The installer and **all of its PE files must be signed** with a certificate that chains to the Microsoft Trusted Root Program. Self-signed certificates are rejected. Certum or SignPath would qualify.
  - The installer must install silently. NSIS `/S` works.
  - It must be offline (no downloader stub) and served from a versioned HTTPS URL that never changes. GitHub Releases works.
  - **The Store does not re-sign or update it.** "The application is responsible for managing its own auto-updates" (https://learn.microsoft.com/windows/apps/distribute-through-store/how-to-distribute-your-win32-app-through-microsoft-store, updated 2026-07-11). A 2024 report says the Store can update some Win32 apps through WinGet, but this is not documented for submitters, so don't rely on it.
- **MSIX:** Microsoft signs the package for free, hosts it, and the OS checks for updates every 24 hours.
- **How an MSIX full-trust (`runFullTrust`, mediumIL) app would cope with this app's behaviour:**
  - **Global hotkeys and UI Automation of other apps:** these are ordinary Win32 calls at medium integrity, so they should work as they do unpackaged. Elevated windows stay off-limits, as they already are. Policy §10.2.8 forbids using "accessibility APIs" to *change Windows settings*. Reading other apps is a different use, but state it plainly in the certification notes.
  - **Microphone:** declare `<DeviceCapability Name="microphone"/>`. The app then appears under Settings › Privacy › Microphone (https://learn.microsoft.com/windows/apps/develop/input/speech-recognition).
  - **Per-process loopback:** I found no documented restriction, and no confirmation either. **Test it packaged.**
  - **Downloaded `llama-server`:** new files the app writes under `%LOCALAPPDATA%` are redirected to `…\Packages\<PFN>\LocalCache\Local\…` but appear at the normal path to the app (https://learn.microsoft.com/windows/msix/desktop/desktop-to-uwp-behind-the-scenes, updated 2026-10-12). A process started by the app may not see that virtual path: Claude Desktop hit exactly this problem (https://github.com/anthropics/claude-code/issues/47977). Launch helpers by the resolved real path, and test.
  - **Policy on downloaded code:** §10.2.2 allows downloaded code only if it is "consistent with the described functionality". Describe the model and `llama-server` downloads in the listing.
  - **Downloaded helpers and SAC:** downloaded helpers are not covered by the Store's signature. Bundling `llama-server` inside the MSIX would avoid SAC blocks; I believe Store-signed package contents pass Code Integrity, but verify this.
  - **Autostart:** a Run-key autostart (as `tauri-plugin-autostart` writes) is virtualized and silently ignored under MSIX. Use the `windows.startupTask` manifest extension plus the StartupTask API (https://www.advancedinstaller.com/startup-programs-msix.html).
  - **Uninstall** removes the redirected AppData, including the multi-GB models.
- **Tauri still has no native MSIX bundler.** The request is tauri-apps/tauri#4818, planned for v3. Microsoft's `winapp` CLI has an official Tauri guide (2026-10-14): `winapp init`, then `winapp pack`, then upload the unsigned package and the Store signs it (https://learn.microsoft.com/windows/apps/dev-tools/winapp-cli/guides/tauri).
- **A Store install avoids SmartScreen** for both MSIX and MSI/EXE ("No SmartScreen prompts during Store install (UAC may still appear)"; code-signing-options page).
- **Web page → Store install:** the badge generator at https://apps.microsoft.com/badge with **Launch mode = Direct** serves Microsoft's small signed "Store Web Installer" EXE. It installs and launches the app without opening the Store, and works for free MSIX *and* Win32 Store apps (https://learn.microsoft.com/windows/apps/distribute-through-store/how-to-use-store-web-installer-for-distribution, updated 2026-09-15). `ms-windows-store://pdp/?ProductId=<id>` opens the Store app directly. Flow: web page → click → run a small Microsoft-signed EXE → app installed and launched, about as clean as Mullvad's.

## 4. WinGet

Not useful for this audience: it is command-line (manifests are PR-reviewed with fixed URLs and SHA-256 hashes, https://learn.microsoft.com/windows/package-manager/package/repository). A cheap extra for technical users later.

## 5. Updates without phone-home

- **MSIX from the Store:** Windows and the Store app check for updates every 24 hours and install them. The app itself makes no network call, so this is the OS, not the app, and it fits a "no automatic network calls by the app" rule. Disclose it honestly, for example: "Updates are delivered by Microsoft Store if installed from the Store."
- **MSI/EXE in the Store and direct download:** the app would have to self-update, which breaks the rule. The alternatives are a manual "check for updates" action, or users re-downloading.

## 6. Recommendation

Ranked by end-user friction, then by developer cost and effort.

1. **Microsoft Store, MSIX (primary).**
   - Users: badge (Direct) → tiny Microsoft EXE → installed and launched. No SmartScreen, no SAC or "Store-only" problems for the app itself, and automatic updates with no phone-home.
   - Cost: €0.
   - Effort: medium. Build an MSIX pipeline with `winapp` CLI or makeappx. Switch autostart to StartupTask. Declare the microphone capability. Test hotkeys, UI Automation, loopback and helper launch while packaged. Consider bundling `llama-server` in the package. Justify `runFullTrust` in certification.
2. **Microsoft Store, existing NSIS as-is, signed with SignPath Foundation (free) or Certum OSS (€49/yr).**
   - Users: same badge flow and no SmartScreen.
   - Downsides: no Store-managed updates; users see "SignPath Foundation" as the publisher if you use SignPath; every PE file must be signed.
   - Effort: low to medium. Mainly a signing pipeline plus the `/S` silent switch.
3. **Signed direct download from GitHub Releases or a website (Certum €49 or SignPath).** Keep this as the fallback for machines without the Store. Users will see "unrecognized app – publisher: <name>" until reputation builds, which a small audience may never reach.
4. **Unsigned direct download (current state).** "Windows protected your PC" plus Run anyway. It is blocked outright under SAC or the Store-only setting. Not acceptable for non-technical friends.
5. **WinGet:** optional extra only. **Not available or not worth it:** Azure Artifact Signing (no EU individuals); EV (no SmartScreen benefit).

**Suggested plan:** Store MSIX under a free individual account, a Direct-mode badge on the project page, and a Certum- or SignPath-signed NSIS on GitHub Releases as the fallback. Prefer bundling `llama-server` in the MSIX; otherwise accept a SAC risk on machines that have SAC on.
