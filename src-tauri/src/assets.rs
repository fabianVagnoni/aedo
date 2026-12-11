//! Verified download of our own model and sidecar assets.
//!
//! Every asset is a fixed URL plus a SHA-256 (see the privacy rule in
//! `AGENTS.md`). [`ensure`] fetches it into `<dest>.part` with the resumable
//! transport Handy's model downloader already has, which checks size and
//! SHA-256 before it reports success. Only then is the file renamed to `dest`
//! (or, for a zip, extracted into a temp directory that is renamed to `dest`)
//! and a `<dest>.verified` marker written. An old `dest` stays until then. [`state`] reads that marker, so it
//! is cheap and never hashes a multi-GB file.
//!
//! This module only returns errors. The caller that knows what the asset is
//! for (cleanup, TTS) raises the user-facing notice through `notices::raise`.

use crate::managers::model::download::HttpDownloadEvent;
use crate::managers::model::download::HttpDownloadOutcome;
use crate::managers::model::ModelManager;
use hf_hub::api::tokio::CancellationToken;
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use tauri::AppHandle;

/// One downloadable file, or a zip that is unpacked into a directory.
#[derive(Debug, Clone, Copy)]
pub struct Asset {
    pub id: &'static str,
    pub url: &'static str,
    /// Lowercase hex SHA-256 of the file at `url` (the zip itself when `unzip`).
    pub sha256: &'static str,
    /// Exact byte size of the file at `url`; 0 when unknown.
    pub size: u64,
    /// Relative to the app data directory. A file, or a directory when `unzip`.
    pub dest: &'static str,
    pub unzip: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetState {
    Missing,
    Downloading { done: u64, total: u64 },
    Ready(PathBuf),
    Failed(String),
}

/// In-process view of what [`state`] cannot read from disk, keyed by the
/// absolute `dest` so two data directories never mix.
#[derive(Default)]
struct Live {
    progress: HashMap<PathBuf, (u64, u64)>,
    failed: HashMap<PathBuf, String>,
    locks: HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>,
}

static LIVE: LazyLock<Mutex<Live>> = LazyLock::new(Mutex::default);

fn live() -> std::sync::MutexGuard<'static, Live> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

/// `<dest>.<ext>`: the `.part`, `.extracting` and `.verified` siblings.
fn sibling(dest: &Path, ext: &str) -> PathBuf {
    let mut s: OsString = dest.as_os_str().to_owned();
    s.push(".");
    s.push(ext);
    PathBuf::from(s)
}

fn remove_any(path: &Path) {
    let _ = remove_path(path);
}

/// Removes a file or directory tree. Already gone is fine.
fn remove_path(path: &Path) -> std::io::Result<()> {
    let removed = if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    match removed {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

pub(crate) fn invalidate_in(base: &Path, asset: &Asset) -> Result<(), String> {
    let marker = sibling(&base.join(asset.dest), "verified");
    remove_path(&marker).map_err(|e| format!("remove {}: {e}", marker.display()))
}

/// Bytes of the asset's file on disk, whole or partly downloaded (the file and any `.part`),
/// verified or not: what [`remove_in`] deletes of a file asset.
pub(crate) fn bytes_on_disk_in(base: &Path, asset: &Asset) -> u64 {
    let dest = base.join(asset.dest);
    [sibling(&dest, "part"), dest]
        .iter()
        .filter_map(|path| fs::metadata(path).ok())
        .filter(|meta| meta.is_file())
        .map(|meta| meta.len())
        .sum()
}

/// Deletes the asset: its file (or directory), its marker and any partial download. Already
/// gone is fine. For an owner's "Remove", never a recovery: the next [`ensure`] fetches it all.
pub(crate) fn remove_in(base: &Path, asset: &Asset) -> Result<(), String> {
    let dest = base.join(asset.dest);
    // The marker first, so a file left behind by a failure below is never taken as verified.
    for path in [
        sibling(&dest, "verified"),
        dest.clone(),
        sibling(&dest, "part"),
        sibling(&dest, "extracting"),
    ] {
        remove_path(&path).map_err(|e| format!("remove {}: {e}", path.display()))?;
    }
    Ok(())
}

/// Makes sure `asset` is on disk and verified, downloading it if not, and
/// returns its path. `on_progress` gets `(done, total)` bytes. Two calls for
/// the same asset take turns: the second finds it ready and downloads nothing.
pub async fn ensure(
    app: &AppHandle,
    asset: &Asset,
    on_progress: impl Fn(u64, u64) + Send,
) -> Result<PathBuf, String> {
    ensure_in(&data_dir(app)?, asset, on_progress).await
}

/// Drops the asset's marker, so the next [`ensure`] downloads and verifies
/// it again. For a caller that found the bytes unusable: a sidecar that
/// won't spawn, a model that won't load. The old bytes stay until their
/// replacement verifies.
pub fn invalidate(app: &AppHandle, asset: &Asset) -> Result<(), String> {
    invalidate_in(&data_dir(app)?, asset)
}

/// The asset's state without touching the network or hashing anything.
pub fn state(app: &AppHandle, asset: &Asset) -> AssetState {
    match data_dir(app) {
        Ok(base) => state_in(&base, asset),
        Err(e) => AssetState::Failed(e),
    }
}

fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    crate::portable::app_data_dir(app).map_err(|e| format!("no app data directory: {e}"))
}

pub(crate) fn state_in(base: &Path, asset: &Asset) -> AssetState {
    let dest = base.join(asset.dest);
    if verified_on_disk(&dest, asset) {
        return AssetState::Ready(dest);
    }
    let live = live();
    if let Some(&(done, total)) = live.progress.get(&dest) {
        return AssetState::Downloading { done, total };
    }
    match live.failed.get(&dest) {
        Some(e) => AssetState::Failed(e.clone()),
        None => AssetState::Missing,
    }
}

/// The marker holds the SHA-256 it was written for, so a changed pin in a
/// newer build invalidates it. The size (or directory-ness) check catches a
/// file truncated or replaced since.
fn verified_on_disk(dest: &Path, asset: &Asset) -> bool {
    let marked = fs::read_to_string(sibling(dest, "verified"))
        .map(|m| m.trim() == asset.sha256)
        .unwrap_or(false);
    if !marked {
        return false;
    }
    match fs::metadata(dest) {
        Ok(m) if asset.unzip => m.is_dir(),
        Ok(m) => m.is_file() && (asset.size == 0 || m.len() == asset.size),
        Err(_) => false,
    }
}

pub(crate) async fn ensure_in(
    base: &Path,
    asset: &Asset,
    on_progress: impl Fn(u64, u64) + Send,
) -> Result<PathBuf, String> {
    let dest = base.join(asset.dest);
    let lock = live().locks.entry(dest.clone()).or_default().clone();
    let _turn = lock.lock().await;

    if verified_on_disk(&dest, asset) {
        return Ok(dest);
    }
    {
        let mut live = live();
        live.failed.remove(&dest);
        live.progress.insert(dest.clone(), (0, asset.size));
    }
    let result = fetch(&dest, asset, on_progress).await;
    let mut live = live();
    live.progress.remove(&dest);
    match &result {
        Ok(_) => live.failed.remove(&dest),
        Err(e) => {
            log::warn!("asset {} failed: {e}", asset.id);
            live.failed.insert(dest.clone(), e.clone())
        }
    };
    result
}

async fn fetch(
    dest: &Path,
    asset: &Asset,
    on_progress: impl Fn(u64, u64) + Send,
) -> Result<PathBuf, String> {
    let part = sibling(dest, "part");
    // Whatever is at `dest` is unverified or stale (a changed pin, a crash
    // between rename and marker, an `invalidate`). It stays until its
    // replacement verifies, so a failed download costs nothing that worked.
    let marker = sibling(dest, "verified");
    remove_path(&marker).map_err(|e| format!("remove {}: {e}", marker.display()))?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
    }

    // Resume, size cap, stall timeouts and the SHA-256 check (which deletes
    // the .part on a mismatch) are Handy's; success leaves verified bytes.
    let on_progress = Mutex::new(on_progress);
    let emit = |event: HttpDownloadEvent<'_>| {
        if let HttpDownloadEvent::Progress(p) = event {
            live()
                .progress
                .insert(dest.to_path_buf(), (p.downloaded, p.total));
            (on_progress.lock().unwrap_or_else(|e| e.into_inner()))(p.downloaded, p.total);
        }
    };
    let outcome = ModelManager::download_http_resumable_with_events(
        asset.id,
        asset.url,
        &part,
        (asset.size > 0).then_some(asset.size),
        Some(asset.sha256),
        &CancellationToken::new(),
        &emit,
    )
    .await
    .map_err(|e| format!("download of {} failed: {e:#}", asset.id))?;
    if !matches!(outcome, HttpDownloadOutcome::Completed) {
        return Err(format!("download of {} was cancelled", asset.id));
    }

