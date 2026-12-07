# Voice notes: design spec

Date: 2026-12-07. Revision 5.

Revision 2 answered an adversarial review against the code (32 findings: 4 critical, 15 important, 13 minor). Revision 3 answers a second review (16 findings: 2 critical, 6 important, 8 minor): the default shortcut becomes Win+Alt+V, because a modifier-only Shift+Win would swallow the Shift of Win+Shift+S; retention keeps its own list of the entries it created; only mono Ogg Opus files count among Ogg files; one size cap; the card's resize protocol; and moving the saved file to the Recycle Bin is deferred to a follow-up, which keeps every file in Downloads as WhatsApp saved it.

Revision 4 follows the owner's live tests in Chrome and Edge (every pick saved the note in 0.2–0.4 s). The owner asked that the audio not be left in Downloads **[owner]**: "we must make it so that the audios are autodeleted once transcribed, else we'll be filling the user's download folder with garbage files". A file the shortcut made WhatsApp save now goes to the Recycle Bin once its text is in History (§5.4), with the reviewed design that revision 3 deferred. The owner also found the browser's download popup awkward; the card shows once how to turn it off (§5.6). Stress tests changed one rule: a file another process still holds open for writing isn't complete (§5.2).

Revision 5 follows the owner's second live test (both revision-4 changes worked): "you can only close the voice note transcript by clicking the X button, but I actually would do it such that you can also click outside of it and that closes it just as the app closes right now" **[owner]**. A click outside the card now closes it (§5.6).

Status: the owner made the builder the lead for this feature ("take the reins from here and do all the process that we've done before with the testing and everything"). Choices the owner made are marked **[owner]**. Choices the builder made are marked **[builder call]**.

Background: two research reports, [Transcribing voice notes on screen](../../reports/Transcribing%20voice%20notes%20on%20screen.md) and [Transcribing social media videos](../../reports/Transcribing%20social%20media%20videos.md). GitHub issue #11 tracks the feature.

## 1. Intent

The owner gets WhatsApp voice notes and wants to read them instead of playing them: "go to a WhatsApp conversation, see an audio there, and click it or something to transcribe it. I don't want to play it" **[owner]**. The text should appear without the owner leaving the chat.

Scope **[owner]**: messengers that let the user save a voice note as a file (WhatsApp, Telegram, Signal and the like). Social media and video sites (YouTube, Reddit, X, Instagram, TikTok, Facebook, LinkedIn, Twitch) are out: they don't offer the audio as a file, and every route to it plays it, downloads it against their terms, or needs a browser extension. Capturing whatever the computer plays is out **[owner]**.

Who it is for: the owner first, then friends. Windows. English and Spanish.

### Probe on the owner's machine (2026-12-07)

With the owner's consent, on a chat the owner chose, in WhatsApp Web in Chrome:

- **Saving needs nothing from us.** Right-click a voice note, then "Descargar", and Chrome writes `WhatsApp Ptt 2026-12-05 at 15.48.07.ogg` to Downloads: Ogg Opus, mono, 48 kHz, 237 KB for 1:34 (about 20 kbit/s). The app already decodes Ogg Opus.
- **Voice notes are visible to UI Automation, even with the window minimized.** Each message is a `DataItem`. A voice note's row holds a `Slider` named "Barra deslizante de progreso de nota de voz" whose value reads `0:00/1:34` (position and length), and a play or download button ("Reproducir mensaje de voz", "Descargar mensaje de voz").
- **The message menu can be used through UI Automation without touching the mouse or keyboard.** While the pointer rests on a message, its row gains a group "Acciones de mensajes" with a `Menu`: six reaction buttons (toggles), then "Reaccionar al mensaje de …", "Responder al mensaje" and "Abrir opciones del mensaje". Invoking "Abrir opciones del mensaje" opens a menu of `MenuItem`s: Responder, Copiar selección, **Descargar**, Reenviar, Fijar, Destacar, Reportar, Eliminar. Invoking "Descargar" saved the voice note 170 ms later.
- The hover group exists only while the pointer is over that message. Hit-testing the waveform returns the whole document, not the row.
- WhatsApp Desktop 2.2647 is installed too (it wraps the same web app and runs as `WhatsApp.Root.exe`), but the owner uses WhatsApp Web in the browser only **[owner]**. The design targets the browser; WhatsApp Desktop stays in the window check, unverified, since it runs the same web code.

