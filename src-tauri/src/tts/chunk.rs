//! Splitting text into chunks that start speaking quickly.
//!
//! The engine synthesizes one chunk at a time and the player starts on the
//! first, so the first chunk is short: about 5 words take 250 ms on the GPU,
//! 12 words 510 to 530 ms (`docs/benchmarks/tts.md`). The second is capped at
//! 12 words so its synthesis finishes while the first plays; later ones at 40.

/// Longest first sentence kept whole as the first chunk.
const FIRST_WHOLE_MAX: usize = 6;
/// Words in a first chunk cut without a punctuation mark.
const FIRST_CUT: usize = 5;
/// Window (in words, inclusive) in which a first chunk may end at a comma,
/// semicolon or colon.
const FIRST_PUNCT_WINDOW: std::ops::RangeInclusive<usize> = 4..=8;
/// Cap of the second chunk, in words.
const SECOND_CAP: usize = 12;
/// Cap of every later chunk, in words.
const LATER_CAP: usize = 40;

/// Splits `text` into the chunks to synthesize and play in order. Text with
/// no letter or digit gives no chunks.
pub fn split_for_speech(text: &str) -> Vec<String> {
    let mut sentences: std::collections::VecDeque<Vec<String>> = text
        .lines()
        .flat_map(|line| sentences(&speakable(line)))
        .map(|s| s.split_whitespace().map(str::to_string).collect())
        .collect();

    let mut chunks: Vec<Vec<String>> = Vec::new();
    if let Some(first) = sentences.pop_front() {
        let (head, rest) = split_first(first);
        chunks.push(head);
        if !rest.is_empty() {
            sentences.push_front(rest);
        }
    }

    let mut buf: Vec<String> = Vec::new();
    for sentence in sentences {
        if !buf.is_empty() && buf.len() + sentence.len() <= cap(chunks.len()) {
            buf.extend(sentence);
            continue;
        }
        if !buf.is_empty() {
            chunks.push(std::mem::take(&mut buf));
        }
        buf = sentence;
        while buf.len() > cap(chunks.len()) {
            let at = cut_point(&buf, cap(chunks.len()));
            let rest = buf.split_off(at);
            chunks.push(std::mem::replace(&mut buf, rest));
        }
    }
    if !buf.is_empty() {
        chunks.push(buf);
    }
    chunks.into_iter().map(|words| words.join(" ")).collect()
}

/// The word cap of chunk number `index` (0 is the first, cut apart by
/// [`split_first`]).
fn cap(index: usize) -> usize {
    if index <= 1 {
        SECOND_CAP
    } else {
        LATER_CAP
    }
}

fn ends_clause(word: &str) -> bool {
    word.ends_with([',', ';', ':'])
}

/// Splits the first sentence into the first chunk and the rest.
fn split_first(mut words: Vec<String>) -> (Vec<String>, Vec<String>) {
    if words.len() <= FIRST_WHOLE_MAX {
        return (words, Vec::new());
    }
    let at = words
        .iter()
        .enumerate()
        .map(|(i, w)| (i + 1, w))
        .find(|(n, w)| FIRST_PUNCT_WINDOW.contains(n) && ends_clause(w))
        .map_or(FIRST_CUT, |(n, _)| n);
    if words.len() - at <= 1 {
        return (words, Vec::new()); // never leave a one-word tail
    }
    let rest = words.split_off(at);
    (words, rest)
}

/// Where to cut a sentence longer than `cap` words: after the last comma,
/// semicolon or colon in the second half of the first `cap` words, else
/// after `cap` words; never leaving a one-word tail.
fn cut_point(words: &[String], cap: usize) -> usize {
    let mut at = (cap / 2..=cap)
        .rev()
        .find(|&n| ends_clause(&words[n - 1]))
        .unwrap_or(cap);
    if words.len() - at == 1 {
        at -= 1;
    }
    at
}

