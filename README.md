# Local Voice

Dictate into any app, and have any text read aloud, on your own PC. Speech recognition, text clean-up and
the voice all run on your graphics card. Nothing you say or select leaves the computer.

<p>
  <img src="docs/screenshots/panel-home-light.png" alt="The Local Voice panel: Ready, hold Ctrl Win to dictate, tap Alt Win to read aloud, and a box to try it in" width="300">
  <img src="docs/screenshots/panel-settings-general.png" alt="General settings: microphone, shortcuts, languages and clean-up" width="300">
</p>

## What it does

- **Hold Ctrl + Win and talk.** Let go, and what you said is typed where your cursor is, in any app. A
  short tap starts hands-free dictation; tap again to stop.
- **Select text and tap Alt + Win.** Local Voice reads it aloud. Tap again, or press Esc, to stop.
- **Add the names it gets wrong.** Put names, products and jargon in My words and dictation helps spell them as you
  wrote them. "Use words on screen" (off until you turn it on) also picks up names from the app you are
  dictating into. Nothing you say or see on screen leaves the computer. The only words kept are the ones you add and, with the switch on, a few
  names it saw on screen.
- **Read a voice note instead of playing it (Windows).** Save a voice note from WhatsApp, Telegram or Signal
  to Downloads and its text appears in a small card that stays out of your way and never takes focus.
  In WhatsApp Web, point at a voice note and press **Win + Alt + V**: WhatsApp saves it for you and the text
  shows beside it. Nothing plays, and nothing leaves your computer. Once transcribed, the note Win + Alt + V
  saved goes to the Recycle Bin; notes you save yourself stay. The last ten voice notes stay in
  History, and "Transcribe voice notes I save" in Settings → General turns the watching of Downloads off.
  Win + Alt + V is checked in Chrome and Edge with WhatsApp Web in Spanish. Firefox, Brave, WhatsApp Web in
  English, the WhatsApp desktop app, and saving voice notes by hand from Telegram or Signal are not checked yet. Chrome and Edge show their
  download popup each time; after the first note the shortcut saves, the card shows once how to turn it off.
- **Stickers, videos and Instagram voice messages (Windows).** The same shortcut works on a WhatsApp video
  (saved, read and, once transcribed, moved to the Recycle Bin), on a WhatsApp sound sticker and on an
  Instagram voice message in Chrome or Edge (Brave not checked yet). A sticker or an Instagram message
  can't be saved, so Local Voice plays it in the browser at near-silence and captures only that browser's
  sound. The browser's volume comes back when the listen ends, and if the app crashes or is killed, at the
  latest the next time Local Voice starts. It does nothing while the browser is already playing something.
  Sound stickers in WhatsApp Web in Chrome and videos saved into Downloads were checked on a device;
  Instagram voice messages, Edge and the shortcut on a WhatsApp video not yet. In Settings → General,
  "Describe stickers and videos" (off until you turn it
  on) adds one or two sentences about what is heard and seen. It needs a one-time optional download of
  5.2 GB, and then runs on your graphics card (a small sound detector that helps it runs on the processor). Everything stays on the computer: the sound, the pictures and
  the description are never sent anywhere.

All three shortcuts can be changed in Settings.

## Install

