//! Voice notes: audio messages saved from a messenger into Downloads, picked up for transcription.
//!
//! Design: docs/superpowers/specs/2026-12-07-voice-notes-design.md.
//! Submodules are declared as they land.

#![cfg_attr(not(windows), allow(dead_code))]

// Until the module thread lands (Task 4).
#[allow(dead_code)]
mod files;
// Until the module thread lands (Task 4).
#[allow(dead_code)]
mod watch;
// Until the module thread lands (Task 4).
#[allow(dead_code)]
mod store;
