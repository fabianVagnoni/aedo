//! Puts the speaker's words back where a cleanup changed them. The prompt
//! lets the model delete fillers and repetitions and fix punctuation, capitals
//! and accents, but in a dictation that mixes English and Spanish it sometimes
//! translates one phrase ("by the way" as "por el modo") or the rest of the
//! sentence. Rejecting the whole reply would lose the cleanup everywhere else,
//! so the reply is aligned with the transcript word by word and only the
//! stretches the model changed get the transcript's words back.

use std::collections::HashSet;
use std::ops::Range;

use super::guard::{explained_words, folded_words, FILLERS};

/// Hesitation sounds, left out of a stretch put back ([`FILLERS`] without
/// "este", "o" and "sea", which are also real words).
const HESITATIONS: [&str; 13] = [
    "um", "umm", "uhm", "uh", "uhh", "eh", "ehm", "em", "er", "erm", "hmm", "mm", "ah",
];
/// Marks a word may end with.
const END_MARKS: [char; 7] = ['.', ',', ';', ':', '!', '?', '…'];
/// Marks that end a sentence, so the next word starts with a capital.
const SENTENCE_ENDS: [char; 4] = ['.', '?', '!', '…'];
/// Spanish opening marks.
const OPENERS: [char; 2] = ['¿', '¡'];

/// A stretch of the alignment: one word the same in both, or words that
/// differ (either side may be empty).
#[derive(Debug, PartialEq)]
enum Hunk {
    Same {
        raw: usize,
        reply: usize,
    },
    Changed {
        raw: Range<usize>,
        reply: Range<usize>,
    },
}

/// `reply` with the transcript's words back wherever it has a word the
/// stretch of `raw` it replaced doesn't explain (by the guard's rules: the
/// same word, a spelling, two words joined or split), and the count of
/// stretches put back. A word the reply only moved counts as explained. When
/// something is put back, words the reply dropped come back too unless they
/// were fillers, a repetition or moved. A reply with nothing to put back, or
/// with a line break (the guard judges those), is returned as it is.
pub fn repair(raw: &str, reply: &str) -> (String, usize) {
    if reply.contains(['\n', '\r']) {
        return (reply.to_string(), 0);
    }
    let raw_words: Vec<&str> = raw.split_whitespace().collect();
    let reply_words: Vec<&str> = reply.split_whitespace().collect();
    let raw_keys: Vec<String> = raw_words.iter().map(|w| key(w)).collect();
    let reply_keys: Vec<String> = reply_words.iter().map(|w| key(w)).collect();
    let hunks = align(&raw_keys, &reply_keys);
    // Words only one side has: a word the reply moved is in both sets.
    let (mut dropped, mut added) = (HashSet::new(), HashSet::new());
    for hunk in &hunks {
        if let Hunk::Changed { raw: r, reply: c } = hunk {
            dropped.extend(raw_keys[r.clone()].iter().map(String::as_str));
            added.extend(reply_keys[c.clone()].iter().map(String::as_str));
        }
    }
    let moved = |keys: &[String], other: &HashSet<&str>| {
        keys.iter()
            .all(|k| k.is_empty() || other.contains(k.as_str()))
    };
    let translated: Vec<bool> = hunks
        .iter()
        .map(|hunk| match hunk {
            Hunk::Changed { raw: r, reply: c } if !c.is_empty() => {
                !explains(&raw_words[r.clone()], &reply_words[c.clone()])
                    && !(r.is_empty() && moved(&reply_keys[c.clone()], &dropped))
            }
            _ => false,
        })
        .collect();
    if !translated.contains(&true) {
        return (reply.to_string(), 0);
    }
    let mut out: Vec<String> = Vec::new();
    let (mut restored, mut lowercase_next) = (0, false);
    for (hunk, translated) in hunks.iter().zip(translated) {
        let (r, c) = match hunk {
            Hunk::Same { raw: i, reply: j } => {
                let mut word = reply_words[*j].to_string();
                if std::mem::take(&mut lowercase_next) && starts_lowercase(raw_words[*i]) {
                    word = lowercased(&word);
                }
                out.push(word);
                continue;
            }
            Hunk::Changed { raw: r, reply: c } => (r.clone(), c.clone()),
        };
        let replied = &reply_words[c.clone()];
        let may_drop =
            || a_cleanup_may_drop(&raw_keys, r.clone()) || moved(&raw_keys[r.clone()], &added);
        if !translated && (!c.is_empty() || may_drop()) {
            lowercase_next = false;
            out.extend(replied.iter().map(|w| w.to_string()));
            continue;
        }
        restored += 1;
        lowercase_next = put_back(&mut out, &raw_words, r, replied);
    }
    (out.join(" "), restored)
}

