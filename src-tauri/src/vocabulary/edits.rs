//! Learning words from the person's edits after a paste (issue #4).
//!
//! Some names never come out right, however the corrector tries: kubectl heard as "Cube
//! Control", Typesense as "type sense". When the person fixes one by hand right after the paste,
//! that edit says what the word is and what it was heard as. Design:
//! docs/superpowers/specs/2026-12-23-learn-from-edits-design.md.
//!
//! With "Use words on screen" on, a typed dictation into a window capture read (not excluded,
//! not a password field, not a private window) starts a watch ([`start`]): the focused field is
//! read on the watch's own thread 0.3 s after the paste, then every half second for a minute,
//! until focus leaves the field or its window, the paste can no longer be found, or the next
//! dictation is pasted. [`Watch`] finds the paste by the text just before and after it, and at
//! the end [`corrections`] compares what was pasted with what the person left there.
//!
//! A correction is 1 to 3 pasted words replaced by 1 to 3 words that make a valid, rare term
//! sounding or spelled like what it replaced, with the paste otherwise kept. More than 2 such
//! changes is a rewrite, and teaches nothing. The term is learned at once, and what it replaced
//! becomes its alias ([`super::alias`]).
//!
//! The field's text stays in memory for the watch only; nothing read is logged or stored but the
//! learned word and its alias. Logs carry counts, times and a fixed reason.

use super::phonetic::{english_keys, key_distance};
use super::terms::{fold, is_common, normalize_term};

#[cfg(windows)]
mod watch;
#[cfg(windows)]
pub(crate) use watch::start;

/// Off Windows no field is read: nothing is learned from edits.
#[cfg(not(windows))]
pub(crate) fn start(
    _pasted: String,
    _window: u64,
    _still_on: Box<dyn Fn() -> bool + Send>,
    _on_done: Box<dyn FnOnce(Vec<Correction>) + Send>,
) {
}

/// A word learned from an edit, and what it replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Correction {
    /// What the person wrote, a valid term.
    pub term: String,
    /// The pasted words it replaced, as written, when they make an alias.
    pub alias: Option<String>,
}

/// Longest paste watched, in characters. Each field read covers 2,000 on each side of the caret,
/// so the paste and the text around it stay in view wherever the caret is in it.
pub const MAX_PASTE_CHARS: usize = 1_500;
/// Characters of the field kept on each side of the paste to find it again.
const ANCHOR_CHARS: usize = 40;
/// Most words on each side of a correction.
const MAX_CORRECTION_WORDS: usize = 3;
/// More corrections than this in one paste is a rewrite: nothing is learned.
const MAX_CORRECTIONS: usize = 2;
/// Largest spelling or sound distance, over the longer of the two, between a correction and what
/// it replaced: "cube control" to kubectl is 0.29 in sound, "the tool" to Terraform 0.8.
const MAX_DISTANCE: f64 = 0.5;

/// One paste being watched: the text around it and its latest form in the field. Holds field text,
/// so it is never logged and lives only as long as the watch.
pub struct Watch {
    pasted: String,
    before: String,
    after: String,
    edited: String,
}

impl Watch {
    /// Starts watching `pasted`, given the field's text before and after the caret right after the
    /// paste. `None` when the text before the caret doesn't end with the paste (whitespace aside:
    /// an app may change line breaks, and a space may follow), or the paste is empty or longer than
    /// [`MAX_PASTE_CHARS`].
    pub fn start(pasted: &str, before_caret: &str, after_caret: &str) -> Option<Watch> {
        if pasted.chars().count() > MAX_PASTE_CHARS {
            return None;
        }
        let at = paste_start(before_caret, pasted)?;
        let earlier = &before_caret[..at];
        let skip = earlier.chars().count().saturating_sub(ANCHOR_CHARS);
        Some(Watch {
            pasted: pasted.to_string(),
            before: earlier.chars().skip(skip).collect(),
            after: after_caret.chars().take(ANCHOR_CHARS).collect(),
            edited: before_caret[at..].to_string(),
        })
    }

