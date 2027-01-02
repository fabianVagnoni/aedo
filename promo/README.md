# Promo films

The films for Aedo's launch, drawn in code with [Remotion](https://remotion.dev). This folder has its own `package.json`, so the app's build, tests and bundle never see it.

The interface in the films is the app's own: `src/app/` runs the real React components from `../src` against a mock of the Rust side, one exact state per frame.

```powershell
bun install            # once, here and in the repository root
bun run studio         # live preview in the browser
bun run compare card   # is the card in the films the app's card, to the pixel?
bun run compare pill   # the same for the recording pill
bun run check:layout   # one still per shot in out/stills/, with its text checked
bun run sheet          # those stills on one page per film
bun run review FilmB   # a whole film, 5 frames a second, on pages in out/review/
                       # also VerticalA, VerticalB (9:16), LoopA and LoopB (silent)
bun run sfx            # makes every sound again, into public/sfx/
bun run check:audio a  # does every sound start on its frame, and how loud is it? (a or b, or a tall)
bun run master FilmB   # the finished file, in out/masters/. Refuses when a take or a rule of the films is broken
                       # --draft makes one to watch, in out/drafts/
bun run typecheck
bun run test
```

Rules:

- Never use `Math.random`, `Date.now` or CSS transitions in a composition. Every frame must come out the same whatever was drawn before it (`bun run compare card --order` checks it).
- Don't edit `../src` for a film.

## What is real and what is staged

- The exchanges with Marta (a) and Sam (b) are **staged**: written for the films, on the app's real interface. Their takes say `staged: true`, and then the end card has to say they are re-creations. A test checks it. The loops have no end card, so say it beside them.
- Aedo's voice in b is always real, and `checkTakeB` refuses a take without it.
- Every figure, and every "not sped up", belongs to the two **screen recordings** in `src/takes/footage.ts`. Each of their moments is a frame of the clip, and `src/films/real.test.ts` works the figures out from those frames.

## The screen recordings

The raw recordings stay out of the repository: they show private chats. `scripts/footage.py` turns each one into a clip in `public/takes/`, twice as large so the camera can come close:

```powershell
python scripts/footage.py whatsapp <raw.mp4> <work folder>
python scripts/footage.py dictation <raw.mp4> <work folder>
python scripts/footage.py voices <folder with read, closing and dub.wav>
```

- The WhatsApp clip starts from a painted-over chat. Only the voice message, WhatsApp's menu and Aedo's card are copied back from the recording, so whatever nobody thought of stays hidden. For another recording, measure those places again, and look at every state of the clip before using it.
- The dictation clip is GitHub's comment box alone, without the browser's red spelling marks. The same command also takes the page's heading from the start of the recording (`page.png`).
- The voice heard over the dictation is an AI voice saying the same words: the person who dictated asked not to be heard. The film says so while it plays and on the end card. `scripts/dub.py` makes it, with the engine Aedo reads aloud with. To use a person instead, cut their sentence to the same place, set `voiceFrame`, `words` and `voiceEndMs` in `src/takes/footage.ts`, and take both notes out.
- Keep the work folder outside the repository too: it has the raw frames.

## What film b says about the screen and the cloud

- **"It checks your screen for names."** "Use words on screen" has to be on, and the end card says it is off until then. Aedo reads the window's title and the page's text. It leaves web addresses out (`src-tauri/src/vocabulary/extract.rs`), so the film shows the name in the page's heading, not in the browser's bar.
- **"By ear alone, it wrote “Aidle”."** The voice of the person who dictated, transcribed again with `--transcribe-file` in a portable copy of Aedo 0.2.4, with and without "aedo" in My words and everything else the same. Without it: "Aidle" twice and "Aido" once, from three slightly different starts. With it: "aedo" all three times. The AI voice behaves the same: "IADO" without it and "aedo" with it. It doesn't always help, though: said so that it sounds like "Ido", the name comes out as "IDO" either way. For another recording, try it again and change `withoutScreen` in `src/takes/footage.ts`.
- **"No cloud. It works offline."** On 2027-01-02, 606 looks at that copy's connections while it transcribed found none, and every request in Aedo's own log went to 127.0.0.1. Only the first download of the models needs the internet.

## Recording a take

`src/takes/a.ts` and `b.ts` hold the two exchanges: their words, voices and waits. To make one real instead of staged, record it as below.

