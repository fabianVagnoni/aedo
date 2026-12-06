//! The corrector (spec 5.7): after transcription, rewrites misheard names to the spelling the
//! user listed ("Xyphrex" becomes "Zyphrex") and never touches ordinary words.
//!
//! Two rules decide a match. The same-letters rule fixes form only ("Use Effect" to
//! `useEffect`). The phonetic rule fixes sound-alikes, and is gated hard: neither end of the
//! span may be a common word, digits must agree, and both the sound and the spelling must be
//! close. Everything outside a replaced span is kept byte for byte.

use super::phonetic::{english_keys, key_distance};
use super::terms::{fold, is_common, normalize_term, spoken_parts};
use std::collections::HashMap;
use std::ops::Range;

/// The thresholds. Task 6 sweeps them without relinking.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// Largest key edit distance when both keys are at least `min_long_key` long.
    pub max_key_distance_long: usize,
    /// Keys shorter than this must be equal.
    pub min_long_key: usize,
    /// Largest normalized Levenshtein distance between the folded letters.
    pub max_spelling_distance: f64,
}

pub const DEFAULT_PARAMS: Params = Params {
    max_key_distance_long: 1,
    min_long_key: 4,
    max_spelling_distance: 0.5,
};

/// Longest span, in tokens.
const MAX_SPAN_TOKENS: usize = 3;

struct TermInfo {
    /// The term as listed (whitespace collapsed).
    text: String,
    /// Digits only.
    digits: String,
    /// Folded letters only.
    letters: String,
    /// Folded letters and digits of each spoken part (`useEffect` gives `use`, `effect`).
    parts: Vec<String>,
    /// The term ends in `'s`, so a possessive in the text is part of what it matches.
    possessive: bool,
    /// English Double Metaphone keys of the spoken parts, joined.
    keys: (String, String),
}

/// A corrector built once per term list.
pub struct Corrector {
    params: Params,
    terms: Vec<TermInfo>,
    /// `alnum` to the terms that have it, in list order.
    by_alnum: HashMap<String, Vec<usize>>,
}

struct Token {
    /// Byte range of the whole token.
    start: usize,
    end: usize,
    /// End of the token without a trailing `'s` or `’s`.
    core_end: usize,
}

struct Candidate {
    score: f64,
    tokens: usize,
    first: usize,
    term: usize,
    /// Put the text's `'s` back after the term (the term did not match it).
    keep_suffix: bool,
}

/// Where a span sits.
struct Context {
    /// Tokens in the span.
    n: usize,
    /// Index of its first token, and whether that token is a common word.
    first: usize,
    first_common: bool,
}

/// What a span says, for one reading of its last token (with or without its possessive).
struct View {
    alnum: String,
    digits: String,
    letters: String,
    joined: String,
    /// Folded letters and digits of each token.
    parts: Vec<String>,
    /// Whether the last token is a common word.
    last_common: bool,
}

impl View {
    fn new(prefix: &[&str], last: &str, last_common: bool) -> View {
        let mut view = View {
            alnum: String::new(),
            digits: String::new(),
            letters: String::new(),
            joined: String::new(),
            parts: Vec::with_capacity(prefix.len() + 1),
            last_common,
        };
        for piece in prefix.iter().copied().chain([last]) {
            let alnum = alnum_of(piece);
            view.alnum.push_str(&alnum);
            view.parts.push(alnum);
            view.digits.push_str(&digits_of(piece));
            view.letters.push_str(&letters_of(piece));
            view.joined.push_str(piece);
        }
        view
    }
}

/// Whether a token is an ordinary word. Curly apostrophes count as straight ones, since the
/// lists hold straight contractions. A hyphenated token is common when the whole is, or when
/// every part is (`follow-up`, `e-mail`).
fn token_is_common(token: &str) -> bool {
    let token = token.replace(['’', '‘'], "'");
    if is_common(&token) {
        return true;
    }
    if !token.contains('-') {
        return false;
    }
    let parts: Vec<&str> = token.split('-').filter(|p| !p.is_empty()).collect();
    parts.len() > 1 && parts.iter().all(|p| is_common(p))
}

fn is_token_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '\'' | '’' | '-' | '_')
}

fn is_edge_trim(c: char) -> bool {
    matches!(c, '\'' | '’' | '-')
}

