//! Tidying the saved file: the file a press of Win+Alt+V made WhatsApp save goes to the
//! Recycle Bin once its transcript is in History. History keeps its own copy of the audio.
//!
//! Design: docs/superpowers/specs/2026-12-07-voice-notes-design.md §5.4, "Tidying the saved
//! file". Every rule must hold, or the file stays: a file left in Downloads is the worst case,
//! as before. A note the user saved by hand is never touched.
//!
//! Logs hold fixed strings only, never a path or a name.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Component, Path, PathBuf};
use std::thread;
use std::time::SystemTime;

use log::{info, warn};

/// How far the decoded length may be from the slider's, in seconds: the slider shows whole
/// seconds.
const LENGTH_SLACK_SECS: f64 = 1.0;

/// What the module remembers of a claimed file, from when the watcher took it.
#[derive(Clone, Debug)]
pub(crate) struct Saved {
    pub path: PathBuf,
    pub size: u64,
    pub created: SystemTime,
    /// The note's length from WhatsApp's slider.
    pub slider_secs: Option<u32>,
}

/// Everything the rules look at, read when the note's job ended.
#[derive(Clone, Debug)]
pub(crate) struct Tidy {
    /// The file was claimed by a press of the shortcut.
    pub claimed: bool,
    /// The note's length from WhatsApp's slider.
    pub slider_secs: Option<u32>,
    /// The length of the audio the job decoded, from History's WAV.
    pub decoded_secs: Option<f64>,
    /// The file's size and creation time now; `None` when it is gone or can't be read.
    pub now: Option<(u64, SystemTime)>,
    /// Its size and creation time when it was taken.
    pub taken: (u64, SystemTime),
    /// The job finished with text.
    pub has_text: bool,
}

/// Why the file stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Keep {
    NotClaimed,
    LengthMismatch,
    Changed,
    NoText,
}

impl Keep {
    /// The fixed reason in the log.
    fn code(self) -> &'static str {
        match self {
            Keep::NotClaimed => "not_claimed",
            Keep::LengthMismatch => "length_mismatch",
            Keep::Changed => "changed",
            Keep::NoText => "no_text",
        }
    }
}

/// Why the Recycle Bin didn't take the file. It stays where it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecycleError {
    /// The path has no volume root, its volume has no Recycle Bin, or the bin wouldn't take
    /// the file (turned off, set to remove files at once, or too small).
    NoBin,
    /// The file isn't there to recycle.
    NotFound,
    /// A COM call failed.
    Com,
    /// The file operation reports an aborted operation.
    Aborted,
    /// The operation said it succeeded, but the file is still there.
    StillThere,
    /// Not on Windows.
    #[cfg(not(windows))]
    Unsupported,
}

impl RecycleError {
    /// The fixed reason in the log.
    fn code(self) -> &'static str {
        match self {
            RecycleError::NoBin => "no_bin",
            RecycleError::NotFound => "not_found",
            RecycleError::Com => "com",
            RecycleError::Aborted => "aborted",
            RecycleError::StillThere => "still_there",
            #[cfg(not(windows))]
            RecycleError::Unsupported => "unsupported",
        }
    }
}

/// Every rule of §5.4 except the bin's. Pure.
pub(crate) fn may_tidy(t: &Tidy) -> Result<(), Keep> {
    if !t.claimed {
        return Err(Keep::NotClaimed);
    }
    if !t.has_text {
        return Err(Keep::NoText);
    }
    if let Some(slider) = t.slider_secs {
        // No decoded length, or NaN, can't confirm the file is the note: it stays.
        let matches = t
            .decoded_secs
            .is_some_and(|decoded| (decoded - f64::from(slider)).abs() <= LENGTH_SLACK_SECS);
        if !matches {
            return Err(Keep::LengthMismatch);
        }
    }
    if t.now != Some(t.taken) {
        return Err(Keep::Changed);
    }
    Ok(())
}

