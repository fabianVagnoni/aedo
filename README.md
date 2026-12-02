# local-voice

Local, system-wide speech-to-text and text-to-speech for Windows 11, running open models on an NVIDIA GPU (RTX 5070).

Goal: dictate into any text field in any app, and have any selected text read aloud — with all inference on-device.

## Status

Research phase. No code yet.

## Docs

- [Research report: Local system wide voice tools](docs/reports/Local%20system%20wide%20voice%20tools.md) — landscape of existing tools (open source, commercial, OS built-ins), how they are built, state-of-the-art open STT/TTS models for this hardware, and gaps a new tool could fill.
- [Research notes](docs/research_notes/Local%20system%20wide%20voice%20tools/) — the six underlying source notes:
  - Open-source dictation apps
  - Commercial and built-in dictation
  - System-wide TTS / read-aloud tools
  - Open STT models
  - Open TTS models
  - Windows integration mechanisms (hotkeys, text insertion, selection capture, overlays, packaging)
