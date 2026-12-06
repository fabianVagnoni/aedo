//! The per-dictation term list and its ticket (spec 5.2).
//!
//! When the dictation shortcut is pressed, [`begin`] creates a [`Ticket`] and keeps it as the
//! pending one. Every reader of that dictation gets the same handle: the live decoder, the final
//! transcription, the corrector and cleanup's second pass. [`take_ticket`] hands it to the stop
//! path; [`on_cancel`] drops it. Paths without a ticket (the CLI, history re-transcribe, file
//! jobs) use My words plus learned words only, never screen state.
//!
//! The term lists are computed where the app handle exists and passed down as plain slices.

use std::collections::{HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError, Weak};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};

use super::correct::{Corrector, DEFAULT_PARAMS};
use super::extract::{extract, Captured};
use super::memory::Memory;
use super::terms::{fold, normalize_term};
use crate::settings::AppSettings;

/// Screen words from this dictation that make the list.
pub const MAX_SCREEN_TERMS: usize = 20;
/// Recently seen words that make the list.
pub const MAX_RECENT_TERMS: usize = 15;
/// The whole list, for the decoder and the corrector.
pub const MAX_ACTIVE_TERMS: usize = 100;
/// A screen capture that finishes later than this after the press is dropped (spec 5.3).
pub const SCREEN_CAPTURE_LIMIT: Duration = Duration::from_millis(150);

/// One dictation's vocabulary handle, shared by everything that reads it.
/// Lock order: `stop_terms` may be held while locking `screen`, never the reverse.
pub struct Ticket {
    /// Which dictation this is; a capture for an older generation is discarded.
    pub generation: u64,
    /// When the shortcut was pressed; screen words that come later than
    /// [`SCREEN_CAPTURE_LIMIT`] after it are dropped.
    pub pressed_at: Instant,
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
            pressed_at: Instant::now(),
            screen: Mutex::new(None),
            stop_terms: Mutex::new(None),
        }
    }

    /// The stop list, computed by `compute` on the first call only.
    fn stop_terms_or(&self, compute: impl FnOnce() -> Vec<String>) -> Vec<String> {
        lock(&self.stop_terms).get_or_insert_with(compute).clone()
    }
}

/// App state for vocabulary: the pending ticket, the generation counter and what was seen and
/// pasted lately (S3). Learned (S4) words join it later.
///
/// Lock order: `slots` may be held while locking a ticket's `screen`, and `stop_terms` while
/// locking `screen`, never the reverse. `memory` is a leaf: it is held for one call of its own,
/// never while taking `slots`, `screen` or `stop_terms`, and never across a capture, a UI
/// Automation call or `extract` (a reader clones what it needs and lets go).
#[derive(Default)]
pub struct VocabularyState {
    /// Shared with screen captures still running, which check it before filling a ticket.
    slots: Arc<Mutex<Slots>>,
    /// Recently seen words and recent pastes. Shared with captures, which read the pastes.
    memory: Arc<Mutex<Memory>>,
    generation: AtomicU64,
}

#[derive(Default)]
struct Slots {
    /// The dictation that is recording.
    pending: Option<TicketRef>,
    /// The generation the stop path took last, until a cancel.
    taken: Option<u64>,
}

/// Which ticket generations a screen capture may still fill: the pending one and the one the
/// stop path took. A cancel clears both.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CaptureTargets {
    pub pending: Option<u64>,
    pub taken: Option<u64>,
}

impl Slots {
    fn targets(&self) -> CaptureTargets {
        CaptureTargets {
            pending: self.pending.as_ref().map(|ticket| ticket.generation),
            taken: self.taken,
        }
    }
}

/// Whether screen words captured for the ticket of `generation`, pressed at `pressed_at`, may
/// fill it `now`: no later than [`SCREEN_CAPTURE_LIMIT`] after the press, and only while the
/// ticket is pending or taken by the stop path. A cancelled or replaced ticket gets nothing.
pub fn accept_capture(
    pressed_at: Instant,
    now: Instant,
    generation: u64,
    targets: CaptureTargets,
) -> bool {
    now.saturating_duration_since(pressed_at) <= SCREEN_CAPTURE_LIMIT
        && (targets.pending == Some(generation) || targets.taken == Some(generation))
}

