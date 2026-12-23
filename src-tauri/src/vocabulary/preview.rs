//! The live preview, corrected (issue #6): the text the overlay shows while recording goes
//! through the corrector, so a listed name looks right before the paste instead of being fixed
//! at it.
//!
//! The list is read once, when the preview first shows text (a second or so into the
//! recording, after the screen capture's 150 ms), and kept for the recording: a list that
//! changed mid-recording would make shown words change with no new audio. The settled text and
//! the tentative tail are corrected separately, so a settled word changes only when a longer
//! listed term ends in the text settled after it. `preview_correction_on_device` in
//! `managers/transcription/preview.rs` measures that against the uncorrected preview.

use std::panic::{catch_unwind, AssertUnwindSafe};

use tauri::AppHandle;

use super::active::{active_terms, TicketRef};
use super::correct::{Corrector, DEFAULT_PARAMS};
use crate::settings::AppSettings;

/// The preview corrector for a dictation: its list is the dictation's active list (screen words
/// as captured by then, recently seen, My words, learned words), read at the first text.
pub(crate) fn for_dictation(
    app: &AppHandle,
    ticket: Option<TicketRef>,
    settings: AppSettings,
) -> PreviewCorrector {
    let app = app.clone();
    PreviewCorrector::new(move || active_terms(&app, ticket.as_deref(), &settings))
}

/// Reads the dictation's list, once.
type ReadTerms = Box<dyn FnOnce() -> Vec<String> + Send>;

/// Corrects one recording's preview text.
pub(crate) struct PreviewCorrector {
    /// The list, until the first text reads it.
    read: Option<ReadTerms>,
    /// `None` for an empty list: the text is shown as decoded.
    corrector: Option<Corrector>,
}

impl PreviewCorrector {
    pub(crate) fn new(read: impl FnOnce() -> Vec<String> + Send + 'static) -> Self {
        Self {
            read: Some(Box::new(read)),
            corrector: None,
        }
    }

    /// The `(committed, tentative)` preview text, each part corrected on its own. Empty text
    /// doesn't read the list yet. Fails open: a corrector panic shows the text as decoded.
    pub(crate) fn apply(&mut self, committed: &str, tentative: &str) -> (String, String) {
        if committed.trim().is_empty() && tentative.trim().is_empty() {
            return (committed.to_string(), tentative.to_string());
        }
        if let Some(read) = self.read.take() {
            let terms = read();
            if !terms.is_empty() {
                self.corrector = Some(Corrector::new(&terms, DEFAULT_PARAMS));
            }
        }
        let Some(corrector) = &self.corrector else {
            return (committed.to_string(), tentative.to_string());
        };
        let correct = |text: &str| {
            if text.trim().is_empty() {
                return text.to_string();
            }
            catch_unwind(AssertUnwindSafe(|| corrector.apply(text))).unwrap_or_else(|_| {
                log::warn!(
                    "Vocabulary preview correction panicked on a {}-character text; showing it as decoded",
                    text.chars().count()
                );
                text.to_string()
            })
        };
        (correct(committed), correct(tentative))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn both_parts_are_corrected() {
        let mut preview = PreviewCorrector::new(|| list(&["Zyphrex", "Okonkwo"]));
        let (committed, tentative) = preview.apply("I talked to zyphrex", "and to okonkwo");
        assert_eq!(committed, "I talked to Zyphrex");
        assert_eq!(tentative, "and to Okonkwo");
    }

    #[test]
    fn the_list_is_read_once_at_the_first_text() {
        let reads = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&reads);
        let mut preview = PreviewCorrector::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            list(&["Zyphrex"])
        });
        // Nothing to show yet: the list (and the screen words in it) can still arrive.
        assert_eq!(preview.apply("", " "), (String::new(), " ".to_string()));
        assert_eq!(reads.load(Ordering::SeqCst), 0);
        preview.apply("zyphrex", "");
        preview.apply("zyphrex said", "hi");
        assert_eq!(reads.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn an_empty_list_shows_the_text_as_decoded() {
        let mut preview = PreviewCorrector::new(Vec::new);
        assert_eq!(
            preview.apply("i talked to zyphrex", "um"),
            ("i talked to zyphrex".to_string(), "um".to_string())
        );
    }

    #[test]
    fn a_settled_word_stays_while_only_the_tail_changes() {
        let mut preview = PreviewCorrector::new(|| list(&["Zyphrex"]));
        let (first, _) = preview.apply("we met zyphrex", "on mon");
        let (second, tentative) = preview.apply("we met zyphrex", "on monday");
        assert_eq!(first, second);
        assert_eq!(tentative, "on monday");
    }
}