No screenshot of the owner's chat was kept.

## 2. Goals, non-goals, anti-goals

Goals:

- **G1. Save it, read it.** A voice note the user saves from a messenger is transcribed by itself, and the text shows in a card. With the speech model loaded, within 2 s of the file landing for a 2-minute note.
- **G2. One key on WhatsApp.** With the pointer on a WhatsApp voice note, one shortcut saves it through WhatsApp's own menu and shows its text beside it. Nothing plays, the mouse doesn't move, no keys are sent.
- **G3. Faithful text.** What the person said, not rewritten, in the user's spoken languages (as dictation detects them), with My words and learned words spelled right.
- **G4. Nothing leaves the machine**, and the app adds no network traffic. WhatsApp's download is WhatsApp's.
- **G5. Never in the way.** The card doesn't take focus, doesn't cover the voice note or the box where the user types, and stays until the user closes it. Dictation always comes first.

Non-goals:

- Social media and video sites, capturing played audio **[owner]**.
- Telegram, Signal and others through the shortcut: they work through saving (G1). Issue to open **[builder call]**.
- Telling speakers apart, summaries, translation, replies.
- Reading WhatsApp's own transcript (not offered on Web or Desktop in the owner's language today).
- A file saved somewhere other than Downloads. Dropping a file on the panel already transcribes it (upstream).
- macOS and Linux: the setting and shortcut are Windows only, unbound elsewhere, like read aloud.

Anti-goals:

- Reading WhatsApp's private storage, linking a second WhatsApp client, or injecting into WhatsApp Web.
- Clicking, typing, moving the mouse, focusing a window, or invoking anything in WhatsApp other than the message's options button and its Download item, matched by exact label (§5.3). In particular, never a reaction: the other person would see it.
- Deleting or moving any file in Downloads that the app didn't cause. A note the user saved by hand stays, even after it is transcribed: they chose to keep it. Only the file a Win+Alt+V press made WhatsApp save goes to the Recycle Bin, never deleted outright (§5.4).
- Logging or storing any original file name, path in Downloads, label, chat name or transcript text in logs. Logs hold counts, durations, entry ids and fixed reason strings.
- A card that takes focus or hides the chat.

## 3. Constraints and facts from the code