impl VocabularyState {
    /// A new ticket, kept as pending in place of any older one.
    pub fn begin(&self) -> TicketRef {
        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        let ticket = Arc::new(Ticket::new(generation));
        let older = lock(&self.slots).pending.replace(Arc::clone(&ticket));
        drop(older);
        ticket
    }

    /// [`begin`](Self::begin), then a screen capture for the new ticket when `screen_words` is
    /// on. Never waits for the capture.
    pub fn begin_capturing(&self, screen_words: bool) -> TicketRef {
        self.begin_with(screen_words, super::capture::start_capture)
    }

    /// [`begin_capturing`](Self::begin_capturing) with the capture starter given, so tests can
    /// watch whether one starts. `start` gets the callback that fills the new ticket.
    fn begin_with(
        &self,
        screen_words: bool,
        start: impl FnOnce(Box<dyn FnOnce(Option<Captured>) + Send>),
    ) -> TicketRef {
        let ticket = self.begin();
        if screen_words {
            let slots = Arc::clone(&self.slots);
            let memory = Arc::clone(&self.memory);
            let target = Arc::downgrade(&ticket);
            start(Box::new(move |captured| {
                on_captured(&slots, &memory, &target, captured)
            }));
        }
        ticket
    }

    /// The pending ticket, which the stop path then owns.
    pub fn take_ticket(&self) -> Option<TicketRef> {
        let mut slots = lock(&self.slots);
        let ticket = slots.pending.take();
        if let Some(ticket) = &ticket {
            slots.taken = Some(ticket.generation);
        }
        ticket
    }

    /// Drops the pending ticket. A screen capture still running fills nothing afterwards.
    pub fn cancel(&self) {
        let pending = {
            let mut slots = lock(&self.slots);
            slots.taken = None;
            slots.pending.take()
        };
        drop(pending);
    }

    /// Recently seen words, newest first, as of now (S3).
    fn recent(&self) -> Vec<String> {
        self.recent_at(Instant::now())
    }

    /// [`recent`](Self::recent) with the clock given, for tests.
    pub(super) fn recent_at(&self, now: Instant) -> Vec<String> {
        lock(&self.memory).recent(now)
    }

    /// The texts this app typed lately, newest first. A brief lock and a clone.
    #[cfg(test)]
    pub(super) fn recent_pastes(&self) -> Vec<String> {
        lock(&self.memory).recent_pastes()
    }

    /// A dictation was typed at `now`: remembers its screen words and its text. The screen words
    /// are read with a blocking lock held for one clone, and let go before the memory is taken.
    pub(super) fn on_typed_at(&self, ticket: Option<&Ticket>, text: &str, now: Instant) {
        let screen = ticket.map(screen_words_waiting).unwrap_or_default();
        let mut memory = lock(&self.memory);
        memory.note_seen(&screen, now);
        memory.note_pasted(text);
    }

