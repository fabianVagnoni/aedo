//! The per-dictation term list and its ticket (spec 5.2).
//!
//! When the dictation shortcut is pressed, [`begin`] creates a [`Ticket`] and keeps it as the
//! pending one. Every reader of that dictation gets the same handle: the live decoder, the final
//! transcription, the corrector and cleanup's second pass. [`take_ticket`] hands it to the stop
//! path; [`on_cancel`] drops it. Paths without a ticket (the CLI, history re-transcribe, file
//! jobs) use My words plus learned words only, never screen state.
//!
//! The term lists are computed where the app handle exists and passed down as plain slices.

use std::collections::HashSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use tauri::{AppHandle, Manager};

use super::correct::{Corrector, DEFAULT_PARAMS};
use super::terms::{fold, normalize_term};
use crate::settings::AppSettings;

/// Screen words from this dictation that make the list.
pub const MAX_SCREEN_TERMS: usize = 20;
/// Recently seen words that make the list.
pub const MAX_RECENT_TERMS: usize = 15;
/// The whole list, for the decoder and the corrector.
pub const MAX_ACTIVE_TERMS: usize = 100;

/// One dictation's vocabulary handle, shared by everything that reads it.
/// Lock order: `stop_terms` may be held while locking `screen`, never the reverse.
pub struct Ticket {
    /// Which dictation this is; a capture for an older generation is discarded.
    pub generation: u64,
    /// Words picked from the screen when the dictation began (filled by capture, S2). Read
    /// without blocking: an empty slot means no screen words yet.
    pub screen: Mutex<Option<Vec<String>>>,
    /// The list read at stop, so the corrector, cleanup's second pass and learning agree.
    pub stop_terms: Mutex<Option<Vec<String>>>,
}

pub type TicketRef = Arc<Ticket>;

impl Ticket {
    fn new(generation: u64) -> Self {
        Self {
            generation,
            screen: Mutex::new(None),
            stop_terms: Mutex::new(None),
        }
    }

    /// The stop list, computed by `compute` on the first call only.
    fn stop_terms_or(&self, compute: impl FnOnce() -> Vec<String>) -> Vec<String> {
        lock(&self.stop_terms).get_or_insert_with(compute).clone()
    }
}

/// App state for vocabulary: the pending ticket and the generation counter. Recently seen (S3)
/// and learned (S4) words join it later.
#[derive(Default)]
pub struct VocabularyState {
    pending: Mutex<Option<TicketRef>>,
    generation: AtomicU64,
}

impl VocabularyState {
    /// A new ticket, kept as pending in place of any older one.
    pub fn begin(&self) -> TicketRef {
        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        let ticket = Arc::new(Ticket::new(generation));
        let older = lock(&self.pending).replace(Arc::clone(&ticket));
        drop(older);
        ticket
    }

    /// The pending ticket, which the stop path then owns.
    pub fn take_ticket(&self) -> Option<TicketRef> {
        lock(&self.pending).take()
    }

    /// Drops the pending ticket.
    pub fn cancel(&self) {
        let pending = lock(&self.pending).take();
        drop(pending);
    }

    /// Recently seen words, newest first (S3).
    fn recent(&self) -> Vec<String> {
        Vec::new()
    }

    /// Learned words, most recently used first (S4).
    fn learned(&self) -> Vec<String> {
        Vec::new()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The dictation shortcut was pressed: creates its ticket and keeps it as pending, replacing
/// any older one.
pub fn begin(app: &AppHandle) -> TicketRef {
    match app.try_state::<VocabularyState>() {
        Some(state) => state.begin(),
        None => Arc::new(Ticket::new(0)),
    }
}

/// Takes the pending ticket of the dictation that just stopped.
pub fn take_ticket(app: &AppHandle) -> Option<TicketRef> {
    app.try_state::<VocabularyState>()
        .and_then(|state| state.take_ticket())
}

/// The dictation was cancelled: drops its pending ticket.
pub fn on_cancel(app: &AppHandle) {
    if let Some(state) = app.try_state::<VocabularyState>() {
        state.cancel();
    }
}

/// How a model takes the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelKind {
    /// Parakeet's phrase boost: gets the whole active list.
    PhraseBoost,
    /// Whisper and the other families that read the list as a prompt: My words only, so screen
    /// text never reaches a prompt a silent clip could answer with.
    Prompt,
}

/// The kind for a loaded model's architecture.
pub fn model_kind(arch: &str) -> ModelKind {
    match arch {
        "parakeet" => ModelKind::PhraseBoost,
        _ => ModelKind::Prompt,
    }
}

/// Where the active list comes from. `my_words` is in stored order: newest last.
pub struct Sources<'a> {
    pub screen: &'a [String],
    pub recent: &'a [String],
    pub my_words: &'a [String],
    pub learned: &'a [String],
}

