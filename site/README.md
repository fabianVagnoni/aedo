# Aedo's web page

The page a friend gets sent: one download button, the voice messages Aedo turns into text
(WhatsApp, Instagram, Telegram, Signal), the Windows warning and how to get past it, how to
start, what it needs, and the privacy policy. English at the root, Spanish in
`es/`. Plain HTML and one stylesheet in the app's colors (ivory, warm ink, terracotta) with
a serif Windows already has: no scripts or web fonts. One invisible image counts visits
(see [Stats](#stats)); the page sends nothing else anywhere. The lyre and the "aedo" lettering are inline SVG, the same drawings as
the app's (`src/components/icons/AppMark.tsx`). The footer credits Handy with its own
wordmark, `handy.svg`, made from `src/components/icons/HandyTextLogo.tsx` in Handy's colours.

`.github/workflows/pages.yml` publishes this folder to https://fabianvagnoni.github.io/aedo/
whenever it changes on `main`. The download button points at
`https://github.com/fabianVagnoni/aedo/releases/latest/download/Aedo-Setup.exe`, so each
release must carry the installer under that name; `src-tauri/packaging/build-release.ps1`
writes it to `bundle/nsis/Aedo-Setup.exe`.

To publish a version: build, then `gh release create v<version> <path>/Aedo-Setup.exe`.

## Films

`films/` has one film per language, `aedo-en` and `aedo-es`, each with a tall cut for phones
(`-tall`) and a picture to show before it plays (`.jpg`, a frame of the film). They play in
the browser's own player, and nothing of a film is fetched until someone presses play. Keep
the files small: they stay in the repository's history for good.

## Stats

- **Visits:** https://fvagnoni.goatcounter.com, the owner's GoatCounter account. Each page ends
  with one 1x1 image, `https://fvagnoni.goatcounter.com/count?p=<page>`, and no script: an
  image can't change the page or its download link. GoatCounter sets no cookies and never
  stores the IP address or User-Agent; its response is `no-store`, so every visit counts.
  Ad blockers hide some visits and an image can't tell which site sent a visitor, so the
  numbers are a floor. Both privacy pages say the site counts visits.
- **Downloads:** GitHub counts every download of the installer, including through the
  page's `releases/latest/download` link. The owner sees the count per version on the
  Releases page, or all of them with
  `gh api repos/fabianVagnoni/aedo/releases --jq '.[] | "\(.tag_name) \(.assets[0].download_count)"'`.
  Our own test downloads count too.
