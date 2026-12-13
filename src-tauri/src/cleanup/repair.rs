//! Puts the speaker's words back where a cleanup changed them. The prompt
//! lets the model delete fillers and repetitions and fix punctuation, capitals
//! and accents, but in a dictation that mixes English and Spanish it sometimes
//! translates one phrase ("by the way" as "por el modo") or the rest of the
//! sentence. Rejecting the whole reply would lose the cleanup everywhere else,
//! so the reply is aligned with the transcript word by word and only the
//! stretches the model changed get the transcript's words back.

use std::ops::Range;

use super::guard::{explained_words, folded_words, FILLERS};

/// Hesitation sounds, dropped from a stretch put back (the start of
/// [`FILLERS`]: the rest, "este", "o" and "sea", are also real words).
const HESITATIONS: &[&str] = FILLERS.split_at(13).0;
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
/// stretches put back. When something is put back, words the reply dropped
/// come back too unless they were fillers or a repetition. A reply with
/// nothing to put back is returned as it is.
pub fn repair(raw: &str, reply: &str) -> (String, usize) {
    let raw_words: Vec<&str> = raw.split_whitespace().collect();
    let reply_words: Vec<&str> = reply.split_whitespace().collect();
    let raw_keys: Vec<String> = raw_words.iter().map(|w| key(w)).collect();
    let reply_keys: Vec<String> = reply_words.iter().map(|w| key(w)).collect();
    let hunks = align(&raw_keys, &reply_keys);
    let translated: Vec<bool> = hunks
        .iter()
        .map(|hunk| match hunk {
            Hunk::Changed { raw: r, reply: c } if !c.is_empty() => {
                !explains(&raw_words[r.clone()], &reply_words[c.clone()])
            }
            _ => false,
        })
        .collect();
    if !translated.contains(&true) {
        return (reply.to_string(), 0);
    }
    let mut out: Vec<String> = Vec::new();
    let mut restored = 0;
    for (hunk, translated) in hunks.iter().zip(translated) {
        let (r, c) = match hunk {
            Hunk::Same { reply: j } => {
                out.push(reply_words[*j].to_string());
                continue;
            }
            Hunk::Changed { raw: r, reply: c } => (r.clone(), c.clone()),
        };
        let replied = &reply_words[c.clone()];
        if !translated && (!c.is_empty() || a_cleanup_may_drop(&raw_keys, r.clone())) {
            out.extend(replied.iter().map(|w| w.to_string()));
            continue;
        }
        restored += 1;
        put_back(&mut out, &raw_words, r, replied);
    }
    (out.join(" "), restored)
}

/// Appends the transcript's `raw[r]` in place of `replied`, carrying over
/// the reply's opening mark, capital and closing mark.
fn put_back(out: &mut Vec<String>, raw: &[&str], r: Range<usize>, replied: &[&str]) {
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
        if let (Some(mark), Some(last)) = (closing, out.last_mut()) {
            if !last.ends_with(END_MARKS) {
                last.push(mark);
            }
        }
        return;
    }
    // Words the reply dropped at the end of a sentence go before its mark.
    if replied.is_empty() && r.start > 0 {
        if let Some(last) = out.last_mut() {
            let mark = last.chars().last().filter(|c| END_MARKS.contains(c));
            if let Some(mark) = mark.filter(|m| !raw[r.start - 1].ends_with(*m)) {
                last.pop();
                if !span[span.len() - 1].ends_with(END_MARKS) {
                    span.last_mut().unwrap().push(mark);
                }
            }
        }
    }
    if let Some(first) = replied.first() {
        if let Some(opener) = first.chars().next().filter(|c| OPENERS.contains(c)) {
            if !span[0].starts_with(OPENERS) {
                span[0].insert(0, opener);
            }
        }
        let sentence_start = out.last().is_none_or(|w| w.ends_with(SENTENCE_ENDS));
        let capital = first.chars().find(|c| c.is_alphabetic());
        if sentence_start && capital.is_some_and(char::is_uppercase) {
            span[0] = capitalized(&span[0]);
        }
    }
    if let Some(mark) = closing {
        if !span[span.len() - 1].ends_with(END_MARKS) {
            span.last_mut().unwrap().push(mark);
        }
    }
    out.extend(span);
}

/// Whether the reply's words are explained by the transcript's words they
/// replaced.
fn explains(raw: &[&str], replied: &[&str]) -> bool {
    let fold = |words: &[&str]| folded_words(&words.join(" "));
    explained_words(&fold(raw), &fold(replied))
        .into_iter()
        .all(|said| said)
}

/// A deletion the prompt allows: fillers, or words repeated right before or
/// after them.
fn a_cleanup_may_drop(keys: &[String], r: Range<usize>) -> bool {
    let dropped = &keys[r.clone()];
    if dropped
        .iter()
        .all(|k| k.is_empty() || FILLERS.contains(&k.as_str()))
    {
        return true;
    }
    let n = r.len();
    keys.get(r.end..r.end + n) == Some(dropped)
        || (r.start >= n && &keys[r.start - n..r.start] == dropped)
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
            hunks.push(Hunk::Same { reply: j });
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