- **File transcription is built** (upstream, `managers/transcription_jobs.rs`). `TranscriptionJobManager::transcribe_file(path)` decodes the whole file into memory (`decode_audio_file`), writes it as a 16 kHz WAV into the recordings folder, adds a History entry (`save_file_entry(file_name, source_name)`, `source_name` = the file's name, `post_process_requested = false`) and queues it. One job at a time, in chunks, each waiting while a dictation runs; cancel; events `TranscriptionJob { entry_id, Queued | Running{percent} | Finished | Failed{error} }`. `Queued` is emitted inside `transcribe_file`, before the caller has the id. `Finished` also means cancelled. A failure raises `FileTranscriptionFailed` (Error level); each success clears `NoticeSource::File`. `Failed.error` is an English string.
- **History never removes file entries** (`history.rs:315`; count and time cleanup select `source_name IS NULL`). Only `delete_history_entry` does, after cancelling the job. So file entries and their WAVs are kept forever unless something deletes them.
- **Upstream logs the path it decodes**: `decode.rs:116-121` at debug, and the default file log level is Debug; `decode.rs:39` puts the path in its error.
- File jobs get My words and learned words (`vocabulary/active.rs:1451`).
- With no model loaded, `transcribe_in_chunks` starts a load; with none installed it fails ("Model is not loaded"). The model unloads after a job only under `ModelUnloadTimeout::Immediately`; otherwise the idle timeout applies.
- The panel's Advanced page shows History, which lists file entries with Copy (`HistorySettings.tsx`).
- **UI Automation.** `selection/uia.rs` serves only the focused element's selection (100 ms per call). `vocabulary/capture.rs` runs a whole tree walk as one job on its own worker under a deadline (`Budget`, `ABANDON_AFTER`, generation and abandon). `selection::uia::create_automation()` is reusable.
- **Shortcuts.** `handy-keys` matches modifiers exactly and fires as soon as they match; a joining modifier doesn't cancel a chord. `ctrl+super` is dictation (HoldOrToggle: a tap locks recording on), `alt+super` is read aloud, fired on the release of a clean tap (`actions.rs:1129-1139`), listed in `is_chord_hotkey` (`shortcut/handy_keys.rs:444-450`). AltGr reads as `alt`.
- **Overlay hint.** `overlay::show_overlay_hint(app, key)` shows a short muted pill for 2 s (`HINT_HOLD`), keys under `overlay.hint.*`, nothing when the overlay is off; text must fit 215 px of 12 px text.
- **Our windows.** The overlay is a `WebviewWindowBuilder` window with `focusable(false)` (tao: `WS_EX_NOACTIVATE`, so it never activates; clicks on its buttons still arrive, as the overlay's buttons show), placed with native `SetWindowPos` in physical pixels and re-placed after `show()` (tao's DPI handling clobbers the first placement), `HWND_TOPMOST` with `SWP_NOACTIVATE`, sizes multiplied by the text scale. Windows need an entry in `capabilities/default.json` and a Vite input. In an unfocused page `navigator.clipboard` fails.
- AGENTS.md: fork code in our own modules, small hooks into upstream files; no new network traffic; Rust sends codes; all UI text through i18n with keys in every locale; sentence case.

## 4. Approaches considered

1. **The messenger's own Download, then the app picks the file up** (chosen as the base). Works in every messenger that saves a voice note, browser or desktop app, with no app-specific code and no terms risk. Costs the user a right-click and a click.
2. **A shortcut that drives WhatsApp's own menu through UI Automation** (chosen, on top of 1). Proven on the owner's machine. One key, and the app knows which bubble the text belongs to. Depends on WhatsApp's labels, which change; WhatsApp only. When it can't find exactly what it needs it says so, and 1 still works.
3. **Read the audio from WhatsApp's cache** (rejected): another app's private storage, undocumented, against the terms.
4. **A WhatsApp Web browser extension** (rejected): browser only, installed outside the stores, breaks with WhatsApp releases.
5. **Capture the audio while it plays** (rejected by the owner).
6. **A second WhatsApp client** (rejected): WhatsApp bans numbers that link one.

For transcription, two ways were weighed **[builder call]**: our own job loop around `transcribe_in_chunks`, or upstream's file jobs. Upstream's jobs already handle decoding, chunking, dictation priority, cancel, progress, the model hold and the vocabulary hook; a second loop would fight them over the model hold (`set_job_active` is one flag). Upstream's jobs win, with the three gaps closed in §5.5: a neutral copy (logging and stored names), our own retention, and reading the entry when a job ends.

## 5. Design

```
 WhatsApp / Telegram / Signal          Local Voice (voice_notes)
 ------------------------------        -----------------------------------------------------------
 user: right-click > Download  ─┐
                                ├──>  Downloads ─> watch (5.2) ─> claim? (5.4) ─> neutral copy ─> file job (5.5) ─> card (5.6)
 shortcut on a WhatsApp note ───┘        ^
   pick (5.3): find the note,            │
   invoke Options > Download ────────────┘
```

New module `src-tauri/src/voice_notes/` **[builder call]**: `watch` (folder watcher), `pick` (the shortcut, its own UIA worker), `claim` (matching a pick to its file), `card` (the window: creation, placement, commands), `store` (retention), `mod` (wiring). New frontend entry `src/voicenote/` for the card.

Hooks into upstream files, each a few lines: `settings.rs` (setting and default binding), `actions.rs` (`ACTION_MAP` entry), `lib.rs` (start the module, register commands with specta), `capabilities/default.json`, `vite.config.ts`, `overlay.rs` (two helpers made `pub(crate)`), `GeneralPage.tsx` (the switch and the shortcut), `src/overlay/RecordingOverlay.tsx` (the hint type), locales, AGENTS.md, `docs/architecture.md`. Job events are listened to with `TranscriptionJob::listen_any`, no hook.

### 5.1 Words

- A **voice note** is an audio file the user saved from a messenger, or the one the shortcut saves.
- The **card** is the small window that shows voice notes and their text.
- A **pick** is one press of the shortcut; a **claim** is a pick waiting for its file.

### 5.2 Watching saved voice notes (G1)

- **Where.** Downloads from the Known Folder API (`FOLDERID_Downloads`, through Tauri's `download_dir()`, so a moved or OneDrive-redirected folder works), and its `Telegram Desktop` subfolder (Telegram's default). Top level only. If Downloads can't be resolved, the watcher doesn't run and the switch's description says so.
- **When it runs.** While the setting is on, once onboarding is done and a speech model is installed. Each start, including turning the setting on and a model finishing its download, takes a fresh baseline: files present then are never taken. A note saved before that is not transcribed by itself (it can be dropped on the panel).
- **What counts.** A new file with extension `.ogg`, `.opus` or `.oga` whose first page is Ogg Opus with one channel (`OggS`, then `OpusHead` with channel count 1, read from its first 64 bytes): that is the voice-note format of WhatsApp and Telegram, and it leaves out music, Vorbis sound effects and most podcasts. Or any other audio extension the decoder takes (`.m4a`, `.mp3`, `.aac`, `.wav`, `.weba`; the decoder has no AMR codec) when its name starts with `WhatsApp Audio`, `WhatsApp Ptt` or `signal-` (Signal's naming is unverified) **[builder call]**.
- **Not yet.** Partial names (`.crdownload`, `.part`, `.tmp`, `.partial`, `.download`) are never taken. A file is complete when its size, read through its own handle (a directory listing can report a stale size while it is written), is above zero and unchanged between two looks 250 ms apart, and it opens for reading while no other process holds it open for writing (opened with a share mode that lets no writer in; a sharing violation means a writer is still at it, so it stays a candidate without timing out, however slow the writer). Until then it stays a candidate, for at most 30 s: a 0-byte placeholder (Firefox), a file still growing, one not yet readable. Cloud placeholders (attributes `RECALL_ON_DATA_ACCESS`, `RECALL_ON_OPEN` or `OFFLINE`) are skipped.
- **How.** Every 250 ms the watcher reads the two folders' last-write times (through the folder's own handle), which change on create, delete and rename; it lists a folder only when its time changed, and re-checks candidates by handle **[builder call]**. Simpler and more robust than change notifications (which can be lost on cloud folders), and nearly free when nothing changes. The `Telegram Desktop` subfolder is looked for on each tick, since it may appear later. Accepted: on a FAT or exFAT Downloads drive, times have 2 s steps, so a second file within the same 2 s can be missed.
- **Taken once.** Files taken are remembered by path, size and creation time for the session (Windows rewrites the modified time of a file that didn't change, when it adds the Mark of the Web); entries whose files are gone are pruned.
- **Too big.** A file over 32 MB isn't transcribed by itself; its card item says "Too long for a voice note. Drop it on Local Voice to transcribe it." (the panel's drop has no cap) **[builder call]**. The decoder has no cheap length probe and decodes the whole file into memory; 32 MB is over 3 hours of WhatsApp's Opus and about 30 minutes of MP3 at 128 kbit/s.
- **Setting.** "Transcribe voice notes I save", on by default, in General (Windows) **[builder call]**: it is the whole feature for messengers other than WhatsApp, it only acts on files saved while the app runs, and it adds no network traffic. Turning it off mid-job lets running and queued notes finish and takes no new ones.

### 5.3 The voice-note shortcut (G2)

A new binding, `transcribe_voice_note`, default `alt+super+v` (Win+Alt+V) on Windows, unbound elsewhere **[builder call]**. It holds a real key, so `handy-keys` blocks only that exact combination and no modifier is swallowed. A modifier-only Shift+Win was rejected: `handy-keys` swallows the modifier that completes such a chord, so Win+Shift+S (the screenshot tool), Win+Shift+arrows and the Copilot key (Win, Shift, F23) would break. Win+Alt+V was free on the owner's machine (`RegisterHotKey` succeeded; Win+Shift+V, Win+Ctrl+V and the Game Bar's Win+Alt+R, T and K are taken). Pressing V while Alt+Win is held already voids read aloud's tap, because read aloud is listed in `is_chord_hotkey`. It fires on press, shown in General with the other shortcuts.