    let (dest_owned, unzip, sha) = (dest.to_path_buf(), asset.unzip, asset.sha256);
    tokio::task::spawn_blocking(move || finalize(&part, &dest_owned, unzip, sha))
        .await
        .map_err(|e| format!("finalize task failed: {e}"))??;
    Ok(dest.to_path_buf())
}

/// Moves verified bytes into place. The old `dest` is removed only now, just
/// before the rename; `dest` appears only complete, and the marker goes in last.
fn finalize(part: &Path, dest: &Path, unzip: bool, sha256: &str) -> Result<(), String> {
    let remove_old = || {
        remove_path(dest).map_err(|e| {
            format!(
                "could not remove the old {} to replace it (is it in use?): {e}",
                dest.display()
            )
        })
    };
    if unzip {
        let tmp = sibling(dest, "extracting");
        remove_any(&tmp);
        let extracted = extract_zip(part, &tmp);
        // The zip passed its hash, so a failed unpack would fail again.
        let _ = fs::remove_file(part);
        if let Err(e) = extracted {
            remove_any(&tmp);
            return Err(e);
        }
        if let Err(e) = remove_old() {
            remove_any(&tmp);
            return Err(e);
        }
        fs::rename(&tmp, dest).map_err(|e| format!("move into {}: {e}", dest.display()))?;
    } else {
        // On failure the verified `.part` stays; the next attempt reuses it.
        remove_old()?;
        fs::rename(part, dest).map_err(|e| format!("move into {}: {e}", dest.display()))?;
    }
    fs::write(sibling(dest, "verified"), sha256)
        .map_err(|e| format!("write marker for {}: {e}", dest.display()))
}

