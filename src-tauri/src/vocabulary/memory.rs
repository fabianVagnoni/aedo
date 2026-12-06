//! What the app has seen and said lately, in memory only (spec 5.5).
//!
//! Two small stores, both gone when the app quits and when "Use words on screen" is turned off:
//!
//! - Recently seen words: the screen words of dictations that were typed, each with the time it
//!   was last seen. They expire after 4 hours, so a name seen on one page is still spelled right
//!   on the next page that doesn't show it.
//! - Recent pastes: the text the app typed in its last 20 dictations. A word that shows on
//!   screen no more often than in them is the app's own output coming back, so it never becomes
//!   a screen word (spec 5.4).
//!
//! The clock is a parameter, so tests move time without waiting. Nothing here logs: the words and
//! the pasted text are private.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use super::terms::{fold, normalize_term};

/// A recently seen word expires this long after it was last seen.
pub const RECENT_LIFETIME: Duration = Duration::from_secs(4 * 60 * 60);
/// Recently seen words that make the list (the rest wait their turn).
pub const MAX_LISTED: usize = super::active::MAX_RECENT_TERMS;
/// Recently seen words kept in memory.
pub const MAX_KEPT: usize = 50;
/// Pasted texts kept.
pub const MAX_PASTES: usize = 20;

#[derive(Debug, Default)]
pub struct Memory {
    /// Newest first; at most one entry per folded term.
    seen: Vec<(String, Instant)>,
    /// Newest first.
    pastes: VecDeque<String>,
}

impl Memory {
    /// Notes that `terms` (best first) were on screen at `now`. A term seen again moves to the
    /// front with the new time and spelling. Invalid terms are skipped; only the newest
    /// [`MAX_KEPT`] stay.
    pub fn note_seen(&mut self, terms: &[String], now: Instant) {
        self.seen
            .retain(|(_, seen)| now.saturating_duration_since(*seen) < RECENT_LIFETIME);
        // Last to first, so the first term ends up at the front.
        for term in terms.iter().rev() {
            let Some(term) = normalize_term(term) else {
                continue;
            };
            let key = fold(&term);
            self.seen.retain(|(known, _)| fold(known) != key);
            self.seen.insert(0, (term, now));
        }
        self.seen.truncate(MAX_KEPT);
    }

    /// The words seen within the last 4 hours as of `now`, newest first, at most [`MAX_LISTED`].
    pub fn recent(&self, now: Instant) -> Vec<String> {
        self.seen
            .iter()
            .filter(|(_, seen)| now.saturating_duration_since(*seen) < RECENT_LIFETIME)
            .take(MAX_LISTED)
            .map(|(term, _)| term.clone())
            .collect()
    }

    /// Notes a text the app typed. Only the newest [`MAX_PASTES`] stay.
    pub fn note_pasted(&mut self, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        self.pastes.push_front(text.to_string());
        self.pastes.truncate(MAX_PASTES);
    }

    /// The texts the app typed lately, newest first.
    pub fn recent_pastes(&self) -> Vec<String> {
        self.pastes.iter().cloned().collect()
    }

    /// Forgets one recently seen word, in any case or accents (the person removed it).
    pub fn forget(&mut self, term: &str) {
        let key = fold(normalize_term(term).as_deref().unwrap_or(term.trim()));
        self.seen.retain(|(known, _)| fold(known) != key);
    }

