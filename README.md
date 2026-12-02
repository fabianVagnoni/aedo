# local-voice

Local, system-wide speech-to-text and text-to-speech, running open models on your own GPU.

## Objectives

- **Works everywhere:** Windows, Linux and macOS. Assumes at least an NVIDIA RTX 5060 (Apple Silicon / Metal on Mac).
- **Minimal latency:** it should feel instant.
- **Two-minute setup:** elegant and simple, in the spirit of Mullvad VPN's install.
- **Intuitive use:**
  - Focus any text box, press a key, speak: it transcribes.
  - Select any text, press a key: it is read aloud.
- **Fully local:** all inference on-device.

## Status

In development (Windows first). Built on [Handy](https://github.com/cjpais/Handy) by CJ Pais (MIT), whose code and history are merged into this repo (`upstream` remote). See the [v1 design spec](docs/superpowers/specs/2026-12-02-local-voice-design.md).

## Docs

1. [Local system wide voice tools](docs/reports/Local%20system%20wide%20voice%20tools.md): what exists (open source, commercial, OS built-ins), how it is built, state-of-the-art open STT/TTS models for this hardware, and gaps a new tool could fill.
   [Notes](docs/research_notes/Local%20system%20wide%20voice%20tools/)
2. [Fast setup and Claude Code voice](docs/reports/Fast%20setup%20and%20Claude%20Code%20voice.md): how Mullvad VPN achieves its fast setup, how Claude Code's voice mode works, cross-platform onboarding and packaging for a 2-minute first run, and latency and interaction design. Ends with concrete design recommendations.
   [Notes](docs/research_notes/Fast%20setup%20and%20Claude%20Code%20voice/)