/// Unpacks `zip_path` into `out`, refusing any entry whose path would leave it.
fn extract_zip(zip_path: &Path, out: &Path) -> Result<(), String> {
    let file = fs::File::open(zip_path).map_err(|e| format!("open zip: {e}"))?;
    let mut archive =
        zip::ZipArchive::new(BufReader::new(file)).map_err(|e| format!("read zip: {e}"))?;
    fs::create_dir_all(out).map_err(|e| format!("create {}: {e}", out.display()))?;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("read zip entry: {e}"))?;
        let rel = entry
            .enclosed_name()
            .ok_or_else(|| format!("zip entry escapes the target directory: {}", entry.name()))?;
        let target = out.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|e| format!("create {}: {e}", target.display()))?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create {}: {e}", parent.display()))?;
        }
        let mut f =
            fs::File::create(&target).map_err(|e| format!("create {}: {e}", target.display()))?;
        std::io::copy(&mut entry, &mut f)
            .map_err(|e| format!("unpack {}: {e}", target.display()))?;
    }
    Ok(())
}

/// Bytes still to fetch: the pinned sizes of the assets that aren't ready.
pub fn missing_bytes(states: &[(&Asset, AssetState)]) -> u64 {
    states
        .iter()
        .filter(|(_, state)| !matches!(state, AssetState::Ready(_)))
        .map(|(asset, _)| asset.size)
        .sum()
}