/// The rules for a note whose job ended. `saved` is its claimed file (`None`: not claimed),
/// `wav` History's copy of its audio. Reads the WAV's header and the file's metadata.
pub(crate) fn decide(
    saved: Option<&Saved>,
    has_text: bool,
    wav: Option<&Path>,
) -> Result<(), Keep> {
    let Some(saved) = saved else {
        return Err(Keep::NotClaimed);
    };
    may_tidy(&Tidy {
        claimed: true,
        slider_secs: saved.slider_secs,
        decoded_secs: wav.and_then(wav_secs),
        now: probe(&saved.path),
        taken: (saved.size, saved.created),
        has_text,
    })
}

/// Logs why a note's file stays.
pub(crate) fn log_kept(keep: Keep) {
    info!("voice notes: kept the saved note ({})", keep.code());
}

/// The file's size and creation time as they read now. `None` when it is gone, can't be read,
/// or is no longer a plain file (a link is never followed).
fn probe(path: &Path) -> Option<(u64, SystemTime)> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    Some((meta.len(), meta.created().ok()?))
}

/// A WAV's length in seconds, from its header.
fn wav_secs(path: &Path) -> Option<f64> {
    let reader = hound::WavReader::open(path).ok()?;
    let rate = reader.spec().sample_rate;
    (rate > 0).then(|| f64::from(reader.duration()) / f64::from(rate))
}

/// The root of the volume `path` is on: `C:\`, or `\\server\share\`. `None` for a relative
/// path.
fn volume_root(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let root: PathBuf = path
        .components()
        .take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
        .collect();
    (!root.as_os_str().is_empty()).then_some(root)
}

/// The Recycle Bin's settings for one volume, as the registry holds them. Missing values are
/// Windows' defaults: a bin that takes files.
#[derive(Clone, Copy, Debug, Default)]
struct BinSettings {
    /// The "Turn off Recycle Bin" policy (`NoRecycleFiles`).
    policy_off: bool,
    /// "Don't move files to the Recycle Bin" for the volume (`NukeOnDelete`).
    nuke_on_delete: bool,
    /// The volume's bin size, in MB (`MaxCapacity`).
    max_capacity_mb: Option<u64>,
}

/// Whether a bin with `settings` takes a file of `size` bytes. `SHQueryRecycleBinW` succeeds
/// either way, and with `FOF_NOCONFIRMATION` a file the bin won't take is deleted outright.
fn bin_takes(settings: BinSettings, size: u64) -> bool {
    !settings.policy_off
        && !settings.nuke_on_delete
        && settings
            .max_capacity_mb
            .is_none_or(|mb| size <= mb.saturating_mul(1024 * 1024))
}

/// `{GUID}` from a volume name such as `\\?\Volume{GUID}\`.
fn volume_guid(volume_name: &str) -> Option<&str> {
    let start = volume_name.find('{')?;
    let end = start + volume_name[start..].find('}')?;
    Some(&volume_name[start..=end])
}

/// The bin's settings for the volume whose root is `root`; `None` when the volume can't be
/// named, so the file stays.
#[cfg(windows)]
fn bin_settings(root: &Path) -> Option<BinSettings> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::GetVolumeNameForVolumeMountPointW;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    const POLICY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
    const VOLUMES: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume";
    let dword = |hive, key: &str, value: &str| -> Option<u32> {
        RegKey::predef(hive)
            .open_subkey(key)
            .ok()?
            .get_value::<u32, _>(value)
            .ok()
    };

    let mut name = [0u16; 64];
    unsafe { GetVolumeNameForVolumeMountPointW(&HSTRING::from(root), &mut name) }.ok()?;
    let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    let name = String::from_utf16(&name[..len]).ok()?;
    let volume = format!(r"{VOLUMES}\{}", volume_guid(&name)?);
    Some(BinSettings {
        policy_off: [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
            .into_iter()
            .any(|hive| dword(hive, POLICY, "NoRecycleFiles") == Some(1)),
        nuke_on_delete: dword(HKEY_CURRENT_USER, &volume, "NukeOnDelete") == Some(1),
        max_capacity_mb: dword(HKEY_CURRENT_USER, &volume, "MaxCapacity").map(u64::from),
    })
}