/// The active list (spec 5.2): screen words (up to 20), recently seen (up to 15), My words
/// newest first, then learned words. Invalid terms are dropped, duplicates removed ignoring
/// case and accents (the first place wins), and the total capped at 100.
pub fn assemble(sources: &Sources) -> Vec<String> {
    let mut terms = Vec::new();
    let mut seen = HashSet::new();
    let mut take = |source: &mut dyn Iterator<Item = &String>, limit: usize| {
        let mut taken = 0;
        for raw in source {
            if taken == limit || terms.len() == MAX_ACTIVE_TERMS {
                return;
            }
            let Some(term) = normalize_term(raw) else {
                continue;
            };
            if seen.insert(fold(&term)) {
                terms.push(term);
                taken += 1;
            }
        }
    };
    take(&mut sources.screen.iter(), MAX_SCREEN_TERMS);
    take(&mut sources.recent.iter(), MAX_RECENT_TERMS);
    take(&mut sources.my_words.iter().rev(), usize::MAX);
    take(&mut sources.learned.iter(), usize::MAX);
    terms
}

/// My words alone: valid, newest first, at most 100. What prompt models get.
pub fn my_words_only(my_words: &[String]) -> Vec<String> {
    assemble(&Sources {
        screen: &[],
        recent: &[],
        my_words,
        learned: &[],
    })
}

/// The list for the decoder of a model of `kind`.
pub(crate) fn decoder_terms(
    app: &AppHandle,
    ticket: Option<&Ticket>,
    settings: &AppSettings,
    kind: ModelKind,
) -> Vec<String> {
    match kind {
        ModelKind::Prompt => my_words_only(&settings.custom_words),
        ModelKind::PhraseBoost => boost_terms(active_terms(app, ticket, settings)),
    }
}

/// The part of the active list the phrase boost gets. The corrector still gets all of it.
pub(crate) fn boost_terms(terms: Vec<String>) -> Vec<String> {
    terms.into_iter().filter(|term| boostable(term)).collect()
}

/// Term characters Parakeet's tokenizer has no piece for. The engine skips a term holding one
/// and logs it by name, which the privacy rule forbids, so such terms never reach it.
/// (`normalize_term` keeps them: the corrector spells "bench stt" as `bench_stt`.)
const DECODER_CANNOT_WRITE: &[char] = &['_'];

/// Terms with a digit stay out of the boost: it pulls nearby numbers onto them (the S1
/// benchmark had "RTX 5080" become a listed "RTX 5070"), and the corrector spells them anyway.
/// So do terms the decoder cannot write.
fn boostable(term: &str) -> bool {
    !term.chars().any(|c| c.is_ascii_digit()) && !term.contains(DECODER_CANNOT_WRITE)
}

/// The active list as of now. Without a ticket: My words plus learned words.
pub(crate) fn active_terms(
    app: &AppHandle,
    ticket: Option<&Ticket>,
    settings: &AppSettings,
) -> Vec<String> {
    let state = app.try_state::<VocabularyState>();
    terms_from(state.as_deref(), ticket, settings)
}

fn terms_from(
    state: Option<&VocabularyState>,
    ticket: Option<&Ticket>,
    settings: &AppSettings,
) -> Vec<String> {
    let screen = ticket
        .and_then(|ticket| lock(&ticket.screen).clone())
        .unwrap_or_default();
    let (recent, learned) = state
        .map(|state| (state.recent(), state.learned()))
        .unwrap_or_default();
    assemble(&Sources {
        screen: &screen,
        recent: &recent,
        my_words: &settings.custom_words,
        learned: &learned,
    })
}

/// The list the corrector uses for this dictation, read at stop. The first call fixes it in
/// the ticket, so the second pass and learning use the same list.
pub(crate) fn correction_terms_at_stop(
    app: &AppHandle,
    ticket: Option<&Ticket>,
    settings: &AppSettings,
) -> Vec<String> {
    match ticket {
        Some(ticket) => ticket.stop_terms_or(|| active_terms(app, Some(ticket), settings)),
        None => active_terms(app, None, settings),
    }
}

