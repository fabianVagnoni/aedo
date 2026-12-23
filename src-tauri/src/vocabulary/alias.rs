//! Aliases of learned words (issue #4): what a word learned from the person's edit was heard as,
//! such as "cube control" for kubectl. Some misses never sound or spell close enough for the
//! corrector ("type sense" for Typesense); an alias writes the word wherever the decoder writes
//! exactly those words again.
//!
//! An alias is 1 to 3 words, folded (lowercase, no accents), at most 40 characters, and never a
//! single common word: "mark" for Marc would rewrite every "mark". It lives with its learned word
//! in `vocabulary.json` and goes when the word is removed.

use std::ops::Range;

use super::terms::{fold, is_common};

/// Most words in an alias.
pub const MAX_ALIAS_WORDS: usize = 3;
/// Longest alias, in characters.
const MAX_ALIAS_CHARS: usize = 40;

/// The alias form of `raw`: its words folded and joined by one space. `None` when it has no
/// words, more than 3, more than 40 characters, or is one common word.
pub fn normalize(raw: &str) -> Option<String> {
    let words: Vec<String> = words(raw).into_iter().map(|(_, word)| word).collect();
    if words.is_empty() || words.len() > MAX_ALIAS_WORDS {
        return None;
    }
    let alias = words.join(" ");
    if alias.chars().count() > MAX_ALIAS_CHARS || (words.len() == 1 && is_common(&alias)) {
        return None;
    }
    Some(alias)
}

/// `text` with each alias replaced by its term, as the term is spelled: whole words, ignoring
/// case and accents, with only whitespace between an alias's words. Left to right, never
/// overlapping; where two aliases start at one word, the longer wins. `aliases` are
/// `(alias, term)` with the alias already [`normalize`]d.
pub fn apply(text: &str, aliases: &[(String, String)]) -> String {
    if aliases.is_empty() {
        return text.to_string();
    }
    let aliases: Vec<(Vec<&str>, &str)> = aliases
        .iter()
        .map(|(alias, term)| (alias.split(' ').collect(), term.as_str()))
        .collect();
    let words = words(text);
    let spaced = |i: usize| text[words[i].0.end..words[i + 1].0.start].trim().is_empty();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    let mut i = 0;
    while i < words.len() {
        let mut best: Option<(usize, &str)> = None;
        for (alias, term) in &aliases {
            let n = alias.len();
            let fits = i + n <= words.len()
                && (0..n).all(|k| words[i + k].1 == alias[k])
                && (i..i + n - 1).all(spaced);
            if fits && best.is_none_or(|(longest, _)| n > longest) {
                best = Some((n, term));
            }
        }
        match best {
            Some((n, term)) => {
                out.push_str(&text[at..words[i].0.start]);
                out.push_str(term);
                at = words[i + n - 1].0.end;
                i += n;
            }
            None => i += 1,
        }
    }
    out.push_str(&text[at..]);
    out
}

/// The words of `text` (runs of letters, digits and `_`), each with its byte range, folded.
fn words(text: &str) -> Vec<(Range<usize>, String)> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        match (word(c), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push((s..i, fold(&text[s..i])));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push((s..text.len(), fold(&text[s..])));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(a, t)| (normalize(a).unwrap(), t.to_string()))
            .collect()
    }

    #[test]
    fn aliases_are_folded_short_and_never_one_common_word() {
        assert_eq!(normalize("Cube  Control"), Some("cube control".into()));
        assert_eq!(normalize("Hirache."), Some("hirache".into()));
        assert_eq!(normalize("Ánxel"), Some("anxel".into()));
        // One common word would rewrite everyday text.
        assert_eq!(normalize("mark"), None);
        assert_eq!(normalize("the"), None);
        // Common words together are rare enough by accident.
        assert_eq!(normalize("type sense"), Some("type sense".into()));
        assert_eq!(normalize("a b c d"), None);
        assert_eq!(normalize("..."), None);
        assert_eq!(normalize(&"x".repeat(41)), None);
    }

    #[test]
    fn an_alias_writes_its_term_as_whole_words() {
        let aliases = pairs(&[("cube control", "kubectl"), ("type sense", "Typesense")]);
        assert_eq!(
            apply("Run Cube Control, then type sense.", &aliases),
            "Run kubectl, then Typesense."
        );
        // Accents and case don't matter; the term keeps its own spelling.
        assert_eq!(apply("CUBE CÓNTROL now", &aliases), "kubectl now");
        // Not inside other words, nor across punctuation.
        assert_eq!(
            apply("cubes control; cube, control; recube control", &aliases),
            "cubes control; cube, control; recube control"
        );
        // Whitespace between the words may be any.
        assert_eq!(apply("cube\n  control", &aliases), "kubectl");
        assert_eq!(apply("no aliases here", &[]), "no aliases here");
    }

    #[test]
    fn the_longer_alias_wins_and_matches_never_overlap() {
        let aliases = pairs(&[
            ("zolb", "Zolbe"),
            ("zolb quen", "Zolquen"),
            ("quen trav", "Quentrav"),
        ]);
        assert_eq!(apply("zolb quen trav", &aliases), "Zolquen trav");
        assert_eq!(apply("zolb, quen trav", &aliases), "Zolbe, Quentrav");
    }
}
