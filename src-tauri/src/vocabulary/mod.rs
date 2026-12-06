//! Custom vocabulary: words the user wants spelled right in dictation.
//!
//! Design: docs/superpowers/specs/2026-12-06-custom-vocabulary-design.md.
//! Submodules are declared as they land.

pub mod active;
pub mod capture;
pub mod correct;
pub mod extract;
pub mod memory;
pub mod phonetic;
pub mod terms;

#[cfg(test)]
mod bench;

// Crate-visible: they take `AppSettings`, which the crate doesn't export.
pub(crate) use active::{active_terms, correction_terms_at_stop, decoder_terms};
pub use active::{
    begin, model_kind, my_words_only, on_cancel, on_dictation_typed, second_pass, take_ticket,
    Ticket, TicketRef, VocabularyState,
};
pub use correct::correct;

/// Turns "Use words on screen" on or off. Turning it off also forgets what was learned from the
/// screen, so nothing lingers after the person said no.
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