It does nothing while a dictation or read aloud runs, or while a pick or claim is open. With no speech model installed or one downloading, it shows the hint "Speech model isn't ready" and doesn't press anything.

On a press:

1. **Is it WhatsApp?** Without UI Automation: `WindowFromPoint` at the pointer, its root window (`GetAncestor(GA_ROOT)`), the process image name. It is WhatsApp if the process is `WhatsApp.Root.exe`, or Chrome, Edge, Brave or Firefox with "WhatsApp" in the window title. Otherwise: hint "Point at a voice note", and stop. No UI Automation call is made in any other app.
2. **Find the note.** On the pick's own UIA worker (one job, modelled on `vocabulary/capture.rs`, `create_automation()` reused): `ElementFromPoint`. If that gives the document or a pane, search its descendant `DataItem`s whose rectangle contains the pointer, within the budget. Walk up at most 12 parents to a `DataItem`. It is a voice note if the row holds a `Slider` whose value reads `m:ss/m:ss` or `h:mm:ss/h:mm:ss`; the second part is the note's length. Budget for this step: 400 ms. If none: hint "Point at a voice note".
3. **Open its options.** In the row, find a `Button` whose name is exactly one of the known "message options" labels, and invoke it. No fallback by position: the same menu holds the reactions.
4. **Choose Download.** Within 1 s, find in the same root window a `MenuItem` whose name is exactly one of the known "Download" labels, and invoke it. If none appears, invoke the options button again to close the menu, and hint "Couldn't save this note".
5. **Claim** (§5.4), and open the card with a "Saving" item beside the bubble.

