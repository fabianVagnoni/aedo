# Local Voice's web page

The page a friend gets sent: one download button, how it works, what it needs, and the
privacy policy the Microsoft Store asks for (the app uses the microphone). English at the
root, Spanish in `es/`. Plain HTML and one stylesheet in the app's colors: no scripts,
web fonts or trackers, so the page itself sends nothing anywhere.

Before publishing, fill in, in all four pages:

- `STORE_PRODUCT_ID`: the Store ID from Partner Center (12 characters, like `9NBLGGH4R32N`).
  The button downloads Microsoft's small installer, which installs and opens Local Voice
  without opening the Store app.
- `INSTALLER_URL`: where the NSIS installer is downloaded from, for PCs without the Store.
- `CONTACT`: how to reach us about privacy.

Where to host it is open. GitHub Pages and downloadable Releases need a public repository,
and this one is private. See [the design](../docs/superpowers/specs/2026-12-11-installer-design.md).
