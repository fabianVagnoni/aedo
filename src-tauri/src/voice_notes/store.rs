//! Retention of the History entries this module created: keep the newest ten, never touch
//! entries the user made otherwise (we only ever look at ids we recorded ourselves). The same
//! store remembers whether the download popup tip was shown for good.

use log::warn;
use tauri_plugin_store::StoreExt;

/// How many of our finished, unstarred entries stay in History.
pub(crate) const KEEP: usize = 10;

const STORE_FILE: &str = "voice_notes.json";
const IDS_KEY: &str = "entry_ids";
const TIP_KEY: &str = "download_tip_shown";

/// One History entry this module created. The caller passes only entries that still exist.
pub(crate) struct Entry {
    pub id: i64,
    /// During a session: the module has seen `Finished` or `Failed` for it. At start: `has_text`.
    pub finished: bool,
    /// Starred by the user.
    pub saved: bool,
    /// The entry holds a transcript.
    pub has_text: bool,
}

/// Ids to delete, oldest first: among `finished && !saved` entries not on the card, all but the
/// newest `keep`. `ours_newest_first` is ordered newest first.
pub(crate) fn to_delete(
    ours_newest_first: &[Entry],
    open_on_card: &[i64],
    keep: usize,
) -> Vec<i64> {
    let mut out: Vec<i64> = ours_newest_first
        .iter()
        .filter(|e| e.finished && !e.saved && !open_on_card.contains(&e.id))
        .skip(keep)
        .map(|e| e.id)
        .collect();
    out.reverse();
    out
}

/// Ids to delete at app start: [`to_delete`] with nothing on the card, plus every unstarred
/// entry without text (a quit mid-job). Each id appears once; the retention ids come first.
pub(crate) fn to_delete_at_start(ours_newest_first: &[Entry], keep: usize) -> Vec<i64> {
    let mut out = to_delete(ours_newest_first, &[], keep);
    for e in ours_newest_first {
        if !e.has_text && !e.saved && !out.contains(&e.id) {
            out.push(e.id);
        }
    }
    out
}

/// The ids of our History entries, newest first, persisted in `voice_notes.json`.
pub(crate) struct IdStore {
    ids: Vec<i64>,
}

impl IdStore {
    /// Reads the ids; a missing or unreadable store yields an empty list.
    pub(crate) fn load(app: &tauri::AppHandle) -> Self {
        let ids = match app.store(crate::portable::store_path(STORE_FILE)) {
            Ok(store) => store
                .get(IDS_KEY)
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default(),
            Err(_) => {
                warn!("voice notes: the id store could not be opened");
                Vec::new()
            }
        };
        Self { ids }
    }

    /// Records a new entry as the newest.
    pub(crate) fn add(&mut self, app: &tauri::AppHandle, id: i64) {
        self.ids.retain(|&i| i != id);
        self.ids.insert(0, id);
        self.write(app);
    }

    /// Forgets entries that were deleted.
    pub(crate) fn remove(&mut self, app: &tauri::AppHandle, ids: &[i64]) {
        self.ids.retain(|i| !ids.contains(i));
        self.write(app);
    }

    pub(crate) fn ids(&self) -> &[i64] {
        &self.ids
    }

    fn write(&self, app: &tauri::AppHandle) {
        let Ok(store) = app.store(crate::portable::store_path(STORE_FILE)) else {
            warn!("voice notes: the id store could not be opened");
            return;
        };
        store.set(IDS_KEY, serde_json::json!(self.ids));
        if store.save().is_err() {
            warn!("voice notes: the id store could not be saved");
        }
    }
}

/// The stored tip flag: only a stored `true` means shown.
fn tip_shown_from(value: Option<serde_json::Value>) -> bool {
    value.and_then(|v| v.as_bool()).unwrap_or(false)
}

fn tip_shown_value(shown: bool) -> serde_json::Value {
    serde_json::Value::Bool(shown)
}