/// Sends the file to the Recycle Bin on a short-lived thread of its own, so the module thread
/// never waits on COM. Just before, the file is looked at again: if it changed since the rules
/// were read, it stays. Logs fixed strings only.
pub(crate) fn spawn(saved: Saved) {
    let run = move || {
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            if probe(&saved.path) != Some((saved.size, saved.created)) {
                return Err(Keep::Changed.code());
            }
            recycle(&saved.path).map_err(RecycleError::code)
        }));
        match outcome {
            Ok(Ok(())) => info!("voice notes: tidied the saved note"),
            Ok(Err(code)) => warn!("voice notes: kept the saved note ({code})"),
            Err(_) => warn!("voice notes: kept the saved note (panicked)"),
        }
    };
    if thread::Builder::new()
        .name("voice-notes-tidy".into())
        .spawn(run)
        .is_err()
    {
        warn!("voice notes: kept the saved note (no_thread)");
    }
}

/// COM for the calling thread, apartment-threaded; undone on drop.
#[cfg(windows)]
struct Com;

#[cfg(windows)]
impl Com {
    fn init() -> Result<Self, RecycleError> {
        use windows::Win32::System::Com::{
            CoInitializeEx, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
        };
        // S_FALSE (already initialized here) is a success that still needs its uninitialize.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
            .ok()
            .map(|()| Com)
            .map_err(|_| RecycleError::Com)
    }
}

#[cfg(windows)]
impl Drop for Com {
    fn drop(&mut self) {
        unsafe { windows::Win32::System::Com::CoUninitialize() };
    }
}

/// Moves `path` to the Recycle Bin, never deletes it outright: only when its volume has a bin
/// (`SHQueryRecycleBinW` on the volume root succeeds) that takes the file (see [`bin_takes`]),
/// with `IFileOperation::DeleteItem` and
/// `FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOFX_RECYCLEONDELETE`.
/// Initializes COM apartment-threaded on the calling thread, so call it on a thread of its own
/// (see [`spawn`]). The file still there afterwards is an error too.
#[cfg(windows)]
pub(crate) fn recycle(path: &Path) -> Result<(), RecycleError> {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{CoCreateInstance, IBindCtx, CLSCTX_ALL};
    use windows::Win32::UI::Shell::{
        FileOperation, IFileOperation, IFileOperationProgressSink, IShellItem,
        SHCreateItemFromParsingName, SHQueryRecycleBinW, FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO,
        FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHQUERYRBINFO,
    };

    let root = volume_root(path).ok_or(RecycleError::NoBin)?;
    // Dropped last: after every COM object below.
    let _com = Com::init()?;
    let mut info = SHQUERYRBINFO {
        cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
        ..Default::default()
    };
    unsafe { SHQueryRecycleBinW(&HSTRING::from(root.as_path()), &mut info) }
        .map_err(|_| RecycleError::NoBin)?;
    let size = std::fs::symlink_metadata(path)
        .map_err(|_| RecycleError::NotFound)?
        .len();
    if !bin_settings(&root).is_some_and(|settings| bin_takes(settings, size)) {
        return Err(RecycleError::NoBin);
    }
    {
        let item: IShellItem =
            unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None::<&IBindCtx>) }
                .map_err(|_| RecycleError::Com)?;
        let op: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }
            .map_err(|_| RecycleError::Com)?;
        unsafe {
            op.SetOperationFlags(
                FOF_ALLOWUNDO
                    | FOF_NOCONFIRMATION
                    | FOF_NOERRORUI
                    | FOF_SILENT
                    | FOFX_RECYCLEONDELETE,
            )
        }
        .map_err(|_| RecycleError::Com)?;
        unsafe { op.DeleteItem(&item, None::<&IFileOperationProgressSink>) }
            .map_err(|_| RecycleError::Com)?;
        unsafe { op.PerformOperations() }.map_err(|_| RecycleError::Com)?;
        // An answer that can't be read counts as aborted.
        if unsafe { op.GetAnyOperationsAborted() }.map_or(true, |aborted| aborted.as_bool()) {
            return Err(RecycleError::Aborted);
        }
    }
    if std::fs::symlink_metadata(path).is_ok() {
        return Err(RecycleError::StillThere);
    }
    Ok(())
}

