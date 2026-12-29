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
bun run master FilmB   # the finished file, in out/masters/. Refuses while the take is a draft
                       # --draft makes one to watch, in out/drafts/
bun run typecheck
bun run test
```

Rules:

- Never use `Math.random`, `Date.now` or CSS transitions in a composition. Every frame must come out the same whatever was drawn before it (`bun run compare card --order` checks it).
- Don't edit `../src` for a film.

## Recording a take

`src/takes/` holds what Aedo really did in one recording: its words, its voice and its waits. While `final` is `false` they are a draft.

1. Close Aedo from its tray icon. Then start it from PowerShell with its debugging port open:

   ```powershell
   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9333'
   & "$env:LOCALAPPDATA\Aedo\handy.exe"
   ```

2. Record the screen at 60 fps, with the system's sound and the microphone on separate tracks.
3. In another PowerShell, in this folder, start `node scripts/record-take.mjs a` or `b`, and do the steps below. Ctrl + C writes the file to `out/takes/`.
4. Close Aedo and start it the normal way. While the port is open, any program on the PC can read Aedo's windows.

**a, a voice message.** Open WhatsApp Web on a chat of your own that has the two-minute message. Point at the message and press Win + Alt + V. Wait for the text. Do it three times; the first one is slower because the model has to load. The file keeps everything the card shows, so don't open other people's messages while it records.

**b, reading and dictation.** With the email text on screen, select Sam's message and tap Alt + Win. Then click in the reply, hold Ctrl + Win and say the sentence with an "um" and a doubled "the", three times. Last, select the closing line and tap Alt + Win.

`out/` is not in git. Only the voice files chosen for a film go into `public/takes/`.
