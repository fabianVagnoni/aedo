//! Win+Alt+V over File Explorer (#13): the audio and video files selected in the Explorer
//! window under the pointer are transcribed on the card, as a voice note or a video saved from
//! a messenger is. Each goes through the feed, which reads a copy under a neutral name, so the
//! file itself is never changed, moved or sent to the Recycle Bin (only a claimed file is).
//!
//! The selection is read through the Shell's own windows list (`IShellWindows`), only on the
//! press and only in the window under the pointer: its active tab's selected items, as paths.
//! Logs hold counts and ms, never a name or a path.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::files::{self, App, Kind};
use super::watch::Taken;

/// At most this many files per press, in Explorer's order; the rest are left.
pub(crate) const MAX_FILES: usize = 10;

/// Audio taken from Explorer: the History drop's list, plus WhatsApp Web's `.weba`.
const AUDIO_EXTENSIONS: [&str; 11] = [
    "mp3", "m4a", "aac", "wav", "flac", "ogg", "oga", "opus", "aif", "aiff", "weba",
];

/// What a selected path is taken as, from its extension: audio as a voice note, video as a
/// video; anything else is not taken.
pub(crate) fn kind_by_extension(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if files::VIDEO_EXTENSIONS.contains(&ext.as_str()) {
        Some(Kind::Video)
    } else if AUDIO_EXTENSIONS.contains(&ext.as_str()) {
        Some(Kind::VoiceNote)
    } else {
        None
    }
}

/// The selection as the feed takes it: each audio or video file (a `size`, so not a folder)
/// with its kind, `too_big` past the kind's cap, at most [`MAX_FILES`], in the order given.
pub(crate) fn taken_from(selected: Vec<(PathBuf, Option<u64>)>, now: SystemTime) -> Vec<Taken> {
    selected
        .into_iter()
        .filter_map(|(path, size)| {
            let size = size?;
            let kind = kind_by_extension(&path)?;
            Some(Taken {
                path,
                size,
                app: App::Unknown,
                kind,
                created: now,
                too_big: size > files::max_bytes(kind),
            })
        })
        .take(MAX_FILES)
        .collect()
}

/// A selected path's size when it is a plain file; `None` for a folder or what can't be read.
pub(crate) fn file_size(path: &Path) -> Option<u64> {
    std::fs::metadata(path)
        .ok()
        .filter(std::fs::Metadata::is_file)
        .map(|m| m.len())
}

#[cfg(windows)]
pub(crate) use win::{explorer_under_pointer, selected_paths};

#[cfg(windows)]
mod win {
    use std::path::PathBuf;

    use windows::core::{w, Interface, PCWSTR};
    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IServiceProvider,
        CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Shell::{
        IFolderView, IShellBrowser, IShellItemArray, IShellWindows, IWebBrowserApp,
        SID_STopLevelBrowser, ShellWindows, _SVGIO, SIGDN_FILESYSPATH, SVGIO_FLAG_VIEWORDER,
        SVGIO_SELECTION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowExW, GetAncestor, GetClassNameW, GetCursorPos, WindowFromPoint, GA_ROOT,
    };

    /// The window class of a File Explorer window (not the desktop, not a file dialog).
    const EXPLORER_CLASS: &str = "CabinetWClass";

    /// The File Explorer window under the pointer, as its handle; plain Win32, no COM.
    pub(crate) fn explorer_under_pointer() -> Option<isize> {
        // SAFETY: plain Win32 queries on handles they return; the buffer outlives the call.
        unsafe {
            let mut at = POINT::default();
            GetCursorPos(&mut at).ok()?;
            let hit = WindowFromPoint(at);
            if hit.is_invalid() {
                return None;
            }
            let root = GetAncestor(hit, GA_ROOT);
            if root.is_invalid() {
                return None;
            }
            let mut class = [0u16; 64];
            let len = GetClassNameW(root, &mut class).max(0) as usize;
            (String::from_utf16_lossy(&class[..len.min(class.len())]) == EXPLORER_CLASS)
                .then_some(root.0 as isize)
        }
    }

