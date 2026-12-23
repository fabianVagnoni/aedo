//! Aedo: paste the last dictation again. Win+Alt+P (binding `paste_last`) puts the
//! text of the newest dictation in History into the focused field, for a paste that
//! failed, landed in the wrong window or was undone by mistake. It is the tray's
//! "Copy last transcript" with the paste done for you: the same entry, the same text
//! (`tray::last_transcript_text`), and the dictation's own paste path, so the
//! clipboard is restored and kept out of clipboard history as after a dictation.
//!
//! Logs fixed strings and ms only, never the text.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use log::{info, warn};
use tauri::{AppHandle, Manager};

use crate::managers::history::HistoryManager;
use crate::notices::{self, Notice, NoticeCode, NoticeSource};

/// The binding's id in settings.
pub const BINDING: &str = "paste_last";

/// The overlay hint when History holds no dictation.
const HINT_NOTHING: &str = "nothingToPaste";

/// How long the paste waits for the shortcut's Shift, Alt and Win keys to go up.
/// Pasting while they are held would send Ctrl+Alt+Win+V, not Ctrl+V.
#[cfg(target_os = "windows")]
const MODIFIER_RELEASE_WAIT: Duration = Duration::from_millis(1500);

/// A paste-last is running: a second press waits for nothing and is dropped.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// What a press does.
#[derive(Debug, PartialEq, Eq)]
enum Route {
    /// A dictation or a read aloud is under way: its own output comes first.
    Busy,
    /// The previous press is still waiting for keys or pasting.
    AlreadyRunning,
    Paste,
}

fn route(busy: bool, running: bool) -> Route {
    if busy {
        Route::Busy
    } else if running {
        Route::AlreadyRunning
    } else {
        Route::Paste
    }
}

/// The text to paste again: the newest dictation's, as `tray::last_transcript_text`
/// picks it. None when History has no dictation, or only blank ones.
fn text_to_paste(text: Option<&str>) -> Option<String> {
    text.filter(|t| !t.trim().is_empty()).map(str::to_owned)
}

/// The shortcut's action. Read aloud's Alt+Win tap is spoiled first (Win+Alt+P holds
/// it), then the paste runs on a thread of its own and this returns at once.
pub(crate) fn on_shortcut(app: &AppHandle) {
    crate::tts::read_aloud::on_other_key(app);
    let busy = crate::tray::dictation_in_progress(app) || crate::tts::read_aloud::is_reading(app);
    match route(busy, RUNNING.load(Ordering::SeqCst)) {
        Route::Busy => {
            info!("paste last: ignored, busy");
            return;
        }
        Route::AlreadyRunning => {
            info!("paste last: ignored, already running");
            return;
        }
        Route::Paste => {}
    }
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("paste-last".into())
        .spawn(move || {
            paste_last(&app);
            RUNNING.store(false, Ordering::SeqCst);
        });
    if let Err(e) = spawned {
        warn!("paste last: couldn't start: {e}");
        RUNNING.store(false, Ordering::SeqCst);
    }
}

fn paste_last(app: &AppHandle) {
    let pressed = Instant::now();
    let latest = app
        .state::<Arc<HistoryManager>>()
        .get_latest_completed_entry();
    let entry = match latest {
        Ok(entry) => entry,
        Err(e) => {
            warn!("paste last: couldn't read History: {e}");
            None
        }
    };
    let Some(text) = text_to_paste(entry.as_ref().map(crate::tray::last_transcript_text)) else {
        info!("paste last: nothing dictated yet");
        crate::overlay::show_overlay_hint(app, HINT_NOTHING);
        return;
    };
    if !keys_released() {
        info!(
            "paste last: shortcut keys still held after {} ms, not pasted",
            pressed.elapsed().as_millis()
        );
        return;
    }
    match crate::utils::paste(text, app.clone()) {
        Ok(crate::utils::PasteOutcome::Pasted) => {
            info!("paste last: pasted, {} ms", pressed.elapsed().as_millis());
            notices::clear(app, NoticeSource::Dictation);
        }
        Ok(crate::utils::PasteOutcome::Blocked) => {
            info!("paste last: blocked by an elevated window");
            notices::raise_without_overlay(
                app,
                Notice::new(NoticeCode::PasteBlockedElevated, NoticeSource::Dictation),
            );
        }
        Err(e) => {
            warn!("paste last: paste failed: {e}");
            notices::raise_without_overlay(
                app,
                Notice::new(NoticeCode::PasteFailed, NoticeSource::Dictation).with_detail(e),
            );
        }
    }
}

/// Waits for the shortcut's keys to go up. The hook swallowed P, so the system can't
/// see it held: `non_ctrl_modifiers_watched` covers what the hook holds.
#[cfg(target_os = "windows")]
fn keys_released() -> bool {
    crate::input::wait_for_modifier_release(
        MODIFIER_RELEASE_WAIT,
        crate::shortcut::handy_keys::non_ctrl_modifiers_watched,
    )
}

#[cfg(not(target_os = "windows"))]
fn keys_released() -> bool {
    std::thread::sleep(Duration::from_millis(300));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dictation_under_way_comes_first() {
        assert_eq!(route(true, false), Route::Busy);
        assert_eq!(route(true, true), Route::Busy);
    }

    #[test]
    fn a_second_press_while_one_runs_is_dropped() {
        assert_eq!(route(false, true), Route::AlreadyRunning);
    }

    #[test]
    fn an_idle_press_pastes() {
        assert_eq!(route(false, false), Route::Paste);
    }

    #[test]
    fn nothing_to_paste_without_a_dictation() {
        assert_eq!(text_to_paste(None), None);
    }

    #[test]
    fn a_blank_dictation_is_not_pasted() {
        assert_eq!(text_to_paste(Some("  \n")), None);
    }

    #[test]
    fn the_dictation_is_pasted_as_it_was() {
        assert_eq!(
            text_to_paste(Some(" Hola, ¿qué tal? ")),
            Some(" Hola, ¿qué tal? ".to_owned())
        );
    }
}
