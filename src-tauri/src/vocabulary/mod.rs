//! Custom vocabulary: words the user wants spelled right in dictation.
//!
//! Design: docs/superpowers/specs/2026-12-06-custom-vocabulary-design.md.
//! Submodules are declared as they land.

pub mod active;
pub mod alias;
pub mod capture;
pub mod correct;
pub mod edits;
pub mod extract;
pub mod learn;
pub mod memory;
pub mod ocr;
pub mod phonetic;
pub mod preview;
pub mod terms;

#[cfg(test)]
pub(crate) mod bench;

// Crate-visible: they take `AppSettings`, which the crate doesn't export.
pub(crate) use active::{active_terms, correction_terms_at_stop, decoder_terms};
pub use active::{
    apply_learned_aliases, begin, model_kind, my_words_only, note_first_pass, on_cancel,
    on_dictation_typed, second_pass, take_ticket, use_data_dir, Ticket, TicketRef, VocabularyState,
};
pub use correct::correct;
pub(crate) use preview::for_dictation as preview_corrector;

/// Turns "Use words on screen" on or off. Turning it off also forgets what was seen on screen
/// (recently seen words, recent pastes, learning's sightings), so nothing lingers after the
/// person said no. Learned words stay: they are listed in My words, where the person removes
/// them. The setting is written before the clear: the typed path relies on that order.
#[tauri::command]
#[specta::specta]
pub fn change_screen_words_enabled_setting(
    app: tauri::AppHandle,
    enabled: bool,
) -> Result<(), String> {
    let mut settings = crate::settings::get_settings(&app);
    settings.screen_words_enabled = enabled;
    crate::settings::write_settings(&app, settings);
    if !enabled {
        active::clear_memory(&app);
    }
    Ok(())
}

/// Learned words, most recently used first: screen words the person said in two separate
/// dictations (spec 5.6). My words shows them with a "learned" tag.
#[tauri::command]
#[specta::specta]
pub fn list_learned_words(app: tauri::AppHandle) -> Vec<String> {
    active::learned_words(&app)
}

/// Removes a learned word and blocks it from being learned again. The block keeps a salted hash
/// of the word, never the word. The panel calls this, never a whole-list write, so it can't
/// overwrite a word learned meanwhile.
#[tauri::command]
#[specta::specta]
pub fn remove_learned_word(app: tauri::AppHandle, word: String) -> Result<(), String> {
    active::remove_learned_word(&app, &word)
}

/// Parses the word lists on a background thread, so no dictation waits for them. Called once
/// at startup. Logs counts and time only.
pub fn warm_up_in_background() {
    let spawned = std::thread::Builder::new()
        .name("vocabulary-warm-up".into())
        .spawn(|| {
            let started = std::time::Instant::now();
            let (common, known) = terms::load_word_lists();
            log::info!(
                "Vocabulary word lists ready: {common} common and {known} known words in {} ms",
                started.elapsed().as_millis()
            );
        });
    if let Err(e) = spawned {
        log::warn!("Vocabulary warm-up thread did not start: {e}");
    }
}