/// Whether the download popup tip was shown for good; a missing or unreadable store says no.
pub(crate) fn tip_shown(app: &tauri::AppHandle) -> bool {
    match app.store(crate::portable::store_path(STORE_FILE)) {
        Ok(store) => tip_shown_from(store.get(TIP_KEY)),
        Err(_) => {
            warn!("voice notes: the id store could not be opened");
            false
        }
    }
}

/// Records the download popup tip as shown for good.
pub(crate) fn mark_tip_shown(app: &tauri::AppHandle) {
    let Ok(store) = app.store(crate::portable::store_path(STORE_FILE)) else {
        warn!("voice notes: the id store could not be opened");
        return;
    };
    store.set(TIP_KEY, tip_shown_value(true));
    if store.save().is_err() {
        warn!("voice notes: the id store could not be saved");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(id: i64, finished: bool, saved: bool, has_text: bool) -> Entry {
        Entry {
            id,
            finished,
            saved,
            has_text,
        }
    }

    /// `n` finished entries, ids `n..=1`, newest first.
    fn finished(n: i64) -> Vec<Entry> {
        (1..=n).rev().map(|id| e(id, true, false, true)).collect()
    }

    fn sorted(mut v: Vec<i64>) -> Vec<i64> {
        v.sort_unstable();
        v
    }

    #[test]
    fn tip_shown_round_trips() {
        assert!(tip_shown_from(Some(tip_shown_value(true))));
        assert!(!tip_shown_from(Some(tip_shown_value(false))));
        // A store from before the tip, or a value we didn't write: not shown yet.
        assert!(!tip_shown_from(None));
        assert!(!tip_shown_from(Some(serde_json::json!("yes"))));
    }

    #[test]
    fn keeps_the_newest_ten_finished() {
        let ours = finished(12);
        assert_eq!(sorted(to_delete(&ours, &[], KEEP)), vec![1, 2]);
    }

    #[test]
    fn retention_never_touches_unfinished() {
        let mut ours: Vec<Entry> = (2..=20)
            .rev()
            .map(|id| e(id, false, false, false))
            .collect();
        ours.push(e(1, true, false, true));
        assert!(to_delete(&ours, &[], KEEP).is_empty());
    }

    #[test]
    fn starred_entries_are_kept() {
        let mut ours = finished(12);
        ours[11].saved = true; // the oldest, id 1
        assert_eq!(sorted(to_delete(&ours, &[], KEEP)), vec![2]);
    }

    #[test]
    fn entries_on_the_card_are_kept() {
        let ours = finished(12);
        assert_eq!(sorted(to_delete(&ours, &[1], KEEP)), vec![2]);
    }

    #[test]
    fn start_also_clears_our_empty_entries() {
        let mut ours = finished(10);
        ours[3].has_text = false; // id 7, within the newest ten
        let del = to_delete_at_start(&ours, KEEP);
        assert_eq!(sorted(del), vec![7]);
    }

    #[test]
    fn start_keeps_a_starred_empty_entry() {
        let mut ours = finished(10);
        ours[3].has_text = false;
        ours[3].saved = true;
        assert!(to_delete_at_start(&ours, KEEP).is_empty());
    }

    #[test]
    fn start_lists_an_old_empty_entry_once() {
        // At start `finished` is `has_text`, so an old empty entry is unfinished: only the
        // empty rule catches it. With keep 1 the oldest text entry goes by retention.
        let ours = vec![
            e(3, true, false, true),
            e(2, true, false, true),
            e(1, false, false, false),
        ];
        assert_eq!(sorted(to_delete_at_start(&ours, 1)), vec![1, 2]);
        // An entry flagged both finished and empty is still listed once.
        let both = vec![e(2, true, false, true), e(1, true, false, false)];
        assert_eq!(to_delete_at_start(&both, 1), vec![1]);
    }
}
