//! The "Describe stickers and videos" setting and its download (spec §5.4 "Setting", §5.8).
//!
//! Rules enforced here:
//! - Nothing downloads until the owner turns the setting on: [`change_describe_enabled_setting`]
//!   starts it, and [`start_describe_download`] only joins or restarts one while the setting is
//!   on (General calls it on a retry and whenever the page opens); so does a description that
//!   finds the sound tagger missing (an owner who turned the setting on before the tagger
//!   existed), at most once a minute.
//! - Six assets, projector, model, cleanup's server binary, the sound tagger and its labels,
//!   then read-aloud's ONNX Runtime ([`DOWNLOAD_ASSETS`]), each resumable and SHA-256 checked by
//!   `assets`, one download at a time. The progress counts only the bytes still missing, so a
//!   server or runtime another feature already fetched costs nothing.
//! - Off keeps the files and stops the server. Only [`remove_describe_models`] deletes, and
//!   only the model files ([`MODEL_ASSETS`]: the model, the projector, the tagger and its
//!   labels), never the server binary or the runtime other features share, and never while a
//!   download runs.
//! - The state goes out as codes ([`DescribeAssetsState`]) and sizes in bytes: the page words
//!   them. A failed download raises no notice: General shows it under the switch.
//! - Logs hold byte counts and fixed reasons, never a path or an error's text.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use log::{debug, info, warn};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use super::{
    lock, DescribeEngine, DESCRIBE_MODEL, DESCRIBE_PROJECTOR, DESCRIBE_TAGGER,
    DESCRIBE_TAGGER_LABELS,
};
use crate::assets::{self, Asset, AssetState};
use crate::cleanup::LLAMA_SERVER;
use crate::tts::ONNX_RUNTIME;

/// Retries inside one download, and the first pause between them, as the read-aloud voice has.
const DOWNLOAD_RETRIES: u32 = 2;
const DOWNLOAD_BACKOFF: Duration = Duration::from_secs(2);

/// What a download fetches, in order.
const DOWNLOAD_ASSETS: [&Asset; 6] = [
    &DESCRIBE_PROJECTOR,
    &DESCRIBE_MODEL,
    &LLAMA_SERVER,
    &DESCRIBE_TAGGER,
    &DESCRIBE_TAGGER_LABELS,
    &ONNX_RUNTIME,
];
/// What "Remove the model" deletes: the model files, never the server binary or the runtime.
const MODEL_ASSETS: [&Asset; 4] = [
    &DESCRIBE_MODEL,
    &DESCRIBE_PROJECTOR,
    &DESCRIBE_TAGGER,
    &DESCRIBE_TAGGER_LABELS,
];

/// Where the download stands. Sent as the `describe-assets-progress` event while it runs and
/// when it ends, and returned by [`start_describe_download`]. Sizes are in bytes. While
/// `Missing`, `downloaded` is what of the model is on disk already (whole or partial files, a
/// download turned off midway), which "Remove the model" deletes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct DescribeAssetsProgress {
    pub state: DescribeAssetsState,
    pub downloaded: u64,
    pub total: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DescribeAssetsState {
    /// Something isn't downloaded and nothing is fetching it (the setting is off).
    Missing,
    Downloading,
    /// All the assets are downloaded and verified.
    Ready,
    Failed,
}

impl DescribeAssetsProgress {
    fn new(state: DescribeAssetsState, downloaded: u64, total: u64) -> Self {
        Self {
            state,
            downloaded,
            total,
        }
    }
}

/// The single-flight claim on the download and its running byte count.
#[derive(Default)]
pub(super) struct Download {
    running: AtomicBool,
    /// `(done, total)` bytes over all the assets of the running download.
    progress: Mutex<(u64, u64)>,
}

impl Download {
    /// Claims the download (single flight) and resets its progress under the progress lock, so
    /// a reader never sees the last download's bytes as this one's. False if one is running.
    fn claim(&self, total: u64) -> bool {
        let mut progress = lock(&self.progress);
        if self.running.swap(true, Ordering::SeqCst) {
            return false;
        }
        *progress = (0, total);
        true
    }

    /// The running download's `(done, total)`, if one runs.
    fn running(&self) -> Option<(u64, u64)> {
        let progress = lock(&self.progress);
        self.running.load(Ordering::SeqCst).then(|| *progress)
    }

    fn set(&self, done: u64, total: u64) {
        *lock(&self.progress) = (done, total);
    }

    fn done(&self) -> u64 {
        lock(&self.progress).0
    }

