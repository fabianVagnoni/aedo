//! Keeping probed selections off the cloud clipboard and out of clipboard
//! history.
//!
//! On the probe's Ctrl+C the app itself writes the selection, so it can't
//! carry the opt-out markers our own writes do. With the cloud clipboard on,
//! the probe doesn't run at all ([`cloud_clipboard_enabled`]); otherwise,
//! after a probe that read text, a background thread deletes that item from
//! the local history (`forget_in_background`), best effort.

use std::time::{Duration, SystemTime};

/// History timestamps and the probe's start come from the same clock, but
/// the history may round; this much earlier still counts as the probe's.
/// Kept small: an item from before the probe is the user's own copy.
const CLOCK_SLACK: Duration = Duration::from_millis(100);

/// Windows clipboard history, so the cleanup can run on a fake.
pub(crate) trait History {
    type Item;
    /// The items in the history.
    fn items(&mut self) -> Result<Vec<Self::Item>, String>;
    fn timestamp(&self, item: &Self::Item) -> Option<SystemTime>;
    fn text(&self, item: &Self::Item) -> Option<String>;
    /// Removes `item`; Ok(false) if the history refused.
    fn delete(&mut self, item: &Self::Item) -> Result<bool, String>;
}

/// How long after the first try the cleanup looks again, in case the
/// history had not recorded the copy yet.
pub(super) const RETRY_AFTER: Duration = Duration::from_millis(300);

/// Deletes the newest history item holding `text` stamped at or after
/// `since`. Ok(true) if one was deleted.
pub(super) fn delete_probed<H: History>(
    history: &mut H,
    since: SystemTime,
    text: &str,
) -> Result<bool, String> {
    let earliest = since.checked_sub(CLOCK_SLACK).unwrap_or(since);
    let items = history.items()?;
    let newest = items
        .iter()
        .filter_map(|item| Some((history.timestamp(item)?, item)))
        .filter(|(at, item)| *at >= earliest && history.text(item).as_deref() == Some(text))
        .max_by_key(|(at, _)| *at)
        .map(|(_, item)| item);
    match newest {
        Some(item) => history.delete(item),
        None => Ok(false),
    }
}

/// [`delete_probed`], and once more after `retry_after` if nothing was
/// deleted.
pub(super) fn forget<H: History>(
    history: &mut H,
    since: SystemTime,
    text: &str,
    retry_after: Duration,
    sleep: impl Fn(Duration),
) -> Result<bool, String> {
    if let Ok(true) = delete_probed(history, since, text) {
        return Ok(true);
    }
    sleep(retry_after);
    delete_probed(history, since, text)
}

/// A WinRT `DateTime` (100 ns ticks since 1601-01-01 UTC) as a `SystemTime`.
pub(super) fn from_winrt_ticks(ticks: i64) -> Option<SystemTime> {
    const UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;
    let since_epoch = u64::try_from(ticks.checked_sub(UNIX_EPOCH_TICKS)?).ok()?;
    Some(SystemTime::UNIX_EPOCH + Duration::from_nanos(since_epoch.checked_mul(100)?))
}

/// Starts `f` on a new thread in a single-threaded COM apartment, the only
/// kind the WinRT clipboard statics accept: from a multithreaded one (or a
/// thread without COM) they fail with 0x8000001D.
#[cfg(windows)]
fn spawn_sta<T: Send + 'static>(
    name: &str,
    f: impl FnOnce() -> T + Send + 'static,
) -> std::io::Result<std::thread::JoinHandle<Result<T, String>>> {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            // SAFETY: this thread is ours; balanced by CoUninitialize below.
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
                .ok()
                .map_err(|e| format!("COM initialization failed: {e}"))?;
            let result = f();
            // SAFETY: `f` has dropped every WinRT object it made.
            unsafe { CoUninitialize() };
            Ok(result)
        })
}