/// A markdown link, `[text](url)`, and a URL in angle brackets, `<url>`.
static LINKS: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"(?i)\[([^\[\]]*)\]\([^()\s]*\)|<(?:https?://|www\.)[^<>\s]*>")
        .expect("valid regex")
});

/// Replaces each URL in a line with the word "link", keeping the
/// punctuation that follows it. A markdown link is spoken by its text (or
/// as "link" without one).
fn speakable(line: &str) -> String {
    let line = LINKS.replace_all(line, |link: &regex::Captures| match link.get(1) {
        Some(text) if has_content(text.as_str()) => text.as_str().to_string(),
        _ => "link".to_string(),
    });
    line.split_whitespace()
        .map(|token| {
            let body = token.trim_start_matches(['(', '[', '"', '\'', '“', '‘']);
            let lower = body.to_ascii_lowercase();
            if lower.starts_with("http://")
                || lower.starts_with("https://")
                || lower.starts_with("www.")
            {
                let open = &token[..token.len() - body.len()];
                let trimmed = body.trim_end_matches([
                    '.', ',', ';', ':', '!', '?', ')', ']', '"', '\'', '”', '’',
                ]);
                format!("{open}link{}", &body[trimmed.len()..])
            } else {
                token.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn has_content(s: &str) -> bool {
    s.chars().any(char::is_alphanumeric)
}

/// Splits one line into sentences at `.!?…` followed by a space or the end,
/// and before a Spanish `¡` or `¿`. Pieces with no letter or digit are
/// dropped.
fn sentences(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if matches!(c, '¡' | '¿') && has_content(&cur) {
            out.push(std::mem::take(&mut cur));
        }
        cur.push(c);
        if matches!(c, '.' | '!' | '?' | '…') {
            while let Some(&n) = chars.peek() {
                if matches!(
                    n,
                    '.' | '!' | '?' | '…' | '"' | '\'' | '”' | '’' | ')' | ']'
                ) {
                    cur.push(n);
                    chars.next();
                } else {
                    break;
                }
            }
            if chars.peek().is_none_or(|n| n.is_whitespace()) {
                out.push(std::mem::take(&mut cur));
            }
        }
    }
    out.push(cur);
    out.retain(|s| has_content(s));
    join_one_word_sentences(out)
}

/// Joins each one-word sentence ("Dr.", "1.") to the sentence after it on
/// the same line: alone, it would be spoken as a sentence.
fn join_one_word_sentences(sentences: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(sentences.len());
    let mut pending: Option<String> = None;
    for sentence in sentences {
        let sentence = match pending.take() {
            Some(word) => format!("{} {}", word.trim_end(), sentence.trim_start()),
            None => sentence,
        };
        if sentence.split_whitespace().count() == 1 {
            pending = Some(sentence);
        } else {
            out.push(sentence);
        }
    }
    out.extend(pending);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace()
            .filter(|w| w.chars().any(char::is_alphanumeric))
            .map(|w| w.to_lowercase())
            .collect()
    }

    fn count(s: &str) -> usize {
        s.split_whitespace().count()
    }

    fn numbered(n: usize) -> String {
        (1..=n)
            .map(|i| format!("w{i}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn assert_lossless(input: &str) {
        let chunks = split_for_speech(input);
        assert_eq!(words(&chunks.join(" ")), words(input), "{chunks:?}");
    }

    #[test]
    fn empty_and_symbol_only_text_gives_no_chunks() {
        assert!(split_for_speech("").is_empty());
        assert!(split_for_speech("   \n\t ").is_empty());
        assert!(split_for_speech("🙂 *** ---").is_empty());
    }

    #[test]
    fn a_short_first_sentence_is_the_first_chunk_as_is() {
        let chunks = split_for_speech("Hello there, friend. This is the second sentence.");
        assert_eq!(chunks[0], "Hello there, friend.");
    }

    #[test]
    fn a_six_word_first_sentence_is_not_cut() {
        let chunks = split_for_speech("One two three four five six. Seven eight.");
        assert_eq!(chunks[0], "One two three four five six.");
    }

    #[test]
    fn the_first_chunk_of_a_long_sentence_has_at_most_6_words() {
        let chunks = split_for_speech(&format!("{}.", numbered(50)));
        assert!(count(&chunks[0]) <= 6, "{chunks:?}");
        assert_eq!(count(&chunks[0]), 5);
    }

    #[test]
    fn the_first_chunk_is_cut_at_a_comma_after_word_3() {
        let chunks =
            split_for_speech("When the meeting finally ended, everyone went home to sleep.");
        assert_eq!(chunks[0], "When the meeting finally ended,");
        let chunks = split_for_speech("Well, the meeting finally ended and everyone went home.");
        assert_eq!(
            count(&chunks[0]),
            5,
            "a comma after word 1 is too early: {chunks:?}"
        );
    }

    #[test]
    fn the_first_chunk_is_cut_at_a_semicolon_or_colon() {
        let chunks = split_for_speech("There was one rule; never open the old door at night.");
        assert_eq!(chunks[0], "There was one rule;");
        let chunks = split_for_speech("The recipe needs three things: flour, eggs and milk.");
        assert_eq!(chunks[0], "The recipe needs three things:");
    }

    #[test]
    fn a_comma_after_word_8_is_ignored() {
        let chunks = split_for_speech("One two three four five six seven eight nine, ten eleven.");
        assert_eq!(count(&chunks[0]), 5, "{chunks:?}");
    }

    #[test]
    fn a_one_word_tail_is_merged_back() {
        // Cut at the comma after word 6 would leave "seven." alone.
        let chunks = split_for_speech("One two three four five six, seven. Next sentence here.");
        assert_eq!(chunks[0], "One two three four five six, seven.");
        for chunk in &chunks {
            assert!(count(chunk) > 1, "{chunks:?}");
        }
        // 5 + 12 + 41 words: the last cut must leave 2 words, not 1.
        let chunks = split_for_speech(&numbered(58));
        assert!(count(chunks.last().unwrap()) > 1, "{chunks:?}");
    }

    #[test]
    fn the_second_chunk_has_at_most_12_words() {
        let chunks = split_for_speech(&format!("{}.", numbered(80)));
        assert!(chunks.len() >= 3);
        assert!(count(&chunks[1]) <= 12, "{chunks:?}");
        let chunks = split_for_speech(
            "Hi. Short one. Another short one here. And one more. Yet another. The end of it.",
        );
        assert!(count(&chunks[1]) <= 12, "{chunks:?}");
    }

    #[test]
    fn later_chunks_have_at_most_40_words() {
        let chunks = split_for_speech(&format!("{}.", numbered(200)));
        for chunk in &chunks[2..] {
            assert!(count(chunk) <= 40, "{chunk}");
        }
        assert!(count(&chunks[2]) >= 30, "chunks should be filled, not tiny");
    }

    #[test]
    fn short_sentences_are_merged_up_to_the_cap() {
        let text = (0..30).map(|_| "It is fine.").collect::<Vec<_>>().join(" ");
        let chunks = split_for_speech(&text);
        // 30 sentences of 3 words: first 3, then 12, then 36-ish chunks of 39.
        assert!(chunks.len() <= 4, "{chunks:?}");
        assert_lossless(&text);
    }

    #[test]
    fn no_words_are_lost_or_reordered() {
        assert_lossless(&format!(
            "{}. {}, {}; {}!",
            numbered(50),
            numbered(13),
            numbered(9),
            numbered(70)
        ));
        assert_lossless("Hello. ¿Qué tal? Fine.");
        assert_lossless(
            "Uno dos tres cuatro cinco seis siete ocho nueve diez once doce trece catorce quince.",
        );
        assert_lossless("Line one is here\nLine two is here too\n\nLine three");
    }

    #[test]
    fn urls_are_spoken_as_link() {
        let chunks = split_for_speech("Visit https://example.com/a?b=c now.");
        let joined = chunks.join(" ");
        assert!(joined.contains("link"), "{joined}");
        assert!(!joined.contains("https"), "{joined}");
        assert_eq!(joined, "Visit link now.");
        let joined = split_for_speech("See www.example.com, then (https://x.org/y).").join(" ");
        assert!(
            !joined.contains("example") && !joined.contains("x.org"),
            "{joined}"
        );
        assert!(joined.contains("link"));
    }

    #[test]
    fn mixed_language_text_keeps_every_word() {
        let chunks = split_for_speech("Hello. ¿Qué tal? Fine.");
        assert!(chunks.len() <= 3);
        assert_lossless("Hello. ¿Qué tal? Fine.");
    }

    #[test]
    fn spanish_inverted_marks_start_a_sentence() {
        let chunks = split_for_speech("Hola amigo ¿cómo estás hoy? Bien, gracias.");
        assert_eq!(chunks[0], "Hola amigo");
        assert!(chunks[1].starts_with("¿cómo"), "{chunks:?}");
        let chunks = split_for_speech("¡Qué día! ¿Vamos al parque? Sí.");
        assert!(chunks.iter().all(|c| !c.starts_with(' ')));
        assert_eq!(chunks.join(" "), "¡Qué día! ¿Vamos al parque? Sí.");
    }

    #[test]
    fn newlines_end_sentences() {
        let chunks = split_for_speech("First line\nSecond line");
        assert_eq!(chunks.join(" "), "First line Second line");
        assert_eq!(chunks[0], "First line");
    }

    #[test]
    fn decimals_and_ellipses_are_handled() {
        let chunks = split_for_speech("Pi is 3.14 today… and tomorrow too.");
        assert_eq!(chunks[0], "Pi is 3.14 today…");
    }

    /// Review fix: an abbreviation or a list number is no sentence of its
    /// own; alone as a chunk it would be spoken as one, with a full stop.
    #[test]
    fn a_one_word_sentence_joins_the_next_one() {
        let chunks = split_for_speech("Dr. Smith is here. He will see you now.");
        assert_eq!(chunks[0], "Dr. Smith is here.");
        let chunks = split_for_speech(
            "1. Buy milk and eggs.
2. Call home.",
        );
        assert_eq!(chunks[0], "1. Buy milk and eggs.");
        assert!(chunks.iter().all(|c| count(c) > 1), "{chunks:?}");
        // A one-word line stays its own sentence, and so does a last one.
        let chunks = split_for_speech(
            "Introduction
The text starts here.",
        );
        assert_eq!(chunks[0], "Introduction");
        let chunks = split_for_speech("This is the end. Bye.");
        assert_eq!(chunks.join(" "), "This is the end. Bye.");
        assert_lossless("Mr. and Mrs. Smith went to St. Louis. Fine.");
    }

    /// Review fix: a URL in angle brackets is a link, and a markdown link is
    /// spoken by its text.
    #[test]
    fn bracketed_and_markdown_links_are_spoken_as_link_or_their_text() {
        assert_eq!(
            split_for_speech("See <https://example.com/a?b=c> now.").join(" "),
            "See link now."
        );
        assert_eq!(
            split_for_speech("Read [the docs](https://x.org/d) today.").join(" "),
            "Read the docs today."
        );
        assert_eq!(
            split_for_speech("Open [https://x.org](https://x.org), then wait.").join(" "),
            "Open link, then wait."
        );
        assert_eq!(
            split_for_speech("A [](https://x.org/y) here.").join(" "),
            "A link here."
        );
        // Not links: kept as they are.
        assert_eq!(
            split_for_speech("Use a < b and [x] (y) here.").join(" "),
            "Use a < b and [x] (y) here."
        );
    }

    #[test]
    fn whitespace_is_normalized() {
        let chunks = split_for_speech("  Hello \t  world.  ");
        assert_eq!(chunks, vec!["Hello world."]);
    }
}
