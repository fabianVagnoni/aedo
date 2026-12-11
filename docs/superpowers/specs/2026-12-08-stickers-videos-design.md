# Sound stickers, videos and Instagram voice messages: design spec

Date: 2026-12-08. Revision 3 (2026-12-10).

Revision 2 answers a review against the code (1 critical, 12 important, 14 minor findings, 4 builder questions) and the owner's answers to the probes: a sticker's sound plays once and the sticker then loops silently; Instagram is used in the browser; Telegram isn't used; Instagram's own transcripts are out, because they run on Meta's servers. The main changes: a sticker or video with no words is a result, not a failure (one hook in the file jobs); the description goes into the History entry's text, so it outlives the card; a video's frames are read before its job, while the file still exists; listening refuses to start while the browser is already playing; the guardian runs once per app session; and the description server has its own arguments, warm-up and timeouts.

Revision 3 follows the owner's live test of descriptions **[owner]**: a sticker of a cat cracking a whip at the viewer came out as "a cat making cat sounds", and "you might be accepting it blindly ... take this a bit more critically". Measured on 15 clips, 8 of them with a sound that doesn't match the picture (a bark over a police car, the owner's whip over a door): asked about the sound and the frames at once, the model named the real sound 6 times and described the sound the picture suggests 8 times. So the sound and the frames are now two requests, each with its own prompt, and a small sound tagger (CED-mini, 11 MB, CPU) hands the sound's question its best AudioSet labels as hints. The sound is now named right 13 times in 15 in each language, with no sound taken from the picture. The question about the frames also asks for written text, and the question about the sound quotes one short sentence and sums up longer speech (§5.4).

Status: extends [Voice notes](2026-12-07-voice-notes-design.md) (shipped in PR #16; read it first: this spec only states what changes). Choices the owner made are marked **[owner]**. Choices the builder made are marked **[builder call]**. The owner made the builder the lead for the voice-notes feature, and this one continues it.

Background: the two research reports behind voice notes, plus two spikes run for this spec on the owner's machine (2026-12-08): a model benchmark for descriptions and a quiet-capture experiment. Their numbers are quoted where used; after the build they go to `docs/benchmarks/voice-notes.md`.

## 1. Intent

The owner, verbatim **[owner]**: "In WhatsApp they introduced stickers with sound last week or so. I want to be able to get either a transcription or, even better, a description of what the sticker says. And it should also be for videos. And the rule is the same as with audios: It should work with all the surfaces where you can download (telegram, etc). Also, explore how can we do the transcription for audios on Instagram (I tried and it's not working)".

Decisions in the conversation:

- The description comes from a second, local model that hears the sound and sees a few frames, through the llama.cpp server the app already ships **[owner]**: "Opt 2".
- Instagram works by capturing the audio while it plays, with the browser made quiet **[owner]**: "We'll do instagram with the capture-while-play". This reverses, for what can't be downloaded, the voice-notes spec's "capturing whatever the computer plays is out".
- Instagram's own "Ver transcripción" is out **[owner]**: "it's done in Meta's server, and you need to specifically agree with sharing the data on the audio with Meta. The idea of this is that this is run completely locally, such that you keep all your data private."
- WhatsApp's sound stickers have no Download in their menu; videos do **[owner]**. A sticker's sound plays once when its speaker icon is pressed, then the sticker keeps looping without sound **[owner]**: "I think it plays once, then loops the sticker's video but it goes muted".
- The owner uses Instagram in the browser, and doesn't use Telegram **[owner]**. Telegram works through downloads, unverified on the owner's machine.

So there are two ways in:

- **Files** (as before): what a messenger lets the user download, now including videos. The watcher picks them up; the shortcut makes WhatsApp download a video.
- **Listening** (new): what can't be downloaded, a WhatsApp sound sticker or an Instagram voice message, is played by the app with the browser turned down to an inaudible level and captured from the browser's own audio.

Who it is for: the owner first, then friends. Windows. English and Spanish.

### Probes on the owner's machine (2026-12-08)

With the owner's consent, in Chrome, reading control types, sizes and button and menu names:

- **WhatsApp sound sticker.** A `DataItem` row holding a `Button` named for the sticker ("Sticker sin etiquetas" when it has no tags) around its `Image` (286×285), and a separate 43×42 `Button` named **"Sonido del sticker"** (the speaker icon). The hover group with "Abrir opciones del mensaje" is as on voice notes. Hit-testing the sticker returned the image, inside the sticker button, inside the row.
- **WhatsApp videos**, in an album row: each video is a `Button` named by its length ("0:31"), each photo a `Button` named "Abrir foto". A single-video row was not probed.
- **Instagram voice message.** No `DataItem` rows. The player is a `Group` (427×147) holding an `Image` (the waveform), a `Button` "Reproducir", a `Slider` and a `Pane` with the elapsed time, and a `Button` "Ver transcripción". Hit-testing the player returned the slider or the button directly. While playing, the button keeps its name "Reproducir" and the slider's value is the position in seconds (1.76 two seconds in). Some players sit inside a `Button` named "Waveform for audio message Reproducir 0".
- **Button names are not all labels.** A group's sender name is a button name in WhatsApp. In Instagram, every message bubble and every chat in the list is a `Button` named with its text. So the pick never reads a button's name outside the small part of the tree it has already identified structurally (§5.3), and never logs or stores one.
- The owner's four presses of Win+Alt+V in Instagram on 2026-12-08 got "not WhatsApp", as designed.

### Spike results (2026-12-08)

**Description model.** Four audio-and-vision models ran on the app's `llama-server` b12927 (Vulkan) next to the running app, on 11 synthetic sticker-like clips (Spanish and English speech, laughter, a bark, a knock, a siren, applause, music, near silence) with three frames each, scored 0–2 per clip:

| model                                 | VRAM added | 5 s clip + 3 frames                                    | score with frames / audio only | verdict                       |
| ------------------------------------- | ---------- | ------------------------------------------------------ | ------------------------------ | ----------------------------- |
| **Gemma 4 E4B-it** Q4_0 + mmproj Q8_0 | 3.1–3.3 GB | 0.8–1.0 s (2.7 s when 0.7 GB spilled to shared memory) | **20/22** / 16/22              | chosen                        |
| Gemma 4 E2B-it                        | 2.3 GB     | 0.5 s                                                  | 15–18 / 10                     | invents quoted speech         |
| Qwen2.5-Omni-3B                       | 2.9 GB     | 9 s                                                    | 13 / 15                        | breaks with any system prompt |
| Voxtral-Mini-3B                       | 2.9 GB     | audio only                                             | ~5                             | speech only                   |

What shapes the design: a request needs `chat_template_kwargs: {"enable_thinking": false}` or the answer is empty; the server takes WAV or MP3, not Ogg Opus; Gemma 4 takes 25 audio tokens per second; with frames, what the model says it hears leans on the picture (laughter over a door picture became "a knock on the door"), so silence is decided by the app; naming WhatsApp in the prompt biases answers toward "notification sound"; the first use compiles Vulkan pipelines once (84–130 s), cached by the driver afterwards (again after a driver update).

**Quiet capture.** Windows' per-process loopback (`AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK`, include the process tree) captures exactly what one program plays. With that program's audio session at volume 1e-4 and the capture in 32-bit float multiplied by 1e4, the capture is as good as at full volume (68 dB SNR either way) while the speakers get −80 dB. A muted session gives a silent capture; 16-bit capture at 1e-4 is useless. The engine converts to 16 kHz mono float itself. Setting the volume from the session-created notification let no audio out at full volume (11 of 11). The tree is the process and its direct children only. **Windows remembers a session's volume per program and output device**: a crash while Chrome is turned down leaves Chrome quiet on its next launches, until restored. A guardian process restored it 20 ms after the controller was killed.

## 2. Goals, non-goals, anti-goals

Goals:

- **G1. Videos like voice notes.** A video the user downloads from a messenger is transcribed by itself and shows in the card. Win+Alt+V on a WhatsApp video downloads it through WhatsApp's menu, as for voice notes, and the file goes to the Recycle Bin once its text is in History.
- **G2. Sound stickers.** Win+Alt+V on a WhatsApp sound sticker shows what it says and, with descriptions on, a description of what is heard and seen, in the user's language. The user hears nothing.
- **G3. Instagram voice messages.** Win+Alt+V on an Instagram voice message in the browser shows its text, transcribed on the machine. The user hears nothing; it takes as long as the message.
- **G4. Descriptions.** With descriptions on, a sticker or a video gets one or two sentences describing what is heard and seen. The words come from Parakeet, the description from the description model, and both end up in History.
- **G5. Never in the way, nothing leaves the machine**, as the voice-notes spec's G4 and G5. And the browser's volume always comes back.

Non-goals:

- Other social media and video sites, and Instagram posts, reels and videos. Listening is written so adding one is a new pick, but none is in this spec.
- Telegram, Signal and others through the shortcut (issue #12). They work through downloads (G1).
- Stickers without sound, photos, GIFs, documents. Describing voice notes or Instagram voice messages.
- A description of a whole long video: the model gets at most the first 30 s of sound, the words of that part, and three frames across the video.
- Listening in Firefox and WhatsApp Desktop: their audio runs in a grandchild process, which process loopback doesn't cover. Their shortcut keeps working for voice notes and videos.

Anti-goals:

- Leaving the browser turned down. Every way out, including a crash or a kill, restores it (§5.6).
- Playing anything audibly, or anything the user didn't point at.
- Pressing Instagram's "Ver transcripción" **[owner]**, or anything else that would send the audio to Meta.
- Invoking anything beyond the exact labels in §5.3: in WhatsApp, the message options, Download and the sticker's sound button; in Instagram, the voice message's play button. Never a reaction.
- Capturing another program's audio, or the browser's audio while it was already playing something (§5.5).
- Keeping screenshots. Frames live in memory until the description is written.
- Logging names, titles, labels, text, transcripts or descriptions (the voice-notes rules, unchanged).
- Transcribing every video the user downloads: only those from a messenger (§5.2).

## 3. Constraints and facts from the code

The voice-notes spec's §3 still holds. In addition:

- **Decoding.** `audio_toolkit/audio/decode.rs` uses symphonia (default formats plus `isomp4`, `aac`; the Matroska/WebM demuxer is in the build) and takes the first track whose codec isn't `CODEC_TYPE_NULL`. An MP4's H.264 track is `NULL` to symphonia, so its AAC track is taken. A file with no audio track fails with "The file has no audio track"; one that decodes to nothing with "The file has no audio". Nothing in the app decodes video frames.
- **Empty text is a failure today.** `transcription_jobs.rs:321-324` turns empty Parakeet text into `Err("Recording contains no speech")`, which raises `FileTranscriptionFailed` (Error) and marks the voice-notes item failed. A sticker of laughter would end as "Couldn't transcribe it" with an error notice.
- **History shows `transcription_text`** and copies it; `HistoryManager::update_transcription` (public) rewrites it. The module's store deletes its own entries with empty text at start (`voice_notes/store.rs:45-53`).
- **The neutral copy is deleted** as soon as `transcribe_file` returns (`voice_notes/mod.rs:719-732`), and a claimed file is recycled once its transcript is in History.
- **Claims and the watcher**: a claim lasts 10 s and takes only `WhatsApp Ptt`/`WhatsApp Audio` names (`claim.rs`); the watcher drops names `wants` refuses before anything else (`watch.rs:316`); the size cap is 32 MB.
- **The pick** gives up after 3 s (`pick.rs:45`) and reads names only of buttons and menu items.
- **The cleanup server.** `cleanup/server.rs` starts `llama-server` b12927 (verified asset `cleanup::LLAMA_SERVER`, x64 Vulkan only) with cleanup's fixed flags (`-c 2048`, `--n-predict 800`, `-t 4`, `--no-slots`, `--reasoning off`, no `--mmproj`), a 20 s health timeout, a 30 s warm-up with cleanup's prompt, and `choose_vulkan_device`, which finds no device without a name match. `assets.rs` downloads fixed URLs with SHA-256, resumable. Its spawn, port, API key, health wait and device choice are reusable; its arguments, warm-up and timeouts are not.
- **Downloads in the UI.** Cleanup's model downloads silently after a dictation and announces with a notice; the read-aloud voice download (`useVoiceDownload`) shows progress in the page. The latter is the pattern here.
- **Helper processes.** `helper_process.rs` makes one kill-on-close job per child; the app itself is in no job of ours. A second launch of the app forwards its arguments to the first and exits (`tauri_plugin_single_instance`), so a guardian mode must be handled in `main.rs` before Tauri starts.
- **Exit paths.** `RunEvent::Exit` already stops cleanup and read aloud (`lib.rs:1285-1287`); some paths call `std::process::exit` (`lib.rs:1049-1055`), which skips drop guards. Panics in `extern "system"` callbacks abort.
- `windows` 0.61 has WASAPI, audio sessions, Media Foundation and GDI as features. The `image` crate (PNG) is already in the tree through Tauri.

## 4. Approaches considered

For what can't be downloaded:

1. **Capture while it plays, quietly** (chosen **[owner]**). No network, no add-on, any page that plays sound. Costs real time and turns the whole browser down while listening.
2. **Instagram's "Ver transcripción"** (rejected **[owner]**): Meta transcribes it on its servers.
3. **A browser extension that taps the player's downloads** (rejected): a second component, per site, unproven.
4. **Fetching the media URL ourselves** (rejected): new network traffic (AGENTS.md).
5. **Reading the browser's cache** (rejected): another program's private storage.

For descriptions **[owner]**: sound labels from a small classifier (crude, no sentences); an audio-and-vision model on the existing server (chosen); both (more to build for little gain). For the model: Gemma 4 E4B from the spike **[builder call]**.

Where the description lives **[builder call]**: in the History entry's text (chosen: History already shows, copies and retains it, and nothing new is stored); a new History column (an upstream schema change); the module's own store (invisible once the card closes).

## 5. Design

```
 WhatsApp / Telegram / Signal / Instagram                     Local Voice (voice_notes)
 ----------------------------------------                     ---------------------------------------------------------------------
 user downloads a voice note or video ───────────────────┐
 Win+Alt+V, WhatsApp voice note or video: Options>Download┴─> watch (5.2) ─> claim ─> neutral copy ─┬─> frames of a video (5.4)
 Win+Alt+V, WhatsApp sound sticker: press its sound button ┐                                       │
 Win+Alt+V, Instagram voice message: press play ───────────┴─> listen (5.5) ─> WAV ────────────────┴─> file job (Parakeet) ─> describe (5.4) ─> History + card
                                                               + frames of the sticker
```

New files in the module **[builder call]**: `listen.rs` (the listen: start, stop rules, the capture thread), `volume.rs` (turning the browser down and always back up; the guardian), `describe/` (the description server, the request, the prompts), `frames.rs` (frames from a video file and from the screen). Hooks: `main.rs` (guardian mode), `transcription_jobs.rs` (empty text as a result), `lib.rs` (`RunEvent::Exit`), settings, General page, locales.

### 5.1 Words

- An **item** is anything on the card: a voice note, a video, a sticker, or an Instagram voice message.
- **Listening** is playing something with the browser turned down and capturing it.
- A **description** is the model's one or two sentences.

### 5.2 Files: videos from messengers (G1)

**What counts**, on top of the voice-notes rules (unchanged for audio):

- A video file (`.mp4`, `.mov`, `.m4v`, `.webm`) whose origin is a messenger:
  - its name starts with `WhatsApp Video` (to be checked on the device) or `signal-`; or
  - it is in the `Telegram Desktop` folder; or
  - **the window in front was a messenger when the file appeared** **[builder call]**: its process is `Telegram.exe` or `Signal.exe`, or a browser whose window title contains "WhatsApp" or "Telegram". The watcher reads the foreground window's process and title (never logged) on every tick where a folder changed, and a new file counts if any such reading in the 10 s before its final name appeared was a messenger. This covers Telegram Web and namings we don't know. The app name comes from the same reading (WhatsApp or Telegram), else from the name rules.
- The same foreground rule admits audio files the voice-notes rules skip (an `.mp3` from Telegram Web, say).
- The watcher keeps every new name it sees for those 10 s, partial or not, so it can apply the rule when the final name appears.
- **Too big** for a video: 128 MB **[builder call]**, about 15–25 minutes of WhatsApp video; the audio is decoded into memory and kept as a WAV in History.
- **No sound.** A video with no audio track, or silent audio, shows "This video has no sound". With descriptions on it is described from its frames, and gets no History entry (there is no audio to keep) **[builder call]**.

**The shortcut's videos.** A claim for a video lasts 60 s (WhatsApp may first fetch it), takes `WhatsApp Video …` files, and its length comes from the video button's name. Its file goes to the Recycle Bin once its text is in History, under the voice-notes rules (length within 1 s, same path, size and creation time) **[builder call]**: the owner's rule against filling Downloads applies to what the shortcut saved; History keeps the sound as a WAV, and the video stays recoverable from the Recycle Bin. A video saved by hand stays, as before.

The neutral copy is named `Video from WhatsApp.mp4` and so on.

### 5.3 The shortcut (G1, G2, G3)

Win+Alt+V keeps its rules (nothing during a dictation, the window check before any UI Automation call, its own worker, its budgets). The window check now knows two sites:

- **WhatsApp**: as before.
- **Instagram**: Chrome, Edge or Brave with "Instagram" in the window title.

**In WhatsApp**, the row under the pointer is found as before, and decides **[builder call]**:

1. **Voice note**: a `Slider` whose value reads `m:ss/m:ss`. As before.
2. **Sound sticker**: a `Button` named exactly one of the sticker-sound labels ("Sonido del sticker"; English provisional "Sticker sound"). Listen (§5.5). The area for frames is the rectangle of the row's other button that contains an `Image` at least 100 px on a side (the sticker), else (an animated sticker while it plays is drawn with no `Image`) the other button that is itself at least 100 px on a side; with neither, it isn't a note. Only in Chrome, Edge and Brave; in WhatsApp Desktop or Firefox the hint is "Stickers work in Chrome or Edge".
3. **Video**: exactly one `Button` whose name parses as a length (`m:ss` or `h:mm:ss`), and no other button in the row containing an `Image` at least 100 px on a side. Options → Download, as for a voice note; a video claim (§5.2). An album (more media) gets the hint "Open the video first" and nothing is invoked: the album's menu may download every item.
4. **Sticker without sound**: no sound button, but a button at least 100 px on a side whose name starts with "Sticker" (its picture). Stickers without sound stay out of scope; the hint says why: "This sticker has no sound" ("Este sticker no tiene sonido"). Added 2026-12-11 after the owner read "Nothing to transcribe here" on such stickers as a failure **[owner]**.
5. Otherwise: "Nothing to transcribe here".

**In Instagram**, from the element under the pointer, walk up at most 4 parents to the first element whose direct children include a `Slider` and a `Button`. That element is the player. Only its direct `Button` children have their names read; one must be exactly a play label ("Reproducir", English provisional "Play"). The length is the slider's `RangeValue` maximum, to be confirmed on the device (§7). Then listen. Otherwise: "Nothing to transcribe here". "Ver transcripción" is never invoked: it isn't in the table.

**Hints.** `pointAtVoiceNote` becomes "Nothing to transcribe here" ("Aquí no hay nada que transcribir"); new: "Open the video first", "Stickers work in Chrome or Edge", "Your browser is playing sound", "Your browser is muted". Each must fit the hint pill (215 px of 12 px text), checked in English and Spanish.

The labels table gains the sticker-sound and play labels. The pick still only compares names, never stores or logs them.

### 5.4 Descriptions (G4)

**Model.** Gemma 4 E4B-it, from ggml-org on Hugging Face, through `assets.rs` with fixed URLs and SHA-256:

- `gemma-4-E4B-it-Q4_0.gguf`, 4,590,807,392 bytes, sha256 `a555b900214b477d8880e7832e0b8925e139b0159640036b09fe472b6f2097f2`
- `mmproj-gemma-4-E4B-it-Q8_0.gguf`, 559,874,848 bytes, sha256 `9257f21a0f5358204b4a612cff83fad2e56412f4f607f0049331ce60c0cf9d34`

Checked 2026-12-08: both URLs answer 200 without a Hugging Face login, the repo isn't gated, and Gemma 4 E4B-it is Apache-2.0 (Google's model card and ggml-org's repo).

**Setting.** "Describe stickers and videos", off by default, under the voice-notes switch in General, with the download size (5.2 GB, plus up to 65 MB for the 38 MB server and the 27 MB ONNX Runtime if cleanup and read aloud haven't fetched them) in its description **[builder call]**: a large download most users won't want. Shown only on Windows x64 with a GPU `choose_vulkan_device` finds. Turning it on downloads the model, the projector, the server binary, the sound tagger with its labels, and read-aloud's ONNX Runtime if read aloud hasn't fetched it (resumable, progress and Retry under the switch, like the read-aloud voice), then runs one warm-up request in the background (health and warm-up timeouts of 180 s each, for the one-time Vulkan compile). Turning it off stops the server and keeps the files; a "Remove" link deletes the model files (the model, the projector, the tagger and its labels), never the server binary or the runtime other features share. Corrupt files are found by SHA-256 as for cleanup, with a bad-asset case for the projector.

**Server** **[builder call]**. A second `llama-server` from the same binary, started on demand when the first item needing a description arrives: `-m <model> --mmproj <projector> -ngl 99 -c 4096 -np 1 --no-slots --jinja --reasoning off --no-webui -t 4 --host 127.0.0.1`, on cleanup's device choice, its own port and API key. It stops after 2 minutes without a request, and on `RunEvent::Exit`. Dictation comes first: a description request waits while a dictation records or transcribes, like file jobs do between chunks. No free-memory check: on the owner's 8 GB GPU, cleanup's server, Parakeet and Gemma fit with a small spill to shared memory, measured at 2.7 s per description instead of 1 s; that is accepted, and the stress test runs with cleanup's server up. A request times out after 30 s. A failed start or request leaves the item with its words and "Couldn't describe it" (no notice: the words are the result).

**What is described.** Stickers and videos, when the setting is on.

**Sound tags** (revision 3). CED-mini (`mispeech/ced-mini` on Hugging Face, Apache-2.0, trained on AudioSet), as ONNX, through `assets.rs` at a pinned revision (`26c3ebcae85d4330f4fc26763f029539a3afcda0`):

- `model.onnx` as `describe/ced-mini.onnx`, 10,890,069 bytes, sha256 `2a86374dbe1fa03e96b0acf6a02618ac71852d12aa3d72a030b062ff1e5c5434`
- `config.json` as `describe/ced-mini.json`, 25,058 bytes, sha256 `4036cba16f3759f5588e731029327969ff30a475fe23268fa698530cd7fd10ea` (its `id2label` gives the 527 labels: none are copied into the app)

It runs on the CPU (2 threads) through read-aloud's ONNX Runtime, loaded by path (`ort` load-dynamic), with its telemetry off, in the app's own process **[builder call]** (11 MB, milliseconds per sound: a worker process would cost more than it saves, at the price that a native crash in ONNX Runtime takes the app down), about 15 to 30 ms per sound. Its graph takes the 16 kHz waveform and gives a probability per label; it takes at most about 10 s, so the first 30 s are cut into the fewest equal windows of at most 10 s and each label keeps its best score. The labels scoring at least 0.15 that say something (not Speech, Animal, Domestic animals, Wild animals, Sound effect, Inside, Outside, Silence, Noise, Environmental noise), at most five, go into the sound's question. Without the tagger (not downloaded, failing to load or run), a description goes on without tags.

**Requests** (revision 3: two, `/v1/chat/completions`, each `temperature 0`, `max_tokens 120`, `chat_template_kwargs.enable_thinking false`, `cache_prompt false`), in the app's language (Spanish when the app is in Spanish, English otherwise):

1. The sound: its system prompt; the first 30 s as 16 kHz mono WAV (`input_audio`); then the text: `Automatic speech transcript: "<words>"` / `Transcripción automática de la voz: "<words>"` when Parakeet wrote words, the tags line when there are tags (`Tags from a sound detector (with their probability; they can be wrong): Whip 0.66` / `Etiquetas de un detector de sonidos (en inglés, con su probabilidad; pueden fallar): Whip 0.66`), when there are words and the tags line keeps tags of 0.30 or more that aren't the voice (its speaking, singing and shouting labels) `"Besides the voice, the detector hears: Breaking. Say what that sound is too."` / `"Además de la voz, el detector oye: Breaking. Di también qué es ese sonido."` **[builder call]**, when the words (after the cut below) are over 20 `"The voice says more than one short sentence: do not copy its words; say in a few words what it talks about."` / `"La voz dice más de una frase corta: no copies sus palabras; di en pocas palabras de qué habla."`, and "Describe this audio." / "Describe este audio.". A sound the app decides is silent (RMS below −50 dBFS over that part) is never asked about: its line is "Nothing can be heard." / "No se oye nada.". For media longer than 30 s, the words are cut to the share of the text that matches the first 30 s (by length ratio), at most 600 characters.
2. The frames, when there are any: their system prompt, three PNG frames of at most 512 px, and "Describe what is seen." / "Describe lo que se ve.".

The description is the sound's answer, a space, and the frames' answer. A failed question about the frames keeps the sound's answer; a failed question about the sound is a failed description.

**Prompts** (revision 3, measured in `docs/benchmarks/voice-notes.md`):

- The sound, English: "You describe the sound of a sticker or short video. Listen to the audio only. Answer in English with one or two short sentences starting with "You can hear": what makes each sound and how it sounds (for example: a voice, laughter, a bark, a crack, a knock, a whistle, a siren, applause, music). If someone says one short sentence, quote it exactly in the language it is spoken, without translating it; if they say more, say in a few words what they talk about, without quoting it. Also mention the music and any other sounds before, during or after the voice. If you are not sure of the source, describe how it sounds instead of guessing. No preamble."
- The sound, Spanish: "Describes el sonido de un sticker o vídeo corto. Escucha solo el audio. Responde en español con una o dos frases cortas que empiecen por «Se oye»: qué produce cada sonido y cómo suena (por ejemplo: voz, risa, ladrido, chasquido, golpe, silbido, sirena, aplausos, música). Si alguien dice una frase corta, cítala exacta entre comillas, en el idioma en que se dice, sin traducirla; si habla más, di en pocas palabras de qué habla, sin citarlo. Menciona también la música y los demás sonidos que haya antes, durante o después de la voz. Si no estás seguro de la fuente, describe cómo suena en vez de adivinar. Sin introducciones."
- The frames, English: "You describe what is seen in a few frames of an animated sticker or short video. Answer in English with one short sentence starting with "You can see": who or what appears and what it does, what it holds in its hands or paws only if it really holds something, and any written text that can be seen, quoted exactly. Name objects precisely. Do not describe sounds. No preamble."
- The frames, Spanish: "Describes lo que se ve en unos fotogramas de un sticker animado o vídeo corto. Responde en español con una frase corta que empiece por «Se ve»: quién o qué aparece y qué hace, lo que sostenga en las manos o patas solo si de verdad sostiene algo, y todo texto escrito que se vea, citado tal cual entre comillas. Nombra los objetos con precisión. No describas sonidos. Sin introducciones."
- The prompts never name WhatsApp. Constants in `describe`, pinned by a test.

Revision 2's single request (P9: the sound, the frames and one prompt for both) is replaced: with both at once, the model describes the sound the picture suggests.

**Order.** A video's job is queued first, and its frames are read from the neutral copy right after, while Parakeet transcribes it, so its words never wait for them (a 60 s video's frames took 1.2 to 2.5 s in a debug build); they wait in memory, and a description whose words are done waits for them. A video with no sound track has its frames read at once. Then Parakeet; then the description, which quotes Parakeet's words when they are one short sentence.

**Frames.**

- From a video file: Media Foundation's source reader, video processing on, RGB32, at 5 %, 50 % and 95 % of the length, scaled, turned upright as a player shows them (the file's `MF_MT_VIDEO_ROTATION`, which the reader doesn't apply), and encoded as PNG with the `image` crate. If they can't be read, the video is described from its sound only.
- From the screen, for a sticker: while listening, every 250 ms, the sticker's rectangle is copied from the screen (GDI `BitBlt` from the screen DC, physical pixels) into a ring of frames. A copy is kept only if, at that moment, the browser's root window is the foreground window, the pointer's original point still hits that root window (`WindowFromPoint`), the sticker's rectangle (re-read from its cached element) hasn't moved, and the card doesn't overlap it. After the stop, the first, middle and last kept frames are used; with none, the description is audio only.

**Where it goes.** When the description is written, the entry's text becomes the description, a blank line, and the words (or the description alone when there are no words), through `HistoryManager::update_transcription`. History shows, copies and retains it like any entry. The card shows the two parts separately.

### 5.5 Listening (G2, G3)

**Empty words are a result** (one hook in `transcription_jobs.rs`): a job queued by the module may carry "empty is fine"; for it, empty Parakeet text finishes the job with empty text, no error and no notice. Stickers, videos and Instagram messages are queued that way; dropped files and voice notes keep upstream's rule. The module's start-up sweep deletes its own empty entries only when their item has no description.

One listen at a time. Win+Alt+V during a listen stops it (§5.5.5).

1. **The browser.** The process owning the root window under the pointer is the browser's main process (Chrome, Edge, Brave). Its audio service is a direct child, which include-tree capture covers. Windows older than 10 build 19041 has no process loopback: hint "Couldn't play it", nothing changed.
2. **Not while it plays or is muted.** If any of the browser's audio sessions, on any active output device, is active and its peak meter is above -60 dBFS over 200 ms (revision: "above zero" refused every hovered sound sticker, whose idle stream Chrome keeps active near -93 dBFS), the hint is "Your browser is playing sound" and nothing is touched **[builder call]**: a call, music or a video in another tab would otherwise be silenced for the user and captured into the item. If its sessions are muted in the mixer, the hint is "Your browser is muted" (a muted session captures silence).
3. **Turn it down** (§5.6): every audio session owned by the browser or its direct children, on every active output device, goes to volume 1e-4 (journaled first); sessions created while listening are turned down from the session-created notification, before their first sound.
4. **Capture.** Process loopback on the browser's main process, include tree, 16 kHz mono 32-bit float from the engine, every sample multiplied by 1e4 and clamped to ±1. Activation is checked before step 3 turns anything down.
5. **Play.** Invoke the sticker's sound button, or Instagram's play button. WhatsApp's sticker button offers only UI Automation's Toggle, not Invoke, so a press toggles where there is no Invoke (seen on the device; every press of the pick works this way, menu items included, which today all have Invoke). The sticker's toggle reads on while its sound plays: a first press that finds it on (left on by a play of the user's) toggles it off, waits 150 ms, then toggles it on, so the press starts the sound instead of stopping it.
6. **Stop** at the first of:
   - a sticker: 1 s below −60 dBFS (20 ms windows) after sound was heard, since its sound plays once **[owner]**;
   - Instagram: the slider's value reaching its maximum (within 0.3 s), or the value not moving for 2 s after sound was heard (paused);
   - nothing heard within 5 s of pressing: "Couldn't play it";
   - the cap: 30 s for a sticker, 10 minutes for an Instagram message **[builder call]**;
   - Stop on the card, ×, Win+Alt+V, or a dictation starting (a dictation wins; what was captured is kept).
7. **Put things back.** If sound is still arriving at the stop (a sticker that didn't stop by itself), press the sound button once more and wait up to 2 s for silence; restore the volume only once the capture is silent, or after 10 s (the cap on staying quiet). Then restore (§5.6). Instagram's player is left where it stopped.
8. The capture becomes a WAV in the voice-notes folder, `Sticker from WhatsApp.wav` or `Voice message from Instagram.wav`, queued as "empty is fine", and goes through the file job, the card and, for a sticker with descriptions on, the description with its frames.

UI Automation during a listen (the sound button, the slider, the sticker's rectangle) runs on the listen's own worker, with the elements found by the pick cached; the pick's 3 s abandon applies to the pick, not to the listen.

The card shows the item from the press as "Listening…" with the elapsed time, a Stop button, and the line "Your browser is quiet while it listens" **[builder call]**.

### 5.6 The browser's volume always comes back (G5)

Four layers **[builder call]**:

1. **Journal first.** Before the first change, the app writes `listen_volume.json` in its data folder, atomically (temporary file, then rename): for each browser program (image path) and output device, the original volume of its sessions. Pending entries for other programs are kept. If an entry already exists for a program and device, its original is kept, never re-read (re-reading would take 1e-4 as the original). A session found at 1e-4 (±1e-5) with no entry is treated as left over by the app and restored to 1.0; any other low volume is the user's and is kept. Mute is never changed.
2. **Restore on every normal path.** When listening ends, fails or is cancelled, every session of that program on each journaled device, re-enumerated (so a session that appeared meanwhile is restored too), goes back to its program's original; then its journal entry is removed. Also from a drop guard on the listen thread, from `RunEvent::Exit`, and before any `std::process::exit` the app calls. COM callbacks catch panics.
3. **Guardian.** At the first listen of an app session, the app starts a copy of itself as `Local Voice --volume-guardian <journal path>`, with an inherited handle to the app's own process, handled in `main.rs` before Tauri starts so single instance never sees it. It isn't put in a job. It lives until the app exits: when the app's handle signals, it restores whatever the journal still holds and exits. If it can't start, listening still runs (layers 2 and 4 remain). Task Manager's "End process tree" kills it too: accepted, layer 4 covers it.
4. **At start.** If the journal holds entries, the app restores the live sessions from it. A program that isn't running keeps its entry, and the app restores its sessions the moment they are created (the session-created notification), then removes the entry. The registry isn't edited.

The system volume and default device are never changed. If the default output device changes while listening, listening stops and restores.

### 5.7 The card

Items gain a kind (voice note, video, sticker, voice message) and an app (WhatsApp, Telegram, Signal, Instagram, unknown), codes from Rust shown through i18n. New states:

- Listening (elapsed time, Stop, the quiet-browser line);
- Describing…, under the words;
- the description, in italics, above the words, or alone when there are no words;
- "This video has no sound", "No words in this sticker" (no words and descriptions off), "Couldn't play it", "Couldn't describe it".

Copy copies what the item shows: the description, then the words. Retention (keep 10) counts every kind. Listening and Describing are unfinished, so an outside click does nothing during them. × during a listen stops it and cancels the item; × during Describing cancels the description and keeps the words in History.

### 5.8 Settings and help

In General, the voice-notes switch's description becomes: "When you download a voice note or a video from a messenger, its text appears in a card. Or point at a WhatsApp voice note, video or sticker, or an Instagram voice message, and press [shortcut]." The new switch "Describe stickers and videos" sits under it (§5.4).

## 6. Privacy

- Nothing is sent anywhere. The new downloads are the model files and the server binary, fixed URLs, verified. Requests to the description server stay on loopback. Instagram's transcript button is never pressed.
- Listening captures only the pointed browser's audio, only after the press, only while that browser wasn't already playing, until it stops. The capture becomes the item's WAV in History, like a voice note's.
- Frames are the sticker's rectangle while the browser is in front, or three frames of a downloaded video; in memory only.
- The watcher's foreground check reads one window's process and title when a folder changes, never logged or stored.
- The pick reads button names only inside the row or player it found structurally.
- Logs: counts, durations, fixed reasons. Never titles, labels, names, text or descriptions.
- Stored: text (words and description) and WAVs in History, the module's entry ids, and the volume journal while a turn-down is pending.

## 7. Testing and gates

**First, on the device, with the owner** (before `pick` and `listen` are built for each, recorded in the plan's ledger; the design adjusts if they differ): a single-video row's shape; a WhatsApp video's Download name and format; the sticker sound button's state while playing and after; Instagram's slider maximum and value at the end, and the English labels if the owner can switch; that process loopback captures Chrome's audio service with the browser root's PID, in Chrome and Edge; whether a Chrome session routed to a non-default device is captured.

**Unit tests:** video names, the foreground rule (messenger titles, other titles, a partial name that becomes final, nothing in front), the caps; pick on fake trees for a sticker row, a single video, an album, an Instagram player (and that no button outside it has its name read), and their misses; the stop rules on synthetic captures (sticker silence, Instagram end, pause, nothing heard, cap); gain and clamp; the "already playing" and "muted" refusals; the journal (first write, existing entry kept, 1e-4 left over, a user's low volume kept, two programs, atomic write, restore of a session that appeared later); the guardian's arguments and its two endings; "empty is fine" jobs (no error, no notice; other jobs unchanged); the request body (audio left out on silence, words line only with words, words cut for long media, prompts without vision parts, no "WhatsApp" in any prompt); the History text with and without words; frame times; the frame keep rules.

**On the device:**

- Description gate: on the spike's clips, at least 18/22 with frames and no invented quote, Spanish answers when the app is in Spanish.
- Timing gates (empty queue): a 5 s sticker, press to words ≤ sticker length + 2 s; description ≤ 3 s after the words with the server running, ≤ 15 s from cold (warm-up done); a 1-minute WhatsApp video downloaded, landing to words ≤ 2 s.
- The volume comes back: after a normal listen, Stop, ×, a dictation, killing the app mid-listen (guardian), killing both (next start), and with the browser closed meanwhile. Chrome's mixer volume checked each time.
- The user hears nothing: the device loopback during a listen stays below −70 dBFS, and the owner listens once with headphones.
- Stress: a sticker with no sound; pressing during a listen; a dictation during a listen; YouTube playing in another tab (refused); a call-like stream started mid-listen; 10 stickers in a row; the description server killed mid-request; descriptions turned off mid-download; cleanup's server running; a 20-minute video; a video with no audio track; Chrome closed mid-listen.
- Recorded flows (the card only, never the chat): a sticker, a video, an Instagram message.

## 8. Documentation

`docs/architecture.md` (the voice-notes section: listening, the volume guard, descriptions, the labels table), README (one paragraph), `docs/benchmarks/voice-notes.md` (the description benchmark and the new timings), THIRD_PARTY_NOTICES (Gemma), AGENTS.md (the module line), i18n in every locale. Issues for later: tab-only capture; other sites through listening; the two-step description (better on mismatched sound and picture, twice as slow); listening in Firefox and WhatsApp Desktop.