/// Maximal runs of letters, digits, apostrophes, hyphens and underscores. A leading or
/// trailing apostrophe or hyphen is left out of the token.
fn tokenize(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut run_start: Option<usize> = None;
    let push = |from: usize, to: usize, tokens: &mut Vec<Token>| {
        let run = &text[from..to];
        let trimmed = run.trim_matches(is_edge_trim);
        if !trimmed.chars().any(char::is_alphanumeric) {
            return;
        }
        let start = from + (run.len() - run.trim_start_matches(is_edge_trim).len());
        let end = start + trimmed.len();
        let mut core_end = end;
        for suffix in ["'s", "’s", "'S", "’S"] {
            if trimmed.len() > suffix.len() && trimmed.ends_with(suffix) {
                core_end = end - suffix.len();
                break;
            }
        }
        tokens.push(Token {
            start,
            end,
            core_end,
        });
    };
    for (i, c) in text.char_indices() {
        if is_token_char(c) {
            run_start.get_or_insert(i);
        } else if let Some(s) = run_start.take() {
            push(s, i, &mut tokens);
        }
    }
    if let Some(s) = run_start {
        push(s, text.len(), &mut tokens);
    }
    tokens
}

fn alnum_of(s: &str) -> String {
    fold(s).chars().filter(|c| c.is_alphanumeric()).collect()
}

fn letters_of(s: &str) -> String {
    fold(s).chars().filter(|c| c.is_alphabetic()).collect()
}

fn digits_of(s: &str) -> String {
    s.chars().filter(|c| c.is_numeric()).collect()
}

/// Edit distance over the longer length.
fn spelling_distance(a: &str, b: &str) -> f64 {
    let longest = a.chars().count().max(b.chars().count());
    if longest == 0 {
        return 1.0;
    }
    strsim::levenshtein(a, b) as f64 / longest as f64
}

impl Corrector {
    /// Invalid terms are skipped. Keys are computed here, once, over the spoken parts joined.
    pub fn new(terms: &[String], params: Params) -> Corrector {
        let mut infos = Vec::new();
        let mut by_alnum: HashMap<String, Vec<usize>> = HashMap::new();
        for raw in terms {
            let Some(text) = normalize_term(raw) else {
                continue;
            };
            let spoken = spoken_parts(&text);
            let joined: String = spoken.concat();
            let alnum = alnum_of(&text);
            by_alnum.entry(alnum).or_default().push(infos.len());
            infos.push(TermInfo {
                digits: digits_of(&text),
                letters: letters_of(&text),
                parts: spoken.iter().map(|p| alnum_of(p)).collect(),
                possessive: text.ends_with("'s") || text.ends_with("'S"),
                keys: english_keys(&joined),
                text,
            });
        }
        Corrector {
            params,
            terms: infos,
            by_alnum,
        }
    }

    /// The smallest key distance over the four primary/alternate pairings, when it passes the
    /// key gate: within `max_key_distance_long` if both keys of a pair achieving it are at
    /// least `min_long_key` long, equal otherwise.
    fn key_gate(&self, span: &(String, String), term: &(String, String)) -> Option<usize> {
        if span.0.is_empty() || term.0.is_empty() {
            return None;
        }
        let mut pairs: Vec<(usize, bool)> = Vec::with_capacity(4);
        for s in [&span.0, &span.1] {
            for t in [&term.0, &term.1] {
                let long = s.chars().count() >= self.params.min_long_key
                    && t.chars().count() >= self.params.min_long_key;
                pairs.push((key_distance(s, t), long));
            }
        }
        let min = pairs.iter().map(|p| p.0).min()?;
        let ok = pairs.iter().any(|&(d, long)| {
            d == min
                && if long {
                    d <= self.params.max_key_distance_long
                } else {
                    d == 0
                }
        });
        ok.then_some(min)
    }

    /// Adds the candidates for one span reading. `possessive` limits it to terms that do
    /// (`Some(true)`) or do not (`Some(false)`) end in `'s`.
    fn consider(
        &self,
        view: &View,
        ctx: &Context,
        possessive: Option<bool>,
        keep_suffix: bool,
        out: &mut Vec<Candidate>,
    ) {
        let n = ctx.n;
        let eligible = |term: &TermInfo| possessive.is_none_or(|p| term.possessive == p);
        let mut same: Vec<usize> = Vec::new();
        if let Some(ids) = self.by_alnum.get(&view.alnum) {
            for &t in ids {
                let term = &self.terms[t];
                // More than one token must line up with the term's spoken parts, one to one,
                // so "in a" is never "Ina" and "a 4" is never "A4".
                if !eligible(term) || (n > 1 && term.parts != view.parts) {
                    continue;
                }
                same.push(t);
                // A single common word that differs from the term only in case or accents
                // is the ordinary word, not the name.
                if n == 1 && view.last_common && fold(&view.joined) == fold(&term.text) {
                    continue;
                }
                out.push(Candidate {
                    score: 0.0,
                    tokens: n,
                    first: ctx.first,
                    term: t,
                    keep_suffix,
                });
            }
        }

        let first_common = if n == 1 {
            view.last_common
        } else {
            ctx.first_common
        };
        if first_common || view.last_common || view.letters.is_empty() {
            return;
        }
        let mut span_keys: Option<(String, String)> = None;
        for (t, term) in self.terms.iter().enumerate() {
            if !eligible(term) || term.digits != view.digits || same.contains(&t) {
                continue;
            }
            let spelling = spelling_distance(&view.letters, &term.letters);
            if spelling > self.params.max_spelling_distance {
                continue;
            }
            let keys = span_keys.get_or_insert_with(|| english_keys(&view.joined));
            if let Some(distance) = self.key_gate(keys, &term.keys) {
                out.push(Candidate {
                    score: distance as f64 + spelling,
                    tokens: n,
                    first: ctx.first,
                    term: t,
                    keep_suffix,
                });
            }
        }
    }