    /// A later read of the field around the caret. True when the paste's place is found between
    /// its anchors, still holding at least half its words: that becomes the edited text. False
    /// ends the watch, keeping the last edited text (a chat field empties when the message is
    /// sent).
    pub fn read(&mut self, around: &str) -> bool {
        let start = if self.before.is_empty() {
            Some(0)
        } else {
            around.find(&self.before).map(|at| at + self.before.len())
        };
        let Some(start) = start else {
            return false;
        };
        let end = if self.after.is_empty() {
            Some(around.len())
        } else {
            around[start..].find(&self.after).map(|at| start + at)
        };
        let Some(end) = end else {
            return false;
        };
        let region = &around[start..end];
        let pasted_chars = self.pasted.chars().count();
        if region.chars().count() > 2 * pasted_chars + 200 || !keeps_half(&self.pasted, region) {
            return false;
        }
        self.edited = region.to_string();
        true
    }

    /// What the person corrected in the paste, by its last edited form.
    pub fn corrections(&self) -> Vec<Correction> {
        corrections(&self.pasted, &self.edited)
    }
}

/// Where `pasted` starts in `before`, which must end with it, whitespace aside.
fn paste_start(before: &str, pasted: &str) -> Option<usize> {
    let wanted: Vec<char> = pasted.chars().filter(|c| !c.is_whitespace()).collect();
    let mut left = wanted.len();
    if left == 0 {
        return None;
    }
    for (at, c) in before.char_indices().rev() {
        if c.is_whitespace() {
            continue;
        }
        if c != wanted[left - 1] {
            return None;
        }
        left -= 1;
        if left == 0 {
            return Some(at);
        }
    }
    None
}

/// Whether `edited` still holds at least half of `pasted`'s words, in order.
fn keeps_half(pasted: &str, edited: &str) -> bool {
    let old = folded_words(pasted);
    let new = folded_words(edited);
    let kept = lcs_table(&old, &new)[0][0] as usize;
    kept * 2 >= old.len()
}

/// The words of `text` as they are compared: folded, without sentence punctuation at their ends,
/// so "Okonkwo." and "okonkwo" are the same word.
fn folded_words(text: &str) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    compared(&words)
}

fn compared(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| fold(trim_punctuation(w))).collect()
}

/// `table[i][j]`: the longest common subsequence of `a[i..]` and `b[j..]`.
fn lcs_table(a: &[String], b: &[String]) -> Vec<Vec<u32>> {
    let mut table = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            table[i][j] = if a[i] == b[j] {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }
    table
}

/// The changed runs between two word lists, as `(old range, new range)`: words in neither's
/// common subsequence, between kept words or the ends.
fn changes(a: &[String], b: &[String]) -> Vec<(std::ops::Range<usize>, std::ops::Range<usize>)> {
    let table = lcs_table(a, b);
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    let (mut from_i, mut from_j) = (0, 0);
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            if from_i < i || from_j < j {
                out.push((from_i..i, from_j..j));
            }
            i += 1;
            j += 1;
            from_i = i;
            from_j = j;
        } else if j < b.len() && (i == a.len() || table[i][j + 1] >= table[i + 1][j]) {
            j += 1;
        } else {
            i += 1;
        }
    }
    if from_i < i || from_j < j {
        out.push((from_i..i, from_j..j));
    }
    out
}

/// The words `pasted` had corrected in `edited` (see the module docs). Words only added or only
/// deleted are no correction; more than 2 corrections teach nothing.
pub fn corrections(pasted: &str, edited: &str) -> Vec<Correction> {
    let old: Vec<&str> = pasted.split_whitespace().collect();
    let new: Vec<&str> = edited.split_whitespace().collect();
    let replaced: Vec<_> = changes(&compared(&old), &compared(&new))
        .into_iter()
        .filter(|(a, b)| !a.is_empty() && !b.is_empty())
        .collect();
    if replaced.len() > MAX_CORRECTIONS {
        return Vec::new();
    }
    replaced
        .into_iter()
        .filter_map(|(a, b)| correction(&old[a], &new[b]))
        .collect()
}

