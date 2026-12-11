# Aedo's web page

The page a friend gets sent: one download button, the voice messages Aedo turns into text
(WhatsApp, Instagram, Telegram, Signal), the Windows warning and how to get past it, how to
start, what it needs, and the privacy policy. English at the root, Spanish in
`es/`. Plain HTML and one stylesheet in the app's colors (ivory, warm ink, terracotta) with
a serif Windows already has: no scripts, web fonts or trackers, so the page itself sends
nothing anywhere. The lyre and the "aedo" lettering are inline SVG, the same drawings as
the app's (`src/components/icons/AppMark.tsx`). The footer credits Handy with its own
wordmark, `handy.svg`, made from `src/components/icons/HandyTextLogo.tsx` in Handy's colours.

`.github/workflows/pages.yml` publishes this folder to https://fabianvagnoni.github.io/aedo/
whenever it changes on `main`. The download button points at
`https://github.com/fabianVagnoni/aedo/releases/latest/download/Aedo-Setup.exe`, so each
release must carry the installer under that name; `src-tauri/packaging/build-release.ps1`
writes it to `bundle/nsis/Aedo-Setup.exe`.

To publish a version: build, then `gh release create v<version> <path>/Aedo-Setup.exe`.
