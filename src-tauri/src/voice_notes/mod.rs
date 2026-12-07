//! Voice notes: audio messages saved from a messenger into Downloads, picked up for transcription.
//!
//! Design: docs/superpowers/specs/2026-12-07-voice-notes-design.md.
//! Submodules are declared as they land.

// The watcher (Task 2) is the first user of these rules; the allowance goes with it.
#[allow(dead_code)]
mod files;