The labels table is one constant in `pick`, from the probe and WhatsApp's translations: options ("Abrir opciones del mensaje", "Open message options"), Download ("Descargar", "Download"). English labels are checked on the device before release (§7). Other languages fail safely with the hint; adding one is one line.

The pick reads only control types, rectangles, the slider's value and the names of buttons and menu items it compares. It never reads message text, never moves the mouse, clicks, types or focuses. The whole pick is abandoned after 3 s.

Hints use the overlay's hint pill (keys `overlay.hint.pointAtVoiceNote`, `overlay.hint.couldNotSaveVoiceNote`, `overlay.hint.modelNotReady`; the hint type in `RecordingOverlay.tsx` gains them). With the overlay turned off they don't show; the switch's description explains the shortcut.

**A browser slow to answer [builder call].** When the browser didn't answer in time (the pick abandoned past its budget, or the find cut off by its 400 ms budget rather than finding no note), the hint is "WhatsApp was slow. Press again." (short enough for the hint pill) (key `overlay.hint.whatsappSlow`), not "Couldn't save this note": the owner's first press after a long idle was dropped this way once (2026-12-07, not reproduced). No automatic retry: by then the chat may have scrolled and another note may be under the point. Each press logs, at debug level, how many ms each stage took (checks, window lookup, worker start, element under the pointer, the note found, the menu, Download), so the next occurrence shows where it stalled.

### 5.4 Claiming (G2)

A claim holds: the time Download was invoked, the note's length from the slider, the bubble's rectangle and the WhatsApp window's rectangle. The first voice-note file the watcher takes within 10 s, named `WhatsApp Ptt …` or `WhatsApp Audio …` and created after the invoke, belongs to it: its card item takes the claim's position and length. If the setting is off, the claim runs its own watch of Downloads for those 10 s (with a fresh baseline at the invoke).

If no file comes within 10 s, the card's Saving item says "WhatsApp didn't save it to Downloads" (a Save As dialog, or a browser set to ask where to save).

**Tidying the saved file [owner].** When a claimed note's transcript is in History (its job finished with text), its file in Downloads goes to the Recycle Bin. History keeps its own copy of the audio (the WAV every file job saves), so the note can still be played or transcribed again from there. All of these must hold, or the file stays:

