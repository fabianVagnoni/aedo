//! Custom vocabulary: words the user wants spelled right in dictation.
//!
//! Design: docs/superpowers/specs/2026-12-06-custom-vocabulary-design.md.
//! Submodules are declared as they land.

pub mod active;
pub mod correct;
pub mod phonetic;
pub mod terms;

#[cfg(test)]
mod bench;

// Crate-visible: they take `AppSettings`, which the crate doesn't export.
pub(crate) use active::{active_terms, correction_terms_at_stop, decoder_terms};
pub use active::{
    begin, model_kind, my_words_only, on_cancel, second_pass, take_ticket, Ticket, TicketRef,
    VocabularyState,
};
pub use correct::correct;
