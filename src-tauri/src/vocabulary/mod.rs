//! Custom vocabulary: words the user wants spelled right in dictation.
//!
//! Design: docs/superpowers/specs/2026-12-06-custom-vocabulary-design.md.
//! Submodules are declared as they land.

pub mod correct;
pub mod phonetic;
pub mod terms;

pub use correct::correct;