- the file was claimed by a press (never a file taken without a claim);
- its decoded length matches the slider's length within 1 s, when the slider gave one;
- it still has the path, size and creation time it had when it was taken;
- the job finished with text (a failed, cancelled or too-long note keeps its file, so the user can try again);
- the volume has a Recycle Bin (`SHQueryRecycleBinW` on its root succeeds) and the move is a recycle: `IFileOperation::DeleteItem` with `FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT` and `FOFX_RECYCLEONDELETE`, on its own short-lived STA thread. If the bin can't take it, the file stays; a delete that can't be recycled would be permanent.

Failures are logged with fixed strings and never shown: the worst case is a file left in Downloads, as before.

### 5.5 Transcription (G3)

1. **Neutral copy.** The taken file is copied into the app's own folder (`<app data>/voice_notes/<millis>/`, through the portable-aware data directory) as `Voice note from WhatsApp.<ext>` (or Telegram, Signal; `Voice note.<ext>` when unknown), so upstream's debug log, its errors and History's `source_name` hold only that name **[builder call]**. The copy is deleted once `transcribe_file` returns: by then the recording is in the recordings folder and the job reads only that. The whole `voice_notes` folder is emptied at start, in case a crash left a copy. The app is: WhatsApp from a claim or a `WhatsApp ` prefix, Telegram from the `Telegram Desktop` folder, Signal from a `signal-` prefix, else unknown.
2. **Queue.** `transcribe_file(copy)` runs off the main thread. It returns the History entry; the module registers its id, then reads the entry to reconcile events that came before.
3. **End.** On `Finished` the module reads the entry: text means done; a missing entry or empty text means cancelled. `Failed` shows on the card as "Couldn't transcribe it". Upstream's notice stays as it is, including its clear of `NoticeSource::File` on success (accepted: it can clear a notice about a dropped file).
4. **No cleanup.** File jobs don't run cleanup. Right here: it's someone else's speech, cleanup's prompt is written for the user's own dictation, and a long note exceeds its length cap.
5. **Retention.** The module records the ids of the entries it created in its own small store (`voice_notes.json`, through `tauri-plugin-store`), and only ever deletes those **[builder call]**. After each note finishes and at start, it keeps the newest 10 finished ones and deletes older finished ones (cancelling first, then deleting, as the `delete_history_entry` command does), skipping entries the user starred and any entry still waiting, transcribing or on the open card. At start it also deletes its own entries with empty text (left by a quit mid-job) and drops ids whose entries are gone. History shows the kept ones, with Copy.
6. **No model.** If no speech model is installed or one is downloading, the item says "Speech model isn't ready" and nothing is queued (no notice: nothing the user did failed).
7. Errors from `transcribe_file` are never logged with their text (they can hold paths); the module logs a fixed reason.
8. Accepted side effects of upstream's jobs: while a voice note is queued, switching the speech model is locked (as for a dropped file); a successful note clears a File notice about a dropped file.

### 5.6 The card (G5)

**Window.** Label `voice_notes_card`, built like the overlay: no decorations, transparent, `focusable(false)`, `focused(false)`, `skip_taskbar(true)`, `HWND_TOPMOST` with `SWP_NOACTIVATE`. Added to `capabilities/default.json` and as a Vite input; i18n set up and the language synced like the overlay. Width 360 logical px times the text scale. Its height follows the content, because a transparent area would still catch clicks meant for WhatsApp: the page measures its content and calls `voice_notes_card_height(px)`; Rust clamps it to 72..360 logical px, converts with the monitor's scale and the text scale, and re-places the window keeping its bottom edge (the card grows upward). The window is built hidden and shown only after the first height report. Placement in the target monitor's physical pixels with native `SetWindowPos`, repeated after `show()`. Past 360 px the list scrolls (the mouse wheel reaches a window that isn't active, with Windows' default setting).

**Where.**

