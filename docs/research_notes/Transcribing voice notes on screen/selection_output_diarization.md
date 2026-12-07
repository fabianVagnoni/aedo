# Selecting an on-screen media item, presenting its transcript, and local speaker diarization (Windows 11, Tauri 2 + Rust, fully local)

Scope: how the user points at a voice note or media file, where the transcript appears, and whether and how to diarize multi-speaker audio locally. The baseline is Parakeet TDT 0.6B v3 on an RTX 5070 laptop GPU, English and Spanish, a tray panel UI, and existing Windows UI Automation (UIA) use. Research date: 2026-12-07.

Note on evidence: lines under "Cited Findings" come from pages fetched or search results seen in this session. Lines under "Inferences" are the researcher's reasoning or general platform knowledge that was **not** re-verified this session, and are labelled as such.

---

## 1. Selection mechanisms on Windows: which ones actually give an audio file path or bytes?

### Takeaway

Only file-based channels return real audio: drag-and-drop, Explorer context menu, Share target, Open with / CLI argument, Explorer selection plus hotkey, and a clipboard holding files. Each gives a path or a StorageFile. "Hover plus hotkey" over a WhatsApp Desktop voice note can only identify the item through UIA, because WhatsApp Desktop is now a WebView2/Chromium app and the audio lives in its private web storage. Getting the bytes needs a second step. Either the user saves or downloads the note (WhatsApp offers Download / Save As, saving `.opus`), or the app captures the audio while it plays. The cheapest robust design is drag-and-drop onto the tray panel or a floating drop target, plus an Explorer-selection hotkey and a "watch Downloads for a new .opus/.ogg" shortcut. Share target and the Windows 11 top-level context menu need package identity: a signed sparse package, which does not need admin when registered per user.

### Cited Findings

**Tauri drag-and-drop (no identity, no admin)**