/// `old` replaced by `new` as a correction, if it is one.
fn correction(old: &[&str], new: &[&str]) -> Option<Correction> {
    if old.len() > MAX_CORRECTION_WORDS || new.len() > MAX_CORRECTION_WORDS {
        return None;
    }
    let (old, new) = (old.join(" "), new.join(" "));
    let old = trim_punctuation(&old);
    let term = normalize_term(trim_punctuation(&new))?;
    let rare = !is_common(&term) && !term.split(' ').all(is_common);
    if fold(old) == fold(&term) || !rare || !sounds_alike(old, &term) {
        return None;
    }
    Some(Correction {
        alias: super::alias::normalize(old).map(|_| old.to_string()),
        term,
    })
}

/// `text` without sentence punctuation at its ends (a term's own `.`, as in `Node.js`, is inside).
fn trim_punctuation(text: &str) -> &str {
    text.trim_matches(|c: char| {
        matches!(
            c,
            '.' | ',' | ';' | ':' | '!' | '?' | '¡' | '¿' | '"' | '“' | '”' | '«' | '»' | '(' | ')'
        )
    })
}

/// Whether `new` could be what `old` was heard as: close in spelling (letters and digits) or in
/// sound (English Double Metaphone), within [`MAX_DISTANCE`] of the longer.
fn sounds_alike(old: &str, new: &str) -> bool {
    let letters = |s: &str| -> String { fold(s).chars().filter(|c| c.is_alphanumeric()).collect() };
    let (a, b) = (letters(old), letters(new));
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let near = |x: &str, y: &str| {
        let longest = x.chars().count().max(y.chars().count());
        longest > 0 && key_distance(x, y) as f64 / longest as f64 <= MAX_DISTANCE
    };
    if near(&a, &b) {
        return true;
    }
    let (a1, a2) = english_keys(old);
    let (b1, b2) = english_keys(new);
    [(&a1, &b1), (&a1, &b2), (&a2, &b1), (&a2, &b2)]
        .iter()
        .any(|(x, y)| !x.is_empty() && !y.is_empty() && near(x, y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn learned(pasted: &str, edited: &str) -> Vec<(String, Option<String>)> {
        corrections(pasted, edited)
            .into_iter()
            .map(|c| (c.term, c.alias))
            .collect()
    }

    fn one(term: &str, alias: &str) -> Vec<(String, Option<String>)> {
        vec![(term.to_string(), Some(alias.to_string()))]
    }

    #[test]
    fn a_misheard_name_fixed_by_hand_is_a_correction() {
        assert_eq!(
            learned(
                "Deploy it with Cube Control tomorrow.",
                "Deploy it with kubectl tomorrow."
            ),
            one("kubectl", "Cube Control")
        );
        assert_eq!(
            learned("Search runs on type sense.", "Search runs on Typesense."),
            one("Typesense", "type sense")
        );
        assert_eq!(
            learned("Hablé con Hirache ayer.", "Hablé con Iratxe ayer."),
            one("Iratxe", "Hirache")
        );
        // At the very start or end of the paste too, punctuation kept apart.
        assert_eq!(
            learned("Bryzinski called.", "Brzezinski called."),
            one("Brzezinski", "Bryzinski")
        );
        assert_eq!(
            learned("I met Shabier", "I met Xabier"),
            one("Xabier", "Shabier")
        );
    }

    #[test]
    fn rewording_common_words_and_case_teach_nothing() {
        // A rare word that sounds nothing like what it replaced: a rewording.
        assert!(learned("Use the tool now.", "Use Terraform now.").is_empty());
        // Common words, whatever they sound like.
        assert!(learned("Their plan works.", "There plan works.").is_empty());
        assert!(learned("a big cat", "a large cat").is_empty());
        // Case and accents only.
        assert!(learned("ask jose", "ask José").is_empty());
        // Only added or only deleted words, punctuation aside.
        assert!(learned("Call Okonkwo.", "Call Okonkwo tomorrow.").is_empty());
        assert!(learned("Call Okonkwo, now", "Call Okonkwo now").is_empty());
        assert!(learned("Call Okonkwo now.", "Call now.").is_empty());
        // More than 3 words on a side.
        assert!(learned("we set up the cube control here", "we kubectl here").is_empty());
        // Not a valid term.
        assert!(learned("ping Bob", "ping B@b").is_empty());
    }

    #[test]
    fn a_rewrite_teaches_nothing() {
        // Three corrections: the person rewrote the text.
        assert!(learned(
            "Hirache and Bryzinski met Shabier.",
            "Iratxe and Brzezinski met Xabier."
        )
        .is_empty());
        // Two are fine.
        assert_eq!(
            learned("Hirache and Bryzinski met.", "Iratxe and Brzezinski met.").len(),
            2
        );
    }

    #[test]
    fn a_single_common_word_replaced_learns_the_word_without_an_alias() {
        // "Mark" is a common word: no alias, or every "mark" would change.
        assert_eq!(
            learned("Ask Mark Vukovic.", "Ask Marek Vukovic."),
            vec![("Marek".to_string(), None)]
        );
    }

    #[test]
    fn the_watch_finds_the_paste_and_follows_its_edits() {
        let pasted = "Deploy it with Cube Control tomorrow.";
        let before = format!("Notes from the call.\n{pasted} ");
        let mut watch = Watch::start(pasted, &before, "\nNext line").unwrap();
        assert!(watch.corrections().is_empty());
        // The person fixes the name; the caret moves, the text around stays.
        let edited = "Notes from the call.\nDeploy it with kubectl tomorrow. \nNext line";
        assert!(watch.read(edited));
        assert_eq!(watch.corrections()[0].term, "kubectl");
        // The field empties (a chat message sent): the watch ends, keeping the last edit.
        assert!(!watch.read(""));
        assert_eq!(watch.corrections()[0].term, "kubectl");
    }

    #[test]
    fn the_paste_must_end_right_before_the_caret() {
        // Line breaks and a trailing space may differ.
        assert!(Watch::start("one\ntwo", "x one\r\ntwo ", "").is_some());
        // Typed after the paste, or a different text: no watch.
        assert!(Watch::start("one two", "one two three", "").is_none());
        assert!(Watch::start("one two", "one too", "").is_none());
        assert!(Watch::start("   ", "x   ", "").is_none());
        assert!(Watch::start(&"a ".repeat(800), &"a ".repeat(800), "").is_none());
        // The paste is the whole field: the anchors are its ends.
        let mut watch = Watch::start("Call Hirache", "Call Hirache", "").unwrap();
        assert!(watch.read("Call Iratxe"));
        assert_eq!(watch.corrections()[0].term, "Iratxe");
    }

    #[test]
    fn a_paste_mostly_gone_ends_the_watch() {
        let pasted = "one two three four five six";
        let mut watch = Watch::start(pasted, &format!("Start. {pasted}"), " End.").unwrap();
        // Most words deleted: not this paste any more.
        assert!(!watch.read("Start. one seven eight nine ten eleven End."));
        // An anchor gone.
        assert!(!watch.read("Begin. one two three four five six End."));
        // Text typed right after the paste is inside the anchors and only added.
        assert!(watch.read("Start. one two three four five six seven End."));
        assert!(watch.corrections().is_empty());
    }

    #[test]
    fn sounding_alike_separates_mishearing_from_rewording() {
        for (old, new) in [
            ("Cube Control", "kubectl"),
            ("type sense", "Typesense"),
            ("Hirache", "Iratxe"),
            ("Shabier", "Xabier"),
            ("Bryzinski", "Brzezinski"),
        ] {
            assert!(sounds_alike(old, new), "{old} -> {new}");
        }
        for (old, new) in [
            ("the tool", "Terraform"),
            ("John", "Ksenia"),
            ("my laptop", "Okonkwo"),
        ] {
            assert!(!sounds_alike(old, new), "{old} -> {new}");
        }
    }
}