    /// The corrected text: `text` with every [`replacements`](Self::replacements) applied.
    pub fn apply(&self, text: &str) -> String {
        let replacements = self.replacements(text);
        if replacements.is_empty() {
            return text.to_string();
        }
        let mut out = String::with_capacity(text.len() + 16);
        let mut at = 0;
        for (range, replacement) in replacements {
            out.push_str(&text[at..range.start]);
            out.push_str(&replacement);
            at = range.end;
        }
        out.push_str(&text[at..]);
        out
    }

    /// What `apply` would change, left to right and never overlapping: the byte range of each
    /// replaced span and what goes there.
    pub fn replacements(&self, text: &str) -> Vec<(Range<usize>, String)> {
        if self.terms.is_empty() {
            return Vec::new();
        }
        let tokens = tokenize(text);
        if tokens.is_empty() {
            return Vec::new();
        }
        let core = |t: &Token| &text[t.start..t.core_end];
        let common: Vec<bool> = tokens.iter().map(|t| token_is_common(core(t))).collect();

        let mut candidates: Vec<Candidate> = Vec::new();
        for first in 0..tokens.len() {
            // The tokens of the span before its last one, without possessives.
            let mut prefix: Vec<&str> = Vec::new();
            for n in 1..=MAX_SPAN_TOKENS {
                let last = first + n - 1;
                if last >= tokens.len() {
                    break;
                }
                if n > 1 {
                    let prev = &tokens[last - 1];
                    // Only a single space may separate tokens, and only the last token may
                    // carry a possessive.
                    if prev.core_end != prev.end || &text[prev.end..tokens[last].start] != " " {
                        break;
                    }
                    prefix.push(core(prev));
                }
                let tok = &tokens[last];
                let ctx = Context {
                    n,
                    first,
                    first_common: common[first],
                };
                let core_view = View::new(&prefix, core(tok), common[last]);
                if tok.core_end == tok.end {
                    self.consider(&core_view, &ctx, None, false, &mut candidates);
                } else {
                    // A term that ends in `'s` matches the token whole; any other term
                    // matches it without the possessive, which goes back after the term.
                    self.consider(&core_view, &ctx, Some(false), true, &mut candidates);
                    let full = &text[tok.start..tok.end];
                    let full_view = View::new(&prefix, full, common[last] || token_is_common(full));
                    self.consider(&full_view, &ctx, Some(true), false, &mut candidates);
                }
            }
        }
        if candidates.is_empty() {
            return Vec::new();
        }

        // Lowest score, then most tokens, then leftmost; the sort is stable so list order
        // settles the rest.
        candidates.sort_by(|a, b| {
            a.score
                .total_cmp(&b.score)
                .then(b.tokens.cmp(&a.tokens))
                .then(a.first.cmp(&b.first))
        });
        let mut used = vec![false; tokens.len()];
        let mut chosen: Vec<&Candidate> = Vec::new();
        for c in &candidates {
            let range = c.first..c.first + c.tokens;
            if used[range.clone()].iter().any(|&u| u) {
                continue;
            }
            used[range].iter_mut().for_each(|u| *u = true);
            chosen.push(c);
        }
        chosen.sort_by_key(|c| c.first);

        chosen
            .into_iter()
            .map(|c| {
                let head = &tokens[c.first];
                let tail = &tokens[c.first + c.tokens - 1];
                let mut replacement = self.terms[c.term].text.clone();
                // The possessive goes back after the term, unless the term has its own.
                if c.keep_suffix {
                    replacement.push_str(&text[tail.core_end..tail.end]);
                }
                (head.start..tail.end, replacement)
            })
            .collect()
    }
}