/// No Recycle Bin here: the file stays.
#[cfg(not(windows))]
pub(crate) fn recycle(_path: &Path) -> Result<(), RecycleError> {
    Err(RecycleError::Unsupported)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, UNIX_EPOCH};

    fn created() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_765_000_000)
    }

    /// A claimed note with text whose file is as it was taken, and whose length matches.
    fn ok() -> Tidy {
        Tidy {
            claimed: true,
            slider_secs: Some(94),
            decoded_secs: Some(94.3),
            now: Some((41_000, created())),
            taken: (41_000, created()),
            has_text: true,
        }
    }

    #[test]
    fn claimed_file_with_text_is_tidied() {
        assert_eq!(may_tidy(&ok()), Ok(()));
    }

    #[test]
    fn unclaimed_file_is_kept() {
        let t = Tidy {
            claimed: false,
            slider_secs: None,
            ..ok()
        };
        assert_eq!(may_tidy(&t), Err(Keep::NotClaimed));
        // Even with every other rule met.
        let t = Tidy {
            claimed: false,
            ..ok()
        };
        assert_eq!(may_tidy(&t), Err(Keep::NotClaimed));
    }

    #[test]
    fn length_off_by_more_than_one_second_is_kept() {
        let with = |decoded: Option<f64>| Tidy {
            slider_secs: Some(94),
            decoded_secs: decoded,
            ..ok()
        };
        assert_eq!(may_tidy(&with(Some(96.2))), Err(Keep::LengthMismatch));
        assert_eq!(may_tidy(&with(Some(92.9))), Err(Keep::LengthMismatch));
        assert_eq!(may_tidy(&with(Some(94.8))), Ok(()));
        assert_eq!(may_tidy(&with(Some(93.1))), Ok(()));
        // The slider gave a length the decode can't confirm.
        assert_eq!(may_tidy(&with(None)), Err(Keep::LengthMismatch));
        assert_eq!(may_tidy(&with(Some(f64::NAN))), Err(Keep::LengthMismatch));
    }

    #[test]
    fn no_slider_length_still_tidies_on_the_other_rules() {
        let t = Tidy {
            slider_secs: None,
            decoded_secs: Some(300.0),
            ..ok()
        };
        assert_eq!(may_tidy(&t), Ok(()));
        let t = Tidy {
            slider_secs: None,
            decoded_secs: None,
            ..ok()
        };
        assert_eq!(may_tidy(&t), Ok(()));
        let t = Tidy {
            slider_secs: None,
            now: None,
            ..ok()
        };
        assert_eq!(may_tidy(&t), Err(Keep::Changed));
    }

    #[test]
    fn changed_or_gone_file_is_kept() {
        let bigger = Tidy {
            now: Some((41_001, created())),
            ..ok()
        };
        assert_eq!(may_tidy(&bigger), Err(Keep::Changed));
        let recreated = Tidy {
            now: Some((41_000, created() + Duration::from_millis(1))),
            ..ok()
        };
        assert_eq!(may_tidy(&recreated), Err(Keep::Changed));
        let gone = Tidy { now: None, ..ok() };
        assert_eq!(may_tidy(&gone), Err(Keep::Changed));
    }

    #[test]
    fn failed_or_empty_transcript_keeps_the_file() {
        let t = Tidy {
            has_text: false,
            ..ok()
        };
        assert_eq!(may_tidy(&t), Err(Keep::NoText));
    }

    #[test]
    fn decoded_length_reads_from_the_wav_header() {
        let dir = std::env::temp_dir().join(format!("lv-tidy-wav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("entry.wav");
        // 2.5 s at 16 kHz, as the file job saves it.
        crate::audio_toolkit::save_wav_file(&wav, &vec![0.0; 40_000]).unwrap();
        let secs = wav_secs(&wav).unwrap();
        assert!((secs - 2.5).abs() < 1e-9, "{secs}");
        assert_eq!(wav_secs(&dir.join("missing.wav")), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_gone_file_reads_as_changed() {
        let dir = std::env::temp_dir().join(format!("lv-tidy-probe-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("note.ogg");
        std::fs::write(&file, b"OggS").unwrap();
        let (size, created) = probe(&file).unwrap();
        assert_eq!(size, 4);
        let saved = Saved {
            path: file.clone(),
            size,
            created,
            slider_secs: None,
        };
        assert_eq!(decide(Some(&saved), true, None), Ok(()));
        assert_eq!(decide(None, true, None), Err(Keep::NotClaimed));
        std::fs::remove_file(&file).unwrap();
        assert_eq!(probe(&file), None);
        assert_eq!(decide(Some(&saved), true, None), Err(Keep::Changed));
        // A folder in its place isn't the file either.
        std::fs::create_dir(&file).unwrap();
        assert_eq!(probe(&file), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_bin_set_to_delete_at_once_or_too_small_does_not_take_it() {
        let size = 3 * 1024 * 1024;
        assert!(bin_takes(BinSettings::default(), size));
        let with = |policy_off, nuke_on_delete, max_capacity_mb| BinSettings {
            policy_off,
            nuke_on_delete,
            max_capacity_mb,
        };
        assert!(bin_takes(with(false, false, Some(3)), size));
        assert!(!bin_takes(with(false, false, Some(2)), size));
        assert!(!bin_takes(with(false, false, Some(0)), size));
        assert!(!bin_takes(with(false, true, None), size));
        assert!(!bin_takes(with(true, false, None), size));
    }

    #[test]
    fn volume_guid_is_read_from_the_volume_name() {
        assert_eq!(
            volume_guid(r"\\?\Volume{0b1f7d2e-1111-4aaa-9bbb-123456789abc}\"),
            Some("{0b1f7d2e-1111-4aaa-9bbb-123456789abc}")
        );
        assert_eq!(volume_guid(r"\\?\Volume\"), None);
        assert_eq!(volume_guid("{unclosed"), None);
    }

    #[cfg(windows)]
    #[test]
    fn volume_root_of_a_drive_or_share_path() {
        assert_eq!(
            volume_root(Path::new(r"C:\Users\me\Downloads\note.ogg")),
            Some(PathBuf::from(r"C:\"))
        );
        assert_eq!(
            volume_root(Path::new(r"\\server\share\Downloads\note.ogg")),
            Some(PathBuf::from(r"\\server\share\"))
        );
        assert_eq!(volume_root(Path::new(r"Downloads\note.ogg")), None);
    }

    /// On-device: moves a temp file of ours to the Recycle Bin. Never runs in CI. Run it alone:
    /// `cargo test --lib -- voice_notes::tidy::tests::recycle_moves_a_temp_file_to_the_bin
    /// --exact --ignored`. It leaves one small file named `local-voice-tidy-test-<n>.txt` in
    /// the Recycle Bin; restore it from there (right-click, Restore) or leave it.
    #[cfg(windows)]
    #[test]
    #[ignore = "on-device: moves a temp file to the Recycle Bin"]
    fn recycle_moves_a_temp_file_to_the_bin() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let file = std::env::temp_dir().join(format!("local-voice-tidy-test-{nanos}.txt"));
        std::fs::write(&file, b"Local Voice tidy test: safe to delete.").unwrap();
        // A thread of its own, as the module uses it.
        let target = file.clone();
        let result = thread::spawn(move || recycle(&target)).join().unwrap();
        assert_eq!(result, Ok(()));
        assert!(!file.exists(), "the file is still in its folder");
        println!(
            "{} is now in the Recycle Bin; restore it from there, or leave it",
            file.display()
        );
    }
}