/// Runs `f` on the app's clipboard thread, a single-threaded apartment
/// started on first use and kept, so each call costs the WinRT call alone
/// rather than a thread, COM and the class's activation. Short calls only:
/// they queue behind each other.
#[cfg(windows)]
fn on_sta_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    use std::sync::mpsc::{channel, Sender};
    use std::sync::{Mutex, OnceLock};
    type Job = Box<dyn FnOnce() + Send>;
    static JOBS: OnceLock<Result<Mutex<Sender<Job>>, String>> = OnceLock::new();
    let jobs = JOBS
        .get_or_init(|| {
            let (send, receive) = channel::<Job>();
            spawn_sta("selection-clipboard", move || {
                while let Ok(job) = receive.recv() {
                    job();
                }
            })
            .map(|_| Mutex::new(send))
            .map_err(|e| format!("could not start the clipboard thread: {e}"))
        })
        .as_ref()?;
    let (send_result, result) = channel();
    let job: Job = Box::new(move || {
        let _ = send_result.send(f());
    });
    jobs.lock()
        .map_err(|_| "the clipboard thread's queue is poisoned".to_string())?
        .send(job)
        .map_err(|_| "the clipboard thread has stopped".to_string())?;
    result
        .recv()
        .map_err(|_| "the clipboard thread dropped the call".to_string())
}

/// WinRT's `Clipboard::IsRoamingEnabled`, which also honors policy.
#[cfg(windows)]
fn roaming_from_winrt() -> Result<bool, String> {
    use windows::ApplicationModel::DataTransfer::Clipboard;
    on_sta_thread(|| Clipboard::IsRoamingEnabled().map_err(|e| e.to_string()))?
}

/// Whether the cloud clipboard is on: WinRT's `Clipboard::IsRoamingEnabled`,
/// else the user's setting in the registry ([`roaming_from_registry`]).
#[cfg(windows)]
pub(super) fn cloud_clipboard_enabled() -> bool {
    match roaming_from_winrt() {
        Ok(enabled) => enabled,
        Err(e) => {
            log::debug!("[selection] IsRoamingEnabled failed ({e}); reading the registry");
            roaming_from_registry(
                winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
                    .open_subkey(r"Software\Microsoft\Clipboard")
                    .and_then(|key| key.get_value::<u32, _>("EnableCloudClipboard")),
            )
        }
    }
}

/// The cloud clipboard setting from the registry's `EnableCloudClipboard`.
/// Fails closed: only a missing key or value means off (the user never
/// turned it on); any other error counts as on, so there is no probe.
fn roaming_from_registry(value: std::io::Result<u32>) -> bool {
    match value {
        Ok(value) => value == 1,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => {
            log::debug!("[selection] cloud clipboard setting unreadable ({e}); assuming on");
            true
        }
    }
}

/// Deletes the probed `text` from clipboard history on a background thread,
/// if history is on. Failures (WinRT may refuse an app that isn't in the
/// foreground) are logged at debug and accepted.
#[cfg(windows)]
pub(super) fn forget_in_background(since: SystemTime, text: String) {
    let spawned = spawn_sta("selection-history", move || win::forget_now(since, &text));
    if let Err(e) = spawned {
        log::debug!("[selection] could not start the history cleanup: {e}");
    }
}

#[cfg(windows)]
mod win {
    use std::time::SystemTime;

    use log::debug;
    use windows::ApplicationModel::DataTransfer::{
        Clipboard, ClipboardHistoryItem, ClipboardHistoryItemsResultStatus, StandardDataFormats,
    };

    use super::{forget, from_winrt_ticks, History, RETRY_AFTER};

    /// Run it in a single-threaded apartment (`spawn_sta`).
    pub(super) fn forget_now(since: SystemTime, text: &str) {
        match Clipboard::IsHistoryEnabled() {
            Ok(true) => match forget(
                &mut WinHistory,
                since,
                text,
                RETRY_AFTER,
                std::thread::sleep,
            ) {
                Ok(true) => {
                    debug!("[selection] removed the probed selection from clipboard history")
                }
                Ok(false) => debug!("[selection] probed selection not found in clipboard history"),
                Err(e) => debug!("[selection] could not clean clipboard history: {e}"),
            },
            Ok(false) => {}
            Err(e) => debug!("[selection] IsHistoryEnabled failed: {e}"),
        }
    }

    struct WinHistory;

    impl History for WinHistory {
        type Item = ClipboardHistoryItem;

