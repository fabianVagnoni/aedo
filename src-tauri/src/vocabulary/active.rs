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
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, TryLockError, Weak};
use std::time::{Duration, Instant, SystemTime};

use tauri::{AppHandle, Manager};

use super::alias;
use super::correct::{Corrector, Rule, DEFAULT_PARAMS};
use super::edits;
use super::extract::{extract, Captured, Source};
use super::learn::{self, Learner};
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
/// A capture in time with fewer screen words than this, from a window it cleared, is followed
/// by OCR of that window (issue #5).
pub const OCR_BELOW_TERMS: usize = 5;

/// One dictation's vocabulary handle, shared by everything that reads it.
/// Lock order: `stop_terms` and `screen` are each held for one read or one store, never while
/// taking another lock. `phonetic` is a leaf: held for one insert or one clone, never while
/// taking another lock.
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
    /// Which window the screen words came from, as capture's key (a hash of the window's handle
    /// and executable), set with them. Learning counts a word's sightings per window (S4).
    /// Memory only, never logged. Unset: no capture filled this ticket.
    pub window: OnceLock<u64>,
    /// The terms the corrector's phonetic rule wrote in this dictation, in either pass, folded.
    /// A phonetic fix is not evidence that the person said the term, so learning gives these no
    /// sighting from this dictation (spec 5.6).
    pub phonetic: Mutex<HashSet<String>>,
}

pub type TicketRef = Arc<Ticket>;

impl Ticket {
    fn new(generation: u64) -> Self {
        Self {
            generation,
            pressed_at: Instant::now(),
            screen: Mutex::new(None),
            stop_terms: Mutex::new(None),
            window: OnceLock::new(),
            phonetic: Mutex::new(HashSet::new()),
        }
    }

    /// Notes the terms `corrector`'s phonetic rule writes into `text`. A possessive the
    /// corrector put back after a term is noted both with and without it.
    fn note_phonetic(&self, corrector: &Corrector, text: &str) {
        let mut written = Vec::new();
        for (_, term, rule) in corrector.replacements_by_rule(text) {
            if rule != Rule::Phonetic {
                continue;
            }
            let key = fold(&term);
            if let Some(bare) = key.strip_suffix("'s").or_else(|| key.strip_suffix("’s")) {
                written.push(bare.to_string());
            }
            written.push(key);
        }
        if !written.is_empty() {
            lock(&self.phonetic).extend(written);
        }
    }

    /// The terms the phonetic rule wrote so far, cloned under a brief lock.
    fn phonetic_terms(&self) -> HashSet<String> {
        lock(&self.phonetic).clone()
    }

    /// The stop list, computed by `compute` until one is fixed. `compute` runs without the
    /// `stop_terms` lock, since it takes the memory and learn locks (and learn may be writing
    /// the file). When two callers race, the first to store its list wins and both get it.
    fn stop_terms_or(&self, compute: impl FnOnce() -> Vec<String>) -> Vec<String> {
        if let Some(terms) = lock(&self.stop_terms).as_ref() {
            return terms.clone();
        }
        let computed = compute();
        lock(&self.stop_terms).get_or_insert(computed).clone()
    }
}

/// App state for vocabulary: the pending ticket, the generation counter, what was seen and
/// pasted lately (S3), and the learned and blocked words (S4).
///
/// Lock order: `slots` may be held while locking a ticket's `screen`, never the reverse. A
/// ticket's `screen` and `stop_terms` are held for one read or one store each, never while
/// taking another lock: the stop list is computed first and stored after. `memory` and `learn`
/// are leaves: each is held for one call of its own, never while taking any other of these locks
/// (`slots`, `screen`, `stop_terms`, `memory`, `learn`), and neither is taken while one of the
/// others is held. Neither is held across a capture, a UI Automation call or `extract` (a reader
/// clones what it needs and lets go). A path that needs both takes one, lets go, then takes the
/// other. The file write of `vocabulary.json` happens under `learn`, so a remove and a learn
/// can't lose each other's change.
#[derive(Default)]
pub struct VocabularyState {
    /// Shared with screen captures still running, which check it before filling a ticket.
    slots: Arc<Mutex<Slots>>,
    /// Recently seen words and recent pastes. Shared with captures, which read the pastes.
    memory: Arc<Mutex<Memory>>,
    /// Learned and blocked words, the sightings that lead to learning, and their file (S4).
    /// Shared with captures, which clone the block list.
    learn: Arc<Mutex<Learner>>,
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
        && still_targeted(generation, targets)
}

/// Whether the ticket of `generation` is still pending or taken by the stop path: neither
/// cancelled nor replaced.
fn still_targeted(generation: u64, targets: CaptureTargets) -> bool {
    targets.pending == Some(generation) || targets.taken == Some(generation)
}

impl VocabularyState {
    /// A state whose learned and blocked words live in `dir/vocabulary.json`.
    pub fn with_data_dir(dir: &Path) -> Self {
        let state = Self::default();
        state.use_data_dir(dir);
        state
    }

