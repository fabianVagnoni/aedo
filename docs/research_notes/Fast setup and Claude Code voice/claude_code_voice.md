# Claude Code voice dictation (/voice): how it works and how other coding tools compare (as of 2026-12-02)

Source-quality legend: **[official]** = Anthropic docs/changelog; **[issue]** = user bug report on anthropics/claude-code (often quoting `--debug` logs); **[3rd-party]** = community reverse-engineering, mirrors, blogs. Some community material comes from the March 2026 leak of the Claude Code source. I did not read the leaked code. Claims from those secondary analyses are marked as unverified.

---

## 1. Enabling and using voice mode (commands, keys, settings, platforms, requirements)

### Takeaway

Voice is a built-in, cloud-transcribed dictation feature. You turn it on with `/voice`. It has two modes: hold Space to talk (the default) and tap to start/stop. Only Claude.ai subscription sign-ins can use it, it needs a local mic, and it works in the CLI on macOS, Windows, Linux and WSL2 (with WSLg) and in the VS Code extension. The text appears live in the prompt box, where you can edit it before sending.

### Cited Findings

- **Launch:** TechCrunch reported the voice mode rollout on 2026-03-03. It started at "~5% of users" and ramped up over the following weeks. — [TechCrunch](https://techcrunch.com/2026/03/03/claude-code-rolls-out-a-voice-mode-capability/)
- **Commands [official]:**
  - `/voice` toggles voice on or off and keeps the current mode.
  - `/voice hold`, `/voice tap` and `/voice off` set the mode or disable it.
  - Enabling it prints: `Turned on voice mode (hold). Hold space to record. Dictation language: en (/config to change).`
  - Enabling it also runs a microphone check. On macOS this triggers the OS mic-permission prompt for the terminal.
    — [Voice dictation docs](https://code.claude.com/docs/en/voice-dictation)
- **Persistence:** the setting carries across sessions. You can also set it in user settings as `{"voice": {"enabled": true, "mode": "tap"}}`, plus `"autoSubmit": true` for hold mode. Older versions used a `voiceEnabled: true` key (changelog 2.1.70 and 2.1.79). — [docs](https://code.claude.com/docs/en/voice-dictation); [changelog](https://code.claude.com/docs/en/changelog)
- **Keybinding:** the action `voice:pushToTalk` in the `Chat` context defaults to `space` and is rebindable in `~/.claude/keybindings.json`, for example `"meta+k": "voice:pushToTalk"`. It is one key only, so a custom binding replaces Space.
  - Bare letter keys are discouraged in hold mode.
  - Caps Lock can't be bound because terminals don't deliver it as a key event (changelog 2.1.122).
  - The rebindable key was added in 2.1.71 (2026-03-07): "modifier+letter combos like `meta+k` have zero typing interference".
    — [docs](https://code.claude.com/docs/en/voice-dictation); [changelog](https://code.claude.com/docs/en/changelog)
- **Requirements [official]:**
  - A Claude.ai account. It is not available with an `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `apiKeyHelper`, Bedrock, Google's Agent Platform or Microsoft Foundry.
  - A local microphone. It does not work in cloud sessions or over SSH.
  - On WSL, WSLg is required; WSL1 is not supported.
  - Organizations can disable it by policy.
  - Transcription "does not consume Claude messages or tokens" and doesn't count toward `/usage` limits.
    — [docs](https://code.claude.com/docs/en/voice-dictation)
- **VS Code:** the extension supports dictation with the same account requirement. It is not available in Remote sessions (SSH, Dev Containers, Codespaces). The shortcut is Ctrl+D (changelog 2.1.314), and there is a `claude-vscode.toggleDictation` command (changelog 2.1.319). — [docs](https://code.claude.com/docs/en/voice-dictation); [changelog](https://code.claude.com/docs/en/changelog)
- **Agent view:** hold-mode dictation also works in agent view's dispatch input and peek-panel replies (fixed in 2.1.145). — [docs](https://code.claude.com/docs/en/voice-dictation); [changelog](https://code.claude.com/docs/en/changelog)
- **Languages:** 20 dictation languages: cs, da, nl, en, fr, de, el, hi, id, it, ja, ko, no, pl, pt, ru, es, sv, tr, uk.
  - Dictation uses the same `language` setting as Claude's responses and defaults to English.
  - An unsupported language warns and falls back to English.
  - 2.1.69 (2026-03-05) added 10 languages to reach 20.
    — [docs](https://code.claude.com/docs/en/voice-dictation); [changelog](https://code.claude.com/docs/en/changelog)

### Inferences

- Voice is a subscription perk billed separately from model tokens. That fits a third-party STT vendor sitting behind an Anthropic proxy (see section 3).

### Gaps

- I found no official statement of which terminals are explicitly supported. Users report Warp intercepting key combos, so custom bindings fail there ([#44194](https://github.com/anthropics/claude-code/issues/44194)).

---

## 2. Audio capture in a Node/Bun CLI

### Takeaway

Claude Code ships its own native Node addon for recording, called `audio-capture-napi` in debug logs, on macOS, Windows and Linux. On Linux only, it falls back to spawning `arecord` (ALSA) or `rec` (SoX). The audio is 16 kHz linear16 PCM according to reverse-engineering, and it is streamed in chunks.

### Cited Findings

- **[official]** "Audio recording uses a built-in native module on macOS, Linux, and Windows. On Linux, if the native module cannot load, Claude Code falls back to `arecord` from ALSA utils or `rec` from SoX. If neither is available, `/voice` prints an install command for your package manager." — [docs](https://code.claude.com/docs/en/voice-dictation)
- **WSLg:** audio there goes through PulseAudio, so you need `sudo apt install sox libsox-fmt-pulse`. The ALSA backend can't record because there is no `/dev/snd`. — [docs](https://code.claude.com/docs/en/voice-dictation)
- **Module name and logs [issue]:**
  - Debug logs show `[voice] audio-capture-napi loaded in 1ms` ([#50433](https://github.com/anthropics/claude-code/issues/50433)) and `audio-capture-napi loaded in 215ms`.
  - Another log line reads `startRecording: buffering audio while WebSocket connects` ([#61370](https://github.com/anthropics/claude-code/issues/61370)).
  - A Windows npm build shipped without the `audio-capture.node` binary in 2.1.69 and 2.1.72 ([#31065](https://github.com/anthropics/claude-code/issues/31065)).
- **Loading and packaging pitfalls in the changelog:**
  - Eager loading of the native audio module caused a 1–8 s UI freeze at startup. It is now lazy (2.1.83).
  - CoreAudio initialization after system wake blocked the main thread for 5–8 s (2.1.71).
  - The macOS native binary needed the `audio-input` entitlement before macOS would show the mic prompt (2.1.74).
  - A cached native module captured silence after the default input device changed (2.1.195).
  - ALSA errors corrupted the TUI on headless Linux (2.1.83).
  - `which` couldn't be spawned on Termux (2.1.83).
  - Three capture failures within 10 s now pause voice (2.1.202).
    — [changelog](https://code.claude.com/docs/en/changelog)
- **Audio format [3rd-party, unverified]:** "binary linear16 PCM frames" at 16 kHz, sent over the WebSocket. — [stt-switch README](https://github.com/gitjfmd/stt-switch)
- **[issue]** One log shows `[voice_stream] Sending audio chunk: 28672 bytes`. — [#50433](https://github.com/anthropics/claude-code/issues/50433)
- **[3rd-party]** One architecture writeup describes macOS native audio as the preferred low-latency path with SoX as a cross-platform fallback. It does not give the sample rate or chunk size. — [ccb.agent-aura.top](https://ccb.agent-aura.top/docs/features/voice-mode)

### Inferences

- 28,672 bytes at 16 kHz × 16-bit mono is about 0.9 s of audio. That fits a single flush of the buffer collected while the WebSocket was still connecting, about 1.15 s in that log. This is my arithmetic, not a documented fact.
- Lesson for a local tool: open the mic first and buffer PCM immediately on key-down, so no audio is lost while the transport or model warms up.

### Gaps

- Channel count, bit depth and native frame size are not officially documented.
- Whether Windows uses WASAPI or another API inside the addon is undocumented.

---

## 3. Transcription: where, how, streaming or batch, partials

### Takeaway

Transcription runs in the cloud. Audio streams over a WebSocket to `wss://api.anthropic.com/api/ws/speech_to_text/voice_stream`, and interim text appears live while you speak. Third-party analysis says Anthropic proxies Deepgram, likely Nova-3, behind its own JSON protocol; Anthropic hasn't confirmed this. There is no official local option.

### Cited Findings

- **[official]** "Voice dictation streams your recorded audio to Anthropic's servers for transcription. Audio is not processed locally." The docs also say: "Your speech is transcribed live into the prompt input." — [docs](https://code.claude.com/docs/en/voice-dictation)
- **[official]** Error messages in the docs confirm a WebSocket transport: `Voice stream error: WebSocket upgrade rejected with HTTP <status>` and `Dictation error: WebSocket error: ... unable to get local issuer certificate`. Changelog 2.1.80 fixed "voice mode WebSocket failures caused by Cloudflare bot detection on non-browser TLS fingerprints". — [docs](https://code.claude.com/docs/en/voice-dictation); [changelog](https://code.claude.com/docs/en/changelog)
- **[issue]** A debug log shows the exact endpoint: `[voice_stream] Connecting to wss://api.anthropic.com/api/ws/speech_to_text/voice_stream?...`, followed by `Sending initial KeepAlive`. — [#61370](https://github.com/anthropics/claude-code/issues/61370)
- **Protocol [3rd-party, unverified]:**
  - Client sends binary PCM frames, `{"type":"KeepAlive"}` about every 8 s, and `{"type":"CloseStream"}` on key release or finalize.
  - Server sends `{"type":"TranscriptText","data":...}`, `{"type":"TranscriptEndpoint"}` and `{"type":"TranscriptError","error_code":...,"description":...}`.
  - "Anthropic wraps Deepgram in their own simpler JSON shape."
  - The base URL can be overridden with the env var `VOICE_STREAM_BASE_URL`, which is how stt-switch redirects to a local proxy.
    — [stt-switch README](https://github.com/gitjfmd/stt-switch)
- **[3rd-party]** One writeup says the Anthropic backend streams over WebSocket to a "Nova 3" endpoint. It also names the gates `feature('VOICE_MODE')`, GrowthBook kill switch `tengu_amber_quartz_disabled`, and `hasVoiceAuth()`, which requires an OAuth token. — [ccb.agent-aura.top](https://ccb.agent-aura.top/docs/features/voice-mode)
- **Deepgram keyterm rules:** keyterm prompting exists only on Nova-3, takes plain terms with no weights, and can be updated mid-stream with a `Configure` message. — [Deepgram live audio docs](https://developers.deepgram.com/reference/speech-to-text/listen-streaming)
- **Interim vs final:**
  - **[official]** "Your speech appears in the prompt as you speak, dimmed until the transcript is finalized." — [docs](https://code.claude.com/docs/en/voice-dictation)
  - **[issue]** After release, a log shows `TranscriptText: "Two three four five"` arriving about 0.9 s after `finishRecording`. — [#50433](https://github.com/anthropics/claude-code/issues/50433)
- **No local mode:** Anthropic offers none. The community tool stt-switch reroutes Claude Code's voice stream to local MLX-Whisper, Moonshine or faster-whisper on macOS. It reports its own MLX latencies of 14–89 ms per 3 s clip on an M5 Max, against "~300–500 ms typical (Anthropic + Deepgram + network)". These are the author's own figures and unverified. — [stt-switch](https://github.com/gitjfmd/stt-switch)

### Inferences

- The `TranscriptText` / `TranscriptEndpoint` split suggests the server sends running text and marks utterance endpoints, much like Deepgram's `is_final`/`speech_final` and UtteranceEnd. The client probably assembles the final transcript from finalized segments, as in the log line `Final transcript assembled (N chars)`.

### Gaps

- Anthropic has not officially named the STT vendor or model.
- The query parameters on the WS URL are redacted (`?...`) in public logs. Likely candidates are language, encoding, sample rate and keyterms, but this is unverified.

---

## 4. Latency techniques

### Takeaway

Perceived latency is low because recording starts at once on key press and audio is buffered while the WebSocket connects. Partial text streams into the prompt, and on release the client only waits for the final segment. The biggest UX cost is the terminal itself: hold-to-talk with a bare Space needs a key-repeat "warmup", which can clip first words. Anthropic's answers were modifier combos (no warmup) and tap mode.

### Cited Findings

- **Start right away and buffer [issue]:** the log shows `handleKeyEvent: idle, starting recording session immediately` → `startRecording: buffering audio while WebSocket connects`. In #50433 the WS connected about 1.15 s after the key press, and in #61370 about 0.9 s after the connect call. — [#61370](https://github.com/anthropics/claude-code/issues/61370), [#50433](https://github.com/anthropics/claude-code/issues/50433)
- **Hold detection depends on key repeat [official]:** "Claude Code detects a held key by watching for rapid key-repeat events from your terminal, so there is a brief warmup before recording begins."
  - The footer shows `keep holding…` and then `listening…`.
  - The first couple of repeated spaces are typed and then removed.
  - A single tap still types a space.
  - Modifier combos such as `meta+k` "start recording on the first keypress".
  - If OS key repeat is disabled, hold detection fails.
    — [docs](https://code.claude.com/docs/en/voice-dictation)
- **Release detection [issue]:** terminals don't send key-up events, so release is inferred when key repeats stop arriving.
  - The log line `No auto-repeat seen, arming release timer via fallback` shows this.
  - One Linux/Ghostty user saw recording end on its own after about 3 s with no key event ("`finishRecording` fires at ~3s on its own").
    — [#61370](https://github.com/anthropics/claude-code/issues/61370); [#50433](https://github.com/anthropics/claude-code/issues/50433) (closed as dup of [#34101](https://github.com/anthropics/claude-code/issues/34101))
- **[issue]** Users have reported that "the first 1-2 words of speech are lost" during the hold-detection delay. — [#44194](https://github.com/anthropics/claude-code/issues/44194)
- **Connection robustness (changelog):**
  - Automatic retry of transient connection failures during quick re-presses (2.1.73).
  - Recovery when the server silently drops the WS (2.1.81).
  - Non-4xx upgrade rejections are retried once while recording (docs).
- **Re-press and busy-state fixes (changelog):**
  - "Fixed space key being swallowed for up to 3 seconds after releasing voice hold-to-talk" (2.1.83).
  - "hold-to-talk dictation stopping early and losing words when Claude Code was busy" (2.1.331).
  - Losing the last words when Space was pressed again while "Transcribing…" was showing (2.1.334).
- **Removed warmup animation:** "imperceptible warmup pulse animations that were causing re-render stutter" were removed (2.1.69). — [changelog](https://code.claude.com/docs/en/changelog)

### Inferences

- A local OS-level push-to-talk tool can avoid the main weakness here. A global hook gets real key-down and key-up events, so there is no warmup and no release guessing.
- Keep a persistent warm model session, or pre-open the stream, so there is no connect delay like Claude Code's 0.9–1.15 s handshake.
- Keep the "buffer from key-down" pattern either way.

### Gaps

- Official timing constants (warmup repeat count, release-timer ms, finalize timeout) are not published.
- I found no official end-to-end latency figures.

---

## 5. UX details

### Takeaway

The UX treats dictation as editable input, not a command. Text goes in at the cursor and shows dimmed while still interim. A cursor-height bar shows the mic level. Footer states show warmup, listening, recording and processing. Esc or Ctrl+C restores the prompt to how it was. Recognition is biased toward dev terms, the project name and the git branch.

### Cited Findings

- **Insertion [official]:** "The transcript is inserted at your cursor position and the cursor stays at the end of the inserted text, so you can mix typing and dictation in any order. Hold `Space` again to append another recording, or move the cursor first to insert speech elsewhere." By default you press Enter to send. — [docs](https://code.claude.com/docs/en/voice-dictation)
- **Level meter [official]:** "the prompt cursor becomes a bar that rises and falls with your microphone level", disabled with `prefersReducedMotion`. The changelog calls it the "Voice waveform cursor" (2.1.69). — [docs](https://code.claude.com/docs/en/voice-dictation); [changelog](https://code.claude.com/docs/en/changelog)
- **Footer states:**
  - `keep holding…` → `listening…` in hold mode.
  - `● REC · tap to send` in tap mode.
  - "Transcribing…" while processing (changelog 2.1.334).
  - A `hold space to speak` hint shows for the first 3 sessions, and only when the prompt is empty.
    — [docs](https://code.claude.com/docs/en/voice-dictation)
- **Auto-submit rules:**
  - Tap mode auto-submits on the second tap if the transcript has 3 or more words; fewer words are inserted but not sent.
  - Hold mode auto-submits only with `autoSubmit: true`, under the same 3-word rule.
  - Japanese, Chinese and Thai count individual words.
  - In shell (`!`) mode it never auto-submits (2.1.333).
    — [docs](https://code.claude.com/docs/en/voice-dictation)
- **Tap-mode stop conditions:**
  - 60 s with no recognized words, or 10 min in total. These were 15 s and 2 min before 2.1.332.
  - Sending or editing the prompt, focus lost to a panel, connection lost, or "lost the microphone".
  - The text stays unsent and the next tap appends to it.
    — [docs](https://code.claude.com/docs/en/voice-dictation); [changelog](https://code.claude.com/docs/en/changelog)
- **Cancel:** Esc or Ctrl+C stops the mic, throws away the transcript and "restores the prompt to what it held before the recording started". It doesn't interrupt Claude or count toward double-Ctrl+C exit. — [docs](https://code.claude.com/docs/en/voice-dictation)
- **Vocabulary biasing [official]:** "Transcription is tuned for coding vocabulary ... `regex`, `OAuth`, `JSON`, and `localhost` are recognized correctly, and your current project name and git branch name are added as recognition hints automatically." This arrived in 2.1.72: "Improved voice input transcription accuracy for repo names and common dev terms". In 2.1.160 a non-ASCII directory or branch name broke the connection, which suggests the hints go in the URL or handshake. — [docs](https://code.claude.com/docs/en/voice-dictation); [changelog](https://code.claude.com/docs/en/changelog)
- **[3rd-party]** `getVoiceKeyterms()` is awaited before the stream connects. — [openclaude copy cited via search](https://gitea.hhdxw.top/yovinchen/openclaude/src/commit/af2f2b0e34dac0cde34bb0c47116457a2bb18d24/src/hooks/useVoice.ts), [ccb.agent-aura.top](https://ccb.agent-aura.top/docs/features/voice-mode)
- **Context guards:** in the transcript viewer Space pages through the conversation, and in vim NORMAL mode it is a command, so neither starts dictation (2.1.280). Very fast typing no longer starts a stray recording (2.1.196). A CJK IME's full-width space is handled (2.1.83). — [docs](https://code.claude.com/docs/en/voice-dictation); [changelog](https://code.claude.com/docs/en/changelog)
- **Distinct error states:** "No audio detected from microphone" (silence captured) vs "No speech detected" (audio arrived but no words) vs "Voice connection failed" (2.1.70, 2.1.200). — [docs](https://code.claude.com/docs/en/voice-dictation)

### Inferences

- UX patterns worth copying:
  - Show dimmed interim text and commit on release.
  - Insert at the cursor, never auto-send short fragments, and offer an undo-to-snapshot cancel.
  - Bias recognition with project name, branch and common dev terms.
  - Separate "silent mic" from "no words" errors.
  - Pause after repeated capture failures.

### Gaps

- It is unknown whether the keyterm list includes file names or identifiers from the conversation. Only a third-party mirror claims conversation-derived hints.

---

## 6. Known issues and user feedback

### Takeaway

More than 60 voice-related changelog entries between March and December 2026 show steady hardening. The recurring pain points:

- Hold detection: warmup, first or last words lost, early cutoff on Linux.
- Native-module and packaging failures on Windows and macOS.
- Silent-mic regressions.
- Proxy/TLS problems.
- Terminal key interception.

### Cited Findings

- Hold-detection delay swallows the first 1–2 words, and Warp intercepts all tested combos. Closed as inactive. — [#44194](https://github.com/anthropics/claude-code/issues/44194)
- Linux recording cuts off after about 2 words or about 3 s, with no key-release event detected. — [#34101](https://github.com/anthropics/claude-code/issues/34101), [#50433](https://github.com/anthropics/claude-code/issues/50433)
- `/voice` stops hearing after a while: the cursor moves but no text appears (v2.1.86). — [#40091](https://github.com/anthropics/claude-code/issues/40091)
- 2.1.148 on macOS captured zero frames and showed a misleading "Voice connection failed". The reporter called it an "accessibility regression" because they rely on voice due to a typing difficulty. — [#61370](https://github.com/anthropics/claude-code/issues/61370)
- Windows npm build was missing `audio-capture.node`. — [#31065](https://github.com/anthropics/claude-code/issues/31065)
- In resumed sessions and agent overview there is persistent "No audio detected", and a tap toggle double-fires (start and stop within about 330 ms). — [#85632](https://github.com/anthropics/claude-code/issues/85632) (title via search)
- Feature request [#34305](https://github.com/anthropics/claude-code/issues/34305) asked for:
  - Wake word, toggle-to-talk and a configurable key. The last two later shipped as tap mode and `voice:pushToTalk`.
  - Commenters also asked for mouse4/mouse5 and foot-pedal bindings, and complained about fixed durations.
- Product Hunt feedback: one commenter found the flow "janky enough that I end up dictating into ChatGPT voice instead and pasting into CC". Other writeups were positive, e.g. "voice for intent, use keyboard for precision". — [Product Hunt](https://www.producthunt.com/products/claude-code-voice-mode?page=2), [dev.to](https://dev.to/gentic_news/claude-codes-voice-mode-the-hybrid-workflow-that-actually-works-25pj) (both via search snippets)
- The docs issue "Voice mode has no documentation outside the changelog" was closed 2026-03-20. A dedicated docs page now exists. — [claudeissues mirror via search](https://claudeissues.com/issue/34154-docs-voice-mode-voice-has-no-documentation-outside-the-changelog)

### Inferences

- Most issues come from (a) inferring hold and release from terminal key repeat and (b) owning cross-platform native capture. A standalone tray or daemon tool with OS-level hotkeys avoids (a).

### Gaps

- I found no substantive Hacker News thread.

---

## 7. Comparison: Codex CLI, Cursor, others

### Takeaway

- **Codex CLI** shipped experimental hold-Space dictation in v0.105.0 (Feb 2026) and reportedly removed it from the TUI later. It has since moved toward Realtime/WebRTC voice conversation: an experimental `/voice` in 0.155.0 and GPT-Live in the desktop app.
- **Cursor** separates non-streaming-feeling "Dictation" (Cmd+Shift+Space) from speech-to-speech "Voice chat".

### Cited Findings

- **Codex 0.105.0 [official]:** "You can now dictate prompts by holding the spacebar to record and transcribe voice input directly in the TUI." It was enabled by `features.voice_transcription = true` (PR #3381). — [openai/codex release rust-v0.105.0](https://github.com/openai/codex/releases/tag/rust-v0.105.0)
- **Codex internals [3rd-party]:** a 1-second minimum clip, `cpal` for capture and `webrtc-vad` in aggressive mode with 200 ms padding. Sources disagree on "Whisper" vs server-side transcription. — [Daniel Vaughan blog](https://codex.danielvaughan.com/2026/08/04/voice-driven-development-codex-cli-gpt-live-full-duplex-push-to-talk-realtime-v3/)
- **Codex removal [3rd-party]:** the TUI dictation was reportedly removed in 0.118.0. A maintainer is said to have pointed users to the desktop app. — [smartscope blog](https://smartscope.blog/en/blog/codex-cli-voice-input-wsl-removed-2026/) (via search; not verified against release notes)
- **Codex 0.155.0 [3rd-party summary]:** experimental voice conversation enabled through `/experimental` and then `/voice`. It runs over a realtime WebRTC connection, with live transcript animation and file links in the composer. — [ai-tldr summary](https://ai-tldr.dev/releases/openai-codex-cli-0-155/index.md); official notes at [rust-v0.155.0](https://github.com/openai/codex/releases/tag/rust-v0.155.0) (not fetched)
- **Codex `[realtime]` config [3rd-party]:** `type = "transcription" | "conversational"`, plus an `[audio]` block with microphone and speaker. — [Vaughan](https://codex.danielvaughan.com/2026/08/04/voice-driven-development-codex-cli-gpt-live-full-duplex-push-to-talk-realtime-v3/)
- **Cursor:**
  - "Dictation" (formerly Voice Mode) puts speech into the chat input and is toggled with Cmd+Shift+Space.
  - "Voice chat" is speech-to-speech on Grok Voice, with zero data retention under Privacy Mode.
  - The forum has requests for real-time streaming STT and reports of the STT service returning nothing (Sep–Oct 2026).
    — [Cursor voice chat docs](https://cursor.com/docs/agent/voice-chat), [forum: latency request](https://forum.cursor.com/t/please-improve-voice-input-latency-hoping-for-real-time-speech-to-text/158923), [forum: no text](https://forum.cursor.com/t/voice-mode-not-working-audio-waves-show-but-no-text-output-on-stop/158735) (via search)
- When fetched on 2026-12-02, `cursor.com/docs/agent/voice-chat.md` 308-redirected to `docs.grok.com/build/agents-window/...`. I did not fetch it. — observed redirect

### Inferences

- Claude Code has the most polished dedicated terminal dictation: live interim text, cursor insertion, vocabulary hints and two modes.
- Codex has moved its effort to full-duplex voice agents rather than plain dictation.

### Gaps

- I could not verify Codex's current TUI dictation status from official notes beyond 0.105.0.
- Cursor's dictation STT provider is unconfirmed.

---

## 8. Replicating fully locally on an RTX GPU

### Takeaway

Every piece of Claude Code's pipeline can be built locally:

- capture: 16 kHz mono PCM
- streaming encoder: interim text every 80–560 ms
- endpointing and finalize on key-up
- keyterm biasing
- insertion at the cursor

NVIDIA's open Nemotron Speech Streaming (cache-aware FastConformer-RNNT, about 0.6B parameters, chunk sizes down to 80 ms) fits the streaming role directly.

### Cited Findings

- Nemotron ASR Streaming has about 600M parameters, a cache-aware FastConformer-RNNT design and configurable chunks of 80/160/560/1120 ms (one FAQ also lists 320 ms). It reuses cached encoder state instead of re-encoding overlapping windows. English-only. The current checkpoint is from March 2026. — [HF model card](https://huggingface.co/nvidia/nemotron-speech-streaming-en-0.6b); [NVIDIA FAQ](https://perspectives.nvidia.com/nemotron-speech/task/faq/what-streaming-speech-recognition-models-support-audio-chunk-sizes-under-100ms-f/)
- NVIDIA quotes 0.04 s single-stream latency, but this may be for a Parakeet-CTC-based blueprint pipeline (conflicting attribution). A June 2026 Nemotron 3.5 ASR NIM covers about 40 locales with the same 80 ms minimum chunk (vendor FAQ). — [NVIDIA FAQ](https://perspectives.nvidia.com/nemotron-speech/task/faq/which-streaming-speech-recognition-model-delivers-the-lowest-end-to-end-latency/)
- An independent arXiv benchmark of on-device streaming ASR rates Nemotron Speech Streaming as the strongest real-time candidate. — [arXiv 2604.14493](https://arxiv.org/html/2604.14493v1)
- Proof that local swap-in works: stt-switch already routes Claude Code's `voice_stream` to local Whisper or Moonshine engines through `VOICE_STREAM_BASE_URL`. — [stt-switch](https://github.com/gitjfmd/stt-switch)

### Inferences

- **Suggested local design:**
  1. A global hotkey with true key-down/up events.
  2. Mic open at all times or pre-warmed, with a ring buffer that includes about 200–300 ms of pre-roll so first words aren't clipped.
  3. A streaming Nemotron decode at 160 ms chunks, shown as dimmed or overlay interim text.
  4. On key-up, flush the last chunk and commit.
  5. Optionally re-decode the whole clip with a stronger offline model (e.g. Parakeet TDT) and swap in the final text if it differs.
  6. Inject text at the cursor, with keyterm/hotword boosting from the repo name, branch and identifiers.
- Local GPU decode removes the 0.9–1.2 s WebSocket handshake seen in Claude Code logs and the network round trip. Sub-200 ms release-to-text should be achievable. This is an estimate, not measured.
- Pressure-test Nemotron's English-only scope if you need other languages.

### Gaps

- No verified head-to-head latency numbers between Claude Code's cloud path and a local Nemotron/Parakeet pipeline on RTX hardware.
- Keyterm or contextual-biasing support in NeMo streaming RNNT decoding was not researched here.
