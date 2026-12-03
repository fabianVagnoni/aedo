# Local Voice

Dictate into any app, and have any text read aloud, on your own PC. Speech recognition, text clean-up and
the voice all run on your graphics card. Nothing you say or select leaves the computer.

<p>
  <img src="docs/screenshots/panel-home-light.png" alt="The Local Voice panel: Ready, hold Ctrl Win to dictate, tap Alt Win to read aloud, and a box to try it in" width="300">
  <img src="docs/screenshots/panel-settings-general.png" alt="General settings: microphone, the two shortcuts, languages and clean-up" width="300">
</p>

## What it does

- **Hold Ctrl + Win and talk.** Let go, and what you said is typed where your cursor is, in any app. A
  short tap starts hands-free dictation; tap again to stop.
- **Select text and tap Alt + Win.** Local Voice reads it aloud. Tap again, or press Esc, to stop.

Both shortcuts can be changed in Settings.

## Install

1. Download `Local Voice_…_x64-setup.exe` from the [Releases](https://github.com/fabianVagnoni/local-voice/releases)
   page.
2. Run it. The installer isn't signed yet, so Windows SmartScreen says "Windows protected your PC". Click
   **More info**, then **Run anyway**.
3. It installs for your user account only, so it doesn't ask for administrator rights. On the rare
   Windows without Microsoft's WebView2 runtime, the installer downloads it from Microsoft first.

To uninstall, use Windows Settings → Apps. Downloaded speech files stay in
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

- Windows 10 or 11, 64-bit.
- An NVIDIA graphics card, RTX 5060 or better recommended. Dictation and read aloud also work on other
  graphics cards and fall back to the processor (CPU) if needed, more slowly. Dictation clean-up only
  runs on a graphics card and is skipped otherwise.
- About 4 GB of free disk space for the downloads.

## Settings

Local Voice lives in the tray, by the clock. Click its icon to open the panel: it shows whether
everything is ready, your two shortcuts, and a box to try them in. The gear opens Settings:

- **General:** microphone, both shortcuts, your languages, dictation clean-up, voice speed, and starting
  Local Voice when you log in.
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