/// Appends the transcript's `raw[r]` in place of `replied`, carrying over
/// the reply's opening mark, capital and closing mark. Returns whether the
/// next word should lose the capital it had as the first of a sentence (when
/// words the reply dropped come back before it).
fn put_back(out: &mut Vec<String>, raw: &[&str], r: Range<usize>, replied: &[&str]) -> bool {
    let closing = replied
        .last()
        .and_then(|w| w.chars().last())
        .filter(|c| END_MARKS.contains(c));
    let mut span: Vec<String> = raw[r.clone()]
        .iter()
        .filter(|w| !HESITATIONS.contains(&key(w).as_str()))
        .map(|w| w.to_string())
        .collect();
    if span.is_empty() {
        // The question or exclamation was the dropped words'.
        let mark = closing.map(|m| if matches!(m, '?' | '!') { '.' } else { m });
        if let (Some(mark), Some(last)) = (mark, out.last_mut()) {
            close_with(last, mark);
        }
        return false;
    }
    // Words the reply dropped at the end of the text go before its last mark.
    if replied.is_empty() && r.end == raw.len() && r.start > 0 {
        if let Some(last) = out.last_mut() {
            let mark = last.chars().last().filter(|c| END_MARKS.contains(c));
            if let Some(mark) = mark.filter(|m| !raw[r.start - 1].ends_with(*m)) {
                last.pop();
                close_with(span.last_mut().unwrap(), mark);
            }
        }
    }
    let sentence_start = out.last().is_none_or(|w| w.ends_with(SENTENCE_ENDS));
    let mut lowercase_next = false;
    match replied.first() {
        Some(first) => {
            if let Some(opener) = first.chars().next().filter(|c| OPENERS.contains(c)) {
                if !span[0].starts_with(OPENERS) {
                    span[0].insert(0, opener);
                }
            }
            let capital = first.chars().find(|c| c.is_alphabetic());
            if sentence_start && capital.is_some_and(char::is_uppercase) {
                span[0] = capitalized(&span[0]);
            }
        }
        // Dropped words that come back first in a sentence take its capital.
        None if sentence_start => {
            span[0] = capitalized(&span[0]);
            lowercase_next = true;
        }
        None => {}
    }
    if let Some(mark) = closing {
        close_with(span.last_mut().unwrap(), mark);
    }
    out.extend(span);
    lowercase_next
}

/// Ends `word` with `mark`: added if it has no mark, replacing a weaker one
/// (a comma, semicolon or colon before a sentence end, a period before "?"
/// or "!").
fn close_with(word: &mut String, mark: char) {
    match word.chars().last() {
        Some(last) if END_MARKS.contains(&last) => {
            let weaker = (!SENTENCE_ENDS.contains(&last) && SENTENCE_ENDS.contains(&mark))
                || (last == '.' && matches!(mark, '?' | '!'));
            if weaker {
                word.pop();
                word.push(mark);
            }
        }
        _ => word.push(mark),
    }
}

/// Whether the reply's words are explained by the transcript's words they
/// replaced.
fn explains(raw: &[&str], replied: &[&str]) -> bool {
    let fold = |words: &[&str]| folded_words(&words.join(" "));
    explained_words(&fold(raw), &fold(replied))
        .into_iter()
        .all(|said| said)
}

/// A deletion the prompt allows: fillers, or a word or phrase repeated any
/// number of times right before or after the copy that was kept.
fn a_cleanup_may_drop(keys: &[String], r: Range<usize>) -> bool {
    let dropped = &keys[r.clone()];
    if dropped
        .iter()
        .all(|k| k.is_empty() || FILLERS.contains(&k.as_str()))
    {
        return true;
    }
    (1..=dropped.len())
        .filter(|k| dropped.len().is_multiple_of(*k))
        .any(|k| {
            let unit = &dropped[..k];
            dropped.chunks(k).all(|c| c == unit)
                && (keys.get(r.end..r.end + k) == Some(unit)
                    || (r.start >= k && &keys[r.start - k..r.start] == unit))
        })
}

/// Whether the first letter of `word` is lowercase.
fn starts_lowercase(word: &str) -> bool {
    word.chars()
        .find(|c| c.is_alphabetic())
        .is_some_and(char::is_lowercase)
}

/// `word` with its first letter lowercase.
fn lowercased(word: &str) -> String {
    match word.char_indices().find(|(_, c)| c.is_alphabetic()) {
        Some((i, c)) => format!(
            "{}{}{}",
            &word[..i],
            c.to_lowercase(),
            &word[i + c.len_utf8()..]
        ),
        None => word.to_string(),
    }
}