- In Tauri 2 the file-drop listener is `onDragDropEvent` (it replaced Tauri 1's `onFileDropEvent`), and `dragDropEnabled` is on by default. The payload `type` is `enter` / `over` / `drop` / `leave`, and absolute filesystem paths arrive on `drop` — [react-dropzone Tauri guide](https://react-dropzone.js.org/guide/tauri/); [@tauri-apps/api diff](https://socket.dev/npm/package/@tauri-apps/api/diff/2.0.0-beta.7)
- In Tauri 2.6.2 source, `enter` and `drop` carry `paths` and `over` carries none — [tauri 2.6.2 source](https://docs.rs/crate/tauri/2.6.2/source/src/manager/window.rs). Paths are sent on enter and again on drop by design, so hover does not allocate repeatedly — [tauri issue 9823](https://redirect.github.com/tauri-apps/tauri/issues/9823)
- Wry 0.52.1 fixed a Windows bug where `DragDropEvent::Drop` paths returned random data, so pin wry at 0.52.1 or later — [wry 0.52.1 release notes](https://v2.tauri.app/fr/release/wry/v0.52.1/)
- Native drop handling stops HTML5 `drop` handlers in the webview from firing. Turning `dragDropEnabled` off lets web-side drop code run, but then absolute paths are lost — [react-dropzone Tauri guide](https://react-dropzone.js.org/guide/tauri/)

**Package identity (prerequisite for Share target, Windows 11 modern context menu, file associations via manifest, toasts with full identity)**

- Packaging with external location (a "sparse" or identity package) gives an unpackaged Win32 app access to toast and push notifications, background tasks, app extensions, **share targets**, **file associations**, startup tasks, privacy consent prompts and Windows AI APIs. No full MSIX conversion is needed — [MS Learn: Grant package identity by packaging with external location (2026-10-03)](https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/grant-identity-to-nonpackaged-apps)
- Steps: write an AppxManifest with `uap10:AllowExternalContent=true`, `runFullTrust` + `unvirtualizedResources`, and `TrustLevel="mediumIL"` / `RuntimeBehavior="win32App"`. Then `MakeAppx pack /nv`, sign with SignTool, add an `<msix>` element to the exe's side-by-side manifest (publisher, packageName and applicationId must match), and register with `Add-AppxPackage -Path … -ExternalLocation <installdir>` or `PackageManager.AddPackageByUriAsync` with `ExternalLocationUri` — [same page](https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/grant-identity-to-nonpackaged-apps)
- A **per-user** registration path exists, and `Cert:\CurrentUser\TrustedPeople` is used for dev certificates. Only machine-wide install or `LocalMachine\TrustedPeople` needs elevation. End-user machines need a production certificate (for example Azure Trusted Signing). A self-signed certificate fails with `CERT_E_UNTRUSTEDROOT` unless it is imported into Trusted People — [same page](https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/grant-identity-to-nonpackaged-apps)
- Common failures: `0x80073D54` (the exe manifest does not match the package, so identity is missing at runtime), and identity silently absent when the ExternalLocation path differs from the actual run directory — [same page](https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/grant-identity-to-nonpackaged-apps)

**Share target (receive files from the Windows Share sheet)**

- An unpackaged Win32 app **needs package identity** to register as a Share Target. The options are MSIX (preferred) or a package with external location. The manifest declares `<uap:Extension Category="windows.shareTarget">` with `SupportedFileTypes` and `<uap:DataFormat>StorageItems</uap:DataFormat>` — [MS Learn: Receive content in your app (2026-10-19)](https://learn.microsoft.com/en-us/windows/apps/develop/windows-integration/integrate-sharesheet-receive)
- Activation for desktop apps comes through `AppInstance.GetCurrent().GetActivatedEventArgs()` with `ExtendedActivationKind.ShareTarget`, then `ShareOperation.Data.GetStorageItemsAsync()`. Call `ReportStarted` / `ReportDataRetrieved` / `ReportCompleted` / `ReportError`, and call `ReportStarted()` before any async work or the sheet errors. Declare only the file types you handle, not `SupportsAnyFileType` — [same page](https://learn.microsoft.com/en-us/windows/apps/develop/windows-integration/integrate-sharesheet-receive)
- The sample registers the external-location package on first run and restarts itself so it runs with identity — [same page](https://learn.microsoft.com/en-us/windows/apps/develop/windows-integration/integrate-sharesheet-receive); [PhotoStoreDemo / PackageWithExternalLocation sample](https://github.com/microsoft/AppModelSamples/tree/master/Samples/PackageWithExternalLocation/cppwinrt/PackageWithExternalLocationCppApp)

**Explorer context menu ("Transcribe with …")**

- The Windows 11 top-level menu shows only commands registered through the `windows.fileExplorerContextMenus` manifest extension and implemented with `IExplorerCommand`. Legacy extensions appear only under "Show more options". Unpackaged apps can use this once a sparse package gives them identity — [MS Learn: integrate packaged app with File Explorer](https://learn.microsoft.com/en-my/WINDOWS/APPS/desktop/modernize/integrate-packaged-app-with-file-explorer); [Windows Dev blog 2021: Extending the context menu and share dialog in Windows 11](https://blogs.windows.com/windowsdeveloper/2021/07/19/extending-the-context-menu-and-share-dialog-in-windows-11/)
- Community reports confirm the pattern (IExplorerCommand + sparse manifest + MakeAppx + signing + PackageManager), for example in Mp3tag — [Mp3tag forum](https://community.mp3tag.de/t/context-menu-on-windows-11/54629/7). Others hit problems: the sample showed no entries on 21H2 ([AppModelSamples issue 25](https://github.com/microsoft/AppModelSamples/issues/25)), and the entry appeared only under "Show more options" in the navigation pane ([MS Q&A](https://learn.microsoft.com/en-us/answers/questions/852435/windows-11-context-menu-right-click-in-navigation))

**Hover / UIA inside WebView2 apps (WhatsApp Desktop)**

- Chromium-based browsers enable native UIA by default from Chrome 138 — [Chrome for Developers: Native UI Automation for Windows in Chromium](https://developer.chrome.com/blog/windows-uia-support-update)
- Chromium builds its accessibility tree lazily: the code activates only when assistive technology is attached or accessibility mode is forced — [Chromium accessibility overview](https://chromium.googlesource.com/chromium/src/+/ee57f57504a32463eca94fac09fc4788dacb7bd2/docs/accessibility/overview.md). Chromium apps can hide their UIA tree when the window is not visible, so activate the window before making UIA calls — [Descolada UIAutomation wiki: pitfalls](https://github.com/Descolada/UIAutomation/wiki/08.-Common-pitfalls;-tips-and-tricks)
- WebView2 content is exposed through UIA when accessibility is enabled (forum answer, not authoritative) — [MS Q&A](https://learn.microsoft.com/en-us/answers/a/12751458)
- Screen-reader users report accessibility regressions in the new WhatsApp Desktop — [NVDA users list](https://groups.google.com/a/nvaccess.org/g/nvda-users/c/3j9FnCT2z7I). An NVDA add-on provides voice-message commands such as playback speed — [WhatsApp+ NVDA add-on](https://addons.nvda-project.org/addons/whatsAppPlus.ar.html). A user guide notes the voice-message playback slider does not respond to arrow keys as expected — [WhatsApp for Windows accessibility guide](https://www.mail-archive.com/accessindia@accessindia.org.in/msg149459/WhatsApp_for_Windows_Accessibility_Guide.docx)

**Getting the bytes out of WhatsApp**

- WhatsApp Desktop lets you right-click a voice message and choose **Save As**, or use the message drop-down and choose **Download**. The file is saved as **OPUS** — [Malavida](https://malavida.com/en/faq/how-to-download-and-save-whatsapp-audios); [wikiHow mirror](https://kiwix.lema.org/wikihow_en_maxi_2023-03/Save-an-Audio-Message-from-WhatsApp-to-Your-Desktop-Computer). These are third-party, possibly dated guides, and menu labels vary by version.
- WhatsApp voice notes are `audio/ogg` with the OPUS codec — [Make community thread citing the WhatsApp Cloud API](https://community.make.com/t/how-to-send-an-m4a-audio-file-as-a-whatsapp-voice-message-using-green-api/111462)

### Inferences

- **Feasibility matrix** (researcher synthesis; "verified" means sourced above):
  | Mechanism | Yields audio? | Identity/admin | Effort from Rust | Notes |
  |---|---|---|---|---|
  | Drag-drop onto tray panel / floating target | Path (verified) | None | Trivial (Tauri event) | Works from Explorer. Dragging a voice note straight out of WhatsApp's WebView2 is unverified and likely unsupported |
  | Hotkey with Explorer focused (read selection via `IShellWindows` → `IShellBrowser` → `IFolderView::Items(SVGIO_SELECTION)`) | Path | None | Moderate (COM via `windows` crate) | Same model as PowerToys Peek (Explorer-only hotkey); see section 2 |
  | Clipboard `CF_HDROP` (user pressed Ctrl+C on a file) | Path list | None | Easy (`DragQueryFileW`) | General Win32 knowledge, not verified this session |
  | `Open with` / CLI arg / single-instance forward | Path | Per-user HKCU registration, no admin (unverified); manifest-based association needs identity (verified) | Easy | Tauri single-instance plugin forwards argv |
  | Share target | StorageFile (verified) | Sparse package + trusted cert | Moderate-high (WinRT activation in Rust) | Only if the source app offers Share. Unverified whether WhatsApp Desktop shares voice notes |
  | Win11 top-level context menu | Path(s) via `IShellItemArray` | Sparse package + COM server DLL/exe | High | Legacy HKCU verbs under "Show more options" need no identity (general knowledge) |
  | Hover + hotkey (`IUIAutomation::ElementFromPoint`) | **No bytes.** Gives role/name ("Voice message 0:42", play button), bounding rect, sometimes sender/time | None | Already implemented in the app | Good for identifying and anchoring the popup, not for getting audio |
  | Pick mode with crosshair overlay | Same as hover | None | Moderate (transparent topmost window) | Gives discoverability; same data limits as hover |
  | Watch Downloads folder (`ReadDirectoryChangesW`) for new `.opus/.ogg/.m4a` after the user clicks Download | Path | None | Easy | Turns WhatsApp's Download into one click plus auto-transcribe. Should be opt-in |
  | Play-and-capture via WASAPI **process loopback** (`AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK`, Win10 2004+) after a UIA Invoke on the voice note's play button | PCM stream | None | Moderate-high | General knowledge, unverified. Takes real time (or 1.5x/2x if WhatsApp's speed control is used). The user hears it unless the session is muted, and it is unverified whether muting the session also silences the loopback capture. Robust to apps that never expose files |
- **Recommended layering:** (1) drag-drop onto the panel and onto a small always-available drop target; (2) a global "transcribe selection" hotkey that tries, in order: Explorer selection → clipboard CF_HDROP → UIA element under cursor. If the element is a recognised voice-note control in WhatsApp, offer "Download & transcribe" (watch Downloads) or "Play & capture"; (3) optional per-user Open-with and a legacy context-menu verb (no identity); (4) later, a sparse package for Share target and a Win11 top-level menu entry once a code-signing certificate is available.
- From Rust, ElementFromPoint in Chromium apps will likely return the innermost web node (a button or slider) and not the message container. Walk up with a `TreeWalker` to find a `ListItem`/`Group` whose Name holds the duration and sender. Expect WhatsApp's UIA names to change between app versions, so pattern-match loosely and in both locales (English and Spanish UI strings).

### Gaps

- No primary source on whether WhatsApp Desktop (WebView2) supports dragging a voice note out to Explorer or other apps, offers the Share sheet for voice notes, or puts files on the clipboard when the user copies a voice message.
- No source documenting the exact UIA tree (ControlType/Name) of a WhatsApp Desktop voice-note bubble. This needs an Accessibility Insights / Inspect session on the target machine.
- `ElementFromPoint` behaviour specifics in WebView2 (for example, whether it triggers lazy accessibility activation) are not documented in sources found.
- Whether WASAPI process-loopback capture still receives audio when the target session is muted was not verified.

---

## 2. Precedents: tools that act on "the thing under the cursor" or the current selection

### Takeaway

The successful precedents work on the current selection in a known host (Peek: Explorer only, Ctrl+Space) or on a screenshot of the screen (Click to Do: Win+click / Win+Q, local analysis). None of them extracts audio from another app's UI. The UX lesson: one memorable hotkey, an immediate overlay anchored near the item, and a small set of actions.

### Cited Findings

- **PowerToys Peek** previews files selected in File Explorer with an activation shortcut (default Ctrl+Space). It "works exclusively within File Explorer"; the shortcut has no effect elsewhere — [MS Learn: PowerToys Peek](https://learn.microsoft.com/en-us/windows/powertoys/peek). Source lives under `src/modules/peek/` in the PowerToys repo — [PowerToys GitHub](https://github.com/microsoft/powertoys)
- The classic way to read the active Explorer window's selection: enumerate `ShellWindows` (`IShellWindows`), match the foreground HWND, get the shell view, and call `Items(SVGIO_SELECTION)` — [Old New Thing, 2004](https://devblogs.microsoft.com/oldnewthing/20040720-00/?p=38393). HWND matching between the foreground window and the browser window needs care (tabs) — [MS Q&A: path of selected file in current Explorer tab](https://learn.microsoft.com/en-gb/answers/questions/2183907/how-to-get-the-path-of-the-selected-file-in-the-cu)
- **Click to Do** (Copilot+ PCs) starts with Win+mouse click or Win+Q. It takes a screenshot, analyses it **locally**, and offers actions on the text or image the user clicked. Text actions use the on-device Phi Silica SLM. "Search the web" sends the selected content to Bing. No screen content is retained, and minimized windows are not analysed — [Microsoft Support: Click to Do](https://support.microsoft.com/windows/click-to-do-do-more-with-what-s-on-your-screen-6848b7d5-7fb0-4c43-b08a-443d6d3f5955); [MS Learn: manage Click to Do](https://learn.microsoft.com/windows/client-management/manage-click-to-do)

### Inferences

- From general knowledge, not re-verified this session: PowerToys Text Extractor (Win+Shift+T), Snipping Tool text actions and ShareX OCR all use a "freeze screen → drag a region → act" model. That shows users accept a modal crosshair for "pick something on screen". A crosshair "pick" mode is a reasonable discoverable fallback next to the hotkey. QuickLook (Space in Explorer) is another Explorer-selection precedent like Peek.
- Click to Do's privacy framing (on-device, no retention, explicit list of which actions go online) is a good template for this app's copy. Here, _every_ action stays local.
- The Peek model (hotkey that acts on the Explorer selection) maps onto a "Transcribe selected file" hotkey and costs nothing in identity or signing.

### Gaps

- PowerToys Peek's actual Explorer-selection code path was not inspected. A search found no write-up.
- No source on Text Extractor, ShareX or Snipping Tool implementation details was fetched this session.

---

## 3. Output placement: where to show the transcript

### Takeaway

Use a small light-dismiss flyout anchored to the item's UIA bounding rectangle (or near the cursor) for short notes, with Copy / Insert / Open-in-panel actions. Open the tray panel's transcript view (persistent, scrollable, copy/save, speaker turns) for long or multi-speaker audio. Use a toast only for "finished in background" notifications. Microsoft guidance says transient tips should not hold critical information and that users read only 3 to 5 words of a tip. So a flyout must never be the only place the transcript lives: always keep it in panel history too.

### Cited Findings

- Teaching tips are "semi-persistent", may be light-dismiss or explicit-dismiss, and can target a UI element with a tail or be untargeted. Because they are transient, they are "not … recommended … for prompting users about errors or important status changes" — [MS Learn: Teaching tips](https://learn.microsoft.com/en-us/windows/apps/design/controls/dialogs-and-flyouts/teaching-tip)
- "Tips are impermanent and should not contain information or options that are critical". "Users, on average, only read 3-5 words and only comprehend 2-3 words before deciding whether to interact with a tip" — [same page](https://learn.microsoft.com/en-us/windows/apps/design/controls/dialogs-and-flyouts/teaching-tip)
- Placement follows Flyout `PreferredPlacement` (13 modes). If the preferred spot has no room, another placement is chosen automatically. `PlacementMargin` controls the offset. `ShouldConstrainToRootBounds=false` lets a tip escape the window, and then light-dismiss is recommended. If no placement fits, the tip force-closes rather than show without an accessible close button. Light-dismiss tips remove the close button and suit scrollable areas. Overflowing content gets a scrollbar automatically — [same page](https://learn.microsoft.com/en-us/windows/apps/design/controls/dialogs-and-flyouts/teaching-tip)
- Toast notifications are among the features that package identity unlocks for unpackaged apps — [MS Learn: package identity](https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/grant-identity-to-nonpackaged-apps)

### Inferences

- **Placement rules (Tauri implementation):** read the target element's `BoundingRectangle` (physical pixels) from UIA. Find its monitor with `MonitorFromRect` and get that monitor's work area and DPI with `GetMonitorInfo` / `GetDpiForMonitor`. Place a borderless, non-activating (`WS_EX_NOACTIVATE`, topmost) Tauri window below or right of the rect and flip it when space runs out, as Flyout placement does. Do not steal focus, so the chat stays usable. Mixed-DPI multi-monitor setups need conversions between physical and logical coordinates. Tauri's `PhysicalPosition` avoids double scaling. (General platform knowledge; not verified this session.)
- **Progressive disclosure:** first show a compact pill or flyout ("Transcribing 0:42 voice note…" with a progress bar and Cancel). The flyout then fills in with the text. Actions: Copy (default, Enter), Insert into focused field (re-uses the existing dictation insertion path), Open in panel, Translate/Summarize with the local Qwen3-4B (optional). Esc dismisses. The transcript is always saved to panel history.
- **Accessibility:** the flyout should raise a UIA notification event or a live region so screen readers announce "Transcript ready". It must be keyboard reachable (hotkey to focus it) and respect high-contrast and text scaling. Given WhatsApp Desktop's reported screen-reader regressions, blind users are a plausible high-value audience for "transcribe without playing".
- **Toasts:** Win32 apps can show toasts without a sparse package by registering an AUMID shortcut / COM activator (general knowledge, unverified here). With a sparse package, toasts come "for free". Keep toasts to "Transcript of <file> ready – Copy / Open" for long background jobs. Do not put full text in a toast.
- Inserting into the focused field as a _default_ is risky: focus may be in WhatsApp's compose box and would send the text into a chat. Keep it as an explicit action.

### Gaps

- No user research or reviews were found comparing popup versus panel versus toast for transcript tools. Statements about what users like are unsourced.
- The Windows guidance pages for Flyout and notifications (beyond teaching tips) were not fetched this session.

---

## 4. Local speaker diarization: options, accuracy, speed, licences, merging, and whether it is needed

### Takeaway

For single voice notes (almost always one speaker), skip diarization by default: it adds latency and false speaker splits. Offer a "Conversation / multiple speakers" toggle, or auto-enable for long files. For a Rust-native, fully local path, **sherpa-onnx offline diarization** fits best: it has Rust bindings, a pyannote segmentation-3.0 ONNX model (5.7 MB, 1.5 MB int8), a TitaNet-small or 3D-Speaker embedding model, and agglomerative clustering with a known speaker count or a threshold. It ran at RTF about 0.11 on one CPU thread in the docs. For best accuracy and GPU speed with at most 4 speakers, **NVIDIA Streaming Sortformer 4spk v2/v2.1** (117M params, CC-BY-4.0, ONNX/GGUF community exports) is the strongest candidate. **pyannote community-1** is the accuracy reference for the open pipeline, but it is Python/PyTorch and gated on Hugging Face. Merge diarization with Parakeet output by giving each Parakeet word the speaker segment with the most time overlap; pyannote's "exclusive" mode makes this simpler.

### Cited Findings

**pyannote speaker-diarization-community-1**

- CC-BY-4.0. Gated on HF (accept conditions). Can be cloned and loaded fully offline from a local path. Runs on CPU by default and on GPU with `pipeline.to(torch.device("cuda"))`. Mono 16 kHz input (downmixes and resamples automatically) — [HF model card](https://huggingface.co/pyannote/speaker-diarization-community-1)
- DER (%), no forgiveness collar, overlap included (3.1 → community-1 → paid precision-2): AMI IHM 18.8 → 17.0 → 12.9. AMI SDM 22.7 → 19.9 → 15.6. CALLHOME part 2 28.5 → 26.7 → 16.6. DIHARD 3 21.4 → 20.2 → 14.7. VoxConverse v0.3 11.2 → 11.2 → 8.5. AISHELL-4 12.2 → 11.7 → 11.4. MSDWild 25.4 → 22.8 → 17.3. Ego4D 51.2 → 46.8 → 39.0 — [HF model card](https://huggingface.co/pyannote/speaker-diarization-community-1)
- Offers `exclusive_speaker_diarization` output (one speaker at a time), backported from precision-2 to make it easier to reconcile diarization with transcription timestamps — [HF model card](https://huggingface.co/pyannote/speaker-diarization-community-1)
- No GPU RTF published on the card — [HF model card](https://huggingface.co/pyannote/speaker-diarization-community-1)
- Independent benchmark (older pyannote 3.1, 0.25 s collar): PyannoteAI best at 11.2% DER, DiariZen 13.3% as an open-source alternative — [arXiv 2509.26177 Benchmarking Diarization Models](https://arxiv.org/html/2509.26177v1). SDBench (13 datasets, 6 systems) reports SpeakerKit built on pyannote v3 runs much faster at comparable error — [arXiv 2507.16136](https://arxiv.org/html/2507.16136v2)

**NVIDIA Streaming Sortformer 4spk v2 (and v2.1)**

- About 117M params, CC-BY-4.0, **max 4 speakers** (degrades with 5 or more), mono 16 kHz. Handles multi-hour recordings, with possible degradation on very long ones. Training data is "primarily English"; "performance may degrade on non-English speech". Streaming/online only. A Q8_0 GGUF (147 MB) exists for use with NeMo-Speech.cpp — [HF model card v2](https://huggingface.co/nvidia/diar_streaming_sortformer_4spk-v2)
- DER at the 30.4 s latency setting with post-processing: DIHARD III eval full 18.85, CALLHOME-part2 full 9.54, CH109 4.61. At 1.04 s latency: 13.24 on DIHARD III with ≤4 speakers — [HF model card v2](https://huggingface.co/nvidia/diar_streaming_sortformer_4spk-v2)
- RTF on an RTX 6000 Ada at batch 1: 0.002 (30.4 s latency), 0.005 (10 s), 0.093 (1.04 s), 0.180 (0.32 s). Latency is the input buffer and excludes compute — [HF model card v2](https://huggingface.co/nvidia/diar_streaming_sortformer_4spk-v2)
- v2.1: NVIDIA Curator docs report 6.2% macro / 6.0% weighted DER on CallHome-eng0 (139 files, 0.25 s collar, streaming) — [NeMo Curator Sortformer docs](https://docs.nvidia.com/nemo/curator/nemo-curator/nemo_curator/stages/audio/inference/sortformer); [HF v2.1](https://huggingface.co/nvidia/diar_streaming_sortformer_4spk-v2.1)
- Community ONNX exports exist: [Recogment/sortformer-4spk-v2-onnx](https://huggingface.co/Recogment/sortformer-4spk-v2-onnx), [soniqo/Sortformer-Diarization-4spk-ONNX](https://huggingface.co/soniqo/Sortformer-Diarization-4spk-ONNX), [DimQ1 int4 CPU](https://huggingface.co/DimQ1/sortformer-4spk-v2-onnx-int4-cpu)
- The card mentions a newer Nemotron-3-Diarization model that reportedly supports 8 speakers — [HF model card v2](https://huggingface.co/nvidia/diar_streaming_sortformer_4spk-v2)

**sherpa-onnx offline speaker diarization**

- Segmentation models: `sherpa-onnx-pyannote-segmentation-3-0` (5.7 MB fp32 / 1.5 MB int8) and `sherpa-onnx-reverb-diarization-v1` (9.1 MB / 2.3 MB, **non-commercial licence**). Embeddings: 3D-Speaker ERes2Net (zh-cn) and NeMo `titanet_small` (English) — [sherpa-onnx diarization models](https://k2-fsa.github.io/sherpa/onnx/speaker-diarization/models.html)
- Clustering: `--clustering.num-clusters=N` when the speaker count is known, otherwise `--clustering.cluster-threshold` (larger means fewer speakers; default 0.5, 0.9 suggested for the demo). Output lines look like `0.318 -- 6.865 speaker_00`. Input is 16 kHz 16-bit mono WAV — [same page](https://k2-fsa.github.io/sherpa/onnx/speaker-diarization/models.html)
- Speed on a 56.9 s file, CPU, 1 thread: pyannote-seg int8 + NeMo TitaNet in 6.23 s (RTF 0.110). pyannote-seg fp32 + NeMo in 6.76 s (0.119). With 3D-Speaker, RTF 0.24 to 0.30 — [same page](https://k2-fsa.github.io/sherpa/onnx/speaker-diarization/models.html)
- Bindings include C, C++, C#, Go, Java, JS, Kotlin, Python, **Rust** and Swift — [sherpa-onnx diarization index](https://k2-fsa.github.io/sherpa/onnx/speaker-diarization/index.html)
- An independent ONNX export of pyannote segmentation 3.0 matches PyTorch (powerset class agreement 1.0000, max abs diff about 1e-4) — [soniqo Pyannote-Segmentation-ONNX](https://huggingface.co/soniqo/Pyannote-Segmentation-ONNX)

**WhisperX approach**

- WhisperX diarizes with pyannote `speaker-diarization-community-1` (needs an HF token and agreement), accepts `min_speakers`/`max_speakers`, and assigns speakers with `whisperx.assign_word_speakers(diarize_segments, result)`. The README says "Diarization is far from perfect", overlapping speech is handled poorly, and word-level diarization is "harder than first thought". Code is BSD-2-Clause — [WhisperX GitHub](https://github.com/m-bain/whisperX)

**Merging with Parakeet TDT v3**

- Parakeet TDT 0.6B v3 returns word-, segment- and character-level timestamps with `timestamps=True`. The search snippet says long audio up to 24 min with full attention on an A100 80GB — [NVIDIA build model card](https://build.nvidia.com/nvidia/parakeet-tdt-0_6b/modelcard); [NGC collection](https://catalog.ngc.nvidia.com/orgs/nvidia/-/collections/parakeet-tdt-0.6b/)
- NVIDIA describes the ASR + diarization workflow: Sortformer produces RTTM speaker turns, ASR gives word timestamps, and a merge step aligns each word to a speaker turn by timestamp overlap. The FAQ pairs Sortformer with Parakeet v2 and does not name the NeMo utility — [NVIDIA Nemotron-speech FAQ](https://perspectives.nvidia.com/nemotron-speech/task/faq/how-do-i-automatically-add-speaker-labels-to-a-transcription-so-i-know-which-per/)

### Inferences

- **Is diarization needed for voice notes?** Usually not. A WhatsApp voice note is one person recording. Diarization adds model load time and a risk of splitting one speaker into two (threshold sensitivity is clear from the sherpa-onnx threshold note). Recommendation: off by default for clips under about 2 to 3 min. Turn it on for "conversation" files (meetings, calls, interviews) or when the user ticks "multiple speakers" or picks a speaker count. An alternative auto mode: run sherpa-onnx with a conservative threshold and show speaker labels only if two or more clusters each hold at least about 10% of speech.
- **Spanish:** speaker embeddings (TitaNet) mostly capture voice traits, not words, so they usually transfer across languages reasonably well. Sortformer warns about non-English degradation. Validate on a few Spanish multi-speaker clips before choosing. (Inference; no Spanish DER found.)
- **GPU vs CPU on an 8 GB laptop RTX 5070:** Parakeet already sits on the GPU. sherpa-onnx diarization at about 0.1 RTF single-threaded CPU means about 6 s per minute of audio. Multithreading or the CUDA EP should cut this a lot, but no source covers it. Sortformer on GPU would be close to free in time (RTF 0.002 to 0.005 on a desktop Ada card, plausibly 2 to 5 times slower on a laptop) but adds about 117M params and VRAM next to Parakeet. Because of the CPU-low preference, consider Sortformer on GPU (ONNX via `ort` with the CUDA EP) once conversation transcription becomes a core feature. Start with sherpa-onnx because it integrates simply.
- **Merge algorithm (Rust):** (1) get diarization segments `[start, end, spk]`, made exclusive by resolving overlaps to the dominant speaker. (2) For each Parakeet word `[ws, we]`, pick the speaker with the largest overlap. If there is none (the word falls in a gap), use the nearest segment within about 0.5 s or else the previous word's speaker. (3) Smooth: absorb runs of fewer than 2 words or under 0.5 s into neighbouring turns. (4) Group consecutive same-speaker words into turns, re-punctuate per turn, and render as "Speaker 1 / Speaker 2" with renamable labels. This mirrors the WhisperX and NeMo "assign by overlap" approach.
- **Fit with this repo's stack:** per the repo's AGENTS.md, STT runs through `transcribe-cpp` (GGML/GGUF, Vulkan on Windows), not ONNX Runtime. Adding sherpa-onnx or `ort` brings a second inference runtime (more binary size and DLLs). The Sortformer Q8_0 GGUF for NeMo-Speech.cpp (see the v2 card) may be the more consistent long-term path if it can share the GGML backend. sherpa-onnx on CPU stays the quickest way to prototype.
- pyannote community-1 needs a Python/PyTorch sidecar. That conflicts with a lean Rust/Tauri app, so use it only as an offline accuracy reference when tuning thresholds.

### Gaps

- No published DER for sherpa-onnx's pyannote-seg-3.0 + TitaNet-small pipeline on standard benchmarks. It is presumably close to pyannote 3.x segmentation with a weaker embedding model, but that is unverified.
- No GPU RTF published for pyannote community-1, and no laptop-GPU RTF for Sortformer.
- No Spanish-language DER found for any candidate.
- Licence of the TitaNet-small embedding ONNX in sherpa-onnx (NeMo models are typically CC-BY-4.0) was not verified this session.
- The name of the NeMo word-to-speaker merging utility was not found.

---

## 5. Long-audio handling and progress UX (cancel, partial results)

### Takeaway

Process long files in chunks: VAD or a fixed window with overlap through Parakeet, then stream finalized chunk text into the panel as it arrives. Show a determinate progress bar (processed audio seconds out of total) and a Cancel button that stops the worker between chunks. Run diarization after ASR, or alongside it on CPU, and add speaker labels when it finishes. Sources found this session give model limits but no UX studies.

### Cited Findings

- Parakeet TDT v3 supports long audio, with the model card citing up to 24 min in full attention on an A100 80GB — [NVIDIA build model card](https://build.nvidia.com/nvidia/parakeet-tdt-0_6b/modelcard)
- Sortformer v2 handles multi-hour recordings with possible degradation on very long inputs, and offers latency/chunk presets from 0.32 s to 30.4 s — [HF model card v2](https://huggingface.co/nvidia/diar_streaming_sortformer_4spk-v2)
- The Windows Share target API provides `ReportStarted` / `ReportDataRetrieved` / `ReportCompleted` for long-running receives. Call `ReportDataRetrieved` early so the source app is released while processing continues — [MS Learn: Receive content](https://learn.microsoft.com/en-us/windows/apps/develop/windows-integration/integrate-sharesheet-receive)

### Inferences

- On an 8 GB laptop GPU, do not rely on full-attention single-pass decoding for long files. Chunk at roughly 30 to 120 s windows with about 1 to 2 s overlap (or VAD-cut at silences), stitch on word timestamps, and drop duplicate words in the overlaps. Parakeet's speed means even a 1 h file finishes in tens of seconds to a few minutes on GPU, so progress UI matters mostly for decode/resample and diarization.
- Decode OPUS/OGG/M4A/MP4 to 16 kHz mono in Rust (for example `symphonia` plus an opus decoder, or bundled ffmpeg). WhatsApp notes are OGG/Opus.
- UX: (1) immediate feedback within 100 ms (pill: "Transcribing 'PTT-2026…opus' (3:12)"); (2) a determinate bar driven by `processed_samples / total`; (3) partial text appended per chunk into the flyout or panel with a subtle "still working" indicator; (4) Cancel (Esc or button) that sets an atomic flag checked between chunks and leaves the partial transcript saved and labelled "(cancelled at 1:45)"; (5) for files over about 10 min, auto-route to the panel or background with a toast on completion; (6) keep a job queue so dropping several files works.
- Speaker labels should arrive as a second pass ("Identifying speakers…") so text is never blocked on diarization.

### Gaps

- No sourced UX research on progress or partial-result patterns for transcription tools was gathered this session.
- The Parakeet v3 local-attention long-audio limit (reportedly much longer than 24 min) and VRAM figures for 8 GB laptop GPUs were not verified.
