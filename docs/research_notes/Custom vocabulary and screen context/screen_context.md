# Screen / app context capture for dictation vocabulary (Windows 11 first, macOS/Linux second)

Scope: how a Tauri 2 (Rust) push-to-talk dictation app can read the text the user is looking at or typing into, at hotkey-press time (~50-150 ms budget, no focus stealing, no clipboard), fully locally, and turn it into a short vocabulary for ASR biasing / LLM correction.

Research note: ~25 searches/fetches (Dec 2026). Some primary pages failed to load (Chromium accessibility overview.md returned 503; the Microsoft Learn Recall privacy page returned 404). Where I relied on search-engine summaries rather than a fetched page, I say so. No benchmark numbers were found for several latency questions; these are listed as gaps rather than guessed.

---

## 1. Windows UI Automation (UIA): focused element, TextPattern/ValuePattern, Chromium/Electron/Office/terminals, pitfalls, Rust crates

### Takeaway

UIA is the primary and cheapest route on Windows: `IUIAutomation::GetFocusedElement` plus TextPattern (document/visible ranges, selection) or ValuePattern gives the focused field's text without screenshots, focus changes or clipboard use. It is exactly what Wispr Flow does on Windows, where it "requires no extra permission". Chromium (Chrome/Edge 138+) now exposes native UIA by default. The main risks are cross-process hangs (default timeouts are 2 s for connection and 20 s for transactions, far over a 150 ms budget), Chromium/Electron building its accessibility tree lazily (the first query can be slow or empty, and turning accessibility on has a performance cost), and editors like VS Code/Monaco that expose only a paged slice of the buffer.

### Cited Findings

**Core API**

