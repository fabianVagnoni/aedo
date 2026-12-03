# Local Voice architecture

Local Voice is a Windows-first fork of [Handy](https://github.com/cjpais/Handy) (Tauri 2, Rust backend, React/TypeScript frontend). Handy provides recording, voice activity detection, local speech-to-text, the model catalog and the settings UI. The fork adds local text-to-speech and transcript cleanup on top. For the inherited structure (managers, commands, settings, notices), read [AGENTS.md](../AGENTS.md).

Everything runs on the machine. The only automatic network traffic is fixed-URL, SHA-256-verified model and binary downloads. Transcript text leaves the machine only if the user configures a cloud post-processing provider (upstream's `llm_client.rs`); that UI is to be reduced to the local provider (spec §8.3, planned in the cleanup tasks).

Each module of ours gets its own section below as it lands.

## Fork and upstream

### What changed from Handy

Only user-facing identity and network behavior changed. Internal names did not.

| Area                                                        | Handy                                | Local Voice                                                            | Where                                                                                                                                                                                    |
| ----------------------------------------------------------- | ------------------------------------ | ---------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Product name (window title, tray tooltip, installer)        | `Handy`                              | `Local Voice`                                                          | `src-tauri/tauri.conf.json`, `.title(...)` in `src-tauri/src/lib.rs`, `version_label()` in `src-tauri/src/tray.rs`                                                                       |
| Bundle identifier (app data directory)                      | `com.pais.handy`                     | `com.localvoice.app`                                                   | `src-tauri/tauri.conf.json`                                                                                                                                                              |
| Updater                                                     | checks GitHub `latest.json`          | forced off                                                             | `update_checks_forced_disabled()` in `src-tauri/src/settings.rs`; `plugins.updater` in `tauri.conf.json` keeps only an empty `pubkey` because the plugin refuses to start with no config |
| Model download mirror                                       | `blob.handy.computer` fallback       | none; Hugging Face only, SHA-256 verified                              | `MIRRORS` in `src-tauri/src/catalog/mod.rs`                                                                                                                                              |
| Legacy Whisper models (small, medium, turbo, large, breeze) | primary URL on `blob.handy.computer` | Hugging Face `resolve` URLs, same files, same SHA-256                  | `ModelSource::Url` entries in `src-tauri/src/managers/model.rs`                                                                                                                          |
| Code signing                                                | Handy's Azure signing command        | none                                                                   | `bundle.windows` in `tauri.conf.json`                                                                                                                                                    |
| Installer                                                   | all bundle targets                   | NSIS only, per-user (`installMode: currentUser`), no updater artifacts | `bundle` in `tauri.conf.json`                                                                                                                                                            |

The legacy Whisper files were matched to Hugging Face by SHA-256, not by name. `small`, `turbo` and `large` come from `ggerganov/whisper.cpp`, `breeze-asr` from `alan314159/Breeze-ASR-25-whispercpp`, and `medium` (`whisper-medium-q4_1.bin`) only exists on the community repo `IrieDinamik/vox-jot-stt-whisper-medium-q4_1`. The hash check means a changed or tampered file is rejected, but if that repo disappears, drop the `medium` entry (the catalog offers `handy-computer/whisper-medium-gguf`).

Left as Handy on purpose, to keep merges cheap or because later tasks replace them: the `handy` cargo package and `handy_app_lib` crate names, `handy-*` crate dependencies, `HANDY_*` environment variables, onboarding and UI copy, logos and icons, the NSIS template text, and the `X-Title` header the optional LLM client sends.

The update check stays off until we have our own release pipeline and signing key. Re-enable it then: restore the environment and platform check in `update_checks_forced_disabled()`, add our endpoint and public key to `plugins.updater`, and set `createUpdaterArtifacts` to `true`.

### Where our code lives

Fork features sit in new files and directories so upstream merges rarely touch them:

- `src-tauri/src/assets.rs` - verified download of our own model assets
- `src-tauri/src/cleanup/` - transcript cleanup
- `src-tauri/src/tts/` - text-to-speech
- `src-tauri/src/selection/` - reading the current selection
- `src-tauri/crates/tts-rs/` - the TTS engine crate (planned)

Upstream files only get small hooks that call into these modules (a module declaration, a manager registration, a settings field, a command registration). If a change to an upstream file grows past a few lines, move the logic into one of our modules.

### Merging upstream

`upstream` is `https://github.com/cjpais/Handy.git`; `origin` is our fork.

```bash
git remote -v                          # check upstream exists; otherwise:
git remote add upstream https://github.com/cjpais/Handy.git

git switch v1                          # or the branch you are updating
git status                             # must be clean
git fetch upstream
git log --oneline HEAD..upstream/main  # see what is coming
git merge upstream/main                # merge, don't rebase; keep upstream history intact
```

Then:

1. Resolve conflicts keeping upstream's side for anything we did not deliberately change. Our deliberate differences are the table above plus the hooks into our modules.
2. Re-check the table above. A merge can bring back the Handy signing command, the updater endpoint and key, `createUpdaterArtifacts: true`, a mirror in `MIRRORS`, a `blob.handy.computer` model URL, or `Handy` in the window title or tray tooltip. Our tests catch three of these: `catalog::tests::no_handy_cdn_mirror_is_configured`, `managers::model::tests::no_model_downloads_from_handys_cdn` and `settings::tests::update_checks_are_forced_disabled_on_every_build`.
3. If upstream changed `src-tauri/Cargo.toml` or `Cargo.lock`, rebuild before running tests (`cd src-tauri && cargo test`). If it changed `src/i18n/locales`, run `bun run check:translations`.
4. If the app runs in debug, `src/bindings.ts` is regenerated; commit it only when the merge really changed the bindings.
5. Keep the merge commit separate from feature work, then push.

Conflict hot spots are the files we touch: `src-tauri/tauri.conf.json`, `src-tauri/src/settings.rs`, `src-tauri/src/catalog/mod.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/tray.rs`, `AGENTS.md`.

Upstream's pull request and issue templates, and its feature freeze, don't apply to this fork.

## assets.rs

`src-tauri/src/assets.rs` is the one downloader for assets we own: the llama-server sidecar, the cleanup GGUF and the Kokoro model and voices. An `Asset` is a fixed `url`, its `sha256` and `size`, a `dest` relative to the app data directory, and an `unzip` flag. Both URL and hash are `&'static str`, so nothing the user types can become a download. `ensure(app, asset, on_progress)` returns the verified path; `state(app, asset)` returns `Missing`, `Downloading { done, total }`, `Ready(path)` or `Failed(message)`.

- **Transport.** It reuses Handy's resumable HTTP downloader (`download_http_resumable_with_events` in `managers/model/download.rs`, made `pub(crate)`): resume from `<dest>.part` with `Range`, a size cap, stall and connect timeouts, and the SHA-256 check, which deletes the `.part` on a mismatch. Nothing else here fetches anything.
- **Landing.** Verified bytes are renamed to `dest`. For a zip they are extracted into `<dest>.extracting` and that directory is renamed to `dest`, so a half-extracted directory never sits there. Entries whose path escapes the target (`..`, absolute paths) fail the whole extraction. An old `dest` (a previous pin, or one dropped by `invalidate`) stays until the new bytes verify and is removed just before the rename. If it can't be removed (a running `llama-server.exe` holds its DLLs), `ensure` fails with that reason. On Windows, removing a directory can delete part of it before it reaches the locked file; that is harmless, because the marker was removed first, so the half-deleted directory is never reported Ready and the next `ensure` replaces it.
- **Marker.** After the rename, `<dest>.verified` gets the asset's SHA-256. `state` is Ready only if the marker matches the pin and the file still has the pinned size (or `dest` is a directory), so it is cheap and never hashes a multi-GB file. A newer build with a new pin sees the old marker as stale and downloads again.
- **Invalidate.** `invalidate(app, asset)` drops only the marker, so the next `ensure` downloads and verifies the asset again. The caller uses it when the bytes turn out unusable, such as a sidecar that won't spawn.
- **Concurrency.** A per-`dest` async lock serializes `ensure` calls. The second caller finds the asset ready and downloads nothing.
- **Errors.** `ensure` returns `Err(String)` and `state` reports `Failed` until the next attempt. It raises no notice itself: the caller knows what the asset is for and raises its own `NoticeCode` through `notices::raise`.
- **Upstream hooks.** `mod assets;` in `lib.rs`, `pub(crate)` on the downloader and its two types in `managers/model/download.rs`, and `pub(crate) mod download;` in `managers/model.rs`. The `zip` crate (deflate only) is a direct dependency; it was already in the lock through Tauri's build tooling.

## Cleanup engine

`src-tauri/src/cleanup/` runs a local llama.cpp `llama-server` on the GPU for the cleanup pass, which removes fillers and false starts from a transcript before it is pasted. The model, build, flags and prompt were chosen by measurement in [docs/benchmarks/cleanup.md](benchmarks/cleanup.md). This module owns the server; the dictation path (Task 8) calls `CleanupEngine::ensure_running(app)` for a session and sends the request through `llm_client` with the `local_builtin` provider.

- **Assets.** `LLAMA_SERVER` is the b12927 Windows Vulkan zip, unpacked into `cleanup/llama-b12927/` (`llama-server.exe` and its DLLs). `CLEANUP_MODEL` is Qwen3-4B-Instruct-2507 Q4_K_M at `cleanup/Qwen3-4B-Instruct-2507-Q4_K_M.gguf`. Both are relative to the app data directory and come through `assets::ensure`; URLs, SHA-256 and sizes are the benchmark's pins, and a test checks they match the benchmark document. A failed `ensure` is retried twice more after 2 s and 4 s (a download resumes from its `.part`).
- **GPU.** The server runs on the GPU transcription uses: the user's choice, or the discrete GPU under Auto (`gpu_pick`). llama.cpp numbers Vulkan devices itself, so the engine runs `llama-server --list-devices` and matches that GPU by name (`server::vulkan_device_index`) to pass `--device VulkanN`. If nothing matches (or transcription runs on the CPU, or the GPU couldn't be named), it picks the first device whose name contains "NVIDIA", because cleanup only runs on a GPU and llama.cpp's own default can land on the integrated one (the laptop's Radeon is `Vulkan0`). With no NVIDIA device either, it starts without `--device` and logs the device list.
- **Process.** `server_args` is the benchmark's flags, `-m <model> --host 127.0.0.1 --port <port> -ngl 99 -c 2048 -np 1 --no-webui --jinja --reasoning off`, then `--no-slots`, plus `--device VulkanN`. Loopback is reachable by any local process and by web pages (llama-server allows every CORS origin), so each start gets a new random key (16 bytes from the OS, as 32 hex characters); every request except `/health` needs it as a bearer token. The key goes to the server in the `LLAMA_API_KEY` environment variable, which b12927 reads like `--api-key`, so it is not on the command line, where any local process could read it, and not in the log. `--no-slots` turns off `/slots`, which would show the last transcript. The port is OS-assigned. The console window is hidden (`CREATE_NO_WINDOW`), output goes to `llama-server.log` in the app log directory (overwritten on each start), and on Windows the child is put in a Job Object with kill-on-close, so it dies with the app even if the app crashes.
- **Start.** `/health` is polled every 200 ms for up to 20 s. Then one warm-up chat completion sends the cleanup system prompt (`cleanup::prompt::cleanup_system_prompt()`, the benchmarked `scripts/cleanup_prompt.txt`, kept LF by `.gitattributes`) with a two-word user message, so the prompt's tokens sit in the server's prompt cache and the first dictation does not pay for them (about 150 ms of prompt processing on the RTX 5070). A failed warm-up only logs a warning. The first run of a freshly unpacked `llama-server.exe` took about 23 s on the development laptop, likely the 41 MB Vulkan DLL being scanned on first load; the device listing comes first and may take up to 60 s, so the server's own start fits the 20 s health limit.
- **Sessions.** `ensure_running` returns a `CleanupSession`: the base URL, the API key to send as the bearer token, and a lease. The caller holds it for the whole request; while any session is alive the server is not stopped for idleness, and dropping it counts as the server's last use.
- **Stop.** The server is killed when no session is alive and it has been idle for the `model_unload_timeout` setting, but never sooner than 60 s, so "Immediately" doesn't reload 2.5 GB for every dictation (checked every 5 s). It is also killed on `RunEvent::Exit`, and by the job object when the app process ends any other way.
- **Failures.** A start failure that points at a file drops that file's marker with `assets::invalidate`, so the next `ensure` fetches it again: the executable can't be spawned or a DLL is missing (`STATUS_DLL_NOT_FOUND`, `STATUS_INVALID_IMAGE_FORMAT`) blames the server; "error loading model" or "failed to load model" in the log blames the model, unless the log also says the GPU ran out of memory ("failed to allocate", "allocation of size", "unable to allocate", "out of memory", "ErrorOutOfDeviceMemory"), which a new download would not fix. A download that fails after its retries raises `CleanupDownloadFailed`, and a server that won't start raises `CleanupStartFailed`. Both are warnings (dictation still pastes, without cleanup) from the `Cleanup` notice source, which clears when the server next starts.
- **Settings.** `cleanup_enabled` (default on) is the user's switch; Task 8 reads it. The `local_builtin` provider ("Local (built-in)", OpenAI format, plain text output because JSON schema mode was slower and flaky in the benchmark) is the default `post_process_provider_id` for new installs; its `base_url` is empty in settings and filled in at runtime from `ensure_running`. Existing stores gain the provider but keep the one the user picked.
- **Upstream hooks.** `mod cleanup;`, `manage(CleanupEngine::new())` and the `RunEvent::Exit` arm in `lib.rs`; `transcription_gpu_name` in `managers/transcription.rs`; the provider, its default model name and `cleanup_enabled` in `settings.rs`; `Win32_System_JobObjects` in `Cargo.toml`.
- **On-device check.** `cargo test --lib cleanup_server_on_device -- --ignored --nocapture` with `LOCAL_VOICE_DATA` (an app data directory holding verified assets) and `LOCAL_VOICE_GPU` (the transcription GPU's name) starts the real server, checks `/health` and the warm-up, and stops it. `LOCAL_VOICE_HOLD_SECS` keeps it running so killing the test process shows the job object at work.
