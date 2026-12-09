//! The listen: what Win+Alt+V does on a WhatsApp sound sticker or an Instagram voice message,
//! which can't be saved as a file. The browser plays it, quietly, while the app captures that
//! one program's audio (spec 2026-12-08-stickers-videos-design.md §5.5).
//!
//! - [`capture`]: process loopback on the browser's main process and its direct children,
//!   16 kHz mono 32-bit float, multiplied by [`capture::GAIN`] to undo the turned-down session
//!   (§5.5 step 4).
//! - [`stop`]: the pure rules for when a listen is over and when the volume may go back up
//!   (§5.5 steps 6 and 7).

mod capture;
mod stop;