- `IUIAutomation::GetFocusedElement` "retrieves the UI Automation element that has the input focus" — [Microsoft Learn: GetFocusedElement](https://learn.microsoft.com/en-us/windows/desktop/api/UIAutomationClient/nf-uiautomationclient-iuiautomation-getfocusedelement)
- The TextPattern models a text container's contents as a text stream. Ranges come from the pattern (document range, selection, visible ranges), and text is read with `GetText(maxLength)`. `GetText(-1)` returns all characters but can be inefficient, so a bounded maxLength should be passed — [Microsoft Learn: IUIAutomationTextPattern](https://learn.microsoft.com/en-us/windows/desktop/api/UIAutomationClient/nn-uiautomationclient-iuiautomationtextpattern); [.NET TextPatternRange.GetText](https://learn.microsoft.com/en-us/dotnet/api/system.windows.automation.text.textpatternrange.gettext) (via search summary)
- An archived Microsoft UIA team blog post is titled "How come I can't find a Text pattern for Notepad, when Inspect tells me it's there?" (I did not fetch the body) — [MS archive blog](https://learn.microsoft.com/de-de/archive/blogs/winuiautomation/how-come-i-cant-find-a-text-pattern-for-notepad-when-inspect-tells-me-its-there)

**Timeouts, hangs, threading (main performance pitfall)**

- `IUIAutomation2::ConnectionTimeout` is how long the client waits for a provider to answer a request for an element. The default is 2 seconds — [Microsoft Learn: get_ConnectionTimeout](https://msdn.microsoft.com/en-us/windows/desktop/hh437200)
- `TransactionTimeout` is the wait for provider responses to information requests. The default is 20 seconds, because "some operations require the provider to process hundreds of elements" — [Microsoft Learn: get_TransactionTimeout](https://msdn.microsoft.com/en-us/library/windows/apps/hh437206.aspx)
- Calls that exceed the timeout return `UIA_E_TIMEOUT`. `IUIAutomation6::ConnectionRecoveryBehavior` (default Disabled) controls whether the client adjusts timeouts when a provider stops responding — [Microsoft Learn: IUIAutomation6](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nn-uiautomationclient-iuiautomation6); [ConnectionRecoveryBehaviorOptions](https://docs.microsoft.com/en-us/windows/win32/api/uiautomationclient/ne-uiautomationclient-connectionrecoverybehavioroptions)
- Microsoft advises that a client which interacts with all elements on the desktop, including its own UI, should make all UIA calls on a separate thread — [UI Automation Threading Issues](https://msdn.microsoft.com/en-gb/library/ms788709.aspx)

**Chromium (Chrome / Edge)**

- From Chrome 138, Chromium-based browsers on Windows enable native UIA support by default (post dated 14 Aug 2025). Before that, UIA clients went through a Windows emulation layer that translated Chromium's MSAA data into UIA, which "added latency, reduced reliability, and introduced compatibility issues". The post gives no benchmark numbers. The enterprise policy `UiAutomationProviderEnabled` can revert to the old mode and is supported through Chrome 146. MSAA/IAccessible2 clients still connect directly — [Chrome for Developers: Native UI Automation for Windows in Chromium](https://developer.chrome.com/blog/windows-uia-support-update?hl=en)
- The rollout began as a gradual stable release around Chrome 126. The older Chromium doc still describes `--enable-features=UiaProvider` (probably outdated) — [Chrome blog: Introducing UIA support on Windows](https://developer.chrome.com/blog/windows-uia-support); [Chromium docs: UI Automation](https://chromium.googlesource.com/chromium/src/+/HEAD/docs/accessibility/browser/uiautomation.md) (via search summary)
- The browser process sends AXMode flags to each renderer, telling it how much accessibility data to produce. `--force-renderer-accessibility[=basic|form-controls|complete]` forces it on. Without that flag, the mode can change at runtime — [Chromium accessibility overview](https://chromium.googlesource.com/chromium/src/+/HEAD/docs/accessibility/overview.md); [browser_accessibility_state_impl.cc](https://chromium.googlesource.com/chromium/src/+/HEAD/content/browser/accessibility/browser_accessibility_state_impl.cc) (via search summaries; the page itself returned 503)
- A Google document on accessibility-related performance warns that turning on accessibility support can cause "performance degradation and in some cases, crashes or lockups in Chromium, which includes Chrome, Edge and Electron applications" — [Google doc (via search summary)](https://docs.google.com/document/d/1jN4itpCe_bDXF0BhFaYwv4xVLsCWkL9eULdzjmLzkuk/export?format=pdf)

**Electron (VS Code, Slack, Discord, etc.)**

- Electron apps can expose Chromium's accessibility tree via `app.setAccessibilitySupportEnabled(enabled)`. The user's system assistive technology takes priority over this setting — [Electron accessibility docs](https://electronjs.org/docs/latest/tutorial/accessibility)
- On macOS, third-party AT can turn on an Electron app's accessibility by setting `AXManualAccessibility` on the app's AX element. Chromium browsers respond to `AXEnhancedUserInterface` instead — [Electron accessibility docs](https://www.electronjs.org/docs/tutorial/accessibility); [Apple dev forum thread](https://developer.apple.com/forums/thread/659755)
- VS Code has an open request to support `--force-renderer-accessibility` — [vscode#84833](https://github.com/microsoft/vscode/issues/84833)

**VS Code / Monaco specifically**

- Monaco supports screen readers "using a strategy based on paging the text". `editor.accessibilitySupport` is on/off/auto — [Monaco Accessibility Guide](https://github.com/Microsoft/monaco-editor/wiki/Monaco-Editor-Accessibility-Guide); [VS Code accessibility docs](https://code.visualstudio.com/docs/configure/accessibility/accessibility)
- Monaco's input element (class `inputarea`) has zero width and height — [Mozilla bug 1694716](https://bugzilla.mozilla.org/show_bug.cgi?id=1694716)
- An NVDA forum discussion (not official documentation) says Monaco exposes only a limited number of lines, roughly 500 — [NVDA discussion #15995](https://github.com/nvaccess/nvda/discussions/15995)

**What a shipping product does on Windows**

- Wispr Flow's Context Awareness on Windows "requires no extra permission" (Mac needs Accessibility permission). It reads the text in the field before and after the cursor, the selected text (plus surrounding text "when Flow can confidently locate a highlight"), on-screen names, conversation text and participants, and variable and file names in coding apps. On Windows, "textbox context is unavailable in Google Docs" — [Wispr Flow docs: Context Awareness](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)

**Rust crates**

- `uiautomation` crate v0.25.3 (x86_64-pc-windows-msvc) re-exports `UIAutomation`, `UIElement`, `UIMatcher`, `UITreeWalker`. It has modules actions, clipboards, controls, core, dialogs, errors, events, filters, inputs, patterns, processes, screenshots, types, variants — [docs.rs uiautomation](https://docs.rs/uiautomation/latest/uiautomation/)
- The `windows` crate (windows-rs) exposes the raw COM interfaces, such as `IUIAutomationTextPattern` — [windows-docs-rs](https://microsoft.github.io/windows-docs-rs/doc/windows/Win32/UI/Accessibility/trait.IUIAutomationTextPattern_Impl.html)
- The `win-wrap` crate (0.3.4) wraps the UIA text pattern, including `get_visible_ranges` — [docs.rs win-wrap text.rs](https://docs.rs/win-wrap/0.3.4/src/win_wrap/uia/pattern/text.rs.html)

### Inferences

- Recommended Windows flow at hotkey-down. Run it on a dedicated MTA COM worker thread that is initialized once, with the `IUIAutomation` object created once:
  1. Get `GetForegroundWindow`, the process exe name and the window title (pure Win32, under 1 ms).
  2. `GetFocusedElement`, then check `IsPassword` and exit early if it is set.
  3. Try TextPattern: selection, `DocumentRange` bounded with `GetText(N)`, or the caret-adjacent window via `GetSelection` plus `ExpandToEnclosingUnit` / `MoveEndpointByUnit`. Fall back to ValuePattern, then to `Name`.
  4. Optionally, for vocabulary, `GetVisibleRanges` and a bounded `FindAll` over the foreground window, fetching only Name and Value through a CacheRequest.
     Wrap the whole capture in a hard deadline (for example 120 ms) and abandon late results without blocking. Set `ConnectionTimeout`/`TransactionTimeout` low (a few hundred ms) through `IUIAutomation2`. This mirrors FluidVoice's 300 ms discard rule (section 2). These numbers are my own design suggestions; I found no published latency benchmarks.
- Because the hotkey only starts recording, context capture can run in parallel with speech. The result is needed only when ASR or the LLM pass begins, which effectively gives the whole utterance duration as budget for slow apps. FluidVoice does exactly this.
- Querying a Chromium or Electron app via UIA probably makes it turn on renderer accessibility. The first query may return a sparse tree, and the app pays an ongoing cost while accessibility stays on. This is inferred from the AXMode design and the Google degradation doc. It is unverified for the exact Windows trigger heuristics, so test it.
- The expected reliability tiers below are inferred. Only Chrome 138+ native UIA and Wispr's Google Docs exception are confirmed above.
  - **High:** Notepad (Win32/RichEdit), Word/Outlook (Office exposes rich UIA), Chrome/Edge text inputs and contenteditable.
  - **Medium:** Electron chat apps (Slack, Discord, Teams 2.x on WebView2), where focused-field text is likely available but window-wide text may be large or lazily built.
  - **Low or partial:** VS Code editor (paged Monaco textarea; window title and open-file names are a cheap, robust substitute), canvas-rendered apps such as Google Docs (confirmed unavailable to Wispr on Windows), Java apps (need the Java Access Bridge; not researched), and games or GPU-drawn UIs.
  - **Terminals:** Windows Terminal and conhost expose a UIA TextPattern for screen readers (from my background knowledge; not re-verified in this session).
- MSAA/IAccessible2 is only a fallback. Chromium still serves IA2 directly, but UIA now covers the main targets.

### Gaps

- No published millisecond figures for `GetFocusedElement` + TextPattern `GetText` per app. Measure on the target machine.
- The exact Chromium heuristic on Windows for when a UIA client turns on renderer accessibility (and whether it auto-disables later) could not be confirmed, because the overview doc returned 503.
- Office (Word/Outlook) UIA TextPattern behavior, Java Access Bridge, Windows Terminal TextPattern and Teams/WebView2 were not verified with primary sources in this session.
- The `uiautomation` crate's pattern types (`UITextPattern`, `UIValuePattern`), its CacheRequest support and its timeout settings were not visible on the docs.rs landing page. Check the source.

---

## 2. OCR route on Windows (and how competitor apps choose OCR vs accessibility)

### Takeaway

OCR is the universal fallback for apps whose accessibility tree is empty (canvas UIs, games, some Electron surfaces). It is heavier and slower than UIA and may surface text the user didn't intend to share.

- **Windows.Media.Ocr:** built in, uses installed Windows language packs (Spanish included when the pack is installed), and needs no NPU.
- **Windows AI TextRecognizer (Windows App SDK):** runs only on NPU devices (Copilot+ PCs), so it is unavailable on an RTX 5070 laptop without an NPU.
- **Capture:** Windows.Graphics.Capture or PrintWindow.

Competitors split by platform: VoiceInk (macOS) uses window screenshot plus on-device Vision OCR. Wispr Flow uses accessibility text by default, with an off-by-default screenshot option. FluidVoice (OSS, macOS) uses accessibility first with window-only OCR as a fallback.

### Cited Findings

**Windows.Media.Ocr (legacy, built in)**

- `OcrEngine` (Windows 10 10240+): `RecognizeAsync(SoftwareBitmap)` returns an `OcrResult` with lines, words and word bounding boxes. Other members are `TryCreateFromLanguage`, `TryCreateFromUserProfileLanguages`, `AvailableRecognizerLanguages` ("all available OCR languages on the device") and `MaxImageDimension` — [Microsoft Learn: OcrEngine](https://learn.microsoft.com/uwp/api/windows.media.ocr.ocrengine)
- Recognizer languages come from the Windows OCR language packs installed on the machine (Windows capability `Language.OCR*`). There is no bundled model. A 2016 post put the language count at 25 — [Windows blog 2016: OCR for Windows 10](https://blogs.windows.com/windowsdeveloper/2016/02/08/optical-character-recognition-ocr-for-windows-10/); [IronOCR comparison (vendor, biased)](https://ironsoftware.com/csharp/ocr/blog/compare-to-other-components/compare-windows-media-ocr-vs-ironocr/) (via search summary)
- Conflict: a search summary claimed that Windows.Media.Ocr APIs "are only supported for desktop apps with package identity". The official OcrEngine reference page I fetched has no such restriction. Unpackaged tools such as the Python `winocr` package call it from ordinary processes — [OcrEngine page](https://learn.microsoft.com/uwp/api/windows.media.ocr.ocrengine); [winocr on PyPI](https://pypi.org/project/winocr/0.0.10). Treat the identity requirement as unconfirmed.

**Windows AI text recognition (new)**

- The Windows App SDK text recognition APIs (`Microsoft.Windows.AI.Imaging.TextRecognizer`, `ImageBuffer.CreateForSoftwareBitmap`, `RecognizeTextFromImage`) "run exclusively on devices with a neural processing unit (NPU), making them faster and more accurate than the legacy Windows.Media.Ocr.OcrEngine APIs". `EnsureReadyAsync` may need to install the model. Word-level `MatchConfidence` and polygon bounds are provided. The doc gives no latency numbers — [Microsoft Learn: Text recognition (updated 2026-10-01)](https://learn.microsoft.com/windows/ai/apis/text-recognition)

**Screen capture**

- `GraphicsCaptureSession.IsBorderRequired` controls the yellow capture border (Windows 10 20348+). If any other app requests the border for the same window, it is still shown — [Microsoft Learn: IsBorderRequired](https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.graphicscapturesession.isborderrequired)
- WebRTC's WGC capture code is designed so that GetFrame() delivers a valid frame with a maximum latency of 200 ms. The design is heuristic, based on manual testing — [webrtc wgc_capture_session.cc](https://webrtc.googlesource.com/src/+/main/modules/desktop_capture/win/wgc_capture_session.cc) (via search summary)
- A forum post claims that WGC session initialization costs about 100 ms (anecdotal) — [handmade.network wcap thread](https://handmade.network/forums/t/8701-wcap/2) (via search summary)
- PrintWindow asks the owning application to render into a DC, so it is synchronous and depends on the target app's responsiveness — (via search summary; no primary doc fetched)
- The Rust `xcap` crate implements WGC window capture — [xcap wgc.rs](https://docs.rs/crate/xcap/0.9.8/source/src/windows/wgc.rs)

**GPU/CPU OCR alternatives**

- RapidOCR packages PP-OCR models for ONNX Runtime — [RapidOCR GitHub](https://github.com/RapidAI/RapidOCR)
- One Chinese-language benchmark lists about 0.23 s detection and about 0.68 s recognition per image for ch_PP-OCRv4 with rapidocr_onnxruntime. Hardware and image size are unknown, and identical timings across backends look suspicious — [juejin.cn](https://juejin.cn/post/7358337136024387635) (via search summary)
- PP-OCRv5's larger dictionary makes it slower than v4 — [PaddleOCR PP-OCRv5 docs](https://www.paddleocr.ai/v3.7.0/en/version3.x/algorithm/PP-OCRv5/PP-OCRv5.html) (via search summary)

**Competitors**

- **VoiceInk (macOS, open source):** "Screen Context" needs Screen Recording permission. "Selected Text" needs Accessibility, and "Clipboard Context" is also offered. Context is used only with AI Enhancement, and only text is shared, "never a screenshot" — [VoiceInk docs: context awareness](https://tryvoiceink.com/docs/context-awareness). Per a search summary of VoiceInk's other doc page, it takes a single still of the active window and runs OCR on-device with Apple's Vision framework — [VoiceInk docs: contextual awareness](https://tryvoiceink.com/docs/contextual-awareness)
- **Wispr Flow:** accessibility/text by default. Screenshots need a separate screen-capture option that is off by default. When it is on, "Flow takes and sends a screenshot during dictation to read names" (cloud product) — [Wispr Flow docs](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)
- **FluidVoice (OSS, macOS):** the design is worth copying.
  - **Timing:** capture starts when dictation starts.
  - **Accessibility first:** it walks the target window's visible Accessibility elements, skips secure or non-text elements, prefers the visible range of text fields, removes duplicate lines and caps the output.
  - **OCR fallback:** "window-only OCR" runs only when the accessibility tree exposes too few words. It uses strict process and window-bounds matching and "fails closed".
  - **Deadline:** a 300 ms wait limit at handoff, after which late context is discarded.
  - **Validation:** context is accepted only if the target process, field and window still match at stop.
  - **Privacy:** off by default.
    — [FluidVoice docs via Greptile](https://www.greptile.com/grepository/altic-dev/fluidvoice/docs/dictation-screen-context)
- Aqua Voice: no information found.

### Inferences

- For this project (RTX 5070 laptop, no NPU assumed), use UIA as the primary path. Use Windows.Media.Ocr on a WGC- or PrintWindow-captured foreground window only as a fallback when UIA yields fewer than about 20 words. Run it asynchronously in parallel with recording, so OCR latency hides behind speech duration. RapidOCR on CUDA/DirectML would add GPU contention with the ASR model and a large dependency for marginal benefit.
- Windows.Media.Ocr is CPU-based. Its typical latency on a full-HD window is likely in the low hundreds of ms, but I found no published figure. This is unverified and must be measured.
- WGC's capture border can flash, and the first frame cost (about 100 ms anecdotal) argues for PrintWindow with PW_RENDERFULLCONTENT or a DXGI duplication crop for one-shot grabs. Measure both.
- OCR output is noisy (UI chrome, menus). Filter it more aggressively than UIA text, for example with a minimum per-word confidence where the API provides one.

### Gaps

- No primary benchmark for Windows.Media.Ocr latency or accuracy (English/Spanish). No PrintWindow vs WGC single-frame benchmark.
- How Aqua Voice captures context: not found.
- Whether the Windows AI TextRecognizer ever works without an NPU: the doc says NPU only, and I found nothing contrary.

---

## 3. macOS (AXUIElement, ScreenCaptureKit + Vision) and Linux (AT-SPI2); permissions

### Takeaway

- **macOS:** the same accessibility-first approach works via AXUIElement. It needs the Accessibility (TCC) permission; OCR additionally needs Screen Recording. Chromium and Electron apps must be poked to build their AX tree (`AXEnhancedUserInterface` for Chrome, `AXManualAccessibility` for Electron).
- **Linux:** AT-SPI2 over D-Bus is the analogue, but the Wayland and GTK4 accessibility stack is in flux (Newton/AccessKit), and Chromium/VS Code editor support on Linux is described as work in progress. Treat Linux as best-effort.

### Cited Findings

- Mac apps need the Accessibility permission to read field text (Wispr, VoiceInk "Selected Text", FluidVoice). Screen Recording is needed for OCR (VoiceInk "Screen Context", FluidVoice fallback) — [Wispr docs](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness); [VoiceInk docs](https://tryvoiceink.com/docs/context-awareness); [FluidVoice docs](https://www.greptile.com/grepository/altic-dev/fluidvoice/docs/dictation-screen-context)
- On macOS, Chromium turns accessibility on or off depending on whether a client such as VoiceOver has set `AXEnhancedUserInterface` on the main window. Electron listens for `AXManualAccessibility`, which third-party AT can set programmatically — [Chromium accessibility design doc](https://chromium.org/developers/design-documents/accessibility); [Electron accessibility docs](https://www.electronjs.org/docs/tutorial/accessibility); [Apple dev forum](https://developer.apple.com/forums/thread/659755)
- On macOS, custom or web-based password fields may be read as normal text if they are not marked secure — [Wispr docs](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)
- VS Code has limited screen reader support with VoiceOver. On Linux, editor screen reader support is "work in progress because the accessibility implementation for Chrome on Linux is work in progress" — [VS Code accessibility docs](https://code.visualstudio.com/docs/configure/accessibility/accessibility)
- GTK4 dropped ATK and talks to AT-SPI directly. GTK 4.14 added `GtkAccessibleText` for complex text widgets — [GTK blog: Accessibility in GTK 4](https://blog.gtk.org/2020/10/21/accessibility-in-gtk-4/); [GTK 4.14 a11y improvements](https://blog.gtk.org/2024/03/08/accessibility-improvements-in-gtk-4-14/)
- GNOME's Newton project (Wayland-native accessibility) reports Orca as "basically usable on Wayland with some real GTK 4 apps". It deliberately exposes the interface via D-Bus so it can be withheld from sandboxed apps — [GNOME a11y blog: Newton update](https://blogs.gnome.org/a11y/?author=460); [LWN](https://lwn.net/Articles/1025127)
- Qt exposes AT-SPI2 through the qt-atspi bridge integrated in Qt5 — [KDE community: qt-atspi](https://community.kde.org/Accessibility/qt-atspi)

### Inferences

- **macOS implementation (background knowledge, standard API names; not re-verified here):**
  - Check trust with `AXIsProcessTrustedWithOptions` (it shows the prompt).
  - Read `kAXFocusedUIElementAttribute` from the system-wide element, then `kAXValueAttribute`, `kAXSelectedTextAttribute` and `kAXSelectedTextRangeAttribute` (with the parameterized `kAXStringForRangeParameterizedAttribute` for caret-adjacent text). `AXVisibleCharacterRange` gives the visible text.
  - Fall back to ScreenCaptureKit (`SCScreenshotManager`, macOS 14+) and `VNRecognizeTextRequest` OCR.
  - Tauri would call these through `objc2`/`accessibility-sys`-style crates.
- **Linux:** use the `atspi` Rust crate (zbus based) to find the focused accessible with the Text interface. X11 is fine. Under Wayland, getting window titles or screenshots needs portals (xdg-desktop-portal Screenshot with a user prompt), so OCR is impractical at hotkey speed.

### Gaps

- No primary-source latency numbers for AX queries or Vision OCR on macOS were collected.
- Linux AT-SPI2 Text-interface reliability for Chromium/Electron under Wayland was not verified.

---

## 4. Privacy and security

### Takeaway

Use these defaults:

- Opt-in with clear consent.
- Never read password or sensitive fields: UIA `IsPassword` on Windows, secure text fields and roles on macOS.
- Skip banking and password-manager apps and browser private windows.
- Keep only an app/site exclusion list the user can edit.
- Hold text in memory only for the duration of one dictation, never log it, and keep only derived terms if anything.

Recall's design (app/website filters, private-browsing exclusion, a sensitive-information filter) is the reference model. Even Microsoft's filter is imperfect, so exclusion-by-default matters more than content detection.

### Cited Findings

- **Wispr Flow controls:**
  - Excludes standard password fields (Mac and Windows), "sensitive and numeric-only fields, and browser URL bars".
  - Filters placeholder and hint text.
  - Skips context reading "in banking and financial apps and inside Wispr Flow".
  - Clears captured text "when a dictation ends", although screenshots and extracted words can remain in local history.
  - Window titles never appear in diagnostic reports. Enterprises can lock the feature off.
  - It still sends app identity and website domain even when the feature is off.
    — [Wispr Flow docs](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)
- **FluidVoice:**
  - Off by default and never requests permissions automatically.
  - "Secure event input, password managers, secure text fields, and protected Accessibility roles produce no context."
  - Captured text is transient and is not logged or retained.
  - Context reaches only the private AI path.
    — [FluidVoice docs](https://www.greptile.com/grepository/altic-dev/fluidvoice/docs/dictation-screen-context)
- **Recall:**
  - Users can filter apps and websites. Some apps are filtered automatically.
  - Website filtering works in Edge, Firefox, Opera and Chrome. For other Chromium 124+ browsers, only private browsing is filtered.
  - Private browsing activity is not saved in supported browsers.
  - A whole browser can be excluded as an app.
  - The sensitive-information filter (passwords, national IDs, credit cards) is on by default. When it detects such content, no snapshot is saved.
  - Recall is removed by default on commercially managed devices, and admins can plug in DLP.
    — [Microsoft Support: Filtering apps, websites, and sensitive information in Recall](https://support.microsoft.com/en-us/windows/filtering-apps-websites-and-sensitive-information-in-recall-a4c28bee-e200-4a4a-b60d-c0522b404a5b); [Microsoft Support: Privacy and control over your Recall experience](https://support.microsoft.com/windows/privacy-and-control-over-your-recall-experience-d404f672-7647-41e5-886c-a3c59680af15); [Learn: Manage Recall](https://learn.microsoft.com/en-us/windows/client-management/manage-recall)
- Tom's Hardware found that Recall still captured credit card and SSN numbers with the sensitive-information filter on: it is "pretty much impossible" to catch every case — [Tom's Hardware](https://www.tomshardware.com/uk/software/windows/microsoft-recall-screenshots-credit-cards-and-social-security-numbers-even-with-the-sensitive-information-filter-enabled)
- Wispr recommends turning context off in legal, healthcare and regulated environments — [Wispr docs](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)

### Inferences

- **Windows implementation checklist:**
  - Check `UIA_IsPasswordPropertyId` on the focused element.
  - Skip windows with `WDA_EXCLUDEFROMCAPTURE` display affinity for OCR (apps that protect content). `GetWindowDisplayAffinity` is a cheap check.
  - Default exclusions by exe name: password managers such as 1Password, Bitwarden and KeePass; banking apps; and our own app.
  - Detect private windows: InPrivate/Incognito window titles are a heuristic, and the UIA tree of the browser frame can help.
  - Run regexes that drop credit-card-like digit runs (Luhn check), IBANs and long numeric tokens before term extraction.
  - Zeroize buffers after extraction, never write raw context to logs or history, and show a visible per-dictation indicator ("context used: 37 terms from Slack").
- Keeping only extracted terms, not raw text, minimizes exposure. If an LLM correction pass needs raw surrounding text, cap it (for example 1-2 KB around the caret) and keep it local.

### Gaps

- The Learn page for Recall's developer-facing privacy design (for example, how apps opt out) returned 404, so app-side opt-out mechanisms were not confirmed.

---

## 5. Turning context into a short vocabulary (candidate term extraction, ranking, capping, EN+ES, code identifiers)

### Takeaway

Use a cheap, deterministic pipeline that runs in under 5 ms on a few KB of text:

1. **Tokenize**, keeping identifiers intact.
2. **Extract candidates:** capitalized and proper-noun-like tokens, acronyms, camelCase/snake_case identifiers (also split into their spoken parts), emails, URLs and domains, and words absent from a general EN+ES frequency list.
3. **Score** with a YAKE-like local score combined with corpus rarity (TF-IDF against a general corpus), plus boosts for proximity to the caret, the focused field and the window title.
4. **Cap** at roughly 50-100 terms.

The ASR biasing literature consistently shows that recognition degrades as the bias list grows with distractors, so a short, high-precision list beats a long one.

### Cited Findings

- YAKE! (Campos et al.) is unsupervised and single-document. It "does not rely on dictionaries nor thesauri, neither is trained against any corpora", and uses local features such as casing, position, term frequency and relatedness to context. It is language-independent (25+ languages), with an open-source Python package. The journal version reports outperforming ten unsupervised methods and the supervised KEA on 20 datasets — [YAKE GitHub](https://github.com/LIAAD/yake); [Information Sciences 2020 via PapersWithCode](https://paperswithcode.com/paper/yake-keyword-extraction-from-single-documents); [INESC TEC](https://www.inesctec.pt/en/technologies/yake)
- **Bias list size vs accuracy:**
  - BR-ASR reports that conventional approaches "degrade linearly beyond 10k entries". Its retrieval method limits degradation to 0.3/2.9% absolute WER/B-WER when scaling to 200k — [BR-ASR arXiv 2505.19179](https://arxiv.org/pdf/2505.19179)
  - Context-phrase filtering "effectively eliminate[s] the WER degradation when using a larger biasing list" — [arXiv 2305.12493](https://arxiv.org/html/2305.12493v5)
  - A neural filter keeps fewer than 1% of phrases with 2000 distractors, improving test-clean WER from 2.7% to 2.1% — [arXiv 2510.23849](https://arxiv.org/html/2510.23849v1)
  - In LLM-based contextual ASR, WER and B-WER rise slightly as the list grows but still beat no-bias at 2000 entries — [arXiv 2411.06437](https://arxiv.org/pdf/2411.06437)
  - Lightweight prompt biasing is evaluated with about 50 vs about 1800 distractors — [arXiv 2506.06252](https://arxiv.org/pdf/2506.06252)
- Wispr Flow uses context specifically for "on-screen names... to recognize proper nouns and preserve capitalization" and for "coding variable and file names". It reuses Slack context and coding-app file names across later dictations in those apps — [Wispr docs](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)

### Inferences

**Candidate rules (EN+ES):**

- Tokenize with Unicode word boundaries, keeping `[_\-.@/]`-joined tokens.
- Keep tokens of 3 characters or more (2 for all-caps acronyms).
- Drop stopwords from both EN and ES lists, and drop pure numbers.
- **Proper-noun signal:** capitalized words that are not sentence-initial, or that are capitalized at least 2 times. Spanish lowercases weekdays, months and nationalities, which lowers the false-positive rate.
- **Rarity:** score with -log frequency from a combined EN+ES wordlist (for example `wordfreq`-style top-100k lists). Words outside both lists are strong candidates: names, brands, jargon, typos.
- **Accents:** keep accented forms (José, Nuñez) as-is, but deduplicate case- and diacritic-insensitively.
- **Identifiers:** emit both the raw identifier (`getUserById`, `max_tokens`) and its spoken split ("get user by id", "max tokens"). LLM correction can then map spoken form to raw form. For acronyms, keep the raw form (API, SQL) plus a letter-spelled hint if the ASR supports phrase hints.
- **Emails/URLs:** keep the domain and local-part words (`acme.io` gives "Acme"). Dropping full URLs reduces noise and privacy exposure.

**Ranking:** combine the following.

- Rarity.
- Source weight: focused field 3x, selection 3x, window title 2x, other visible text 1x, OCR 0.5x.
- Distance from the caret.
- YAKE score for multi-word phrases (2-3 grams such as "Q3 roadmap" or "Banco Santander").
- A user-dictionary boost.

**Cap:** about 50 terms for prompt-style biasing (a Whisper initial prompt is limited to about 224 tokens; that is from background knowledge, so verify in the ASR-specific notes), and 100-200 only if the engine uses a filtering or trie-based biasing mechanism. Persist a small per-app MRU of accepted terms, as Wispr does for Slack and coding apps, but only terms, never raw text.

**Implementation:** a Rust port is trivial for the regex and frequency parts. YAKE has non-Python ports (I have not verified a maintained Rust crate; a `yake-rust` crate may exist). A simplified YAKE (casing + position + frequency + context diversity) is about 200 lines.

### Gaps

- I found no paper that evaluates screen-context-derived vocabularies specifically for dictation (as opposed to generic contextual biasing on LibriSpeech-like data).
- No verified open-source implementation of camelCase spoken-form expansion in a dictation tool was found in this session.
- Not checked: existence and quality of a maintained Rust YAKE or RAKE crate, and EN+ES frequency list licensing.