    /// Loads the learned and blocked words from `dir/vocabulary.json`, where they are kept from
    /// now on. Called once at startup; until then they live in memory only.
    pub fn use_data_dir(&self, dir: &Path) {
        let learner = Learner::open(dir);
        *lock(&self.learn) = learner;
    }

    /// The learn lock. A leaf: see the lock order above.
    pub(super) fn learner(&self) -> MutexGuard<'_, Learner> {
        lock(&self.learn)
    }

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
    pub(super) fn begin_with(
        &self,
        screen_words: bool,
        start: impl FnOnce(Box<dyn FnOnce(Option<Captured>) + Send>),
    ) -> TicketRef {
        let ticket = self.begin();
        if screen_words {
            let slots = Arc::clone(&self.slots);
            let memory = Arc::clone(&self.memory);
            let learn = Arc::clone(&self.learn);
            let target = Arc::downgrade(&ticket);
            start(Box::new(move |captured| {
                let Some(hwnd) = on_captured(&slots, &memory, &learn, &target, captured) else {
                    return;
                };
                super::ocr::start_ocr(
                    hwnd,
                    Box::new(move |text| on_ocr(&slots, &memory, &learn, &target, text)),
                );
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

    /// A dictation was typed at `now`, with the switch on and no My words: see
    /// [`on_typed_with`](Self::on_typed_with).
    #[cfg(test)]
    pub(super) fn on_typed_at(&self, ticket: Option<&Ticket>, text: &str, now: Instant) {
        self.on_typed_with(ticket, text, &[], now, SystemTime::now(), &|| true);
    }

    /// A dictation was typed at `now` (`wall` on the clock learning uses): remembers its screen
    /// words and its text, then lets learning count the screen words it said (S4). Does nothing
    /// unless `still_on()` holds once each lock is taken (see [`on_dictation_typed`]).
    ///
    /// The screen words are read with a blocking lock held for one clone, and let go before the
    /// memory is taken; the memory is let go before the learn lock is taken.
    pub(super) fn on_typed_with(
        &self,
        ticket: Option<&Ticket>,
        text: &str,
        my_words: &[String],
        now: Instant,
        wall: SystemTime,
        still_on: &dyn Fn() -> bool,
    ) -> learn::LearnOutcome {
        let mut screen = ticket.map(screen_words_waiting).unwrap_or_default();
        let phonetic = ticket.map(Ticket::phonetic_terms).unwrap_or_default();
        // A word removed since the capture picked it isn't remembered as seen.
        let blocked = lock(&self.learn).blocked_check();
        screen.retain(|term| !blocked.contains(term));
        let recent = {
            let mut memory = lock(&self.memory);
            if !still_on() {
                return learn::LearnOutcome::default();
            }
            memory.note_seen(&screen, now);
            memory.note_pasted(text);
            memory.recent(now)
        };
        let window = ticket.and_then(|ticket| ticket.window.get().copied());
        let outcome = learn::on_typed_if(
            self, text, &screen, &recent, my_words, &phonetic, window, wall, still_on,
        );
        // A remove that blocked one of them after the check above and forgot it from memory
        // before it was noted: look again and forget it now.
        let blocked = lock(&self.learn).blocked_check();
        let removed: Vec<&String> = screen.iter().filter(|t| blocked.contains(t)).collect();
        if !removed.is_empty() {
            let mut memory = lock(&self.memory);
            for term in removed {
                memory.forget(term);
            }
        }
        outcome
    }

    /// Forgets recently seen words, recent pastes and the sightings learning counts. Learned and
    /// blocked words stay: the person manages those in My words.
    pub(super) fn clear_memory(&self) {
        lock(&self.memory).clear();
        lock(&self.learn).clear_sightings();
    }

    /// Forgets recently seen words and recent pastes, keeping learning's sightings: the learning
    /// replay keeps each clip's list to its own screen word while sightings add up.
    #[cfg(test)]
    pub(super) fn clear_recent_only(&self) {
        lock(&self.memory).clear();
    }

    /// Learned words, most recently used first (S4).
    pub(super) fn learned(&self) -> Vec<String> {
        lock(&self.learn).list()
    }

    /// Learned words' aliases, as `(alias, word)` (issue #4).
    pub(super) fn aliases(&self) -> Vec<(String, String)> {
        lock(&self.learn).aliases()
    }

    /// Removes a learned word and blocks it (saved before this returns), then forgets it from
    /// recently seen words, so the next dictation's list doesn't have it either. One lock at a
    /// time. When the file can't be written the word is still removed and blocked in memory, the
    /// next learn or remove writes it again, and the error is returned for the panel to show.
    pub(super) fn remove_learned(&self, word: &str) -> Result<(), String> {
        let saved = lock(&self.learn).remove(word);
        lock(&self.memory).forget(word);
        if let Err(e) = &saved {
            log::warn!("[vocabulary] learned word removed but not saved: {e}");
        }
        saved
    }
}

/// Whether what the screen shows may be remembered and learned from: "Use words on screen" is
/// on. The typed path checks it before it starts and again under each lock it writes under.
pub(crate) fn screen_memory_on(settings: &AppSettings) -> bool {
    settings.screen_words_enabled
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Picks the screen words of a finished capture and fills the ticket with them, if it may
/// still take them ([`accept_capture`]). Runs on the capture worker. Logs counts and times only.
/// Returns the window to read by OCR when it gave fewer than [`OCR_BELOW_TERMS`] words.
fn on_captured(
    slots: &Mutex<Slots>,
    memory: &Mutex<Memory>,
    learn: &Mutex<Learner>,
    target: &Weak<Ticket>,
    captured: Option<Captured>,
) -> Option<isize> {
    let captured = captured?;
    let ticket = target.upgrade()?;
    // Each cloned under a brief lock of its own, so neither is held while `extract` runs.
    let pastes = lock(memory).recent_pastes();
    let blocked = lock(learn).blocked_check();
    let terms = extract(
        &captured,
        // The app's own output isn't taken for screen words.
        &pastes,
        // S4: the words the person removed from the learned ones.
        &|term| blocked.contains(term),
    );
    let slots = lock(slots);
    let now = Instant::now();
    let after = now.saturating_duration_since(ticket.pressed_at).as_millis();
    let targets = slots.targets();
    // The window is known even when its words come too late to use: learning still counts the
    // dictation's place by it. Set before the words are stored, so whoever reads the words finds
    // the window too.
    if still_targeted(ticket.generation, targets) {
        if let Some(window) = captured.window {
            let _ = ticket.window.set(window);
        }
    }
    if accept_capture(ticket.pressed_at, now, ticket.generation, targets) {
        log::info!(
            "[vocabulary] {} screen words, {after} ms after the press",
            terms.len()
        );
        let few = terms.len() < OCR_BELOW_TERMS;
        *lock(&ticket.screen) = Some(terms);
        captured.hwnd.filter(|_| few)
    } else {
        log::info!("[vocabulary] screen words dropped: {after} ms after the press, or cancelled");
        None
    }
}

/// Adds the screen words OCR found to the ticket's, after them and under the same cap, if the
/// ticket is still live and its stop list not yet made (issue #5). Runs on the OCR thread.
/// Logs counts and times only.
fn on_ocr(
    slots: &Mutex<Slots>,
    memory: &Mutex<Memory>,
    learn: &Mutex<Learner>,
    target: &Weak<Ticket>,
    text: Option<String>,
) {
    let Some(text) = text else {
        return;
    };
    let Some(ticket) = target.upgrade() else {
        return;
    };
    let pastes = lock(memory).recent_pastes();
    let blocked = lock(learn).blocked_check();
    let read = Captured {
        parts: vec![(Source::Window, text)],
        ..Default::default()
    };
    let terms = extract(&read, &pastes, &|term| blocked.contains(term));
    // Merged outside the lock: the decoder reads the screen words without waiting, and a held
    // lock would read as none. Only OCR writes them once the capture has.
    let mut words = lock(&ticket.screen).clone().unwrap_or_default();
    let before = words.len();
    for term in terms {
        if words.len() >= MAX_SCREEN_TERMS {
            break;
        }
        if !words.iter().any(|word| fold(word) == fold(&term)) {
            words.push(term);
        }
    }
    let added = words.len() - before;
    let stored = {
        let slots = lock(slots);
        let live = still_targeted(ticket.generation, slots.targets())
            && lock(&ticket.stop_terms).is_none();
        if live {
            *lock(&ticket.screen) = Some(words);
        }
        live
    };
    let after = ticket.pressed_at.elapsed().as_millis();
    if stored {
        log::info!("[vocabulary] OCR added {added} screen words, {after} ms after the press");
    } else {
        log::info!(
            "[vocabulary] OCR words dropped: {after} ms after the press, cancelled or stopped"
        );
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
/// words (for 4 hours) and its text (so it is never taken for screen words), and learns the
/// screen words it said a second time (S4). Does nothing while "Use words on screen" is off, so
/// nothing builds up that the switch would then have to clear, and nothing is learned.
///
/// The switch can be turned off while this runs. It writes the setting before it clears, and
/// this checks the setting again under the memory lock and under the learn lock, so either it
/// sees the switch off or what it wrote is wiped by the clear.
///
/// Pastes typed while the switch is off are not remembered, so after it is turned back on they
/// are not excluded from screen words: a misrecognition the app typed then can be picked up from
/// the screen like any other word.
pub fn on_dictation_typed(app: &AppHandle, ticket: Option<&Ticket>, text: &str) {
    let settings = crate::settings::get_settings(app);
    if !screen_memory_on(&settings) {
        return;
    }
    if let Some(state) = app.try_state::<VocabularyState>() {
        let still_on = || screen_memory_on(&crate::settings::get_settings(app));
        state.on_typed_with(
            ticket,
            text,
            &settings.custom_words,
            Instant::now(),
            SystemTime::now(),
            &still_on,
        );
    }
    // Issue #4: only into a window capture read, so with its exclusions.
    if let Some(window) = ticket.and_then(|ticket| ticket.window.get().copied()) {
        watch_edits(app, window, text);
    }
}

/// Watches the field a dictation was typed into for the person's fixes, and learns from them
/// (issue #4). Both the watch and the learning stop when "Use words on screen" goes off.
fn watch_edits(app: &AppHandle, window: u64, pasted: &str) {
    let on = app.clone();
    let done = app.clone();
    edits::start(
        pasted.to_string(),
        window,
        Box::new(move || screen_memory_on(&crate::settings::get_settings(&on))),
        Box::new(move |corrections| {
            let Some(state) = done.try_state::<VocabularyState>() else {
                return;
            };
            let my_words = crate::settings::get_settings(&done).custom_words;
            let still_on = || screen_memory_on(&crate::settings::get_settings(&done));
            learn::on_edited_if(
                &state,
                &corrections,
                &my_words,
                SystemTime::now(),
                &still_on,
            );
        }),
    );
}

/// Writes learned words where `text`, a transcript, has what they were heard as (issue #4).
/// Runs before the corrector, on every transcription learned words apply to. Fails open: a
/// panic leaves the text as it was.
pub fn apply_learned_aliases(app: &AppHandle, text: &mut String) {
    let aliases = learned_aliases(app);
    if aliases.is_empty() {
        return;
    }
    match catch_unwind(AssertUnwindSafe(|| alias::apply(text, &aliases))) {
        Ok(written) => *text = written,
        Err(_) => log::warn!(
            "Vocabulary aliases panicked on a {}-character text; keeping it as it was",
            text.chars().count()
        ),
    }
}

/// The person removed a learned word in My words: it is blocked from being learned again.
pub fn remove_learned_word(app: &AppHandle, word: &str) -> Result<(), String> {
    match app.try_state::<VocabularyState>() {
        Some(state) => state.remove_learned(word),
        None => Err("vocabulary state is not ready".to_string()),
    }
}

/// Learned words' aliases, as `(alias, word)` (issue #4).
pub(crate) fn learned_aliases(app: &AppHandle) -> Vec<(String, String)> {
    app.try_state::<VocabularyState>()
        .map(|state| state.aliases())
        .unwrap_or_default()
}

/// Learned words, most recently used first.
pub fn learned_words(app: &AppHandle) -> Vec<String> {
    app.try_state::<VocabularyState>()
        .map(|state| state.learned())
        .unwrap_or_default()
}

/// Keeps the learned and blocked words in the app data directory from now on. Called once at
/// startup.
pub fn use_data_dir(app: &AppHandle) {
    let Some(state) = app.try_state::<VocabularyState>() else {
        return;
    };
    match crate::portable::app_data_dir(app) {
        Ok(dir) => state.use_data_dir(&dir),
        Err(e) => log::warn!("No app data directory; learned words stay in memory: {e}"),
    }
}

/// Turns off what the switch learned: forgets recently seen words, recent pastes and the
/// sightings learning counts.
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
/// lock is held for one clone, and the writer (`on_captured`) holds it for one store, so this
/// waits for a store at most.
fn screen_words_waiting(ticket: &Ticket) -> Vec<String> {
    lock(&ticket.screen).clone().unwrap_or_default()
}

/// The list for a dictation with `ticket`, or without one: My words and learned words only, no
/// screen state at all (neither this dictation's screen words nor recently seen ones).
fn terms_from(
    state: Option<&VocabularyState>,
    ticket: Option<&Ticket>,
    settings: &AppSettings,
) -> Vec<String> {
    match ticket {
        Some(ticket) => dictation_terms(state, screen_words(ticket), settings),
        None => {
            let learned = state.map(VocabularyState::learned).unwrap_or_default();
            assemble(&Sources {
                screen: &[],
                recent: &[],
                my_words: &settings.custom_words,
                learned: &learned,
            })
        }
    }
}

/// A dictation's list: its screen words, recently seen words, My words and learned words.
fn dictation_terms(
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
        Some(ticket) => {
            ticket.stop_terms_or(|| dictation_terms(state, screen_words_waiting(ticket), settings))
        }
        None => terms_from(state, None, settings),
    }
}

/// The first correction pass is about to run over `text`, the decoder's transcript, with
/// `terms`, the stop list: notes on the ticket which terms its phonetic rule will write, so
/// learning doesn't count them (spec 5.6). The pass itself runs where the ticket isn't, so this
/// runs the same corrector over the same input (the Chinese script conversion before it leaves
/// Latin letters alone). A panic notes nothing: the pass then fails open too, and pastes the
/// decoder's text.
pub fn note_first_pass(ticket: Option<&Ticket>, text: &str, terms: &[String]) {
    let Some(ticket) = ticket else {
        return;
    };
    if terms.is_empty() || text.trim().is_empty() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        ticket.note_phonetic(&Corrector::new(terms, DEFAULT_PARAMS), text);
    }));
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
    // What the phonetic rule writes here is no evidence for learning either. A panic notes
    // nothing; the pass below then keeps the text as it was.
    let _ = catch_unwind(AssertUnwindSafe(|| {
        ticket.note_phonetic(&corrector, final_text);
        ticket.note_phonetic(&corrector, cleaned);
    }));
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
        // Another caller storing its list while this one computes: the first stored wins.
        let raced = state.begin();
        let got = raced.stop_terms_or(|| {
            *lock(&raced.stop_terms) = Some(list(&["Qwen"]));
            list(&["Llama"])
        });
        assert_eq!(got, list(&["Qwen"]));
        assert_eq!(lock(&raced.stop_terms).clone(), Some(list(&["Qwen"])));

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
            ..Default::default()
        };
        let state = VocabularyState::default();
        let ticket = state.begin();
        on_captured(
            &state.slots,
            &state.memory,
            &state.learn,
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
            &state.learn,
            &Arc::downgrade(&cancelled),
            Some(captured),
        );
        assert!(lock(&cancelled.screen).is_none());

        // No capture, or a dropped ticket: nothing happens.
        let empty = state.begin();
        on_captured(
            &state.slots,
            &state.memory,
            &state.learn,
            &Arc::downgrade(&empty),
            None,
        );
        assert!(lock(&empty.screen).is_none());
    }

    fn captured_text(text: &str) -> Captured {
        Captured {
            parts: vec![(super::super::extract::Source::Field, text.to_string())],
            ..Default::default()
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
            &state.learn,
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
            &state.learn,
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
            &state.learn,
            &Arc::downgrade(&taken),
            Some(captured.clone()),
        );
        assert!(lock(&taken.screen).is_none());

        // The live ticket of the newest press still gets its own words.
        let live = state.begin();
        on_captured(
            &state.slots,
            &state.memory,
            &state.learn,
            &Arc::downgrade(&live),
            Some(captured),
        );
        assert!(lock(&live.screen).is_some());
        assert!(lock(&new.screen).is_none());
    }

    #[test]
    fn a_sparse_capture_asks_for_ocr_of_its_window() {
        let state = VocabularyState::default();
        let capture = |ticket: &TicketRef, captured: Captured| {
            on_captured(
                &state.slots,
                &state.memory,
                &state.learn,
                &Arc::downgrade(ticket),
                Some(captured),
            )
        };
        let sparse = || Captured {
            hwnd: Some(7),
            ..captured_text("Call Okonkwo about Zyphrex.")
        };
        // Two words from a cleared window: OCR it.
        assert_eq!(capture(&state.begin(), sparse()), Some(7));
        // No handle, or five words: no OCR.
        let no_handle = captured_text("Call Okonkwo about Zyphrex.");
        assert_eq!(capture(&state.begin(), no_handle), None);
        let rich = Captured {
            hwnd: Some(7),
            ..captured_text("Okonkwo, Zyphrex, Brzezinski, Kubeflow and Hallgrimsson.")
        };
        let ticket = state.begin();
        assert_eq!(capture(&ticket, rich), None);
        assert_eq!(lock(&ticket.screen).as_ref().map(Vec::len), Some(5));
        // Cancelled: no OCR.
        let ticket = state.begin();
        state.cancel();
        assert_eq!(capture(&ticket, sparse()), None);
    }

    #[test]
    fn ocr_words_follow_the_screen_words_until_the_stop() {
        let state = VocabularyState::default();
        let ocr = |ticket: &TicketRef, text: Option<&str>| {
            on_ocr(
                &state.slots,
                &state.memory,
                &state.learn,
                &Arc::downgrade(ticket),
                text.map(str::to_string),
            )
        };
        let ticket = state.begin();
        *lock(&ticket.screen) = Some(list(&["Okonkwo"]));
        ocr(&ticket, None);
        ocr(&ticket, Some("okonkwo met Zyphrex and Brzezinski."));
        assert_eq!(
            lock(&ticket.screen).clone().unwrap(),
            list(&["Okonkwo", "Zyphrex", "Brzezinski"])
        );

        // A ticket with no capture words yet gets them; the cap holds.
        let ticket = state.begin();
        *lock(&ticket.screen) = Some(numbered("Few", MAX_SCREEN_TERMS - 1));
        ocr(&ticket, Some("Zyphrex and Brzezinski."));
        let screen = lock(&ticket.screen).clone().unwrap();
        assert_eq!(screen.len(), MAX_SCREEN_TERMS);
        assert_eq!(screen.last().unwrap(), "Zyphrex");
        let fresh = state.begin();
        ocr(&fresh, Some("Zyphrex and Brzezinski."));
        assert_eq!(
            lock(&fresh.screen).clone().unwrap(),
            list(&["Zyphrex", "Brzezinski"])
        );

        // After the stop list is made, or once cancelled: dropped.
        let taken = state.take_ticket().expect("pending ticket");
        *lock(&taken.stop_terms) = Some(Vec::new());
        ocr(&taken, Some("Kubeflow numbers."));
        assert!(!lock(&taken.screen)
            .clone()
            .unwrap()
            .contains(&"Kubeflow".to_string()));
        let cancelled = state.begin();
        state.cancel();
        ocr(&cancelled, Some("Kubeflow numbers."));
        assert!(lock(&cancelled.screen).is_none());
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
            &state.learn,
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

        // Recently seen words reach a dictation's list...
        lock(&state.memory).note_seen(&list(&["Recentword"]), Instant::now());
        let next = state.begin();
        assert_eq!(
            terms_from(Some(&state), Some(&next), &settings),
            list(&["Recentword", "Qwen"])
        );

        // ...but without a ticket, no path sees screen words, recent ones included: history
        // re-transcribe, file jobs and the CLI get My words and learned words only.
        assert_eq!(
            decoder_terms_from(Some(&state), None, &settings, ModelKind::PhraseBoost),
            list(&["Qwen"])
        );
        assert_eq!(
            correction_terms_from(Some(&state), None, &settings),
            list(&["Qwen"])
        );
        assert_eq!(terms_from(Some(&state), None, &settings), list(&["Qwen"]));
    }

    #[test]
    fn the_switch_gates_memory_and_learning() {
        // The gate is the setting, nothing else.
        let off = AppSettings::default();
        assert!(!screen_memory_on(&off));
        let on = AppSettings {
            screen_words_enabled: true,
            ..Default::default()
        };
        assert!(screen_memory_on(&on));

        // Off once the locks are taken (turned off on the way): nothing remembered or learned.
        let state = VocabularyState::default();
        let now = Instant::now();
        for window in [1, 2] {
            let ticket = ticket_showing(&state, &["Zyphrex"]);
            ticket.window.set(window).unwrap();
            let outcome = state.on_typed_with(
                Some(&ticket),
                "Call Zyphrex",
                &[],
                now,
                SystemTime::now(),
                &|| screen_memory_on(&off),
            );
            assert_eq!(outcome, learn::LearnOutcome::default());
        }
        assert!(state.recent_at(now).is_empty());
        assert!(state.recent_pastes().is_empty());
        assert!(state.learned().is_empty());

        // Turned off between the memory and the learn lock: remembered, then not learned.
        let state = VocabularyState::default();
        for window in [1, 2] {
            let ticket = ticket_showing(&state, &["Zyphrex"]);
            ticket.window.set(window).unwrap();
            let checks = std::cell::Cell::new(0);
            state.on_typed_with(
                Some(&ticket),
                "Call Zyphrex",
                &[],
                now,
                SystemTime::now(),
                &|| {
                    checks.set(checks.get() + 1);
                    checks.get() == 1
                },
            );
            assert_eq!(checks.get(), 2, "checked under each lock");
        }
        assert_eq!(state.recent_at(now), list(&["Zyphrex"]));
        assert!(state.learned().is_empty());

        // Switching off forgets the sightings too: one before, one after, never two.
        let state = VocabularyState::default();
        let first = ticket_showing(&state, &["Zyphrex"]);
        first.window.set(1).unwrap();
        state.on_typed_at(Some(&first), "Call Zyphrex", now);
        state.clear_memory();
        let second = ticket_showing(&state, &["Zyphrex"]);
        second.window.set(2).unwrap();
        state.on_typed_at(Some(&second), "Call Zyphrex", now);
        assert!(state.learned().is_empty());
    }

    #[test]
    fn the_capture_window_reaches_learning() {
        let state = VocabularyState::default();
        let page = |window| Captured {
            parts: vec![(
                super::super::extract::Source::Field,
                "Call Okonkwo about Zyphrex.".to_string(),
            )],
            window,
            ..Default::default()
        };
        // Two dictations in one captured window, a minute apart: one place, not learned.
        let ticket = state.begin();
        on_captured(
            &state.slots,
            &state.memory,
            &state.learn,
            &Arc::downgrade(&ticket),
            Some(page(Some(42))),
        );
        assert_eq!(ticket.window.get(), Some(&42));
        state.on_typed_at(Some(&ticket), "Okonkwo said yes", Instant::now());
        let again = state.begin();
        on_captured(
            &state.slots,
            &state.memory,
            &state.learn,
            &Arc::downgrade(&again),
            Some(page(Some(42))),
        );
        state.on_typed_at(Some(&again), "Okonkwo said yes", Instant::now());
        assert!(state.learned().is_empty());
        // Another window: learned. It joins the list after My words.
        let other = state.begin();
        on_captured(
            &state.slots,
            &state.memory,
            &state.learn,
            &Arc::downgrade(&other),
            Some(page(Some(7))),
        );
        state.on_typed_at(Some(&other), "Okonkwo said yes", Instant::now());
        assert_eq!(state.learned(), list(&["Okonkwo"]));
        state.clear_memory();
        let settings = AppSettings {
            custom_words: list(&["Qwen"]),
            ..Default::default()
        };
        assert_eq!(
            terms_from(Some(&state), None, &settings),
            list(&["Qwen", "Okonkwo"])
        );

        // A cancelled ticket gets no window either.
        let cancelled = state.begin();
        state.cancel();
        on_captured(
            &state.slots,
            &state.memory,
            &state.learn,
            &Arc::downgrade(&cancelled),
            Some(page(Some(9))),
        );
        assert!(cancelled.window.get().is_none());
    }

    #[test]
    fn a_late_capture_still_names_the_window() {
        let state = VocabularyState::default();
        let late = Arc::new(Ticket {
            pressed_at: Instant::now() - Duration::from_secs(1),
            ..Ticket::new(99)
        });
        lock(&state.slots).pending = Some(Arc::clone(&late));
        on_captured(
            &state.slots,
            &state.memory,
            &state.learn,
            &Arc::downgrade(&late),
            Some(Captured {
                window: Some(42),
                ..captured_text("Call Okonkwo about Zyphrex.")
            }),
        );
        // Too late for its words, not for its window.
        assert!(lock(&late.screen).is_none());
        assert_eq!(late.window.get(), Some(&42));

        // A late capture for a ticket a newer dictation replaced gets neither.
        let replaced = Arc::new(Ticket {
            pressed_at: Instant::now() - Duration::from_secs(1),
            ..Ticket::new(100)
        });
        lock(&state.slots).pending = Some(Arc::clone(&replaced));
        let _newer = state.begin();
        on_captured(
            &state.slots,
            &state.memory,
            &state.learn,
            &Arc::downgrade(&replaced),
            Some(Captured {
                window: Some(43),
                ..captured_text("Call Okonkwo about Zyphrex.")
            }),
        );
        assert!(lock(&replaced.screen).is_none());
        assert!(replaced.window.get().is_none());
    }

    #[test]
    fn a_word_removed_during_a_dictation_is_not_seen_again() {
        let state = VocabularyState::default();
        // The capture picked it before the person removed it.
        let ticket = ticket_showing(&state, &["Okonkwo", "Zyphrex"]);
        state.remove_learned("Okonkwo").unwrap();
        state.on_typed_at(Some(&ticket), "Okonkwo and Zyphrex", Instant::now());
        assert_eq!(state.recent_at(Instant::now()), list(&["Zyphrex"]));
        // The next dictation's list has the other word, not the removed one.
        let next = state.begin();
        assert_eq!(
            terms_from(Some(&state), Some(&next), &AppSettings::default()),
            list(&["Zyphrex"])
        );
    }

    /// What a prompt model reads, and what its echo check reads back, is My words alone: never
    /// this dictation's screen words, recently seen words or learned words (spec 5.2).
    #[test]
    fn prompt_models_never_get_screen_recent_or_learned_words() {
        let state = VocabularyState::default();
        // Learned from two windows, so recently seen as well.
        for window in [1, 2] {
            let ticket = ticket_showing(&state, &["Okonkwo"]);
            ticket.window.set(window).unwrap();
            state.on_typed_at(Some(&ticket), "Okonkwo said yes", Instant::now());
        }
        assert_eq!(state.learned(), list(&["Okonkwo"]));
        lock(&state.memory).note_seen(&list(&["Recentword"]), Instant::now());
        let ticket = ticket_showing(&state, &["Screenword"]);
        let settings = AppSettings {
            custom_words: list(&["Qwen", "Zyphrex"]),
            ..Default::default()
        };
        // The boost list has all of them; the prompt has My words only.
        let boost = decoder_terms_from(
            Some(&state),
            Some(&ticket),
            &settings,
            ModelKind::PhraseBoost,
        );
        for word in ["Screenword", "Recentword", "Okonkwo"] {
            assert!(boost.contains(&word.to_string()), "{word} {boost:?}");
        }
        for ticket in [Some(&*ticket), None] {
            assert_eq!(
                decoder_terms_from(Some(&state), ticket, &settings, ModelKind::Prompt),
                my_words_only(&settings.custom_words)
            );
        }
        assert_eq!(
            my_words_only(&settings.custom_words),
            list(&["Zyphrex", "Qwen"])
        );
    }

    #[test]
    fn the_stop_list_lock_is_free_while_computing() {
        let state = VocabularyState::default();
        let ticket = ticket_showing(&state, &["Zyphrex"]);
        let settings = AppSettings::default();
        std::thread::scope(|scope| {
            // Learning holds its lock (say, writing the file) while the stop list is computed.
            let learning = state.learner();
            let stop =
                scope.spawn(|| correction_terms_from(Some(&state), Some(&ticket), &settings));
            std::thread::sleep(Duration::from_millis(100));
            // The second pass can still read the stop list meanwhile.
            assert!(ticket.stop_terms.try_lock().is_ok());
            drop(learning);
            assert_eq!(stop.join().unwrap(), list(&["Zyphrex"]));
        });
        assert_eq!(lock(&ticket.stop_terms).clone(), Some(list(&["Zyphrex"])));
    }

    #[test]
    fn removed_words_leave_the_screen_words_and_the_list() {
        let state = VocabularyState::default();
        // Learned from two windows, and recently seen.
        for window in [1, 2] {
            let ticket = ticket_showing(&state, &["Okonkwo"]);
            ticket.window.set(window).unwrap();
            state.on_typed_at(Some(&ticket), "Okonkwo said yes", Instant::now());
        }
        assert_eq!(state.learned(), list(&["Okonkwo"]));
        state.remove_learned("okonkwo").unwrap();
        assert!(state.learned().is_empty());
        // Gone from recently seen too, so no list has it.
        assert!(state.recent_at(Instant::now()).is_empty());
        let settings = AppSettings::default();
        assert!(terms_from(Some(&state), None, &settings).is_empty());
        // A capture skips it now; another name on the same page still comes through. (Shown
        // more often than the app typed it, so only the block keeps it out.)
        let ticket = state.begin();
        on_captured(
            &state.slots,
            &state.memory,
            &state.learn,
            &Arc::downgrade(&ticket),
            Some(captured_text(
                "Okonkwo, Okonkwo and Okonkwo again: call Okonkwo about Zyphrex.",
            )),
        );
        let screen = lock(&ticket.screen).clone().expect("screen words");
        assert!(!screen.iter().any(|t| fold(t) == "okonkwo"), "{screen:?}");
        assert!(screen.contains(&"Zyphrex".to_string()), "{screen:?}");
    }

    /// One dictation in window `window` showing `screen`, whose decoder wrote `decoded`: the stop
    /// list is fixed, the first pass is noted and applied, and the paste is typed. Returns the
    /// paste.
    fn dictate(state: &VocabularyState, screen: &[&str], window: u64, decoded: &str) -> String {
        let settings = AppSettings::default();
        let ticket = ticket_showing(state, screen);
        ticket.window.set(window).unwrap();
        let terms = correction_terms_from(Some(state), Some(&ticket), &settings);
        note_first_pass(Some(&ticket), decoded, &terms);
        let pasted = super::super::correct::correct(decoded, &terms);
        state.on_typed_with(
            Some(&ticket),
            &pasted,
            &settings.custom_words,
            Instant::now(),
            SystemTime::now(),
            &|| true,
        );
        pasted
    }

    #[test]
    fn phonetic_fixes_are_not_learned() {
        // Xyphrex -> Zyphrex by the phonetic rule, in two windows: not learned.
        let state = VocabularyState::default();
        for window in [1, 2] {
            let pasted = dictate(&state, &["Zyphrex"], window, "founders of Xyphrex about");
            assert_eq!(pasted, "founders of Zyphrex about");
        }
        assert!(state.learned().is_empty());
        // A phonetic fix in one window and the decoder's own Zyphrex in another: one sighting.
        dictate(&state, &["Zyphrex"], 3, "founders of Zyphrex about");
        assert!(state.learned().is_empty());
        // A second dictation the decoder wrote it in: learned.
        dictate(&state, &["Zyphrex"], 4, "founders of Zyphrex about");
        assert_eq!(state.learned(), list(&["Zyphrex"]));

        // Cleanup's second pass counts too: a phonetic fix there is noted on the ticket.
        let ticket = VocabularyState::default().begin();
        ticket.stop_terms_or(|| list(&["Zyphrex"]));
        let mut final_text = "founders of Zyphrex about".to_string();
        let mut cleaned = Some("The founders of Xyphrex, about.".to_string());
        second_pass(&ticket, &mut final_text, &mut cleaned);
        assert_eq!(cleaned.as_deref(), Some("The founders of Zyphrex, about."));
        assert!(ticket.phonetic_terms().contains("zyphrex"));
    }

    #[test]
    fn decoder_written_terms_are_learned() {
        let state = VocabularyState::default();
        for window in [1, 2] {
            let pasted = dictate(&state, &["Zyphrex"], window, "founders of Zyphrex about");
            assert_eq!(pasted, "founders of Zyphrex about");
        }
        assert_eq!(state.learned(), list(&["Zyphrex"]));
    }

    #[test]
    fn same_letters_fixes_count() {
        // "ZYPHREX" -> "Zyphrex" changes only the case: the same-letters rule, which counts.
        let state = VocabularyState::default();
        for window in [1, 2] {
            let pasted = dictate(&state, &["Zyphrex"], window, "Call ZYPHREX today");
            assert_eq!(pasted, "Call Zyphrex today");
        }
        assert_eq!(state.learned(), list(&["Zyphrex"]));
        // Only as a screen word: with something else on screen, nothing is learned.
        let state = VocabularyState::default();
        for window in [1, 2] {
            dictate(&state, &["Okonkwo"], window, "Call ZYPHREX today");
        }
        assert!(state.learned().is_empty());
    }
}