/// Corrects cleanup's output with the stop list, as the transcript was before it (spec 5.7).
/// Does nothing unless cleanup produced a text (`post_processed_text` is set) and a stop list
/// was fixed, so history and the paste never diverge. Fails open: a corrector panic leaves the
/// text as it was, and the dictation is still saved and pasted.
pub fn second_pass(
    ticket: &Ticket,
    final_text: &mut String,
    post_processed_text: &mut Option<String>,
) {
    let Some(cleaned) = post_processed_text else {
        return;
    };
    let Some(terms) = lock(&ticket.stop_terms).clone() else {
        return;
    };
    if terms.is_empty() {
        return;
    }
    let corrector = Corrector::new(&terms, DEFAULT_PARAMS);
    *final_text = fail_open(final_text, |text| corrector.apply(text));
    *cleaned = fail_open(cleaned, |text| corrector.apply(text));
}

/// `correct(text)`, or `text` unchanged if it panics. Logs counts only, never the text: a
/// panic message can quote it.
fn fail_open(text: &str, correct: impl FnOnce(&str) -> String) -> String {
    match catch_unwind(AssertUnwindSafe(|| correct(text))) {
        Ok(corrected) => corrected,
        Err(_) => {
            log::warn!(
                "Vocabulary second pass panicked on a {}-character text; keeping it as it was",
                text.chars().count()
            );
            text.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn numbered(prefix: &str, count: usize) -> Vec<String> {
        (1..=count).map(|i| format!("{prefix}{i:03}")).collect()
    }

    #[test]
    fn assemble_orders_dedups_and_caps() {
        // My words: newest first, one Zyphrex (the newest spelling), capped at 100.
        let mut mine = numbered("Term", 150);
        mine.extend(list(&["zyphrex", "Zyphrex"]));
        let terms = assemble(&Sources {
            screen: &[],
            recent: &[],
            my_words: &mine,
            learned: &[],
        });
        assert_eq!(terms.len(), MAX_ACTIVE_TERMS);
        assert_eq!(terms[0], "Zyphrex");
        assert_eq!(terms[1], "Term150");
        assert_eq!(terms[99], "Term052");
        assert_eq!(terms.iter().filter(|t| fold(t) == "zyphrex").count(), 1);

        // Screen and recent get their reserved places first.
        let screen = numbered("Screen", 25);
        let recent = numbered("Recent", 20);
        let terms = assemble(&Sources {
            screen: &screen,
            recent: &recent,
            my_words: &mine,
            learned: &list(&["Learnedword"]),
        });
        assert_eq!(terms.len(), MAX_ACTIVE_TERMS);
        assert_eq!(&terms[..20], &screen[..20]);
        assert_eq!(&terms[20..35], &recent[..15]);
        assert_eq!(terms[35], "Zyphrex");
        assert!(!terms.contains(&"Learnedword".to_string()));

        // A word on screen and in My words appears once, at the screen place, as the screen
        // spells it. Invalid terms are dropped.
        let terms = assemble(&Sources {
            screen: &list(&["Zyphrex", "<bad>"]),
            recent: &list(&["  "]),
            my_words: &list(&["Qwen", "zyphrex"]),
            learned: &list(&["Llama", "QWEN"]),
        });
        assert_eq!(terms, list(&["Zyphrex", "Qwen", "Llama"]));
    }

    #[test]
    fn prompt_models_get_my_words_only() {
        let settings = AppSettings {
            custom_words: list(&["Qwen", "bad\u{0}word", "Zyphrex"]),
            ..Default::default()
        };
        assert_eq!(
            my_words_only(&settings.custom_words),
            list(&["Zyphrex", "Qwen"])
        );
        assert_eq!(
            my_words_only(&numbered("Term", 150)).len(),
            MAX_ACTIVE_TERMS
        );

        // Screen words never reach a prompt model's list, but reach the active list.
        let state = VocabularyState::default();
        let ticket = state.begin();
        *lock(&ticket.screen) = Some(list(&["Screenword"]));
        let active = terms_from(Some(&state), Some(&ticket), &settings);
        assert_eq!(active, list(&["Screenword", "Zyphrex", "Qwen"]));
        assert!(!my_words_only(&settings.custom_words).contains(&"Screenword".to_string()));
        // Without a ticket: My words (plus learned) only.
        assert_eq!(
            terms_from(Some(&state), None, &settings),
            list(&["Zyphrex", "Qwen"])
        );
    }

    #[test]
    fn terms_with_digits_stay_out_of_the_boost() {
        let terms = list(&["Qwen3", "RTX 5070", "Zyphrex", "GPT-4o", "Núñez", "Llama"]);
        assert_eq!(boost_terms(terms), list(&["Zyphrex", "Núñez", "Llama"]));
        assert!(boost_terms(Vec::new()).is_empty());
    }

    #[test]
    fn terms_the_decoder_cannot_write_stay_out_of_the_boost() {
        let terms = list(&[
            "bench_stt",
            "serde_json",
            "useEffect",
            "Byrne-Donoghue",
            "O'Neill",
        ]);
        assert_eq!(
            boost_terms(terms),
            list(&["useEffect", "Byrne-Donoghue", "O'Neill"])
        );
        // They are still valid terms, for the corrector.
        assert_eq!(normalize_term("bench_stt").as_deref(), Some("bench_stt"));
    }

    /// Spec 7.6: at 200 terms the S1 benchmark still had a wrong insertion (the decoder boost
    /// turned "RTX 5080" into a listed "RTX 5070"), so the cap stays at 100. See
    /// docs/benchmarks/vocabulary.md before raising it.
    #[test]
    fn the_list_cap_is_the_benchmarked_one() {
        assert_eq!(MAX_ACTIVE_TERMS, 100);
    }

    #[test]
    fn model_kind_maps_arch() {
        assert_eq!(model_kind("parakeet"), ModelKind::PhraseBoost);
        assert_eq!(model_kind("whisper"), ModelKind::Prompt);
        assert_eq!(model_kind("qwen3_asr"), ModelKind::Prompt);
    }

    #[test]
    fn stop_terms_are_fixed_at_first_call() {
        let state = VocabularyState::default();
        let ticket = state.begin();
        let first = ticket.stop_terms_or(|| list(&["Qwen"]));
        let second = ticket.stop_terms_or(|| list(&["Llama"]));
        assert_eq!(first, list(&["Qwen"]));
        assert_eq!(second, list(&["Qwen"]));

        // The second pass corrects with the fixed list, in both texts.
        let mut final_text = "the QN model".to_string();
        let mut cleaned = Some("the QN model".to_string());
        second_pass(&ticket, &mut final_text, &mut cleaned);
        assert_eq!(final_text, "the Qwen model");
        assert_eq!(cleaned.as_deref(), Some("the Qwen model"));

        // No list fixed: the second pass leaves the text alone.
        let unfixed = state.begin();
        let mut text = "the QN model".to_string();
        let mut cleaned = Some("the QN model".to_string());
        second_pass(&unfixed, &mut text, &mut cleaned);
        assert_eq!(text, "the QN model");
        assert_eq!(cleaned.as_deref(), Some("the QN model"));
    }

    #[test]
    fn second_pass_runs_only_on_cleanup_output() {
        // Cleanup off or skipped: no cleaned text, so the paste stays the first-pass
        // transcript that history stores.
        let ticket = VocabularyState::default().begin();
        ticket.stop_terms_or(|| list(&["Qwen"]));
        let mut final_text = "the QN model".to_string();
        let mut cleaned = None;
        second_pass(&ticket, &mut final_text, &mut cleaned);
        assert_eq!(final_text, "the QN model");
        assert_eq!(cleaned, None);
    }

    #[test]
    fn a_panicking_correction_keeps_the_text() {
        let kept = fail_open("the QN model", |_| panic!("corrector bug"));
        assert_eq!(kept, "the QN model");
        assert_eq!(fail_open("the QN model", str::to_uppercase), "THE QN MODEL");
    }

    #[test]
    fn a_newer_begin_replaces_pending_and_cancel_drops_it() {
        let state = VocabularyState::default();
        let first = state.begin();
        let second = state.begin();
        assert!(second.generation > first.generation);
        let taken = state.take_ticket().expect("pending ticket");
        assert!(Arc::ptr_eq(&taken, &second));
        assert!(state.take_ticket().is_none());

        let _third = state.begin();
        state.cancel();
        assert!(state.take_ticket().is_none());
    }
}
