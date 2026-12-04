# Windows integration mechanisms for system-wide voice tools (dictation + read-aloud)

Scope note: most findings come from reading the current source code of open-source tools on 2026-12-02. Those tools are Handy (cjpais/Handy, Tauri/Rust), its hotkey crate handy-keys, OpenWhispr (Electron plus native C helpers), Whispering (EpicenterHQ/epicenter, Tauri), WhisperWriter (Python/PyQt5) and Parrot (rishiskhare/parrot, a Tauri read-aloud app forked from Handy's architecture). The rest come from Microsoft Win32/UIA docs and Wispr Flow's public docs. Wispr Flow and Superwhisper are closed source, so only their documented behavior is reported.

## 1. Global hotkeys and push-to-talk

### Takeaway

There are two Windows mechanisms. (a) `RegisterHotKey`/`WM_HOTKEY` is what the Tauri global-shortcut plugin uses. It is simple and safe, but it reports only key-down, so key-up has to be found by polling. (b) A `WH_KEYBOARD_LL` low-level hook sees every down/up, supports modifier-only hotkeys and can swallow keys. Serious push-to-talk tools (Handy via handy-keys, OpenWhispr via a native C helper) have moved to (b). Its main hazard is that Windows silently removes the hook if the callback exceeds the timeout budget.

### Cited Findings

- **Tauri `global-hotkey` crate (backend of `tauri-plugin-global-shortcut`) on Windows:** it calls `RegisterHotKey(hwnd, id, mods, vk)` on a hidden window and handles `WM_HOTKEY`. Only a "Pressed" event comes from the OS. To get "Released" it spawns a thread that polls `GetAsyncKeyState(vk)` every 50 ms until the key is up ("50ms keeps release latency imperceptible", issue #176). — [global-hotkey windows/mod.rs](https://github.com/tauri-apps/global-hotkey/blob/dev/src/platform_impl/windows/mod.rs)
- **Handy ships both backends.** Its Cargo.toml depends on `tauri-plugin-global-shortcut = "2.3.1"` and on `handy-keys = "0.3.5"`. `rdev` (rustdesk fork) is also listed. — [Handy Cargo.toml](https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml)
- Handy describes handy-keys as "an alternative to Tauri's global-shortcut plugin using the handy-keys library for more control over keyboard events". A dedicated manager thread owns the `HotkeyManager`, built with `HotkeyManager::new_with_blocking()`, and receives register/unregister commands over an mpsc channel. — [Handy shortcut/handy_keys.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/shortcut/handy_keys.rs)
- **handy-keys on Windows "Uses low-level keyboard hooks. No special permissions required."** Its features are global hotkeys, "Hotkey blocking: Registered hotkeys are blocked from reaching other applications", modifier-only hotkeys (e.g., `Cmd+Shift`), and a low-level listener for "record a hotkey" UIs. macOS needs Accessibility permission. Linux reads evdev `/dev/input/event*` directly (works on Wayland/X11/console, needs the `input` group). Blocking on Linux needs `/dev/uinput` write access because it grabs keyboards exclusively and re-injects them. — [handy-keys README](https://github.com/handy-computer/handy-keys)
- handy-keys' Windows listener installs `SetWindowsHookExW(WH_KEYBOARD_LL, …)` and `WH_MOUSE_LL`, so mouse buttons can be hotkeys too. It re-installs the hooks defensively: "Windows silently removes an LL hook whose callback exceeds its timeout budget, and a session away from the interactive desktop or a suspend/resume cycle is a common moment for that to surface (Handy #1620)". The new hooks are installed before the old ones are removed. — [handy-keys windows/listener.rs](https://github.com/handy-computer/handy-keys/blob/main/src/platform/windows/listener.rs)
- **The Win/Alt "menu mask" trick.** When a Win- or Alt-based hotkey's key is swallowed, the shell sees a lone Win/Alt tap and opens the Start menu or menu bar. handy-keys injects an unassigned VK ("AutoHotkey's default mask key") between them so the release no longer reads as a tap (Handy #917). The injection is stamped with a `dwExtraInfo` marker so the hook recognizes and ignores its own events. — [handy-keys windows/listener.rs](https://github.com/handy-computer/handy-keys/blob/main/src/platform/windows/listener.rs)
- **OpenWhispr's push-to-talk on Windows is a separate native process.** `windows-key-listener.c` "Uses Windows Low-Level Keyboard Hook to detect key up/down events… Outputs "KEY_DOWN" and "KEY_UP" to stdout". The Electron main process reads that stdout. Its code also handles an AltGr quirk: "On AltGr layouts (e.g. AZERTY) Windows sends a synthetic Left Ctrl before every Right Alt press, marked by 0x200 in its scan code… AltGr must not satisfy a Ctrl+Alt hotkey" (#2762). — [OpenWhispr windows-key-listener.c](https://github.com/OpenWhispr/openwhispr/blob/main/resources/windows-key-listener.c)
- **WhisperWriter (Python)** has an `InputBackend` abstraction with `EvdevBackend` and `PynputBackend` (`input_backend: auto`). Its recording modes are `continuous`, `voice_activity_detection`, `press_to_toggle` and `hold_to_record`. — [WhisperWriter key_listener.py](https://github.com/savbell/whisper-writer/blob/main/src/key_listener.py); [WhisperWriter README](https://github.com/savbell/whisper-writer)
- **Handy's modes and IPC:** hold-to-record, toggle, and hold-only/toggle-only variants. CLI flags (`--toggle-transcription`, `--cancel`) reach the running instance through the single-instance plugin, and on Linux SIGUSR2 toggles transcription. On Wayland, shortcuts are bound through the DE/WM, not by Handy. — [Handy README](https://github.com/cjpais/Handy)
- **Microsoft's rules for LL hooks:** "the thread that installed the hook must have a message loop". If the callback exceeds `LowLevelHooksTimeout` (HKCU\Control Panel\Desktop), "on Windows 7 and later, the hook is silently removed without being called. There is no way for the application to know whether the hook is removed". Since Windows 10 1709 the maximum timeout is 1000 ms. MS recommends running hooks "on a dedicated thread that passes the work off to a worker thread and then immediately returns", and says that in most cases raw input is preferable for monitoring. Returning nonzero blocks the key from the rest of the chain and the target window. — [LowLevelKeyboardProc docs](https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc)
- **Elevated apps:** the Handy README notes a Windows issue related to the "Handy Keys keyboard implementation" when an administrator app has focus. Paste into elevated apps is also blocked (see §2). — [Handy README](https://github.com/cjpais/Handy)
- **macOS difference:** handy-keys uses CGEventTaps. When any process enables Secure Event Input (password fields, Terminal "Secure Keyboard Entry"), "CGEventTaps stop receiving KeyDown/KeyUp events while FlagsChanged still flows", so keyed shortcuts die silently. Handy detects this and shadow-registers through the Carbon-based Tauri global-shortcut path, which is unaffected. — [Handy secure_input.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/secure_input.rs)

### Inferences

- Push-to-talk on Windows needs both key-down and key-up. `RegisterHotKey` gives only down and needs a polling thread for up. It also cannot register modifier-only chords (like "hold Right Ctrl") or a lone key without swallowing it system-wide. This is why both mature tools moved to `WH_KEYBOARD_LL`.
- The hook callback must be tiny (enqueue and return). Any heavy work such as starting audio or loading a model must run on another thread, or Windows will unhook you silently after about 1 s. Re-arming the hook after resume or session switch is a proven mitigation.
- OpenWhispr runs the hook in a separate small process because Electron's main JS thread cannot meet the LL-hook latency budget reliably. Rust/C#/C++ apps can host the hook on a dedicated in-process thread instead.

### Gaps

- I did not verify the internals of the Python `keyboard`/`pynput` libraries or AutoHotkey, beyond WhisperWriter's use of pynput/evdev.
- I found no primary source on anti-cheat (Vanguard, EAC) interaction with LL hooks or SendInput in games. Nor did I find what Handy's `rdev` dependency is currently used for.
- Microsoft recommends Raw Input for monitoring. I found no voice tool using Raw Input, and Raw Input cannot block keys.

## 2. Text insertion into the focused field

### Takeaway

Every surveyed open-source tool defaults to **clipboard + simulated paste chord (SendInput Ctrl+V)**, and some save and restore the clipboard. Per-character typing (SendInput `KEYEVENTF_UNICODE` via enigo/pynput) exists as a fallback option, but it is slower and breaks in some setups. No surveyed open-source tool uses UIA `ValuePattern.SetValue` or a TSF text service for insertion. The best engineering is in clipboard restore timing (delayed rendering in Handy), terminal-aware chords (OpenWhispr) and refocusing the original window.

### Cited Findings

- **Handy:** "Pastes text using the clipboard: saves current content, writes text, sends paste keystroke, restores clipboard." Users can pick the chord: `CtrlV`, `CtrlShiftV` or `ShiftInsert`. Direct typing is available but "can drop capitals and accented characters" on non-US layouts. — [Handy clipboard.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/clipboard.rs); [Handy README](https://github.com/cjpais/Handy)
- **Handy's fixed-delay restore race:** under load, the target app may read the clipboard _after_ it has been restored (issue #502). Handy exposes "Paste Delay (Before/After)" settings. — [Handy README](https://github.com/cjpais/Handy)
- **Handy's "Reliable Paste" on Windows uses delayed rendering.** It "Publishes the transcript as a delayed-render clipboard format (`SetClipboardData(CF_UNICODETEXT, NULL)`) owned by a hidden message-only window. Windows sends the owner `WM_RENDERFORMAT` when a consumer actually requests the data — that message is the read receipt. The previous clipboard contents (snapshotted with full format fidelity) are restored once receipts go quiet… guarded by the clipboard sequence number so we never clobber a newer user copy." Clipboard ownership is per-thread and needs a message pump, so the transaction runs on a dedicated worker thread. Bitmaps are snapshotted by duplicating the GDI handle. — [Handy paste_tx/windows.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/paste_tx/windows.rs)
- **Keyboard-layout safety:** Handy sends Ctrl+V "using platform-specific virtual key codes. This ensures the paste works regardless of keyboard layout (e.g., Russian, AZERTY, DVORAK)". It also holds the modifier briefly after V (`hold_ms`, 100 ms on the legacy path) because some apps "poll global keyboard state when handling the key". — [Handy input.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/input.rs)
- **Handy on Linux** prefers native tools: `wtype`, `dotool` or `ydotool` on Wayland (wtype fails on KDE and GNOME, which lack `zwp_virtual_keyboard_manager_v1`), `xdotool` on X11, and `kwtype` on KDE ("supports umlauts"). It falls back to enigo. For Shift+Insert it writes both CLIPBOARD and PRIMARY, because terminals read PRIMARY. — [Handy clipboard.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/clipboard.rs)
- **OpenWhispr's Windows "fast paste" (C, SendInput):** it "Detects the foreground window, checks if it's a terminal emulator, and simulates… Ctrl+V for normal applications, Ctrl+Shift+V for terminal emulators". Terminals are detected by window class (`ConsoleWindowClass`, `mintty`, …) or by executable name for Electron terminals, which share `Chrome_WidgetWin_1`. It releases modifiers the user is still holding before injecting and restores them afterward. **Focus restore** (#859): the target HWND is captured at record start and re-activated before pasting, "so dictation lands in the field the user was in, even when something stole the foreground during transcription." — [OpenWhispr windows-fast-paste.c](https://github.com/OpenWhispr/openwhispr/blob/main/resources/windows-fast-paste.c)
- **OpenWhispr fallbacks and timings:** without the native binary it falls back to PowerShell `[System.Windows.Forms.SendKeys]::SendWait('^v')`. Paste delays are `win32_fast: 10` ms and `win32_pwsh: 40` ms, and the restore delay is `win32_pwsh: 500` ms. It skips the restore "because clipboard changed" if the user copied something in between. It also sends the media key natively because App Control or Constrained Language Mode can block PowerShell `Add-Type`. — [OpenWhispr clipboard.js](https://github.com/OpenWhispr/openwhispr/blob/main/src/helpers/clipboard.js); [windows-fast-paste.c](https://github.com/OpenWhispr/openwhispr/blob/main/resources/windows-fast-paste.c)
- **Whispering takes the opposite approach.** "The clipboard is always written first and never restored, so a paste that does not land costs the person one ⌘V." It sends Ctrl+V via enigo using "Key codes, not characters: the V key pastes on every keyboard layout", and always sends every release, "so a failure never leaves the modifier held down". — [Whispering paste.rs](https://github.com/EpicenterHQ/epicenter/blob/main/apps/whispering/src-tauri/src/paste.rs)
- **WhisperWriter types character by character** with `pynput` `Controller` (default) or `dotool`, with a configurable `writing_key_press_delay`. — [WhisperWriter input_simulation.py](https://github.com/savbell/whisper-writer/blob/main/src/input_simulation.py)
- **How enigo "types" on Windows:** its `text()` encodes each char to UTF-16 and sends `KEYEVENTF_UNICODE` down/up for each surrogate (VK_PACKET style). It stamps `dwExtraInfo` with an `EVENT_MARKER` and reports "not all input events were sent. they may have been blocked by UIPI". — [enigo win_impl.rs](https://github.com/enigo-rs/enigo/blob/main/src/win/win_impl.rs)
- **UIPI (elevated windows):** SendInput "is subject to UIPI. Applications are permitted to inject input only into applications that are at an equal or lesser integrity level". "neither GetLastError nor the return value will indicate the failure was caused by UIPI blocking." SendInput "does not reset the keyboard's current state", so keys still held (e.g., the push-to-talk chord) interfere unless you check `GetAsyncKeyState` and correct. — [SendInput docs](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput)
- **The only legitimate UIPI bypass is UIAccess.** It requires an Authenticode-signed binary with `uiAccess="true"` in the manifest, installed in a secure location (`\Program Files\`, `\Program Files (x86)\`, `\Windows\system32\`), enforced by the "Only elevate UIAccess applications that are installed in secure locations" policy. — [UI Automation Security Overview](https://learn.microsoft.com/windows/win32/winauto/uiauto-securityoverview); [UAC secure-locations policy](https://technet.microsoft.com/en-us/library/jj852244.aspx)
- **Windows' own dictation lineage is TSF.** Microsoft's Vista-era dictation was "implemented on top of the Text Services Framework (TSF)", and it only worked well in apps implementing TSF interfaces (Word, WordPad and Notepad, but not Excel or PowerPoint at the time). — [MS Speech blog 2007](https://blogs.msdn.microsoft.com/speech/2007/10/24/where-does-dictation-work-in-windows-speech-recognition)

### Inferences

- Clipboard paste wins because it is one atomic action, fast for long text, and handles any Unicode, including Spanish accents and emoji, with no dependence on the keyboard layout. Per-character `KEYEVENTF_UNICODE` is layout-independent in principle, but Handy's README reports dropped capitals and accents in practice. It is also slow, and terminals, games and some Electron or remote-desktop clients mishandle VK_PACKET events. For Spanish text, clipboard paste is the safer default.
- A robust Windows paste routine, assembled from these projects: capture the foreground HWND at record start; snapshot all clipboard formats; set the text (ideally with delayed rendering to get a read receipt); release any held modifiers; re-activate the target; send VK-based Ctrl+V (Ctrl+Shift+V for terminals); restore only if `GetClipboardSequenceNumber` is unchanged; and mark the content as excluded from clipboard history (§9).
- Elevated targets (admin terminals, Task Manager) cannot receive input from a normal-integrity app. The options are to run the tool elevated (SendInput can inject at equal or lower integrity, so this works, but it is a poor security posture) or to ship a signed UIAccess build installed under Program Files.
- A TSF text service (an IME-style approach) would avoid clipboard and UIPI issues but requires a COM in-proc DLL loaded into every app. No surveyed open-source tool does this.

### Gaps

- I could not confirm which insertion method Wispr Flow, Superwhisper or modern Windows 11 Voice Typing (Win+H) use internally. No primary source was found.
- I found no primary data on RDP/Citrix clients specifically. Expect clipboard paste to work when clipboard redirection is enabled and VK_PACKET typing to be unreliable, but this is not verified.

## 3. Reading selected text for TTS (read-aloud)

### Takeaway

The best path is accessibility-API-first with a simulated-copy fallback. On Windows, UIA `IUIAutomationTextPattern::GetSelection` reads the selection without touching the clipboard. Many surfaces do not expose TextPattern, so tools fall back to injecting Ctrl+C with a sentinel value on the clipboard and then restoring it. Parrot, a Kokoro read-aloud Tauri app, uses AX on macOS but **only** the Ctrl+C sentinel method on Windows and Linux.

### Cited Findings

- **UIA GetSelection semantics:** it returns one range per selected span. With a caret but no selection it returns a degenerate (empty) range. If the control has no insertion point or does not support selection, `ranges` is NULL. Check `SupportedTextSelection` first. — [IUIAutomationTextPattern::GetSelection](https://learn.microsoft.com/en-us/windows/win32/api/uiautomationclient/nf-uiautomationclient-iuiautomationtextpattern-getselection)
- **OpenWhispr uses UIA in production** (for its post-paste edit monitor and "is this field editable" probe). It reads `GetFocusedElement` → TextPattern `DocumentRange.GetText`, checks `UIA_IsReadOnlyAttributeId`, and calls `GetSelection` to detect a live selection. It outputs `EDITABLE`/`NOT_EDITABLE`/`NO_ELEMENT`/`NO_VALUE`, and it monitors value changes to learn user corrections. — [OpenWhispr windows-text-monitor.c](https://github.com/OpenWhispr/openwhispr/blob/main/resources/windows-text-monitor.c)
- **Parrot's selection capture:** on macOS it reads the AX selected-text attribute ("Does not touch the clipboard"), retrying at 0/40/90 ms "because some apps only expose selection once the shortcut state has settled". As a fallback it writes a unique sentinel (`__PARROT_SELECTION_PROBE_<ms>__`) to the clipboard, sends Cmd/Ctrl+C, waits 120 ms, reads, restores the previous clipboard, and treats "still sentinel" as "nothing selected". On non-macOS, the copy-probe is the method. On Wayland, synthetic Ctrl+C only reaches XWayland windows, so it falls back to the PRIMARY selection. — [Parrot actions.rs](https://github.com/rishiskhare/parrot/blob/main/src-tauri/src/actions.rs)
- **The held-modifier pitfall when injecting Ctrl+C from a hotkey:** "Release Shift/Alt/Meta that may still be held from the trigger shortcut. Without this, Ctrl+Shift+P leaves Shift held, turning the injected Ctrl+C into Ctrl+Shift+C (which opens Windows Terminal). Ctrl is intentionally NOT released here: releasing it while the user physically holds it causes a brief up/down cycle that stops the focused app from registering the copy." — [Parrot input.rs](https://github.com/rishiskhare/parrot/blob/main/src-tauri/src/input.rs)
- **Chromium/Edge/Electron accessibility:** Chrome "doesn't enable accessibility for the main web area by default unless it detects a screen reader or other advanced assistive technology", and `--force-renderer-accessibility` overrides this. — [Chromium Windows accessibility](https://www.chromium.org/developers/accessibility/windows-accessibility/). From Chrome 138, Chromium on Windows enables **native UIA** by default. Before that, UIA clients went through a Windows MSAA→UIA emulation "middleman" that "added latency, reduced reliability". — [Chrome for Developers: Native UIA](https://developer.chrome.com/blog/windows-uia-support-update)
- **Other read-aloud tray apps exist** (TinyReadAloud: Windows tray, Kokoro ONNX, Ctrl+Alt+R; Parrot: Ctrl+Space speak, Alt+P pause; Piper-Tray: reads the clipboard). I found only search-result descriptions for TinyReadAloud and Piper-Tray. — [TinyReadAloud](https://gh.r-mj.com/dorofino/TinyReadAloud); [Piper-Tray](https://github.com/jame25/Piper-Tray); [Parrot](https://github.com/rishiskhare/parrot)

### Inferences

- Recommended order for Windows: (1) UIA TextPattern `GetSelection` on the focused element. This works in native edits, Office/Word, WinUI/WPF and Chromium with native UIA, though the first query may trigger the Chromium tree build and be slow. (2) Fall back to a Ctrl+C sentinel probe with clipboard restore. (3) Optionally read the clipboard directly if the user pressed Ctrl+C themselves.
- Electron apps (VS Code, Slack, Discord) inherit Chromium's lazy accessibility, so UIA reads can be empty or slow the first time. That is why the copy-probe remains the de facto universal fallback.

### Gaps

- No measured success rates for UIA GetSelection across apps (Office, PDF readers, Electron, terminals) were found. Windows Terminal and conhost UIA support was not verified.
- Whether Electron apps receive Chrome 138's native UIA behavior depends on their bundled Chromium version. This was not verified per app.

## 4. Context awareness (reading the active app/field to adapt formatting)

### Takeaway

Wispr Flow reads app identity, website domain and focused-field text (plus surrounding text) through accessibility APIs. It needs Accessibility permission on Mac but no permission on Windows. Screenshots are a separate, opt-in option. Open-source tools do lighter versions: OpenWhispr reads foreground window class and exe name (terminal detection) and uses UIA field value and editability.

### Cited Findings

- **What Wispr Flow reads:** focused-field content and formatting (Mac), "text before and after a highlight when Flow can locate it confidently" (Mac and Windows), on-screen names, conversation participants, code variable and file names, app identity and category, and the website domain (browser URL bar excluded). It needs Accessibility permission on Mac and "Windows requires none". Windows supports site recognition only in Chrome, Edge, Firefox, Opera and Brave, and "textbox context is unavailable in Google Docs". Password, sensitive, numeric-only and banking fields are excluded. Screenshots require a separate screen-capture option that is off by default. Context Awareness is on by default. — [Wispr Flow docs: Context Awareness](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)
- Even with Context Awareness off, Flow "still sends the app name and website domain with each dictation". A third-party critic reports an earlier screenshot controversy. That is secondhand and unverified. — [Wispr Flow docs (via search summary)](https://docs.wisprflow.ai/articles/4678293671-Context-Awareness); [getvoibe critique](https://www.getvoibe.com/resources/is-wispr-flow-safe/)
- **Wispr Flow app categories:** AI, Email, Work messaging, Personal messaging, Document, Other. Terminals are "Other" except AI terminals (Warp, Ghostty). — [Wispr Flow docs](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)
- **OpenWhispr's lightweight context:** foreground HWND class and executable name decide the paste chord (terminal vs. not). A UIA probe decides whether the field is "safely writable" with no live selection. — [OpenWhispr windows-fast-paste.c](https://github.com/OpenWhispr/openwhispr/blob/main/resources/windows-fast-paste.c); [windows-text-monitor.c](https://github.com/OpenWhispr/openwhispr/blob/main/resources/windows-text-monitor.c)

### Inferences

- On Windows, "no permission needed" means plain UIA from a medium-integrity process. A DIY implementation is: `GetForegroundWindow` → `GetWindowThreadProcessId` → process name; then UIA `GetFocusedElement` → ControlType, `IsPassword`, TextPattern/ValuePattern text, and `GetSelection` for surrounding context; for browsers, read the address bar or document URL through UIA. Feed that to an LLM post-processing prompt.
- Microsoft's statement that UIPI also blocks hooks and messages into higher-integrity processes means context reading of elevated windows will also fail without UIAccess.

### Gaps

- Superwhisper's mechanism was not researched (no primary source found). Its Windows version status is unknown.

## 5. Audio pipeline (capture, VAD, streaming, TTS output with interruption)

### Takeaway

The Rust tools use `cpal` (WASAPI on Windows) for capture and `rodio` (built on cpal) for playback. Python tools use `sounddevice` (PortAudio). Capture is at 16 kHz for Whisper-family models, and Silero VAD trims silence. TTS playback is interruptible by holding a handle to a rodio sink/player and stopping it, with text chunked so the first audio starts quickly.

### Cited Findings

- Handy's audio device code imports `rodio::cpal`. Its VAD module has Silero (now run through `transcribe_cpp::VadSession`, frame size and sample rate checked against `WHISPER_SAMPLE_RATE`), a lightweight `earshot` VAD (crate `earshot = "1.2.2"`) and a smoothing wrapper. — [Handy audio/device.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/audio_toolkit/audio/device.rs); [Handy vad/silero.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/audio_toolkit/vad/silero.rs); [Handy Cargo.toml](https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml)
- Handy README: "Silence is filtered using VAD (Voice Activity Detection) with Silero". It also warns that Bluetooth headset mics can degrade playback quality because Bluetooth switches to the bidirectional (HFP) profile. — [Handy README](https://github.com/cjpais/Handy)
- Handy has chunked and live transcription managers (`managers/transcription/chunked.rs`, `live.rs`), which indicates streaming or partial transcription support. — [Handy source tree](https://github.com/cjpais/Handy/tree/main/src-tauri/src/managers/transcription)
- WhisperWriter: `sounddevice`, `sample_rate` default 16000, `silence_duration`, `min_duration`, and an optional Silero `vad_filter` (through faster-whisper). — [WhisperWriter README](https://github.com/savbell/whisper-writer)
- OpenWhispr's `windows-mic-listener.c` "Monitors every active WASAPI capture endpoint and emits process-scoped MIC_START/MIC_STOP transitions", which it uses for meeting detection. It also ships an AEC helper (`native/meeting-aec-helper`). — [OpenWhispr windows-mic-listener.c](https://github.com/OpenWhispr/openwhispr/blob/main/resources/windows-mic-listener.c)
- **Parrot TTS playback:** it uses `cpal 0.17.1` and `rodio 0.22.1`. The TTS manager keeps `current_sink: Arc<Mutex<Option<ActiveSink>>>` and implements `begin_request_or_toggle_stop()`, where pressing the hotkey again stops playback. Request IDs prevent stale chunks from playing. It applies a 10 ms crossfade (at 24 kHz) between text chunks and has a "shorten first chunk" setting to cut time-to-first-audio. — [Parrot managers/tts.rs](https://github.com/rishiskhare/parrot/blob/main/src-tauri/src/managers/tts.rs); [Parrot Cargo.toml](https://github.com/rishiskhare/parrot/blob/main/src-tauri/Cargo.toml)

### Inferences

- For interruption, design TTS as a producer (sentence chunks → synthesis) feeding a consumer (audio sink) with a cancellation token or request ID. Stop means clearing the sink and dropping in-flight synthesis results.
- Keep the VAD model resident (it is tiny). Speaches does the same by default (`vad_model_ttl=-1`, §8).

### Gaps

- No primary source compared WASAPI exclusive vs. shared mode latency for these tools. Streaming partial-result UX (live text insertion while speaking) was not examined in depth.

## 6. UI: tray, overlay, and not stealing focus

### Takeaway

The recording indicator must never take focus, or paste will go to the wrong window. Tauri tools create the overlay as `focusable(false)`, `always_on_top`, `skip_taskbar` and transparent, and on Windows they re-assert `HWND_TOPMOST` with `SetWindowPos(... SWP_NOACTIVATE ...)`. On macOS they use a non-activating `NSPanel`. On Win32 the canonical style is `WS_EX_NOACTIVATE` (+ `WS_EX_TOOLWINDOW`/`WS_EX_TOPMOST`, and `WS_EX_LAYERED|WS_EX_TRANSPARENT` for click-through).

### Cited Findings

- **Handy overlay:** `.always_on_top(true).skip_taskbar(true).focusable(false).focused(false)` with decorations off and transparency. On Windows it forces z-order with `SetWindowPos(HWND_TOPMOST, SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE|SWP_SHOWWINDOW)`, because this is "more reliable than Tauri's set_always_on_top which can be overridden". On X11, `set_focus_on_map(false)` is needed or "the WM activates the overlay on map and steals focus (#2316)". — [Handy overlay.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/overlay.rs)
- On Linux the overlay "can steal focus and break pasting" and is disabled by default. It uses `gtk-layer-shell`. — [Handy README](https://github.com/cjpais/Handy)
- **Whispering "pill":** 224×40, transparent, over every app. "On a Mac it is a non-activating NSPanel. A plain always-on-top window still activates Whispering when clicked, which would pull the main window over the app the person is dictating into… Elsewhere it is a plain always-on-top window without a frame." — [Whispering pill.rs](https://github.com/EpicenterHQ/epicenter/blob/main/apps/whispering/src-tauri/src/pill.rs)
- **Win32 semantics:** `WS_EX_NOACTIVATE` means "does not become the foreground window when the user clicks it… not activated through programmatic access or via keyboard navigation by accessible technology… does not appear on the taskbar by default". `WS_EX_TOOLWINDOW` means not on the taskbar or in Alt+Tab. `WS_EX_TOPMOST` means stays above non-topmost windows (set it via SetWindowPos). `WS_EX_LAYERED` makes a layered window. The global-hotkey crate's hidden message window itself uses `WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW|WS_EX_LAYERED`. — [Extended Window Styles](https://learn.microsoft.com/en-us/windows/win32/winmsg/extended-window-styles); [global-hotkey windows/mod.rs](https://github.com/tauri-apps/global-hotkey/blob/dev/src/platform_impl/windows/mod.rs)
- OpenWhispr captures the target HWND at record start and re-activates it before pasting, as a defense against focus theft. — [OpenWhispr windows-fast-paste.c](https://github.com/OpenWhispr/openwhispr/blob/main/resources/windows-fast-paste.c)

### Inferences

- In a Tauri/Electron overlay, a clickable "Stop" button that does not activate needs `WS_EX_NOACTIVATE` applied to the HWND, since Tauri's `focusable(false)` does not guarantee this on all versions. A purely visual indicator should add `WS_EX_TRANSPARENT|WS_EX_LAYERED` (or Tauri `set_ignore_cursor_events(true)`) for click-through. Capture-and-restore of the target HWND is a cheap extra safeguard.

### Gaps

- The tray implementation details (Tauri tray plugin vs. pystray) were not examined. Both are standard.

## 7. App frameworks, GPU backends and packaging

### Takeaway

Open-source leaders split between Tauri/Rust (Handy, Whispering, Parrot) and Electron + native helpers (OpenWhispr), with Python/PyQt for hobby tools (WhisperWriter). To avoid shipping CUDA/cuDNN, the Rust tools compile whisper.cpp/ggml with **Vulkan** on Windows x64, which runs on NVIDIA, AMD and Intel. Python/CTranslate2 (faster-whisper) stacks require users to have exact CUDA 12 + cuDNN versions.

### Cited Findings

- **Handy's inference stack:** "Every model runs through transcribe-cpp (GGUF/ggml, native backends)". Windows x86_64 "ships the Vulkan GPU backend and keeps the dynamic-backends posture (loadable per-ISA CPU modules + Vulkan)". Windows-on-ARM is CPU-only, macOS Apple Silicon uses static Metal, and Linux uses Vulkan. — [Handy Cargo.toml](https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml)
- Handy skips Vulkan implicit layers by default "to avoid crashes from overlay and capture hooks" (issue #2049). Overlay and capture tools such as OBS, RTSS and Discord inject Vulkan layers. — [Handy README](https://github.com/cjpais/Handy)
- Handy's models: Whisper Small/Medium/Turbo/Large (GGML/GGUF) and Parakeet V3 ("CPU-optimized… automatic language detection"). It downloads from Hugging Face via an `hf-hub` fork with cancellable downloads. — [Handy README](https://github.com/cjpais/Handy); [Handy Cargo.toml](https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml)
- **OpenWhispr:** Electron 41, React 19, whisper.cpp, Parakeet through sherpa-onnx ("cross-platform ONNX runtime"), and llama.cpp for local LLM cleanup. Local Whisper GPU acceleration is "on Metal, CUDA, and Vulkan (AMD/Intel)". The native helpers are C/Swift binaries built in separate CI workflows. — [OpenWhispr README](https://github.com/OpenWhispr/openwhispr)
- **Whispering:** Tauri, `transcribe-cpp`, `enigo 0.5`, `tauri-plugin-global-shortcut 2.4`. It can also send audio to any OpenAI-compatible server. — [Whispering Cargo.toml](https://github.com/EpicenterHQ/epicenter/blob/main/apps/whispering/src-tauri/Cargo.toml)
- **WhisperWriter on GPU** needs "cuBLAS and cuDNN 8 for CUDA 12". Current `ctranslate2` supports only CUDA 12, and `nvidia-cudnn-cu12` v9+ "reportedly causes issues". The UI is PyQt5. — [WhisperWriter README](https://github.com/savbell/whisper-writer)
- **Tauri size:** a minimal Tauri app "can be less than 600KB" because it uses the system webview instead of bundling a browser engine. — [Tauri docs](https://v2.tauri.app/start/)

### Inferences

- On an RTX 5070 (Blackwell), the Vulkan ggml build avoids the CUDA/cuDNN version matrix entirely, at some speed cost versus CUDA. A CUDA build or a CTranslate2/ONNX Runtime CUDA EP gets more speed but needs a CUDA 12.8+ runtime for Blackwell, which means hundreds of MB of DLLs. That tradeoff is not directly measured in sources found here.
- Rust/Tauri gives direct Win32 access (hooks, clipboard delayed rendering, SetWindowPos) in-process. Electron needs helper executables for the same.

### Gaps

- No primary benchmark of Vulkan vs. CUDA whisper.cpp on RTX 50-series was found in this pass. DirectML/ONNX Runtime usage by these tools was not found. Installer sizes for Handy and OpenWhispr were not measured.

## 8. Architecture: in-process vs. local server; warm vs. on-demand models

### Takeaway

Handy runs inference in a **supervised child process** (same executable with a worker flag). A GPU driver crash then kills only the worker, and the supervisor retries on CPU. It has a configurable idle-unload timer. Server-style designs (Speaches, formerly faster-whisper-server; Kokoro-FastAPI) expose OpenAI-compatible `/v1/audio/transcriptions` and `/v1/audio/speech` with per-model TTLs. Whispering acts as a client to any OpenAI-compatible endpoint.

### Cited Findings

- **Handy engine supervisor:** "All transcribe.cpp native code (backend init, device enumeration, model load, inference, streaming) runs in a child process: the Handy executable re-launched with WORKER_FLAG. A GPU driver fault, GGML_ASSERT abort, or hang then kills only the worker… recovers from crashes and hangs (retrying in a CPU-only worker when the GPU was at fault)… At most one worker holds a model at a time, and it lives exactly as long as that model, so unloading returns all of its CPU and GPU memory to the OS." It uses a framed request/response protocol over stdin/stdout. — [Handy engine_supervisor/mod.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/engine_supervisor/mod.rs)
- **Handy's `ModelUnloadTimeout`:** Never, Immediately, 2/5/10/15 min. An idle watcher keeps the timer fresh while recording "so the model is never unloaded mid-session". — [Handy settings.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/settings.rs); [Handy managers/transcription.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/managers/transcription.rs)
- **Handy's transcription hook:** an executable at `hooks/transcription` receives text on stdin and returns text on stdout. It has a 30 s timeout and falls back to the original. — [Handy README](https://github.com/cjpais/Handy)
- **Speaches config:** `stt_model_ttl` and `tts_model_ttl` default to 300 s (-1 means never unload, 0 means unload after each use). `vad_model_ttl` defaults to -1. It supports `preload_models`, `whisper.inference_device=auto` and `compute_type` (e.g., int8). — [Speaches configuration](https://speaches.ai/configuration/)
- Speaches (formerly faster-whisper-server) uses faster-whisper for STT and Kokoro/Piper for TTS, as a drop-in for OpenAI's audio endpoints, with a Realtime WebSocket API at `/v1/realtime`. This comes from a third-party summary and should be verified against the repo. — [Speaches docs (search summary)](https://speaches-ai.github.io/speaches); Kokoro-FastAPI is a Dockerized FastAPI wrapper for Kokoro-82M — [Kokoro-FastAPI](https://github.com/remsky/Kokoro-FastAPI)
- **Whispering's server client:** it sends audio to `POST <base>/audio/transcriptions` and cleanup to `POST <base>/chat/completions` from Rust (not the webview), keeping API keys in the OS credential store. — [Whispering servers.rs](https://github.com/EpicenterHQ/epicenter/blob/main/apps/whispering/src-tauri/src/servers.rs)

### Inferences

- With 12 GB VRAM (RTX 5070), keeping STT (e.g., Whisper large-v3-turbo or Parakeet) and Kokoro warm at once is feasible. Warm models remove first-use latency, and an idle TTL frees VRAM for games. Putting inference in a separate process (Handy) or local server (Speaches) isolates driver crashes and lets the tray UI stay light.
- An OpenAI-compatible local endpoint lets the same UI swap engines (whisper.cpp server, Speaches, Kokoro-FastAPI) without code changes.

### Gaps

- The Wyoming protocol (Home Assistant) was not researched in this pass. Kokoro-FastAPI streaming/chunking details were not verified.

## 9. Privacy and security considerations

### Takeaway

The risky primitives are the global LL keyboard hook (keylogger-shaped), synthetic input, and transient clipboard writes. The mitigations seen in the code are: never logging key identities, marking transient clipboard data so Windows clipboard history and cloud sync and clipboard managers ignore it, restoring only when the sequence number is unchanged, and keeping API keys in the OS credential store.

### Cited Findings

- **Handy registers these clipboard formats on its transient paste data:** `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory = 0` and `CanUploadToCloudClipboard = 0`. Windows clipboard history (Win+V), cloud clipboard and monitors therefore do not record the transcript or swap. — [Handy paste_tx/windows.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/paste_tx/windows.rs)
- Handy restores the clipboard only if `GetClipboardSequenceNumber()` still matches, "so we never clobber a newer user copy". OpenWhispr likewise skips the restore "because clipboard changed". — [Handy paste_tx/windows.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/paste_tx/windows.rs); [OpenWhispr clipboard.js](https://github.com/OpenWhispr/openwhispr/blob/main/src/helpers/clipboard.js)
- Handy's keyboard diagnostic is "count-only… Only event kinds are counted — key identity is never logged or returned." — [Handy secure_input.rs](https://github.com/cjpais/Handy/blob/main/src-tauri/src/secure_input.rs)
- Whispering keeps the server API key in the OS keychain or credential store. "the page… never reads one back", and requests are made from Rust so the webview's CSP can allow no network origins. — [Whispering keys.rs / servers.rs](https://github.com/EpicenterHQ/epicenter/blob/main/apps/whispering/src-tauri/src/servers.rs)
- UIPI exists to stop lower-integrity apps from sending messages or installing hooks into higher-integrity ones. UIAccess (signed + secure location) is the sanctioned bypass, and Project Zero notes that location-check bypasses enable DLL-planting attacks. — [UIA Security Overview](https://learn.microsoft.com/windows/win32/winauto/uiauto-securityoverview); [Project Zero 2026](https://projectzero.google/2026/02/windows-administrator-protection.html)
- Wispr Flow excludes password, sensitive and banking fields from context, and screenshots are a separate opt-in. — [Wispr Flow docs](https://docs.wisprflow.ai/articles/4678293671-feature-context-awareness)

### Inferences

- For a local tool: skip context reading on UIA `IsPassword` fields, set the three clipboard-exclusion formats, avoid logging transcripts by default, sign binaries (this reduces SmartScreen/AV friction for hook + SendInput apps), and do not run elevated.

### Gaps

- I found no primary source documenting specific antivirus or Defender detections of voice tools for LL hooks. SmartScreen reputation effects on unsigned builds are implied (OpenWhispr ships an `electron-builder.unsigned-win.json`) but were not documented.