/// A word as the alignment compares it: its folded letters and digits.
fn key(word: &str) -> String {
    folded_words(word).concat()
}

/// `word` with its first letter in capitals.
fn capitalized(word: &str) -> String {
    match word.char_indices().find(|(_, c)| c.is_alphabetic()) {
        Some((i, c)) => format!(
            "{}{}{}",
            &word[..i],
            c.to_uppercase(),
            &word[i + c.len_utf8()..]
        ),
        None => word.to_string(),
    }
}

/// The longest common subsequence of `raw` and `reply` (words without letters
/// never match), as hunks in order.
fn align(raw: &[String], reply: &[String]) -> Vec<Hunk> {
    let (n, m) = (raw.len(), reply.len());
    let mut longest = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            longest[i][j] = if !raw[i].is_empty() && raw[i] == reply[j] {
                longest[i + 1][j + 1] + 1
            } else {
                longest[i + 1][j].max(longest[i][j + 1])
            };
        }
    }
    let mut hunks = Vec::new();
    let (mut i, mut j, mut from) = (0, 0, (0, 0));
    while i < n && j < m {
        if !raw[i].is_empty() && raw[i] == reply[j] {
            if from != (i, j) {
                hunks.push(Hunk::Changed {
                    raw: from.0..i,
                    reply: from.1..j,
                });
            }
            hunks.push(Hunk::Same { raw: i, reply: j });
            i += 1;
            j += 1;
            from = (i, j);
        } else if longest[i + 1][j] >= longest[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    if from != (n, m) {
        hunks.push(Hunk::Changed {
            raw: from.0..n,
            reply: from.1..m,
        });
    }
    hunks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repaired(raw: &str, reply: &str) -> String {
        repair(raw, reply).0
    }

    #[test]
    fn a_good_cleanup_is_left_as_it_is() {
        for (raw, reply) in [
            (
                "um so i was thinking we should uh move the meeting to thursday",
                "So I was thinking we should move the meeting to Thursday.",
            ),
            (
                "we should we should probably talk to the client first",
                "We should probably talk to the client first.",
            ),
            (
                "El manajer dijo que el de Adeline es el quince de diciembre.",
                "El manager dijo que el de Adeline es el quince de diciembre.",
            ),
            ("the front end is ready", "The frontend is ready."),
        ] {
            assert_eq!(repair(raw, reply), (reply.to_string(), 0), "{raw}");
        }
    }

    /// Replies Qwen3-4B gave (2026-12-12/13), the first in the owner's use of
    /// 0.2.2.
    #[test]
    fn a_swapped_phrase_gets_the_speakers_words_back() {
        for (raw, reply, expected) in [
            (
                "Bueno, by the way, mañana tengo una call con el cliente.",
                "Bueno, por el modo, mañana tengo una call con el cliente.",
                "Bueno, by the way, mañana tengo una call con el cliente.",
            ),
            (
                "eh no te preocupes no big deal lo arreglo yo",
                "No te preocupes, no es un gran problema, lo arreglo yo.",
                "No te preocupes, no big deal, lo arreglo yo.",
            ),
            (
                "eh gracias por la respuesta lo reviso esta noche",
                "Gracias por la respuesta, la reviso esta noche.",
                "Gracias por la respuesta, lo reviso esta noche.",
            ),
            (
                "has visto mis gafas por algún lado",
                "¿Ha visto mis gafas por algún lado?",
                "¿Has visto mis gafas por algún lado?",
            ),
        ] {
            assert_eq!(repaired(raw, reply), expected);
        }
    }

    #[test]
    fn a_translated_rest_of_the_sentence_gets_the_speakers_words_back() {
        for (raw, reply, expected) in [
            (
                "by the way el meeting es a las tres",
                "By the way, the meeting is at three.",
                "By the way, el meeting es a las tres.",
            ),
            (
                "the thing is que no tengo tiempo",
                "The thing is that I don't have time.",
                "The thing is que no tengo tiempo.",
            ),
            (
                "um no sé si el sprint va a terminar a tiempo porque hay muchos tickets abiertos",
                "I don't know if the sprint will end on time because there are many open tickets.",
                "No sé si el sprint va a terminar a tiempo porque hay muchos tickets abiertos.",
            ),
            (
                "Thank you por venir, de verdad que lo aprecio mucho.",
                "Thank you for coming, I really appreciate it.",
                "Thank you por venir, de verdad que lo aprecio mucho.",
            ),
        ] {
            assert_eq!(repaired(raw, reply), expected);
        }
    }

    #[test]
    fn added_words_are_dropped() {
        assert_eq!(
            repaired("create a bash", "Create a bash script."),
            "Create a bash."
        );
    }

    /// Fillers and repetitions the cleanup dropped stay dropped next to a
    /// stretch put back.
    #[test]
    fn allowed_deletions_stay_deleted() {
        assert_eq!(
            repaired(
                "um we should we should call the client mañana",
                "We should call the client tomorrow."
            ),
            "We should call the client mañana."
        );
    }

    /// Review of the first version: words put back first in a sentence take
    /// its capital, a moved word is not a translation, longer stutters stay
    /// dropped, and the reply's sentence end wins over a comma.
    #[test]
    fn put_back_words_read_right() {
        for (raw, reply, expected) in [
            (
                "so um the meeting es mañana",
                "The meeting is tomorrow.",
                "So the meeting es mañana.",
            ),
            (
                "y bueno el meeting es mañana by the way",
                "Bueno, la reunión es mañana, por cierto.",
                "Y bueno, el meeting es mañana, by the way.",
            ),
            ("I I I think que sí", "I think that yes.", "I think que sí."),
            (
                "llámame mañana",
                "Llámame mañana, ¿vale?",
                "Llámame mañana.",
            ),
            (
                "nos vemos mañana pues hablamos luego by the way",
                "Nos vemos mañana. Hablamos luego, por cierto.",
                "Nos vemos mañana. Pues hablamos luego, by the way.",
            ),
        ] {
            assert_eq!(repaired(raw, reply), expected, "{raw}");
        }
    }

    #[test]
    fn a_moved_word_is_left_as_it_is() {
        let reply = "Tengo una call mañana.";
        assert_eq!(
            repair("mañana tengo una call", reply),
            (reply.to_string(), 0)
        );
    }

    #[test]
    fn a_reply_with_a_line_break_is_left_to_the_guard() {
        let reply = "Bueno, por el modo,\nmañana tengo una call.";
        assert_eq!(
            repair("bueno by the way mañana tengo una call", reply),
            (reply.to_string(), 0)
        );
    }

    #[test]
    fn every_fixture_expectation_is_left_as_it_is() {
        for fixtures in [
            include_str!("../../tests/fixtures/cleanup/en.jsonl"),
            include_str!("../../tests/fixtures/cleanup/es.jsonl"),
            include_str!("../../tests/fixtures/cleanup/mixed.jsonl"),
        ] {
            for line in fixtures.lines().filter(|l| !l.trim().is_empty()) {
                let fixture: serde_json::Value = serde_json::from_str(line).unwrap();
                let (raw, expected) = (
                    fixture["raw"].as_str().unwrap(),
                    fixture["expected"].as_str().unwrap(),
                );
                assert_eq!(repair(raw, expected), (expected.to_string(), 0), "{raw}");
            }
        }
    }

    /// The benchmark's two flagged outputs come back as their fixtures'
    /// expected outputs, and so does one it scored as a cleanup ("lo reviso"
    /// came back as "la reviso"); its other outputs are left as they are.
    #[test]
    fn the_benchmarks_changed_outputs_are_repaired() {
        let results: serde_json::Value = serde_json::from_str(
            include_str!(
                "../../../docs/benchmarks/cleanup-results/qwen3-4b-instruct-2507-plain.json"
            )
            .trim_start_matches('\u{feff}'),
        )
        .unwrap();
        let mut repaired = Vec::new();
        for fixture in results["fixtures"].as_array().unwrap() {
            let (raw, output, expected) = (
                fixture["raw"].as_str().unwrap(),
                fixture["output"].as_str().unwrap(),
                fixture["expected"].as_str().unwrap(),
            );
            match repair(raw, output) {
                (text, 0) => assert_eq!(text, output, "{raw}"),
                (text, _) => {
                    assert_eq!(text, expected, "{raw}");
                    repaired.push(raw);
                }
            }
        }
        assert_eq!(
            repaired,
            [
                "eh gracias por la respuesta lo reviso esta noche",
                "Thank you por venir, de verdad que lo aprecio mucho.",
                "eh no te preocupes no big deal lo arreglo yo",
            ]
        );
    }

    #[test]
    fn empty_and_unworded_input_is_safe() {
        assert_eq!(repair("", ""), (String::new(), 0));
        assert_eq!(repair("hola", ""), (String::new(), 0));
        assert_eq!(repair("—", "¿?"), ("¿?".to_string(), 0));
    }
}