    fn release(&self) {
        self.running.store(false, Ordering::SeqCst);
    }
}

/// The progress to report now, and whether a download starts for it: ready; the running one's
/// `(done, total)`; or, when `wanted` (the setting is on), one that starts now with `missing`
/// bytes to fetch. With the setting off and nothing running, what is missing, and the model's
/// bytes `on_disk` already.
fn progress_now(
    ready: bool,
    running: Option<(u64, u64)>,
    wanted: bool,
    missing: u64,
    on_disk: u64,
) -> (DescribeAssetsProgress, bool) {
    use DescribeAssetsState::{Downloading, Missing, Ready};
    match (ready, running, wanted) {
        (true, _, _) => (DescribeAssetsProgress::new(Ready, 0, 0), false),
        (false, Some((done, total)), _) => {
            (DescribeAssetsProgress::new(Downloading, done, total), false)
        }
        (false, None, true) => (DescribeAssetsProgress::new(Downloading, 0, missing), true),
        (false, None, false) => (
            DescribeAssetsProgress::new(Missing, on_disk, missing),
            false,
        ),
    }
}

/// Bytes of the model files on disk under `base`, whole or partial: what "Remove the model"
/// deletes (never the server binary).
fn model_bytes_on_disk_in(base: &std::path::Path) -> u64 {
    MODEL_ASSETS
        .iter()
        .map(|asset| assets::bytes_on_disk_in(base, asset))
        .sum()
}

fn model_bytes_on_disk(app: &AppHandle) -> u64 {
    crate::portable::app_data_dir(app).map_or(0, |base| model_bytes_on_disk_in(&base))
}