/// `Corrector::new` and `apply` with the default thresholds. Build a `Corrector` instead when
/// correcting more than once with the same list.
pub fn correct(text: &str, terms: &[String]) -> String {
    Corrector::new(terms, DEFAULT_PARAMS).apply(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    fn base_terms() -> Vec<String> {
        list(&[
            "Zyphrex",
            "Qwen",
            "Llama",
            "Okonkwo",
            "Tadhg",
            "useEffect",
            "PanelApp",
            "Nuvexa",
            "Vagnoni",
            "Brightloom",
            "Halcyra Health",
            "Xabier",
            "GPT-4",
            "RTX 5070",
        ])
    }

    const FIXES: [(&str, &str); 9] = [
        ("founders of Xyphrex about", "founders of Zyphrex about"),
        ("The QN model", "The Qwen model"),
        ("copy Akonquo on", "copy Okonkwo on"),
        (
            "the Use Effect hook inside Panel app.",
            "the useEffect hook inside PanelApp.",
        ),
        ("a Nubexa antes", "a Nuvexa antes"),
        ("Pagnoni va", "Vagnoni va"),
        ("código de Brictloum esta", "código de Brightloom esta"),
        ("El modelo Quen funciona", "El modelo Qwen funciona"),
        ("deal with Halcyra health.", "deal with Halcyra Health."),
    ];

    #[test]
    fn fixes_spike_errors() {
        let terms = base_terms();
        for (input, expected) in FIXES {
            assert_eq!(correct(input, &terms), expected, "input: {input}");
        }
    }

    #[test]
    fn leaves_common_words_alone() {
        let mut terms = base_terms();
        terms.extend(list(&["Kasa", "Handy"]));
        for input in [
            "Please book a meeting with Siobhan and Tag next Tuesday.",
            "Hablé con Xavier ayer.",
            "I need to get data from the panel.",
            "There is a lot to do.",
            "Read me the report.",
            "Talk to Bagnoli today.",
            "We tested GPT 5 and RTX 5080.",
            "Me llama mañana.",
            "Vamos a casa.",
            "I use handy tools.",
        ] {
            assert_eq!(correct(input, &terms), input, "input: {input}");
        }
    }

    #[test]
    fn common_phrases_are_not_read_as_a_listed_name() {
        // Joined letters alone are not enough: the tokens must line up with the term's
        // spoken parts, so these ordinary phrases stay as they are.
        let terms = list(&["Enel", "Delos", "Aton", "Tobe", "Ina", "A4"]);
        for input in [
            "vivo en el centro",
            "uno de los",
            "a ton of work",
            "to be",
            "in a",
            "a 4",
        ] {
            assert_eq!(correct(input, &terms), input, "input: {input}");
        }
        // Aligned spans still apply.
        let terms = list(&["useEffect", "GPT-4", "getData", "Halcyra Health"]);
        assert_eq!(correct("Use Effect", &terms), "useEffect");
        assert_eq!(correct("GPT 4", &terms), "GPT-4");
        assert_eq!(correct("get data", &terms), "getData");
        assert_eq!(correct("Halcyra health", &terms), "Halcyra Health");
        // A single token keeps the looser rule.
        assert_eq!(correct("rtx5070", &list(&["RTX 5070"])), "RTX 5070");
    }

    #[test]
    fn curly_contractions_and_hyphenated_words_are_common() {
        assert!(token_is_common("don’t"));
        assert!(token_is_common("can’t"));
        assert!(token_is_common("I’ll"));
        assert!(token_is_common("e-mail"));
        assert!(token_is_common("follow-up"));
        assert!(token_is_common("co-op"));
        assert!(!token_is_common("Zyphrex-Quen"));
        assert_eq!(correct("I don’t know.", &list(&["Dante"])), "I don’t know.");
        assert_eq!(correct("I can’t go.", &list(&["Kent"])), "I can’t go.");
        assert_eq!(
            correct("Send an e-mail today.", &list(&["Emil"])),
            "Send an e-mail today."
        );
        assert_eq!(
            correct("a follow-up call", &list(&["Fallop"])),
            "a follow-up call"
        );
    }

    #[test]
    fn terms_ending_in_s_are_stable() {
        let terms = list(&["Applebee's"]);
        assert_eq!(correct("Applebee's", &terms), "Applebee's");
        assert_eq!(correct("Applebees", &terms), "Applebee's");
        assert_eq!(correct("Applebee's", &terms), "Applebee's");
        assert_eq!(
            correct("at Applebee's today", &terms),
            "at Applebee's today"
        );
        assert_eq!(correct("at Applebees today", &terms), "at Applebee's today");
        // A term without the possessive still takes it from the text.
        assert_eq!(correct("Pagnoni's code", &base_terms()), "Vagnoni's code");
    }

    #[test]
    fn my_words_compounds_apply_as_listed() {
        let mut terms = base_terms();
        terms.push("getData".to_string());
        assert_eq!(
            correct("I need to get data from the panel.", &terms),
            "I need to getData from the panel."
        );
    }

    #[test]
    fn keeps_punctuation_and_quotes() {
        let terms = base_terms();
        assert_eq!(correct("Pagnoni, please.", &terms), "Vagnoni, please.");
        assert_eq!(correct("«Quen»", &terms), "«Qwen»");
        assert_eq!(correct("'Quen'", &terms), "'Qwen'");
        assert_eq!(correct("Pagnoni's code", &terms), "Vagnoni's code");
        assert_eq!(correct("Pagnoni’s code", &terms), "Vagnoni’s code");
    }

    #[test]
    fn no_terms_changes_nothing() {
        let s = "  Hello,  world!\n";
        assert_eq!(correct(s, &[]), s);
        // A list with only invalid terms is the same as none.
        assert_eq!(correct(s, &list(&["", "名前"])), s);
        // So is a list with nothing to correct.
        assert_eq!(correct(s, &base_terms()), s);
    }

    #[test]
    fn same_letters_rule_restores_spelling() {
        let terms = base_terms();
        assert_eq!(correct("UseEffect", &terms), "useEffect");
        assert_eq!(correct("use-effect", &terms), "useEffect");
        assert_eq!(correct("QWEN", &terms), "Qwen");
        assert_eq!(correct("GPT 4", &terms), "GPT-4");
        assert_eq!(correct("rtx5070", &terms), "RTX 5070");
        // "llama" is an ordinary word, so a differently cased one is left alone.
        assert_eq!(correct("LLAMA", &terms), "LLAMA");
    }

    #[test]
    fn never_crosses_punctuation() {
        let terms = base_terms();
        assert_eq!(correct("Panel, app", &terms), "Panel, app");
        assert_eq!(correct("Panel  app", &terms), "Panel  app");
        assert_eq!(correct("Panel\napp", &terms), "Panel\napp");
    }

    #[test]
    fn is_idempotent() {
        let terms = base_terms();
        for (_, expected) in FIXES {
            assert_eq!(correct(expected, &terms), expected, "output: {expected}");
        }
        for out in [
            "Vagnoni, please.",
            "«Qwen»",
            "Vagnoni's code",
            "useEffect",
            "GPT-4",
        ] {
            assert_eq!(correct(out, &terms), out);
        }
    }

    #[test]
    fn params_change_the_gates() {
        let terms = list(&["Qwen"]);
        // "QN" is 0.5 from "Qwen" in spelling, so a stricter bound rejects it.
        let strict = Params {
            max_spelling_distance: 0.4,
            ..DEFAULT_PARAMS
        };
        assert_eq!(
            Corrector::new(&terms, strict).apply("The QN model"),
            "The QN model"
        );
        assert_eq!(
            Corrector::new(&terms, DEFAULT_PARAMS).apply("The QN model"),
            "The Qwen model"
        );
    }

    /// Task 6 gates p95 at 2 ms for a 30-word sentence against 100 terms. This prints the
    /// average without asserting on it (debug builds are slow and machines differ).
    #[test]
    fn timing_30_words_100_terms() {
        let syllables = [
            "zor", "vak", "mel", "quin", "tra", "bex", "lun", "dar", "phi", "ko",
        ];
        let terms: Vec<String> = (0..100)
            .map(|i| {
                format!(
                    "{}{}{}",
                    syllables[i % 10].to_uppercase(),
                    syllables[(i / 10) % 10],
                    syllables[(i * 7 + 3) % 10]
                )
            })
            .collect();
        let corrector = Corrector::new(&terms, DEFAULT_PARAMS);
        let sentence = "Yesterday Zorvakmel and Quintra talked with the founders of Xyphrex about \
                        the new release, then Brictloum sent the notes to everyone on the team \
                        before Friday lunch and went home.";
        assert_eq!(sentence.split_whitespace().count(), 30);
        let runs = 200;
        let start = std::time::Instant::now();
        let mut total = 0;
        for _ in 0..runs {
            total += corrector.apply(std::hint::black_box(sentence)).len();
        }
        let per_run = start.elapsed() / runs;
        println!("corrector: {per_run:?} per 30-word sentence, 100 terms ({total} bytes)");
    }
}