### Before

- In Aedo's settings, set the overlay's style to **Live** and leave **Clean up my dictation** on. Without them there are no live words, and the "um" stays in.
- Each voice message you transcribe is kept, and Aedo keeps the last ten. Star the older ones you want to keep.
- Close every chat and window you wouldn't show. The recorder writes down everything Aedo's card or pill shows while it runs, in `out/takes/`, which is not in git.

### Every time

1. Close Aedo from its tray icon. Then start it from PowerShell with its debugging port open:

   ```powershell
   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9333'
   & "$env:LOCALAPPDATA\Aedo\handy.exe"
   ```

2. Warm it up, or the waits will be those of a cold start: wait 30 seconds, dictate a sentence and have another one read aloud. For a, also press Win + Alt + V on the message once and wait for its text: the recorder can only listen to a card that has been open before.
3. In another PowerShell, in this folder, start `node scripts/record-take.mjs a` or `b`.
4. Record the screen at 60 fps, with the system's sound and the microphone on separate tracks. Do the steps below.
5. Ctrl + C in the recorder writes the file to `out/takes/`. If it says that some have no time from the keys, don't use those.
6. Close Aedo and start it the normal way. While the port is open, any program on the PC can read Aedo's windows.

### a, a voice message

The message is Spanish, about two minutes long, on any subject you'd show, and it ends with a short sentence that gives the answer: "Total, que la cena es a las nueve." A goodbye of up to eight words after it is fine. The film answers "A las nueve, perfecto.", so for another hour change `reply` in `src/films/a/timeline.ts`.

Open WhatsApp Web on a chat of your own that has it. Point at the message, press Win + Alt + V and wait for the text. Do it three times and use the second or the third.

### b, reading and dictation

Put these two texts on screen, in a new email for example:

> Are you still coming tonight? Tell me when your train gets in, and I’ll keep you a seat.

> Free. No account. Your voice never leaves your PC.

1. Select the first, tap Alt + Win and let Aedo finish. Three times.
2. Click in an empty reply, hold Ctrl + Win and say: "Hi Sam, um, the the train gets in at six. Could you make it a window seat?" Three times. **Keep the text Aedo types each time**: the recorder can't see it.
3. Select the second text, tap Alt + Win and let Aedo finish. Three times.

### From the file to the film

Pick one take of each and copy it into `src/takes/a.ts` or `b.ts`.

| Field                                                    | Where it comes from                                                                                                    |
| -------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| `text`, `lengthSecs`, `cardMs`, `waitMs`, `progress`     | the file (a)                                                                                                           |
| `answer`                                                 | the sentence that gives the answer, copied from `text` letter by letter                                                |
| `live`, `bars`, `releaseMs`, `workingMs`, `workingKind`  | the file (b), from the dictation                                                                                       |
| `readDelayMs`                                            | the file (b), `delayMs` of the reading you picked                                                                      |
| `samText`, `closingText`                                 | the two texts above                                                                                                    |
| `reply`                                                  | the text Aedo typed                                                                                                    |
| `spoken`                                                 | the microphone's track: each word, when it starts, and `dropped: true` for the ones that aren't in `reply`             |
| `readWords`, `readEndMs`, `closingWords`, `closingEndMs` | the system's track: when each word starts and when the voice ends, counted from the start of the voice                 |
| `audio`                                                  | those three stretches as WAV files in `public/takes/`: `voice` starts when the keys go down, the others with the voice |
| `source`                                                 | Aedo's version, the graphics card and the day                                                                          |

Then set `staged: false`, take the line about the re-creation out of the small print (`SMALL_PRINT_A` or `SMALL_PRINT_B` in the film's `timeline.ts`), and run `bun run test`, `bun run check:layout` and `bun run check:audio a` or `b`. They say what doesn't fit.

`cardMs` comes from Aedo's log, a few hundredths of a second short. Check it against the screen recording: from the frame where the last key goes down to the one where the card opens. If they are more than three frames apart, add the difference to `cardMs`, `waitMs` and every `progress` time.

The films say "RTX 5070" in four places. On another computer, change them in the small print of both `timeline.ts` and in the label of `src/films/b/scenes.tsx`.

`out/` is not in git. Only the voice files chosen for a film go into `public/takes/`.