    /// Forgets recently seen words and recent pastes.
    pub(super) fn clear_memory(&self) {
        lock(&self.memory).clear();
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

/// Picks the screen words of a finished capture and fills the ticket with them, if it may
/// still take them ([`accept_capture`]). Runs on the capture worker. Logs counts and times only.
fn on_captured(
    slots: &Mutex<Slots>,
    memory: &Mutex<Memory>,
    target: &Weak<Ticket>,
    captured: Option<Captured>,
) {
    let Some(captured) = captured else {
        return;
    };
    let Some(ticket) = target.upgrade() else {
        return;
    };
    // Cloned under a brief lock, so the memory is free while `extract` runs.
    let pastes = lock(memory).recent_pastes();
    let terms = extract(
        &captured,
        // The app's own output isn't taken for screen words.
        &pastes,
        // S4: the words the person blocked.
        &|_| false,
    );
    let slots = lock(slots);
    let now = Instant::now();
    let after = now.saturating_duration_since(ticket.pressed_at).as_millis();
    if accept_capture(ticket.pressed_at, now, ticket.generation, slots.targets()) {
        log::debug!(
            "[vocabulary] {} screen words, {after} ms after the press",
            terms.len()
        );
        *lock(&ticket.screen) = Some(terms);
    } else {
        log::debug!("[vocabulary] screen words dropped: {after} ms after the press, or cancelled");
    }
}

/// The dictation shortcut was pressed: creates its ticket and keeps it as pending, replacing
/// any older one. With `screen_words` on, it also starts reading the window being dictated
/// into, without waiting for it.
pub fn begin(app: &AppHandle, screen_words: bool) -> TicketRef {
    match app.try_state::<VocabularyState>() {
        Some(state) => state.begin_capturing(screen_words),
        None => Arc::new(Ticket::new(0)),
    }
}

/// Takes the pending ticket of the dictation that just stopped.
pub fn take_ticket(app: &AppHandle) -> Option<TicketRef> {
    app.try_state::<VocabularyState>()
        .and_then(|state| state.take_ticket())
}

/// A dictation was typed, after every cancel check and a successful paste: remembers its screen
/// words (for 4 hours) and its text (so it is never taken for screen words). Does nothing while
/// "Use words on screen" is off, so nothing builds up that the switch would then have to clear.
pub fn on_dictation_typed(app: &AppHandle, ticket: Option<&Ticket>, text: &str) {
    if !crate::settings::get_settings(app).screen_words_enabled {
        return;
    }
    if let Some(state) = app.try_state::<VocabularyState>() {
        state.on_typed_at(ticket, text, Instant::now());
    }
}

/// Turns off what the switch learned: forgets recently seen words and recent pastes.
pub fn clear_memory(app: &AppHandle) {
    if let Some(state) = app.try_state::<VocabularyState>() {
        state.clear_memory();
    }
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
/// case and accents (the first place wins, spelled as My words spell it if they hold the term:
/// the user's choice beats the spelling any other source shows), and the total capped at 100.
pub fn assemble(sources: &Sources) -> Vec<String> {
    let mut terms = Vec::new();
    let mut seen = HashSet::new();
    // My words' spelling of each term, the newest one when they hold it twice.
    let mut mine = HashMap::new();
    for term in sources
        .my_words
        .iter()
        .rev()
        .filter_map(|raw| normalize_term(raw))
    {
        mine.entry(fold(&term)).or_insert(term);
    }
    let mut take = |source: &mut dyn Iterator<Item = &String>, limit: usize| {
        let mut taken = 0;
        for raw in source {
            if taken == limit || terms.len() == MAX_ACTIVE_TERMS {
                return;
            }
            let Some(term) = normalize_term(raw) else {
                continue;
            };
            let key = fold(&term);
            if seen.insert(key.clone()) {
                terms.push(mine.get(&key).cloned().unwrap_or(term));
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
    let state = app.try_state::<VocabularyState>();
    decoder_terms_from(state.as_deref(), ticket, settings, kind)
}

pub(super) fn decoder_terms_from(
    state: Option<&VocabularyState>,
    ticket: Option<&Ticket>,
    settings: &AppSettings,
    kind: ModelKind,
) -> Vec<String> {
    match kind {
        ModelKind::Prompt => my_words_only(&settings.custom_words),
        ModelKind::PhraseBoost => boost_terms(terms_from(state, ticket, settings)),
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

/// The ticket's screen words, read without waiting: a fill in progress (the capture worker holds
/// the lock only to store them) reads as no screen words yet.
fn screen_words(ticket: &Ticket) -> Vec<String> {
    let slot = match ticket.screen.try_lock() {
        Ok(slot) => slot,
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => return Vec::new(),
    };
    slot.clone().unwrap_or_default()
}

/// The ticket's screen words, waiting for a fill in progress. Only the stop path uses it: it
/// fixes the list for the whole dictation, so it must not miss words that are being stored. The
/// lock is held for one clone, and the writer (`on_captured`) holds it for one store, never
/// while taking `stop_terms`, so this cannot deadlock.
fn screen_words_waiting(ticket: &Ticket) -> Vec<String> {
    lock(&ticket.screen).clone().unwrap_or_default()
}

fn terms_from(
    state: Option<&VocabularyState>,
    ticket: Option<&Ticket>,
    settings: &AppSettings,
) -> Vec<String> {
    let screen = ticket.map(screen_words).unwrap_or_default();
    terms_with_screen(state, screen, settings)
}

fn terms_with_screen(
    state: Option<&VocabularyState>,
    screen: Vec<String>,
    settings: &AppSettings,
) -> Vec<String> {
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
    let state = app.try_state::<VocabularyState>();
    correction_terms_from(state.as_deref(), ticket, settings)
}

pub(super) fn correction_terms_from(
    state: Option<&VocabularyState>,
    ticket: Option<&Ticket>,
    settings: &AppSettings,
) -> Vec<String> {
    match ticket {
        // The stop list is fixed for the whole dictation, so it waits for a fill in progress.
        Some(ticket) => ticket
            .stop_terms_or(|| terms_with_screen(state, screen_words_waiting(ticket), settings)),
        None => terms_from(state, None, settings),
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

        // A word on screen and in My words appears once, at the screen place, spelled as My
        // words spell it (the user's choice wins). Invalid terms are dropped.
        let terms = assemble(&Sources {
            screen: &list(&["Zyphrex", "<bad>"]),
            recent: &list(&["  "]),
            my_words: &list(&["Qwen", "zyphrex"]),
            learned: &list(&["Llama", "QWEN"]),
        });
        assert_eq!(terms, list(&["zyphrex", "Qwen", "Llama"]));
    }

    #[test]
    fn my_words_spelling_wins_over_the_screens() {
        // The newest My-words spelling of a term the screen also shows.
        let terms = assemble(&Sources {
            screen: &list(&["ZYPHREX", "Okonkwo"]),
            recent: &[],
            my_words: &list(&["Zyphrex", "zyphrex", "Núñez"]),
            learned: &[],
        });
        assert_eq!(terms, list(&["zyphrex", "Okonkwo", "Núñez"]));
        // Folded the same: accents and case.
        let terms = assemble(&Sources {
            screen: &list(&["nunez"]),
            recent: &[],
            my_words: &list(&["Núñez"]),
            learned: &[],
        });
        assert_eq!(terms, list(&["Núñez"]));
        // A screen word that is not in My words keeps its own spelling.
        let terms = assemble(&Sources {
            screen: &list(&["ZYPHREX"]),
            recent: &[],
            my_words: &list(&["Qwen"]),
            learned: &[],
        });
        assert_eq!(terms, list(&["ZYPHREX", "Qwen"]));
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

    /// Spec 7.6: at 200 terms the S1 record (holdout2) still had 5 wrong insertions, as many as
    /// at 100, so the cap stays at 100. See docs/benchmarks/vocabulary.md before raising it.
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

    fn targets(state: &VocabularyState) -> CaptureTargets {
        lock(&state.slots).targets()
    }

    #[test]
    fn a_capture_fills_only_a_live_ticket_in_time() {
        let pressed = Instant::now();
        let soon = pressed + Duration::from_millis(40);
        let state = VocabularyState::default();

        // Pending, in time: accepted. At exactly 150 ms still; later: dropped.
        let ticket = state.begin();
        assert!(accept_capture(
            pressed,
            soon,
            ticket.generation,
            targets(&state)
        ));
        let limit = pressed + SCREEN_CAPTURE_LIMIT;
        assert!(accept_capture(
            pressed,
            limit,
            ticket.generation,
            targets(&state)
        ));
        let late = limit + Duration::from_millis(1);
        assert!(!accept_capture(
            pressed,
            late,
            ticket.generation,
            targets(&state)
        ));

        // Taken by the stop path, in time: accepted; late: dropped.
        let taken = state.take_ticket().expect("pending ticket");
        assert!(accept_capture(
            pressed,
            soon,
            taken.generation,
            targets(&state)
        ));
        assert!(!accept_capture(
            pressed,
            late,
            taken.generation,
            targets(&state)
        ));

        // After a cancel: dropped, pending or taken.
        state.cancel();
        assert!(!accept_capture(
            pressed,
            soon,
            taken.generation,
            targets(&state)
        ));
        let cancelled = state.begin();
        state.cancel();
        assert!(!accept_capture(
            pressed,
            soon,
            cancelled.generation,
            targets(&state)
        ));

        // An older generation, replaced by a newer press: dropped; the newer one is accepted.
        let older = state.begin();
        let newer = state.begin();
        assert!(!accept_capture(
            pressed,
            soon,
            older.generation,
            targets(&state)
        ));
        assert!(accept_capture(
            pressed,
            soon,
            newer.generation,
            targets(&state)
        ));
    }

    #[test]
    fn a_finished_capture_fills_the_ticket_unless_cancelled() {
        let captured = Captured {
            parts: vec![(
                super::super::extract::Source::Field,
                "Call Okonkwo about Zyphrex.".to_string(),
            )],
        };
        let state = VocabularyState::default();
        let ticket = state.begin();
        on_captured(
            &state.slots,
            &state.memory,
            &Arc::downgrade(&ticket),
            Some(captured.clone()),
        );
        let screen = lock(&ticket.screen).clone().expect("screen words");
        assert!(screen.contains(&"Okonkwo".to_string()), "{screen:?}");

        let cancelled = state.begin();
        state.cancel();
        on_captured(
            &state.slots,
            &state.memory,
            &Arc::downgrade(&cancelled),
            Some(captured),
        );
        assert!(lock(&cancelled.screen).is_none());

        // No capture, or a dropped ticket: nothing happens.
        let empty = state.begin();
        on_captured(&state.slots, &state.memory, &Arc::downgrade(&empty), None);
        assert!(lock(&empty.screen).is_none());
    }

    fn captured_text(text: &str) -> Captured {
        Captured {
            parts: vec![(super::super::extract::Source::Field, text.to_string())],
        }
    }

    #[test]
    fn screen_words_lead_and_are_capped_at_20() {
        let settings = AppSettings {
            custom_words: numbered("Mine", 120),
            ..Default::default()
        };
        let state = VocabularyState::default();
        let ticket = state.begin();
        let screen = numbered("Screen", 30);
        *lock(&ticket.screen) = Some(screen.clone());
        let terms = terms_from(Some(&state), Some(&ticket), &settings);
        // The first 20 screen words lead, in the order they came; the 10 after are cut.
        assert_eq!(&terms[..MAX_SCREEN_TERMS], &screen[..MAX_SCREEN_TERMS]);
        assert!(!terms.contains(&"Screen021".to_string()));
        // My words follow, newest first, and the whole list stays at 100.
        assert_eq!(terms[MAX_SCREEN_TERMS], "Mine120");
        assert_eq!(terms.len(), MAX_ACTIVE_TERMS);
        // Fewer words than the cap: all of them.
        *lock(&ticket.screen) = Some(numbered("Few", 3));
        let terms = terms_from(Some(&state), Some(&ticket), &settings);
        assert_eq!(&terms[..3], &numbered("Few", 3)[..]);
        assert_eq!(terms[3], "Mine120");
    }

    #[test]
    fn reading_the_screen_words_never_blocks() {
        let settings = AppSettings {
            custom_words: list(&["Qwen"]),
            ..Default::default()
        };
        let state = VocabularyState::default();
        let ticket = state.begin();
        *lock(&ticket.screen) = Some(list(&["Screenword"]));
        {
            // A fill in progress: the read returns at once, without the screen words.
            let _filling = lock(&ticket.screen);
            assert_eq!(
                terms_from(Some(&state), Some(&ticket), &settings),
                list(&["Qwen"])
            );
        }
        assert_eq!(
            terms_from(Some(&state), Some(&ticket), &settings),
            list(&["Screenword", "Qwen"])
        );
    }

    #[test]
    fn the_stop_list_waits_for_the_screen_words() {
        let settings = AppSettings {
            custom_words: list(&["Qwen"]),
            ..Default::default()
        };
        let state = VocabularyState::default();
        let ticket = state.begin();
        // A fill in progress on another thread when the stop list is read: it waits for the
        // store and includes the words, and the list it fixes keeps them.
        let (locked_tx, locked_rx) = std::sync::mpsc::channel();
        let filler = {
            let ticket = Arc::clone(&ticket);
            std::thread::spawn(move || {
                let mut slot = lock(&ticket.screen);
                locked_tx.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(50));
                *slot = Some(list(&["Screenword"]));
            })
        };
        locked_rx.recv().unwrap();
        let started = Instant::now();
        let at_stop = correction_terms_from(Some(&state), Some(&ticket), &settings);
        assert!(started.elapsed() >= Duration::from_millis(30), "it waited");
        assert_eq!(at_stop, list(&["Screenword", "Qwen"]));
        filler.join().unwrap();
        assert_eq!(
            correction_terms_from(Some(&state), Some(&ticket), &settings),
            at_stop
        );
    }

    #[test]
    fn a_cancelled_or_replaced_ticket_never_gets_late_screen_words() {
        let captured = captured_text("Call Okonkwo about Zyphrex.");
        let state = VocabularyState::default();

        // Replaced by a newer press: a late fill for the old generation is refused. The old
        // ticket's slot staying empty is the real check; the callback only knows the old
        // ticket, so the new one's slot is empty by construction.
        let old = state.begin();
        let new = state.begin();
        on_captured(
            &state.slots,
            &state.memory,
            &Arc::downgrade(&old),
            Some(captured.clone()),
        );
        assert!(lock(&old.screen).is_none());
        assert!(lock(&new.screen).is_none());

        // Cancelled: nothing, whether the ticket was pending or taken by the stop path.
        state.cancel();
        on_captured(
            &state.slots,
            &state.memory,
            &Arc::downgrade(&new),
            Some(captured.clone()),
        );
        assert!(lock(&new.screen).is_none());
        state.begin();
        let taken = state.take_ticket().expect("pending ticket");
        state.cancel();
        on_captured(
            &state.slots,
            &state.memory,
            &Arc::downgrade(&taken),
            Some(captured.clone()),
        );
        assert!(lock(&taken.screen).is_none());

        // The live ticket of the newest press still gets its own words.
        let live = state.begin();
        on_captured(
            &state.slots,
            &state.memory,
            &Arc::downgrade(&live),
            Some(captured),
        );
        assert!(lock(&live.screen).is_some());
        assert!(lock(&new.screen).is_none());
    }

    #[test]
    fn switch_off_means_no_capture() {
        let state = VocabularyState::default();
        let mut starts = 0;
        let off = state.begin_with(false, |_| starts += 1);
        assert_eq!(starts, 0);
        assert!(lock(&off.screen).is_none());

        // On: one capture, whose result fills this press's ticket and no other.
        let mut done = None;
        let on = state.begin_with(true, |on_done| done = Some(on_done));
        let on_done = done.expect("a capture started");
        on_done(Some(captured_text("Call Okonkwo about Zyphrex.")));
        assert!(lock(&on.screen).is_some());
        assert!(lock(&off.screen).is_none());

        // The switch off for the next press: nothing started, nothing filled.
        let mut starts = 0;
        let next = state.begin_with(false, |_| starts += 1);
        assert_eq!(starts, 0);
        assert!(lock(&next.screen).is_none());
    }

    /// A ticket whose screen words are `words`, without a state (the screen slot is public).
    fn ticket_showing(state: &VocabularyState, words: &[&str]) -> TicketRef {
        let ticket = state.begin();
        *lock(&ticket.screen) = Some(list(words));
        ticket
    }

    #[test]
    fn t_then_t_plus_1() {
        // Page p shows Zyphrex; the dictation there is typed.
        let settings = AppSettings::default();
        let state = VocabularyState::default();
        ticket_showing(&state, &["Zyphrex"]);
        let at_p = state.take_ticket().expect("pending");
        state.on_typed_at(Some(&at_p), "Call Zyphrex today", Instant::now());

        // Page k shows nothing, but the name is still on the list, in the corrector's too.
        let at_k = state.begin();
        assert!(lock(&at_k.screen).is_none());
        assert_eq!(
            terms_from(Some(&state), Some(&at_k), &settings),
            list(&["Zyphrex"])
        );
        assert_eq!(
            correction_terms_from(Some(&state), Some(&at_k), &settings),
            list(&["Zyphrex"])
        );
        // A prompt model still gets My words only.
        assert!(
            decoder_terms_from(Some(&state), Some(&at_k), &settings, ModelKind::Prompt).is_empty()
        );

        // 4 hours later it is gone (the clock is injected).
        let later = Instant::now() + Duration::from_secs(4 * 3600 + 1);
        assert!(state.recent_at(later).is_empty());

        // Screen words still lead, and a word on both is listed once.
        *lock(&at_k.screen) = Some(list(&["Okonkwo", "zyphrex"]));
        assert_eq!(
            terms_from(Some(&state), Some(&at_k), &settings),
            list(&["Okonkwo", "zyphrex"])
        );
    }

    #[test]
    fn cancel_adds_nothing_to_recent() {
        let state = VocabularyState::default();
        let _ticket = ticket_showing(&state, &["Zyphrex"]);
        // Cancelled at any point: no typed hook runs, so nothing is remembered.
        state.cancel();
        assert!(state.recent_at(Instant::now()).is_empty());
        assert!(state.recent_pastes().is_empty());
        ticket_showing(&state, &["Zyphrex"]);
        let taken = state.take_ticket().expect("pending ticket");
        state.cancel();
        drop(taken);
        assert!(state.recent_at(Instant::now()).is_empty());
        assert!(state.recent_pastes().is_empty());
    }

    #[test]
    fn typing_remembers_the_screen_words_and_the_paste() {
        let state = VocabularyState::default();
        let ticket = ticket_showing(&state, &["Zyphrex", "Okonkwo"]);
        let now = Instant::now();
        state.on_typed_at(Some(&ticket), "Call Zyphrex", now);
        assert_eq!(state.recent_at(now), list(&["Zyphrex", "Okonkwo"]));
        assert_eq!(state.recent_pastes(), list(&["Call Zyphrex"]));
        // No ticket (or no screen words yet): the paste is remembered, the words are not.
        state.on_typed_at(None, "Second text", now);
        assert_eq!(state.recent_at(now), list(&["Zyphrex", "Okonkwo"]));
        assert_eq!(
            state.recent_pastes(),
            list(&["Second text", "Call Zyphrex"])
        );
        // A fill in progress does not lose the words: the typed hook waits for the store.
        let filling = state.begin();
        let writer = {
            let filling = Arc::clone(&filling);
            let (locked_tx, locked_rx) = std::sync::mpsc::channel();
            let handle = std::thread::spawn(move || {
                let mut slot = lock(&filling.screen);
                locked_tx.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(50));
                *slot = Some(list(&["Late"]));
            });
            locked_rx.recv().unwrap();
            handle
        };
        state.on_typed_at(Some(&filling), "Third", now);
        writer.join().unwrap();
        assert_eq!(state.recent_at(now)[0], "Late");
    }

    #[test]
    fn clearing_forgets_words_and_pastes() {
        let state = VocabularyState::default();
        let ticket = ticket_showing(&state, &["Zyphrex"]);
        let now = Instant::now();
        state.on_typed_at(Some(&ticket), "Call Zyphrex", now);
        state.clear_memory();
        assert!(state.recent_at(now).is_empty());
        assert!(state.recent_pastes().is_empty());
        let settings = AppSettings::default();
        let next = state.begin();
        assert!(terms_from(Some(&state), Some(&next), &settings).is_empty());
    }

    #[test]
    fn the_apps_own_pastes_never_become_screen_words() {
        // The app typed "Cifrex" (a misrecognition); a page now shows it once. It is the app's own
        // output coming back, so it is not a screen word. A name the app never typed still is.
        let state = VocabularyState::default();
        state.on_typed_at(None, "the Cifrex project", Instant::now());
        let ticket = state.begin();
        on_captured(
            &state.slots,
            &state.memory,
            &Arc::downgrade(&ticket),
            Some(captured_text("Call Okonkwo about the Cifrex project.")),
        );
        let screen = lock(&ticket.screen).clone().expect("screen words");
        assert!(screen.contains(&"Okonkwo".to_string()), "{screen:?}");
        assert!(!screen.contains(&"Cifrex".to_string()), "{screen:?}");
    }

    #[test]
    fn screen_words_reach_boost_models_only() {
        let settings = AppSettings {
            custom_words: list(&["Qwen"]),
            ..Default::default()
        };
        let state = VocabularyState::default();
        let ticket = state.begin();
        *lock(&ticket.screen) = Some(list(&["Okonkwo", "serde_json", "Qwen3"]));

        // A prompt model gets My words only.
        let prompt = decoder_terms_from(Some(&state), Some(&ticket), &settings, ModelKind::Prompt);
        assert_eq!(prompt, list(&["Qwen"]));

        // A boost model gets the screen words first, less what its tokenizer or the boost's
        // number pull rule keeps out.
        let boost = decoder_terms_from(
            Some(&state),
            Some(&ticket),
            &settings,
            ModelKind::PhraseBoost,
        );
        assert_eq!(boost, list(&["Okonkwo", "Qwen"]));

        // The corrector gets all of them, and the list is fixed at the first call.
        let at_stop = correction_terms_from(Some(&state), Some(&ticket), &settings);
        assert_eq!(at_stop, list(&["Okonkwo", "serde_json", "Qwen3", "Qwen"]));
        *lock(&ticket.screen) = Some(list(&["Late"]));
        assert_eq!(
            correction_terms_from(Some(&state), Some(&ticket), &settings),
            at_stop
        );

        // Without a ticket, no path sees screen words.
        assert_eq!(
            decoder_terms_from(Some(&state), None, &settings, ModelKind::PhraseBoost),
            list(&["Qwen"])
        );
        assert_eq!(
            correction_terms_from(Some(&state), None, &settings),
            list(&["Qwen"])
        );
    }
}