- From a pick: beside the bubble, on the side with room inside the WhatsApp window (left of outgoing notes at the right edge, right of incoming ones), bottom aligned with the bubble's bottom so it grows upward, and never over the window's bottom 100 logical px (the typing area). If no side has room: the corner below.
- Otherwise: the bottom-right corner of the work area of the monitor the pointer is on, above the taskbar, its bottom lifted by the same 100 logical px so it never covers a maximized messenger's typing box or send button (G5).
- A new note moves the card to that note's position.

**What it shows.** Voice notes since it was opened, newest first. Each item: the app it came from (a code from Rust, shown through i18n), its length when known, and its state:

- Saving (a pick, before the file lands), or "WhatsApp didn't save it to Downloads";
- Waiting (queued, or behind a dictation);
- Transcribing, with a progress bar and Cancel;
- the text, selectable for reading, with a Copy button;
- "Couldn't transcribe it";
- "Speech model isn't ready";
- Too long for a voice note: drop it on Local Voice.

**Actions.** Copy writes the text through a Rust command (`tauri-plugin-clipboard-manager`), because the card never has focus. It is an ordinary copy, so it shows in Win+V history like any copy the user makes. Cancel cancels that note's job and deletes its entry. × closes the card, cancels its unfinished notes and deletes their entries; finished ones stay in History. **The download popup tip.** Chrome and Edge show their download popup when WhatsApp saves the note. The app can't hide it cleanly (closing it through UI Automation would still flash, and break with the browser's next layout) **[builder call]**. After the first note a press saved, the card shows a one-time tip under that note: "To hide the browser's download popup: in Chrome, Settings → Downloads → turn off "Show downloads when they're done"; in Edge, Settings → Downloads → turn off "Show downloads menu when a download starts"." with a "Got it" button. Got it, or × on the card, marks it shown for good (key `download_tip_shown` in `voice_notes.json`).

**Closing by clicking outside [owner].** A mouse button press (left, right, middle, or a side button) anywhere outside the card closes it as × does, including the tip rule. The press is never swallowed: it still reaches what the user clicked. While any item on the card is unfinished (Saving, Waiting or Transcribing), an outside press does nothing **[builder call]**: a click back into the chat right after Win+Alt+V must not cancel the note being transcribed; once every item is finished, the next outside press closes the card. A press within 250 ms after an item finished or was added doesn't count either: the user pressed before seeing it. Clicks on the card itself (text, Copy, Cancel, Got it, the scroll area) never close it. How: a low-level mouse hook (`WH_MOUSE_LL`) on its own thread with a message loop, installed only while the card is shown and removed when it hides. Its callback does no more than compare the press point with the card's window rectangle (physical pixels, kept current on every move and resize) and forward an "outside press" to the module thread, then calls the next hook; it never blocks.

Nothing else closes the card by itself (no timeout, no closing when the user switches apps), and it stays on top of other apps until closed.

**Focus.** Showing, moving or clicking the card never takes focus. Ctrl+C after selecting text goes to the foreground app, which is why Copy exists.

### 5.7 Settings and help

In General (Windows only), under the existing items:

- the switch "Transcribe voice notes I save", described as "When you save a voice note to Downloads, its text appears in a card. Or point at a WhatsApp voice note and press [shortcut]." When Downloads can't be found, the description says so;
- the shortcut, in the shortcuts list with the others.

No separate page: past voice notes are in History **[builder call]**.

### 5.8 Failures

- Transcription failures: upstream's `FileTranscriptionFailed` notice, plus the card item.
- A file the watcher took that can't be decoded: the card item "Couldn't transcribe it", and `notices::raise(FileTranscriptionFailed)` with no detail (the detail could hold a path). AGENTS.md: a failure the user didn't watch happen is a notice.
- The shortcut's misses: the overlay hint (an answer to the key press), or the card item for the late "didn't save".
- No model: the card item only.

## 6. Privacy

- Nothing is sent anywhere. The only download is WhatsApp's, to the user's Downloads.
- The watcher reads two folders' times, names, sizes and attributes, the first 64 bytes of Ogg candidates, and opens only the files it takes.
- The pick checks the window's process and title without UI Automation, then reads control types, rectangles, one slider value and a few button and menu names, only in WhatsApp, only on the key press.
- Logs: counts, durations, millisecond timings, entry ids, fixed reasons. Never original file names, Downloads paths, labels, window titles or text.
- Stored: the last 10 voice notes' text and WAV, in History, under a neutral name, plus their ids in `voice_notes.json`. The copy in app data lives only while it is decoded. Nothing in Downloads is moved or deleted.

## 7. Testing and gates

**First, on the device** (before building `pick` for it): the English labels (the owner switches WhatsApp Web to English for a minute, if it allows); the time the `DataItem` search takes in Chrome. WhatsApp Desktop, Firefox and Brave aren't used on the owner's machine; their support stays unverified, and Edge is checked once. Results recorded in the plan's ledger; the design adjusts if they differ.

**Unit tests:**

- watch: extensions and names; partial names; renamed `.crdownload`; Firefox 0-byte then `.part` then final; growing then stable; 30 s timeout; baseline files; cloud attributes; taken twice; pruning; size caps. Through a fake folder.
- the slider parser (`0:00/1:34`, `1:02:03/1:10:00`, `0:12`, junk).
- pick on fake trees: a voice row; a text row; the document hit then the `DataItem` search; no hover group; a menu without Download; English and Spanish labels; a reaction-only menu (nothing invoked); the 12-parent limit; non-WhatsApp processes (no UIA call made).
- claim: in time; late ("didn't save"); a hand-saved file created before the invoke (not claimed); a second press during a claim (ignored); the setting off (own watch).
- neutral copy: the name passed to `transcribe_file` never contains the original stem.
- retention: 12 finished notes → 10 kept; 20 queued with 1 finished → none deleted; a starred one kept; a dropped file named `Voice note 3.m4a` untouched (not in the store); empty-text entries of ours deleted at start.
- Ogg header: mono Opus taken; stereo Opus, Vorbis, truncated header skipped.
- card placement: incoming and outgoing bubbles, no room either side, the typing area, clamping, two monitors with different scaling.
- the shortcut: `alt+super+v` is the Windows default and parses; unbound elsewhere.

**Accuracy** (`#[ignore]` on-device test, like the vocabulary bench): the bench's Kokoro sentences, English and Spanish, each as WAV and as Ogg Opus mono 48 kHz at 20 kbit/s. Gate: word error rate on Opus within 1 point of WAV.

**Timing gates** (RTX 5070, Parakeet TDT 0.6B v3 loaded): file landing to text on the card ≤ 2 s for a 2-minute note (reported cold too); shortcut press to Download invoked ≤ 500 ms; watcher idle cost below 0.1 % of one core with 5,000 files in Downloads.

**Stress:** 20 notes saved at once; a file over 32 MB ("too long"); a 3-hour WAV; a corrupt `.ogg`; a 0-byte file; a file locked by another process; a download growing for 20 s; dictating while a note transcribes; Cancel; × with notes queued; quitting mid-job and restarting; turning the setting off mid-job; a file arriving during the model download; the shortcut pressed 10 times quickly; Chrome's "multiple downloads" prompt after repeated picks; Win+Alt+V while Alt+Win read aloud would otherwise fire (read aloud must not); Win+Shift+S and the Game Bar shortcuts still work with the app running.

**On the device** (owner's consent, a chat the owner chooses): WhatsApp Web in Chrome, and in Edge; a played note and a never-loaded one; a note half out of view; incoming and outgoing notes; the card on each monitor; Copy with WhatsApp in front; screenshots of every card state (the card only, never the chat); a recording of the whole flow.

## 8. Documentation

- `docs/architecture.md`: a "Voice notes" section: module, flow, privacy, the labels table and how to update it when WhatsApp changes.
- AGENTS.md: `src-tauri/src/voice_notes/` and `src/voicenote/` in "Where our code lives".
- README: one paragraph and the shortcut.
- `docs/benchmarks/voice-notes.md`: accuracy and timing results.
- i18n: card states, app names, hints, the setting, the binding's name and description, in English and Spanish, and present in every locale.
- Issues for later: the speech engine's occasional slow decoding (seen in debug and release, per-step times 100× the usual, not reproduced on demand); Telegram and Signal through the shortcut; files in Explorer; WhatsApp's own transcripts when they reach Web.
