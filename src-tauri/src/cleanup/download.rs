//! Fetches the cleanup assets in the background once dictation works. The
//! dictation path never downloads: until both assets are verified,
//! `should_clean` says no and the transcript is pasted as it is. After a
//! dictation is typed, if cleanup is on, an asset is missing and the server
//! would have a GPU, both assets are fetched here, with one notice that
//! carries the download's size.

use super::{lock, raise, CleanupEngine, CLEANUP_MODEL, LLAMA_SERVER};
use crate::assets::{self, Asset, AssetState};
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use crate::settings::get_settings;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

/// After a failed download, dictations don't start another one for this
/// long, so an offline machine isn't told so after every dictation. (The
/// retries inside one download are `ENSURE_RETRIES`.)
const RETRY_AFTER: Duration = Duration::from_secs(10 * 60);

/// Whether a dictation that was just typed should start the download.
fn should_download(
    cleanup_enabled: bool,
    ready: bool,
    on_gpu: bool,
    downloading: bool,
    since_failure: Option<Duration>,
) -> bool {
    cleanup_enabled
        && !ready
        && on_gpu
        && !downloading
        && since_failure.is_none_or(|since| since >= RETRY_AFTER)
}

/// Bytes still to fetch: the pinned sizes of the assets that aren't ready.
fn missing_bytes(states: &[(&Asset, AssetState)]) -> u64 {
    states
        .iter()
        .filter(|(_, state)| !matches!(state, AssetState::Ready(_)))
        .map(|(asset, _)| asset.size)
        .sum()
}

/// A dictation was typed: start the cleanup download if it is wanted and
/// not already running. Returns at once; the work runs in the background.
pub fn on_dictation_typed(app: &AppHandle) {
    let Some(engine) = app.try_state::<CleanupEngine>() else {
        return;
    };
    let (engine, app) = (engine.inner().clone(), app.clone());
    tauri::async_runtime::spawn(async move { engine.download_if_wanted(&app).await });
}

impl CleanupEngine {
    async fn download_if_wanted(&self, app: &AppHandle) {
        let cleanup_enabled = get_settings(app).cleanup_enabled;
        if !cleanup_enabled || self.is_ready(app) {
            return;
        }
        let assets = [&LLAMA_SERVER, &CLEANUP_MODEL];
        let states: Vec<_> = assets.iter().map(|a| (*a, assets::state(app, a))).collect();
        let downloading = self.shared.downloading.load(Ordering::SeqCst)
            || states
                .iter()
                .any(|(_, s)| matches!(s, AssetState::Downloading { .. }));
        let since_failure = lock(&self.shared.download_failed_at).map(|t| t.elapsed());
        let on_gpu = self.on_gpu(app).await;
        if !should_download(cleanup_enabled, false, on_gpu, downloading, since_failure) {
            log::debug!(
                "No cleanup download now (on a GPU: {on_gpu}, downloading: {downloading}, \
                 since last failure: {since_failure:?})"
            );
            return;
        }
        // Claimed atomically: two dictations typed together start one download.
        if self.shared.downloading.swap(true, Ordering::SeqCst) {
            return;
        }
        let bytes = missing_bytes(&states);
        log::info!("Downloading the cleanup assets ({bytes} bytes) in the background");
        notices::raise(
            app,
            Notice::new(NoticeCode::CleanupDownloading, NoticeSource::Cleanup)
                .with_detail(bytes.to_string()),
        );
        let result = self.ensure_assets(app).await;
        self.shared.downloading.store(false, Ordering::SeqCst);
        match result {
            Ok(_) => {
                log::info!("Cleanup assets downloaded and verified");
                *lock(&self.shared.download_failed_at) = None;
                // Fresh assets may fix what made the server fail to start.
                self.forget_start_failure();
                // Only our own notice: the user may have dismissed it, and a
                // newer one about the engine stays.
                notices::clear_matching(
                    app,
                    NoticeSource::Cleanup,
                    Some(NoticeCode::CleanupDownloading),
                );
            }
            Err(e) => {
                log::error!("Cleanup download failed: {e}");
                *lock(&self.shared.download_failed_at) = Some(Instant::now());
                raise(app, NoticeCode::CleanupDownloadFailed, &e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn a_typed_dictation_downloads_only_when_cleanup_could_use_it() {
        assert!(should_download(true, false, true, false, None));
        assert!(
            !should_download(false, false, true, false, None),
            "cleanup off"
        );
        assert!(
            !should_download(true, true, true, false, None),
            "already there"
        );
        assert!(!should_download(true, false, false, false, None), "no GPU");
        assert!(
            !should_download(true, false, true, true, None),
            "already running"
        );
    }

    #[test]
    fn a_failed_download_waits_before_the_next_try() {
        let minute = Duration::from_secs(60);
        assert!(!should_download(true, false, true, false, Some(minute)));
        assert!(!should_download(true, false, true, false, Some(minute * 9)));
        assert!(should_download(true, false, true, false, Some(minute * 10)));
    }

    #[test]
    fn the_notice_counts_only_what_is_missing() {
        let ready = AssetState::Ready(PathBuf::from("x"));
        assert_eq!(
            missing_bytes(&[
                (&LLAMA_SERVER, AssetState::Missing),
                (&CLEANUP_MODEL, AssetState::Failed("offline".into())),
            ]),
            2_535_376_666
        );
        assert_eq!(
            missing_bytes(&[
                (&LLAMA_SERVER, ready.clone()),
                (&CLEANUP_MODEL, AssetState::Missing)
            ]),
            CLEANUP_MODEL.size
        );
        assert_eq!(
            missing_bytes(&[(&LLAMA_SERVER, ready.clone()), (&CLEANUP_MODEL, ready)]),
            0
        );
    }
}