    /// Forgets everything.
    pub fn clear(&mut self) {
        self.seen.clear();
        self.pastes.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn recent_terms_expire_after_4_hours() {
        let start = Instant::now();
        let mut memory = Memory::default();
        memory.note_seen(&list(&["Zyphrex"]), start);
        let almost = start + RECENT_LIFETIME - Duration::from_secs(1);
        assert_eq!(memory.recent(start), list(&["Zyphrex"]));
        assert_eq!(memory.recent(almost), list(&["Zyphrex"]));
        // Exactly 4 hours after it was last seen it is gone.
        assert!(memory.recent(start + RECENT_LIFETIME).is_empty());

        // Seen again, it lasts 4 hours from then.
        memory.note_seen(&list(&["Zyphrex"]), almost);
        assert_eq!(
            memory.recent(start + RECENT_LIFETIME + Duration::from_secs(60)),
            list(&["Zyphrex"])
        );
        assert!(memory.recent(almost + RECENT_LIFETIME).is_empty());

        // Only the expired one goes; a newer one stays. A later note also drops the expired.
        let mut memory = Memory::default();
        memory.note_seen(&list(&["Old"]), start);
        memory.note_seen(&list(&["New"]), start + Duration::from_secs(3 * 3600));
        let later = start + Duration::from_secs(5 * 3600);
        assert_eq!(memory.recent(later), list(&["New"]));
        memory.note_seen(&list(&["Newer"]), later);
        assert_eq!(memory.seen.len(), 2);
    }

    #[test]
    fn recent_keeps_50_newest() {
        let start = Instant::now();
        let mut memory = Memory::default();
        // 60 batches of one, a second apart: only the newest 50 are kept.
        for i in 1..=60u64 {
            memory.note_seen(&[format!("Term{i:03}")], start + Duration::from_secs(i));
        }
        assert_eq!(memory.seen.len(), MAX_KEPT);
        let now = start + Duration::from_secs(61);
        let recent = memory.recent(now);
        // The list gets the newest 15, newest first.
        assert_eq!(recent.len(), MAX_LISTED);
        assert_eq!(recent[0], "Term060");
        assert_eq!(recent[14], "Term046");
        // The oldest kept is the 50th newest; the ten older ones are gone.
        assert_eq!(memory.seen.last().map(|(t, _)| t.as_str()), Some("Term011"));

        // One batch bigger than the store: the best-ranked terms stay, in order.
        let mut memory = Memory::default();
        let batch: Vec<String> = (1..=70).map(|i| format!("Batch{i:03}")).collect();
        memory.note_seen(&batch, start);
        assert_eq!(memory.seen.len(), MAX_KEPT);
        assert_eq!(memory.recent(start)[0], "Batch001");
        assert_eq!(
            memory.seen.last().map(|(t, _)| t.as_str()),
            Some("Batch050")
        );
    }

    #[test]
    fn a_term_seen_again_moves_to_newest_with_its_new_spelling() {
        let start = Instant::now();
        let mut memory = Memory::default();
        memory.note_seen(&list(&["Zyphrex", "Okonkwo"]), start);
        assert_eq!(memory.recent(start), list(&["Zyphrex", "Okonkwo"]));
        // Folded the same (case, accents); one entry, newest spelling, newest place, new time.
        let later = start + Duration::from_secs(3 * 3600);
        memory.note_seen(&list(&["OKONKWO"]), later);
        assert_eq!(memory.recent(later), list(&["OKONKWO", "Zyphrex"]));
        assert_eq!(memory.seen.len(), 2);
        // Its time was refreshed, the other's was not.
        let after = start + RECENT_LIFETIME + Duration::from_secs(1);
        assert_eq!(memory.recent(after), list(&["OKONKWO"]));
        // Accents fold too, and invalid terms are skipped.
        memory.note_seen(&list(&["Núñez", "<bad>", "  "]), later);
        memory.note_seen(&list(&["nunez"]), later);
        assert_eq!(memory.recent(later), list(&["nunez", "OKONKWO", "Zyphrex"]));
    }

    #[test]
    fn pastes_keep_the_newest_20() {
        let mut memory = Memory::default();
        for i in 1..=25 {
            memory.note_pasted(&format!("text {i}"));
        }
        memory.note_pasted("   ");
        let pastes = memory.recent_pastes();
        assert_eq!(pastes.len(), MAX_PASTES);
        assert_eq!(pastes[0], "text 25");
        assert_eq!(pastes[19], "text 6");
    }

    #[test]
    fn clear_empties_both() {
        let now = Instant::now();
        let mut memory = Memory::default();
        memory.note_seen(&list(&["Zyphrex"]), now);
        memory.note_pasted("the founders of Zyphrex");
        assert!(!memory.recent(now).is_empty());
        assert!(!memory.recent_pastes().is_empty());
        memory.clear();
        assert!(memory.recent(now).is_empty());
        assert!(memory.recent_pastes().is_empty());
    }
}