    /// The file system paths selected in the active tab of the Explorer window `root`, in
    /// Explorer's order. Starts and ends COM on the calling thread, which must be one of its
    /// own. `Err` when the window isn't in the Shell's list or its view can't be read.
    pub(crate) fn selected_paths(root: isize) -> Result<Vec<PathBuf>, ()> {
        // SAFETY: COM is started for this thread and ended after every object is dropped.
        unsafe {
            if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
                return Err(());
            }
            let paths = selection_of(HWND(root as *mut _));
            CoUninitialize();
            paths
        }
    }

    /// # Safety
    /// COM must be started on this thread.
    unsafe fn selection_of(root: HWND) -> Result<Vec<PathBuf>, ()> {
        let windows: IShellWindows =
            CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER).map_err(|_| ())?;
        // Windows 11 shows tabs: each is in the list with the window's handle, and the
        // active one's view is the window's first `ShellTabWindowClass` child.
        let active_tab = FindWindowExW(Some(root), None, w!("ShellTabWindowClass"), PCWSTR::null())
            .ok()
            .filter(|tab| !tab.is_invalid());
        let count = windows.Count().map_err(|_| ())?;
        for i in 0..count {
            let Ok(item) = windows.Item(&VARIANT::from(i)) else {
                continue;
            };
            let Ok(browser) = item.cast::<IWebBrowserApp>() else {
                continue;
            };
            if browser.HWND().map(|h| h.0) != Ok(root.0 as isize) {
                continue;
            }
            let Ok(provider) = browser.cast::<IServiceProvider>() else {
                continue;
            };
            let Ok(shell) = provider.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) else {
                continue;
            };
            if let Some(tab) = active_tab {
                if shell.GetWindow().ok() != Some(tab) {
                    continue;
                }
            }
            return selected_in(&shell);
        }
        Err(())
    }

    /// # Safety
    /// COM must be started on this thread.
    unsafe fn selected_in(shell: &IShellBrowser) -> Result<Vec<PathBuf>, ()> {
        let view = shell.QueryActiveShellView().map_err(|_| ())?;
        let folder: IFolderView = view.cast().map_err(|_| ())?;
        // An empty selection is an error here, not an empty array.
        let Ok(items) =
            folder.Items::<IShellItemArray>(_SVGIO(SVGIO_SELECTION.0 | SVGIO_FLAG_VIEWORDER.0))
        else {
            return Ok(Vec::new());
        };
        let count = items.GetCount().map_err(|_| ())?;
        let mut paths = Vec::new();
        for i in 0..count {
            let Ok(item) = items.GetItemAt(i) else {
                continue;
            };
            // Items that aren't files on disk (inside a zip, a phone) have no path.
            let Ok(name) = item.GetDisplayName(SIGDN_FILESYSPATH) else {
                continue;
            };
            let path = name.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(name.0 as *const _));
            paths.extend(path);
        }
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(name: &str, size: u64) -> (PathBuf, Option<u64>) {
        (
            PathBuf::from(format!(r"C:\Users\someone\Music\{name}")),
            Some(size),
        )
    }

    #[test]
    fn audio_is_a_voice_note_and_video_a_video() {
        assert_eq!(
            kind_by_extension(Path::new("a.OPUS")),
            Some(Kind::VoiceNote)
        );
        assert_eq!(kind_by_extension(Path::new("a.mp3")), Some(Kind::VoiceNote));
        assert_eq!(
            kind_by_extension(Path::new("a.weba")),
            Some(Kind::VoiceNote)
        );
        assert_eq!(kind_by_extension(Path::new("a.mp4")), Some(Kind::Video));
        assert_eq!(kind_by_extension(Path::new("a.MOV")), Some(Kind::Video));
    }

    #[test]
    fn other_files_are_not_taken() {
        for name in [
            "notes.txt",
            "photo.jpg",
            "archive.zip",
            "no_extension",
            ".mp3",
        ] {
            assert_eq!(kind_by_extension(Path::new(name)), None, "{name}");
        }
    }

    #[test]
    fn the_selection_keeps_its_order_and_skips_the_rest() {
        let now = SystemTime::UNIX_EPOCH;
        let taken = taken_from(
            vec![
                at("b.mp4", 2_000),
                at("readme.txt", 10),
                (PathBuf::from(r"C:\folder.mp3"), None),
                at("a.ogg", 1_000),
            ],
            now,
        );
        let names: Vec<_> = taken
            .iter()
            .map(|t| t.path.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(names, ["b.mp4", "a.ogg"]);
        assert_eq!(taken[0].kind, Kind::Video);
        assert_eq!(taken[1].kind, Kind::VoiceNote);
        assert!(taken.iter().all(|t| t.app == App::Unknown && !t.too_big));
        assert_eq!(taken[1].size, 1_000);
        assert_eq!(taken[1].created, now);
    }

    #[test]
    fn at_most_ten_files_a_press() {
        let selected = (0..15).map(|i| at(&format!("{i}.m4a"), 100)).collect();
        let taken = taken_from(selected, SystemTime::UNIX_EPOCH);
        assert_eq!(taken.len(), MAX_FILES);
        assert!(taken[9].path.ends_with("9.m4a"));
    }

    #[test]
    fn a_file_past_its_kinds_cap_is_marked_too_big() {
        let taken = taken_from(
            vec![
                at("long.mp3", files::max_bytes(Kind::VoiceNote) + 1),
                at("film.mp4", files::max_bytes(Kind::Video)),
            ],
            SystemTime::UNIX_EPOCH,
        );
        assert!(taken[0].too_big);
        assert!(!taken[1].too_big);
    }

    #[test]
    fn a_folder_has_no_file_size() {
        let dir = std::env::temp_dir();
        assert_eq!(file_size(&dir), None);
        let file = dir.join(format!("aedo-explorer-test-{}.mp3", std::process::id()));
        std::fs::write(&file, [0u8; 7]).unwrap();
        assert_eq!(file_size(&file), Some(7));
        std::fs::remove_file(&file).unwrap();
    }
}