        fn items(&mut self) -> Result<Vec<ClipboardHistoryItem>, String> {
            let result = Clipboard::GetHistoryItemsAsync()
                .and_then(|operation| operation.get())
                .map_err(|e| format!("GetHistoryItemsAsync failed: {e}"))?;
            let status = result.Status().map_err(|e| e.to_string())?;
            if status != ClipboardHistoryItemsResultStatus::Success {
                return Err(format!("history refused: {status:?}"));
            }
            let items = result.Items().map_err(|e| e.to_string())?;
            let count = items.Size().map_err(|e| e.to_string())?;
            Ok((0..count).filter_map(|i| items.GetAt(i).ok()).collect())
        }

        fn timestamp(&self, item: &ClipboardHistoryItem) -> Option<SystemTime> {
            from_winrt_ticks(item.Timestamp().ok()?.UniversalTime)
        }

        fn text(&self, item: &ClipboardHistoryItem) -> Option<String> {
            let content = item.Content().ok()?;
            if !content.Contains(&StandardDataFormats::Text().ok()?).ok()? {
                return None;
            }
            let text = content.GetTextAsync().ok()?.get().ok()?;
            Some(text.to_string())
        }

        fn delete(&mut self, item: &ClipboardHistoryItem) -> Result<bool, String> {
            Clipboard::DeleteItemFromHistory(item).map_err(|e| e.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[derive(Clone, Debug, PartialEq)]
    struct Item {
        at: SystemTime,
        text: Option<String>,
    }

    #[derive(Default)]
    struct FakeHistory {
        items: Vec<Item>,
        /// Items that appear only on the second look.
        late: Vec<Item>,
        looks: u32,
        deleted: Vec<Item>,
    }

    impl History for FakeHistory {
        type Item = Item;
        fn items(&mut self) -> Result<Vec<Item>, String> {
            self.looks += 1;
            if self.looks == 2 {
                self.items.append(&mut self.late);
            }
            Ok(self.items.clone())
        }
        fn timestamp(&self, item: &Item) -> Option<SystemTime> {
            Some(item.at)
        }
        fn text(&self, item: &Item) -> Option<String> {
            item.text.clone()
        }
        fn delete(&mut self, item: &Item) -> Result<bool, String> {
            self.items.retain(|i| i != item);
            self.deleted.push(item.clone());
            Ok(true)
        }
    }

    fn item(at: SystemTime, text: &str) -> Item {
        Item {
            at,
            text: Some(text.to_string()),
        }
    }

    #[test]
    fn deletes_the_newest_matching_item_after_the_probe_started() {
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let old_same = item(start - Duration::from_secs(60), "words");
        let other = item(start + Duration::from_millis(50), "other");
        let probed = item(start + Duration::from_millis(80), "words");
        let mut history = FakeHistory {
            items: vec![probed.clone(), other.clone(), old_same.clone()],
            ..Default::default()
        };
        assert_eq!(delete_probed(&mut history, start, "words"), Ok(true));
        assert_eq!(history.deleted, vec![probed]);
        assert_eq!(history.items, vec![other, old_same]);
    }

    #[test]
    fn nothing_matching_deletes_nothing() {
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let mut history = FakeHistory {
            items: vec![
                item(start - Duration::from_secs(60), "words"),
                item(start + Duration::from_millis(5), "other"),
                Item {
                    at: start + Duration::from_millis(5),
                    text: None,
                },
            ],
            ..Default::default()
        };
        assert_eq!(delete_probed(&mut history, start, "words"), Ok(false));
        assert!(history.deleted.is_empty());
    }

    #[test]
    fn looks_again_once_if_the_history_was_late() {
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let probed = item(start + Duration::from_millis(400), "words");
        let mut history = FakeHistory {
            late: vec![probed.clone()],
            ..Default::default()
        };
        let slept = Cell::new(Duration::ZERO);
        let deleted = forget(&mut history, start, "words", RETRY_AFTER, |d| {
            slept.set(slept.get() + d)
        });
        assert_eq!(deleted, Ok(true));
        assert_eq!(history.deleted, vec![probed]);
        assert_eq!(slept.get(), RETRY_AFTER);

        let mut never = FakeHistory::default();
        assert_eq!(
            forget(&mut never, start, "words", RETRY_AFTER, |_| {}),
            Ok(false)
        );
        assert_eq!(never.looks, 2);
    }

    #[test]
    fn found_at_once_means_no_second_look() {
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let mut history = FakeHistory {
            items: vec![item(start + Duration::from_millis(30), "words")],
            ..Default::default()
        };
        assert_eq!(
            forget(&mut history, start, "words", RETRY_AFTER, |_| panic!(
                "slept"
            )),
            Ok(true)
        );
        assert_eq!(history.looks, 1);
    }

    /// Review fix: the probe must fail closed. Only a missing key or value
    /// means the user never turned the cloud clipboard on; any other registry
    /// error might hide an "on", so it counts as on (no probe).
    #[test]
    fn the_registry_fallback_fails_closed() {
        use std::io::{Error, ErrorKind};
        assert!(roaming_from_registry(Ok(1)));
        assert!(!roaming_from_registry(Ok(0)));
        assert!(!roaming_from_registry(Err(Error::from(
            ErrorKind::NotFound
        ))));
        assert!(roaming_from_registry(Err(Error::from(
            ErrorKind::PermissionDenied
        ))));
        assert!(roaming_from_registry(Err(Error::other("bad value type"))));
    }

    /// Review fix: an item from before the probe is the user's own copy of
    /// the same text, so only a little clock rounding is allowed.
    #[test]
    fn a_copy_from_well_before_the_probe_is_left_alone() {
        let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let users_own = item(start - Duration::from_millis(500), "words");
        let rounded = item(start - Duration::from_millis(50), "other");
        let mut history = FakeHistory {
            items: vec![users_own.clone(), rounded.clone()],
            ..Default::default()
        };
        assert_eq!(delete_probed(&mut history, start, "words"), Ok(false));
        assert!(history.deleted.is_empty());
        assert_eq!(delete_probed(&mut history, start, "other"), Ok(true));
        assert_eq!(history.deleted, vec![rounded]);
    }

    #[test]
    fn winrt_ticks_convert_to_system_time() {
        // 1970-01-01 is 11644473600 s after 1601-01-01.
        assert_eq!(
            from_winrt_ticks(116_444_736_000_000_000),
            Some(SystemTime::UNIX_EPOCH)
        );
        assert_eq!(
            from_winrt_ticks(116_444_736_000_000_000 + 15),
            Some(SystemTime::UNIX_EPOCH + Duration::from_nanos(1500))
        );
        assert_eq!(from_winrt_ticks(0), None);
    }

    /// Reads the real setting (no clipboard contents are touched) and times
    /// it, since every probe pays for it.
    #[cfg(windows)]
    #[test]
    fn reads_the_cloud_clipboard_setting() {
        let started = std::time::Instant::now();
        let enabled = cloud_clipboard_enabled();
        let first = started.elapsed();
        let started = std::time::Instant::now();
        cloud_clipboard_enabled();
        println!(
            "cloud clipboard enabled: {enabled}; first read {:.1} ms, second {:.1} ms",
            first.as_secs_f64() * 1000.0,
            started.elapsed().as_secs_f64() * 1000.0
        );
    }

    /// The clipboard statics refuse any thread but a single-threaded
    /// apartment (0x8000001D, as they did on the probe's and the cleanup's
    /// threads). Reads settings only, no clipboard contents.
    #[cfg(windows)]
    #[test]
    fn the_clipboard_statics_answer_on_our_sta_thread() {
        use windows::ApplicationModel::DataTransfer::Clipboard;
        let started = std::time::Instant::now();
        let roaming = roaming_from_winrt();
        let history = on_sta_thread(|| Clipboard::IsHistoryEnabled().map_err(|e| e.to_string()));
        println!(
            "roaming {roaming:?}, history {history:?}, in {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
        assert!(roaming.is_ok(), "IsRoamingEnabled: {roaming:?}");
        assert!(
            matches!(history, Ok(Ok(_))),
            "IsHistoryEnabled: {history:?}"
        );
    }
}
