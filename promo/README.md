# Promo films

The films for Aedo's launch, drawn in code with [Remotion](https://remotion.dev). This folder has its own `package.json`, so the app's build, tests and bundle never see it.

The interface in the films is the app's own: `src/app/` runs the real React components from `../src` against a mock of the Rust side, one exact state per frame.

```powershell
bun install            # once, here and in the repository root
bun run studio         # live preview in the browser
bun run compare card   # is the card in the films the app's card, to the pixel?
bun run compare pill   # the same for the recording pill
bun run typecheck
```

Rules:

- Never use `Math.random`, `Date.now` or CSS transitions in a composition. Every frame must come out the same whatever was drawn before it (`bun run compare card --order` checks it).
- Don't edit `../src` for a film.