/// Runs `attempt` (an [`ensure`]) once, then up to `retries` more times
/// after a growing pause: `backoff`, twice that, and so on.
pub async fn ensure_with_retry<F, Fut>(
    mut attempt: F,
    retries: u32,
    backoff: std::time::Duration,
) -> Result<PathBuf, String>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<PathBuf, String>>,
{
    let mut tries = 0;
    loop {
        match attempt().await {
            Ok(path) => return Ok(path),
            Err(e) if tries < retries => {
                tries += 1;
                log::warn!("asset download failed ({e}); retry {tries} of {retries}");
                tokio::time::sleep(backoff * tries).await;
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::io::Write;
    use std::sync::{Arc, Mutex};
    use tempfile::TempDir;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    fn sha_hex(data: &[u8]) -> String {
        format!("{:x}", Sha256::digest(data))
    }

    /// Test bodies are generated at runtime, so leak them to get the
    /// `&'static str` fields `Asset` requires.
    fn leak(s: String) -> &'static str {
        Box::leak(s.into_boxed_str())
    }

    fn payload(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 7 % 251) as u8).collect()
    }

    /// A local HTTP server for one body. Honors `Range: bytes=N-`. When
    /// `cut_first` is set, the first request sends only that many body bytes
    /// (after a full-length header) and hangs up, like a dropped connection.
    struct TestServer {
        url: String,
        requests: Arc<Mutex<Vec<String>>>,
    }

    async fn read_head(sock: &mut TcpStream) -> String {
        let mut buf = Vec::new();
        let mut byte = [0u8; 1];
        while !buf.ends_with(b"\r\n\r\n") {
            if sock.read_exact(&mut byte).await.is_err() {
                break;
            }
            buf.push(byte[0]);
        }
        String::from_utf8_lossy(&buf).to_lowercase()
    }

    async fn serve(body: Vec<u8>, cut_first: Option<usize>) -> TestServer {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/asset", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::<String>::new()));
        let log = requests.clone();
        tokio::spawn(async move {
            let mut cut = cut_first;
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                let head = read_head(&mut sock).await;
                log.lock().unwrap().push(head.clone());
                let start: usize = head
                    .lines()
                    .find_map(|l| l.strip_prefix("range: bytes="))
                    .and_then(|r| r.trim_end_matches('-').parse().ok())
                    .unwrap_or(0);
                let rest = &body[start..];
                let (status, extra) = if start > 0 {
                    (
                        "206 Partial Content",
                        format!(
                            "Content-Range: bytes {}-{}/{}\r\n",
                            start,
                            body.len() - 1,
                            body.len()
                        ),
                    )
                } else {
                    ("200 OK", String::new())
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n",
                    rest.len()
                );
                let _ = sock.write_all(head.as_bytes()).await;
                let send = cut.take().map_or(rest.len(), |n| n.min(rest.len()));
                let _ = sock.write_all(&rest[..send]).await;
                let _ = sock.shutdown().await;
            }
        });
        TestServer { url, requests }
    }

    fn asset(
        name: &str,
        server: &TestServer,
        body: &[u8],
        sha: Option<String>,
        unzip: bool,
    ) -> Asset {
        Asset {
            id: leak(name.to_string()),
            url: leak(server.url.clone()),
            sha256: leak(sha.unwrap_or_else(|| sha_hex(body))),
            size: body.len() as u64,
            dest: leak(name.to_string()),
            unzip,
        }
    }

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut out));
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            for (name, data) in entries {
                w.start_file(*name, opts).unwrap();
                w.write_all(data).unwrap();
            }
            w.finish().unwrap();
        }
        out
    }

    fn part_of(base: &Path, a: &Asset) -> PathBuf {
        base.join(format!("{}.part", a.dest))
    }

    #[tokio::test]
    async fn full_download_verifies_and_lands_at_dest() {
        let base = TempDir::new().unwrap();
        let body = payload(300_000);
        let srv = serve(body.clone(), None).await;
        let a = asset("model.gguf", &srv, &body, None, false);
        assert_eq!(state_in(base.path(), &a), AssetState::Missing);

        let last = Arc::new(Mutex::new((0u64, 0u64)));
        let l = last.clone();
        let path = ensure_in(base.path(), &a, move |d, t| *l.lock().unwrap() = (d, t))
            .await
            .unwrap();

        assert_eq!(path, base.path().join("model.gguf"));
        assert_eq!(std::fs::read(&path).unwrap(), body);
        assert!(!part_of(base.path(), &a).exists());
        assert_eq!(state_in(base.path(), &a), AssetState::Ready(path));
        assert_eq!(
            *last.lock().unwrap(),
            (body.len() as u64, body.len() as u64)
        );
    }

    #[tokio::test]
    async fn wrong_hash_is_an_error_and_leaves_nothing() {
        let base = TempDir::new().unwrap();
        let body = payload(50_000);
        let srv = serve(body.clone(), None).await;
        let a = asset("bad.gguf", &srv, &body, Some("0".repeat(64)), false);

        let err = ensure_in(base.path(), &a, |_, _| {}).await.unwrap_err();

        assert!(!err.is_empty());
        assert!(!base.path().join("bad.gguf").exists());
        assert!(!part_of(base.path(), &a).exists());
        assert!(matches!(state_in(base.path(), &a), AssetState::Failed(_)));
    }

    #[tokio::test]
    async fn interrupted_download_resumes_from_the_part_file() {
        let base = TempDir::new().unwrap();
        let body = payload(400_000);
        let srv = serve(body.clone(), Some(150_000)).await;
        let a = asset("resume.gguf", &srv, &body, None, false);

        ensure_in(base.path(), &a, |_, _| {}).await.unwrap_err();
        let kept = std::fs::metadata(part_of(base.path(), &a)).unwrap().len();
        assert!(kept > 0 && kept < body.len() as u64, "kept {kept}");
        assert!(!base.path().join("resume.gguf").exists());

        let path = ensure_in(base.path(), &a, |_, _| {}).await.unwrap();

        assert_eq!(std::fs::read(path).unwrap(), body);
        let reqs = srv.requests.lock().unwrap();
        assert_eq!(reqs.len(), 2);
        assert!(
            reqs[1].contains(&format!("range: bytes={kept}-")),
            "second request: {}",
            reqs[1]
        );
    }

    #[tokio::test]
    async fn zip_asset_extracts_into_a_directory_at_dest() {
        let base = TempDir::new().unwrap();
        let zip = zip_of(&[
            ("llama-server.exe", b"exe bytes"),
            ("lib/ggml.dll", b"dll bytes"),
        ]);
        let srv = serve(zip.clone(), None).await;
        let a = asset("llama", &srv, &zip, None, true);

        let path = ensure_in(base.path(), &a, |_, _| {}).await.unwrap();

        assert!(path.is_dir());
        assert_eq!(
            std::fs::read(path.join("llama-server.exe")).unwrap(),
            b"exe bytes"
        );
        assert_eq!(
            std::fs::read(path.join("lib/ggml.dll")).unwrap(),
            b"dll bytes"
        );
        assert!(!part_of(base.path(), &a).exists());
        assert!(!base.path().join("llama.extracting").exists());
        assert_eq!(state_in(base.path(), &a), AssetState::Ready(path));
    }

    #[tokio::test]
    async fn zip_slip_entry_is_rejected_and_nothing_is_left() {
        let base = TempDir::new().unwrap();
        let root = base.path().join("root");
        std::fs::create_dir(&root).unwrap();
        let zip = zip_of(&[("ok.txt", b"fine"), ("../evil.txt", b"escaped")]);
        let srv = serve(zip.clone(), None).await;
        let a = asset("slip", &srv, &zip, None, true);

        let err = ensure_in(&root, &a, |_, _| {}).await.unwrap_err();

        assert!(err.contains("escapes"), "{err}");
        assert!(!root.join("slip").exists(), "half-extracted dir at dest");
        assert!(!root.join("slip.extracting").exists());
        assert!(!root.join("evil.txt").exists());
        assert!(!base.path().join("evil.txt").exists());
        assert!(matches!(state_in(&root, &a), AssetState::Failed(_)));
    }

    #[tokio::test]
    async fn ready_file_is_not_downloaded_again() {
        let base = TempDir::new().unwrap();
        let body = payload(20_000);
        let srv = serve(body.clone(), None).await;
        let a = asset("again.gguf", &srv, &body, None, false);

        ensure_in(base.path(), &a, |_, _| {}).await.unwrap();
        ensure_in(base.path(), &a, |_, _| {}).await.unwrap();

        assert_eq!(srv.requests.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn state_ignores_files_without_a_valid_marker() {
        let base = TempDir::new().unwrap();
        let body = payload(20_000);
        let srv = serve(body.clone(), None).await;
        let a = asset("marker.gguf", &srv, &body, None, false);
        let path = ensure_in(base.path(), &a, |_, _| {}).await.unwrap();

        // Truncated since verification: wrong size.
        std::fs::write(&path, b"short").unwrap();
        assert_eq!(state_in(base.path(), &a), AssetState::Missing);

        // Bytes present but never verified (no marker): not ready.
        std::fs::write(&path, &body).unwrap();
        std::fs::remove_file(base.path().join("marker.gguf.verified")).unwrap();
        assert_eq!(state_in(base.path(), &a), AssetState::Missing);
    }

    #[tokio::test]
    async fn concurrent_ensures_share_one_download() {
        let base = TempDir::new().unwrap();
        let body = payload(200_000);
        let srv = serve(body.clone(), None).await;
        let a = asset("shared.gguf", &srv, &body, None, false);

        let (r1, r2) = tokio::join!(
            ensure_in(base.path(), &a, |_, _| {}),
            ensure_in(base.path(), &a, |_, _| {})
        );

        assert_eq!(r1.unwrap(), r2.unwrap());
        assert_eq!(
            std::fs::read(base.path().join("shared.gguf")).unwrap(),
            body
        );
        assert_eq!(srv.requests.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn failed_replacement_keeps_the_old_file() {
        let base = TempDir::new().unwrap();
        let body = payload(30_000);
        let srv = serve(body.clone(), None).await;
        // A stale copy (say, an older pin) sits at dest without a valid marker.
        std::fs::write(base.path().join("old.gguf"), b"old bytes").unwrap();
        let a = asset("old.gguf", &srv, &body, Some("0".repeat(64)), false);

        ensure_in(base.path(), &a, |_, _| {}).await.unwrap_err();

        assert_eq!(
            std::fs::read(base.path().join("old.gguf")).unwrap(),
            b"old bytes"
        );
    }

    #[tokio::test]
    async fn verified_zip_replaces_a_stale_directory() {
        let base = TempDir::new().unwrap();
        let stale = base.path().join("server");
        std::fs::create_dir(&stale).unwrap();
        std::fs::write(stale.join("old.dll"), b"old").unwrap();
        let zip = zip_of(&[("llama-server.exe", b"new exe")]);
        let srv = serve(zip.clone(), None).await;
        let a = asset("server", &srv, &zip, None, true);

        let path = ensure_in(base.path(), &a, |_, _| {}).await.unwrap();

        assert_eq!(
            std::fs::read(path.join("llama-server.exe")).unwrap(),
            b"new exe"
        );
        assert!(!path.join("old.dll").exists());
    }

    /// A file inside the old directory is open without delete sharing, as a
    /// running `llama-server.exe` would be, so the old directory can't go.
    #[cfg(windows)]
    #[tokio::test]
    async fn an_old_directory_that_cannot_be_removed_is_a_clear_error() {
        use std::os::windows::fs::OpenOptionsExt;
        let base = TempDir::new().unwrap();
        let stale = base.path().join("busy");
        std::fs::create_dir(&stale).unwrap();
        std::fs::write(stale.join("in-use.dll"), b"old").unwrap();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(stale.join("in-use.dll"))
            .unwrap();
        let zip = zip_of(&[("llama-server.exe", b"new exe")]);
        let srv = serve(zip.clone(), None).await;
        let a = asset("busy", &srv, &zip, None, true);

        let err = ensure_in(base.path(), &a, |_, _| {}).await.unwrap_err();

        assert!(err.contains("remove the old"), "{err}");
        assert!(!base.path().join("busy.extracting").exists());
        drop(held);
    }

    #[tokio::test]
    async fn invalidate_makes_the_next_ensure_fetch_again() {
        let base = TempDir::new().unwrap();
        let body = payload(20_000);
        let srv = serve(body.clone(), None).await;
        let a = asset("bad-later.gguf", &srv, &body, None, false);
        let path = ensure_in(base.path(), &a, |_, _| {}).await.unwrap();

        invalidate_in(base.path(), &a).unwrap();

        assert_eq!(state_in(base.path(), &a), AssetState::Missing);
        assert!(path.exists(), "invalidate drops only the marker");
        ensure_in(base.path(), &a, |_, _| {}).await.unwrap();
        assert_eq!(srv.requests.lock().unwrap().len(), 2);
        assert_eq!(state_in(base.path(), &a), AssetState::Ready(path));
        // Nothing to drop is fine.
        invalidate_in(base.path(), &a).unwrap();
        invalidate_in(base.path(), &a).unwrap();
    }

    #[tokio::test]
    async fn remove_deletes_the_file_its_marker_and_its_part() {
        let base = TempDir::new().unwrap();
        let body = payload(20_000);
        let srv = serve(body.clone(), None).await;
        let a = asset("removed.gguf", &srv, &body, None, false);
        let path = ensure_in(base.path(), &a, |_, _| {}).await.unwrap();
        fs::write(part_of(base.path(), &a), b"half").unwrap();

        remove_in(base.path(), &a).unwrap();

        assert!(!path.exists());
        assert!(!part_of(base.path(), &a).exists());
        assert_eq!(state_in(base.path(), &a), AssetState::Missing);
        // Nothing left to remove is fine.
        remove_in(base.path(), &a).unwrap();
    }

    #[tokio::test]
    async fn state_reports_downloading_while_in_flight() {
        let base = TempDir::new().unwrap();
        let body = payload(100_000);
        let srv = serve(body.clone(), None).await;
        let a = asset("flight.gguf", &srv, &body, None, false);
        let seen = Arc::new(Mutex::new(None));
        let (s, b) = (seen.clone(), base.path().to_path_buf());

        ensure_in(base.path(), &a, move |_, _| {
            *s.lock().unwrap() = Some(state_in(&b, &a));
        })
        .await
        .unwrap();

        assert!(matches!(
            seen.lock().unwrap().clone(),
            Some(AssetState::Downloading { total: 100_000, .. })
        ));
    }
}
