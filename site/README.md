# Local Voice's web page

The page a friend gets sent: one download button, the Windows warning and how to get past
it, how it works, what it needs, and the privacy policy. English at the root, Spanish in
`es/`. Plain HTML and one stylesheet in the app's colors: no scripts, web fonts or
trackers, so the page itself sends nothing anywhere.

It is published from the public repository `fabianVagnoni/local-voice-app` with GitHub
Pages; the source stays in this repository. The download button points at
`https://github.com/fabianVagnoni/local-voice-app/releases/latest/download/LocalVoice-Setup.exe`,
so each release must carry the installer under that name. `src-tauri/packaging/build-release.ps1`
writes it to `bundle/nsis/LocalVoice-Setup.exe`.

To publish a version: build, create a release in `local-voice-app` tagged `v<version>`,
attach `LocalVoice-Setup.exe`, and copy this folder (without this README) to the root of
that repository if the page changed.