1. Download `Local Voice_…_x64-setup.exe` from the [Releases](https://github.com/fabianVagnoni/local-voice/releases)
   page.
2. Run it. The installer isn't signed yet, so Windows SmartScreen says "Windows protected your PC". Click
   **More info**, then **Run anyway**.
3. Choose **Normal installation** (recommended): it installs for your user account with a Start menu
   entry and an uninstaller, and doesn't ask for administrator rights. **Portable installation** puts
   everything in one folder (on the Desktop unless you pick another) and keeps settings and downloads
   in a `Data` folder next to the app, with no shortcuts or uninstaller; to remove it, delete the
   folder.
4. On the rare Windows without Microsoft's WebView2 runtime, the installer downloads it from Microsoft
   first.

To uninstall a normal installation, use Windows Settings → Apps. Downloaded speech files stay in
`%APPDATA%\com.localvoice.app`; delete that folder to remove them too.

## First run

A short setup opens: pick the languages you speak, try dictation, then try read aloud. While you go through
it, Local Voice downloads what it needs in the background, once:

- about 705 MB of speech recognition files (Parakeet, for most European languages; another model if you
  pick a language it doesn't cover),
- about 375 MB of voice files for reading aloud,
- about 2.4 GB for the model that cleans up dictation (removes "um"s and false starts). This one starts
  after your first dictation, and only on a computer with a suitable graphics card. Until it's there,
  dictation is typed as you said it.

Sizes are as Windows shows them. Setup shows progress, and you can use dictation as soon as its own
download finishes.

## Privacy

- Everything runs on your computer. Your voice, your transcripts and the text you have read aloud are
  never sent anywhere.
- The only network traffic is downloading the files above, each from a fixed address (Hugging Face,
  GitHub and PyPI) and checked against a fixed SHA-256 fingerprint before it's used.
- There are no automatic updates, no accounts, no analytics and no telemetry. New versions are on the
  Releases page.

## Hardware

- Windows 11, 64-bit (tested). Windows 10, 64-bit, should work but is untested.
- An NVIDIA graphics card, RTX 5060 or better, is required for the full experience: fast dictation,
  clean-up and read aloud, all on the graphics card.
- Without one, Local Voice still works, more slowly. Dictation runs on other graphics cards, AMD and
  Intel included, or on the processor (CPU) when there is no usable one. Read aloud uses a dedicated
  AMD or Intel card with at least 2 GB of memory, or falls back to the CPU. Dictation clean-up only
  runs on a graphics card and is skipped otherwise, so dictation is typed as you said it.
- About 4 GB of free disk space for the downloads.

## Settings

Local Voice lives in the tray, by the clock. Click its icon to open the panel: it shows whether
everything is ready, your shortcuts, and a box to try them in. The gear opens Settings:

- **General:** microphone, the shortcuts, your languages, dictation clean-up, voice speed, voice notes, and
  starting Local Voice when you log in.
- **Advanced:** the speech model, sounds, how text is typed, history, and the rest of the options
  inherited from Handy.

Click outside the panel or press Esc to close it.

## Troubleshooting

- **The shortcuts do nothing during setup.** They switch on at the "Try it" step and stay on once setup
  is finished. If you closed the setup window, click the tray icon to bring it back and finish it.
- **Ctrl + Win says "Still downloading".** The speech model isn't on disk yet. The panel shows how far
  the download is.
- **Alt + Win and the Xbox Game Bar.** Game Bar's Win + Alt shortcuts (such as Win + Alt + R to record)
  don't reach Windows while Alt + Win is the read-aloud shortcut. If you use them, pick another
  read-aloud shortcut in Settings → General.
- **Read aloud in terminals.** In Windows Terminal, PowerShell, Command Prompt and other terminals,
  Local Voice never sends Ctrl + C (it would stop the running program), so it can only read a selection
  the terminal exposes to accessibility tools. If it can't, it says "Couldn't read the selection here".
  The same goes for code editors such as VS Code (turn on its screen reader mode).
- **Read aloud runs on the CPU.** If the graphics card can't be used, read aloud still works but takes
  longer to start, and a notice says so.

## Credits and licenses

Local Voice is a fork of [Handy](https://github.com/cjpais/Handy) by CJ Pais, which provides the
recording, speech recognition, model downloads and much of the settings. Handy is MIT licensed, and so is
Local Voice (see [LICENSE](LICENSE)). It builds on:

| Component                                                                                     | Used for                                    | License                                                 |
| --------------------------------------------------------------------------------------------- | ------------------------------------------- | ------------------------------------------------------- |
| [Handy](https://github.com/cjpais/Handy)                                                      | the app this one is built from              | MIT                                                     |
| [tts-rs](https://github.com/rishiskhare/parrot) from Parrot                                   | the read-aloud engine (vendored)            | MIT                                                     |
| [Kokoro-82M](https://huggingface.co/hexgrad/Kokoro-82M)                                       | the read-aloud voice                        | Apache-2.0                                              |
| [kokoro-onnx](https://github.com/thewh1teagle/kokoro-onnx)                                    | Kokoro's ONNX export and voice pack         | MIT                                                     |
| [Parakeet TDT 0.6B v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3) by NVIDIA          | speech recognition                          | CC-BY-4.0                                               |
| [Qwen3-4B-Instruct-2507](https://huggingface.co/Qwen/Qwen3-4B-Instruct-2507) by the Qwen team | dictation clean-up                          | Apache-2.0                                              |
| [llama.cpp](https://github.com/ggml-org/llama.cpp)                                            | runs the clean-up model                     | MIT                                                     |
| [espeak-ng](https://github.com/espeak-ng/espeak-ng)                                           | pronunciation for the voice                 | GPL-3.0-or-later, run as a separate program, not linked |
| [ONNX Runtime](https://github.com/microsoft/onnxruntime)                                      | runs the voice on the graphics card         | MIT                                                     |
| [Silero VAD](https://github.com/snakers4/silero-vad)                                          | detecting speech (shipped in the installer) | MIT                                                     |

Models and helper programs are downloaded from their publishers; the installer doesn't contain them.
Full notices are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). Building from source is in
[BUILD.md](BUILD.md), and the design in [docs/architecture.md](docs/architecture.md).