/// The three assets' states, and the bytes still missing.
fn download_states(app: &AppHandle) -> (Vec<(&'static Asset, AssetState)>, u64) {
    let states: Vec<_> = DOWNLOAD_ASSETS
        .iter()
        .map(|asset| (*asset, assets::state(app, asset)))
        .collect();
    let missing = assets::missing_bytes(&states);
    (states, missing)
}

impl DescribeEngine {
    /// Downloads what is missing, single flight, reporting `describe-assets-progress`. Returns
    /// whether all of it is there; false also for a caller that found a download running.
    ///
    /// Stops with the switch: nothing starts while the setting is off, and the setting is read
    /// again before each asset. An asset already being fetched finishes (its `.part` resumes
    /// later); `assets` can't cancel one.
    async fn download(&self, app: &AppHandle) -> bool {
        if !crate::voice_notes::describe_on(app) {
            return false;
        }
        let (states, total) = download_states(app);
        if total == 0
            && states
                .iter()
                .all(|(_, s)| matches!(s, AssetState::Ready(_)))
        {
            return true;
        }
        // Claimed atomically: two callers start one download.
        if !self.shared.download.claim(total) {
            return false;
        }
        info!("voice notes: describe: downloading the model ({total} bytes)");
        let send = |state, downloaded| {
            if let Err(e) = DescribeAssetsProgress::new(state, downloaded, total).emit(app) {
                debug!("voice notes: describe: could not send the download's progress: {e}");
            }
        };
        send(DescribeAssetsState::Downloading, 0);
        let sent_percent = AtomicU64::new(0);
        // Bytes of the assets this download already fetched.
        let mut fetched_before = 0;
        let mut failed = false;
        for (asset, was) in &states {
            if !crate::voice_notes::describe_on(app) {
                info!("voice notes: describe: turned off; the download stops");
                self.shared.download.release();
                send(DescribeAssetsState::Missing, model_bytes_on_disk(app));
                return false;
            }
            let on_progress = |done: u64, _: u64| {
                let downloaded = (fetched_before + done).min(total);
                self.shared.download.set(downloaded, total);
                let now = crate::tts::read_aloud::percent(downloaded, total);
                if sent_percent.swap(now, Ordering::SeqCst) != now {
                    send(DescribeAssetsState::Downloading, downloaded);
                }
            };
            let fetched = assets::ensure_with_retry(
                || assets::ensure(app, asset, on_progress),
                DOWNLOAD_RETRIES,
                DOWNLOAD_BACKOFF,
            )
            .await;
            if fetched.is_err() {
                warn!("voice notes: describe: the download of {} failed", asset.id);
                failed = true;
                break;
            }
            if !matches!(was, AssetState::Ready(_)) {
                fetched_before += asset.size;
            }
        }
        let downloaded = self.shared.download.done();
        self.shared.download.release();
        if failed {
            send(DescribeAssetsState::Failed, downloaded);
            return false;
        }
        info!("voice notes: describe: the model is downloaded and verified");
        // Fresh files may fix what made the server fail to start.
        *lock(&self.shared.start_failed_at) = None;
        send(DescribeAssetsState::Ready, total);
        true
    }

    /// The setting turned on: download what is missing, then start the server so the first
    /// description doesn't wait for it. Returns at once; the work runs in the background.
    pub(super) fn on_in_background(&self, app: &AppHandle) {
        let (engine, app) = (self.clone(), app.clone());
        tauri::async_runtime::spawn(async move {
            if !engine.download(&app).await {
                return;
            }
            if !crate::settings::get_settings(&app).describe_enabled {
                return;
            }
            // The start's own warm-up request runs inside; a failure is already logged there.
            let _ = engine.ensure_running(&app).await;
            // Turned off while it started: no server is kept.
            if !crate::settings::get_settings(&app).describe_enabled {
                engine.stop_server();
            }
        });
    }

    /// Kills the server, if one runs. A later request starts it again.
    pub(super) fn stop_server(&self) {
        let running = lock(&self.shared.running).take();
        drop(running);
    }
}

/// The "Describe stickers and videos" switch. On: saves, downloads what is missing and warms
/// the server in the background. Off: saves and stops the server; the files stay.
#[tauri::command]
#[specta::specta]
pub async fn change_describe_enabled_setting(app: AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = crate::settings::get_settings(&app);
    settings.describe_enabled = enabled;
    crate::settings::write_settings(&app, settings);
    let Some(engine) = app.try_state::<DescribeEngine>() else {
        return Ok(());
    };
    if enabled {
        engine.on_in_background(&app);
    } else {
        let engine = engine.inner().clone();
        // Killing the process waits for it: not on an async worker.
        let _ = tauri::async_runtime::spawn_blocking(move || engine.stop_server()).await;
    }
    Ok(())
}

/// General's ask for the download: where it stands, and, with the setting on and something
/// missing, starts it (or joins the one running). `describe-assets-progress` follows from there.
/// With the setting off it only reports.
#[tauri::command]
#[specta::specta]
pub fn start_describe_download(app: AppHandle) -> DescribeAssetsProgress {
    let (states, missing) = download_states(&app);
    let ready = states
        .iter()
        .all(|(_, s)| matches!(s, AssetState::Ready(_)));
    let engine = app.try_state::<DescribeEngine>();
    let running = engine
        .as_ref()
        .and_then(|engine| engine.shared.download.running());
    let wanted = engine.is_some() && crate::settings::get_settings(&app).describe_enabled;
    let on_disk = if ready || running.is_some() || wanted {
        0
    } else {
        model_bytes_on_disk(&app)
    };
    let (now, start) = progress_now(ready, running, wanted, missing, on_disk);
    if let (true, Some(engine)) = (start, engine) {
        engine.on_in_background(&app);
    }
    now
}

/// Deletes the model files ([`MODEL_ASSETS`], not the server binary), after stopping the
/// server that has them open. Refused while the setting is on (the files are in use or
/// wanted) and while a download runs; the download's claim is held for the removal, so none
/// starts meanwhile.
#[tauri::command]
#[specta::specta]
pub async fn remove_describe_models(app: AppHandle) -> Result<(), String> {
    let enabled = crate::voice_notes::describe_on(&app);
    let engine = app.try_state::<DescribeEngine>().map(|e| e.inner().clone());
    let removed = tauri::async_runtime::spawn_blocking(move || {
        // Where no engine is managed there is no download to hold off.
        let none = Download::default();
        let download = engine.as_ref().map_or(&none, |e| &e.shared.download);
        remove_while_claimed(download, enabled, || {
            if let Some(engine) = &engine {
                engine.stop_server();
            }
            let base = crate::portable::app_data_dir(&app)
                .map_err(|_| "no app data directory".to_string())?;
            remove_models_in(&base)
        })
    })
    .await
    .map_err(|_| "the removal stopped".to_string())?;
    if removed.is_err() {
        warn!("voice notes: describe: the model files could not be removed");
    }
    removed
}

/// Runs `remove` holding the download's claim, unless the setting is on (`"enabled"`) or a
/// download runs (`"downloading"`): `remove` is not called then.
fn remove_while_claimed(
    download: &Download,
    enabled: bool,
    remove: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if enabled {
        return Err("enabled".into());
    }
    if !download.claim(0) {
        return Err("downloading".into());
    }
    let removed = remove();
    download.release();
    removed
}

/// Removes [`MODEL_ASSETS`] under `base`, all of them even if one fails.
fn remove_models_in(base: &std::path::Path) -> Result<(), String> {
    let mut result = Ok(());
    for asset in MODEL_ASSETS {
        if let Err(e) = assets::remove_in(base, asset) {
            result = Err(e);
        }
    }
    result
}

/// Whether descriptions can run on this machine, so General shows the switch. The GPU test may
/// run transcription's first device probe: off the command thread.
#[tauri::command]
#[specta::specta]
pub async fn describe_available(app: AppHandle) -> bool {
    tauri::async_runtime::spawn_blocking(move || super::available(&app))
        .await
        .unwrap_or(false)
}

/// Whether the 38 MB server binary (cleanup's) or the 27 MB ONNX Runtime (read aloud's) is still
/// to download, so the setting's description says up to 65 MB more.
#[tauri::command]
#[specta::specta]
pub fn describe_server_missing(app: AppHandle) -> bool {
    [&LLAMA_SERVER, &ONNX_RUNTIME]
        .iter()
        .any(|asset| !matches!(assets::state(&app, asset), AssetState::Ready(_)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn ready() -> AssetState {
        AssetState::Ready(std::path::PathBuf::from("x"))
    }

    #[test]
    fn progress_counts_only_missing_bytes() {
        // Cleanup already fetched the server and read-aloud the runtime: only the model files
        // are to download.
        let states: Vec<_> = DOWNLOAD_ASSETS
            .iter()
            .map(|asset| {
                let state = if asset.id == LLAMA_SERVER.id || asset.id == ONNX_RUNTIME.id {
                    ready()
                } else {
                    AssetState::Missing
                };
                (*asset, state)
            })
            .collect();
        let missing = assets::missing_bytes(&states);
        assert_eq!(missing, 4_590_807_392 + 559_874_848 + 10_890_069 + 25_058);

        let (now, start) = progress_now(false, None, true, missing, 0);
        assert!(start);
        assert_eq!(
            now,
            DescribeAssetsProgress::new(DescribeAssetsState::Downloading, 0, missing)
        );

        // A partly downloaded asset or an earlier failure is still missing in full.
        let states = [
            (
                &DESCRIBE_PROJECTOR,
                AssetState::Downloading { done: 5, total: 9 },
            ),
            (&DESCRIBE_MODEL, AssetState::Failed("offline".into())),
            (&LLAMA_SERVER, AssetState::Missing),
        ];
        assert_eq!(
            assets::missing_bytes(&states),
            DESCRIBE_PROJECTOR.size + DESCRIBE_MODEL.size + LLAMA_SERVER.size
        );
        let all_ready = [
            (&DESCRIBE_PROJECTOR, ready()),
            (&DESCRIBE_MODEL, ready()),
            (&LLAMA_SERVER, ready()),
        ];
        assert_eq!(assets::missing_bytes(&all_ready), 0);
    }

    #[test]
    fn the_progress_to_report_follows_the_setting_and_the_files() {
        use DescribeAssetsState::{Downloading, Missing, Ready};
        // Ready wins, whatever the setting.
        for wanted in [true, false] {
            let (now, start) = progress_now(true, None, wanted, 0, 0);
            assert_eq!(now, DescribeAssetsProgress::new(Ready, 0, 0));
            assert!(!start);
        }
        // A download running is joined, never restarted.
        for wanted in [true, false] {
            let (now, start) = progress_now(false, Some((10, 100)), wanted, 100, 0);
            assert_eq!(now, DescribeAssetsProgress::new(Downloading, 10, 100));
            assert!(!start);
        }
        // Off, nothing downloads: it only says what is missing.
        let (now, start) = progress_now(false, None, false, 100, 0);
        assert_eq!(now, DescribeAssetsProgress::new(Missing, 0, 100));
        assert!(!start);
        // Turned off midway: what is on disk already, so it can be removed.
        let (now, _) = progress_now(false, None, false, 100, 40);
        assert_eq!(now, DescribeAssetsProgress::new(Missing, 40, 100));
    }

    #[test]
    fn partial_model_files_count_as_on_disk_and_the_server_never() {
        // A temp data directory: the owner's own files are never touched.
        let base = TempDir::new().unwrap();
        assert_eq!(model_bytes_on_disk_in(base.path()), 0);
        let mut part = base.path().join(DESCRIBE_MODEL.dest).into_os_string();
        part.push(".part");
        std::fs::create_dir_all(base.path().join(DESCRIBE_MODEL.dest).parent().unwrap()).unwrap();
        std::fs::write(&part, b"half").unwrap();
        put(base.path(), &DESCRIBE_PROJECTOR);
        let projector = std::fs::metadata(base.path().join(DESCRIBE_PROJECTOR.dest))
            .unwrap()
            .len();
        let server = base.path().join(LLAMA_SERVER.dest);
        std::fs::create_dir_all(server.parent().unwrap()).unwrap();
        std::fs::write(&server, b"not counted").unwrap();
        assert_eq!(model_bytes_on_disk_in(base.path()), 4 + projector);
    }

    #[test]
    fn removal_is_refused_while_downloading_or_while_on() {
        let download = Download::default();
        let mut called = 0;
        let mut remove = || {
            called += 1;
            Ok(())
        };
        assert_eq!(
            remove_while_claimed(&download, true, &mut remove),
            Err("enabled".into())
        );
        assert!(download.claim(10), "a download is running");
        assert_eq!(
            remove_while_claimed(&download, false, &mut remove),
            Err("downloading".into())
        );
        assert_eq!(download.running(), Some((0, 10)), "its claim is untouched");
        download.release();
        assert_eq!(remove_while_claimed(&download, false, &mut remove), Ok(()));
        assert_eq!(called, 1, "only the allowed removal ran");
        assert_eq!(download.running(), None, "the claim is given back");
        // Held for the removal: a download starting meanwhile finds it taken.
        let during = remove_while_claimed(&download, false, || {
            assert!(!download.claim(5));
            Ok(())
        });
        assert_eq!(during, Ok(()));
    }

    #[test]
    fn one_download_runs_at_a_time() {
        let download = Download::default();
        assert_eq!(download.running(), None);
        assert!(download.claim(100));
        assert!(!download.claim(100), "a second caller joins the first");
        assert_eq!(download.running(), Some((0, 100)));
        download.set(40, 100);
        assert_eq!(download.running(), Some((40, 100)));
        assert_eq!(download.done(), 40);
        download.release();
        assert_eq!(download.running(), None);
        // The next one starts from zero, not from the last one's bytes.
        assert!(download.claim(70));
        assert_eq!(download.running(), Some((0, 70)));
    }

    #[test]
    fn the_states_go_out_as_snake_case_codes() {
        let json = |state| serde_json::to_string(&state).unwrap();
        assert_eq!(json(DescribeAssetsState::Missing), "\"missing\"");
        assert_eq!(json(DescribeAssetsState::Downloading), "\"downloading\"");
        assert_eq!(json(DescribeAssetsState::Ready), "\"ready\"");
        assert_eq!(json(DescribeAssetsState::Failed), "\"failed\"");
    }

    fn put(base: &std::path::Path, asset: &Asset) {
        let dest = base.join(asset.dest);
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::write(&dest, b"bytes").unwrap();
        let mut marker = dest.into_os_string();
        marker.push(".verified");
        std::fs::write(marker, asset.sha256).unwrap();
    }

    #[test]
    fn remove_never_deletes_the_server() {
        // A temp data directory: the owner's own files are never touched.
        let base = TempDir::new().unwrap();
        put(base.path(), &DESCRIBE_MODEL);
        put(base.path(), &DESCRIBE_PROJECTOR);
        let server = base.path().join(LLAMA_SERVER.dest);
        std::fs::create_dir_all(&server).unwrap();
        std::fs::write(server.join("llama-server.exe"), b"exe").unwrap();
        let mut marker = server.clone().into_os_string();
        marker.push(".verified");
        std::fs::write(&marker, LLAMA_SERVER.sha256).unwrap();
        // A partial download of the model goes too.
        let mut part = base.path().join(DESCRIBE_MODEL.dest).into_os_string();
        part.push(".part");
        std::fs::write(&part, b"half").unwrap();

        remove_models_in(base.path()).unwrap();

        for asset in MODEL_ASSETS {
            let dest = base.path().join(asset.dest);
            assert!(!dest.exists(), "{} is gone", asset.id);
            assert!(matches!(
                assets::state_in(base.path(), asset),
                AssetState::Missing
            ));
        }
        assert!(!std::path::Path::new(&part).exists());
        assert!(server.join("llama-server.exe").exists());
        assert!(std::path::Path::new(&marker).exists());
        assert!(matches!(
            assets::state_in(base.path(), &LLAMA_SERVER),
            AssetState::Ready(_)
        ));
        // Nothing left to remove is fine.
        remove_models_in(base.path()).unwrap();
        assert!(MODEL_ASSETS
            .iter()
            .all(|a| a.id != LLAMA_SERVER.id && a.id != ONNX_RUNTIME.id));
    }
}
