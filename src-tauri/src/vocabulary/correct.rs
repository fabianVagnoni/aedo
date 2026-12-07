//! The corrector (spec 5.7): after transcription, rewrites misheard names to the spelling the
//! user listed ("Xyphrex" becomes "Zyphrex") and never touches ordinary words.
//!
//! Two rules decide a match. The same-letters rule fixes form only ("Use Effect" to
//! `useEffect`). The phonetic rule fixes sound-alikes, and is gated hard: neither end of the
//! span may be a common word, numbers must agree (digits with the letters right after them),
//! and both the sound and the spelling must be close, and a span the decoder wrote as a real
//! word is never respelled by sound. Everything outside a replaced span is kept byte for byte.

use super::phonetic::{english_keys, key_distance};
use super::terms::{
    common_languages, fold, is_common, is_common_english_only, is_common_spanish_only,
    known_word_tenths, normalize_term, spoken_parts,
};
use std::collections::HashMap;
use std::ops::Range;

/// The thresholds. The benchmark sweeps them without relinking; `DEFAULT_PARAMS` holds the
/// values it chose on its tune half (docs/benchmarks/vocabulary.md).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    /// Largest key edit distance when one of the two keys is at least `min_long_key` long.
    pub max_key_distance_long: usize,
    /// Keys must be equal unless one of them is at least this long.
    pub min_long_key: usize,
    /// Largest normalized Levenshtein distance between the folded letters.
    pub max_spelling_distance: f64,
    /// The same, when the keys are not equal (a sound one edit away needs a closer spelling).
    pub max_spelling_distance_near_key: f64,
    /// The known-word guard: a token of at least `min_known_letters` letters whose Zipf
    /// frequency (`known_words.txt`) is at least this is a real word, and the phonetic rule
    /// never replaces a span made of real words. `f64::INFINITY` turns the guard off.
    pub min_known_zipf: f64,
    pub min_known_letters: usize,
}

pub const DEFAULT_PARAMS: Params = Params {
    max_key_distance_long: 1,
    min_long_key: 4,
    max_spelling_distance: 0.5,
    max_spelling_distance_near_key: 0.4,
    min_known_zipf: 2.0,
    min_known_letters: 5,
};

/// Longest span, in tokens.
const MAX_SPAN_TOKENS: usize = 3;

struct TermInfo {
    /// The term as listed (whitespace collapsed).
    text: String,
    /// Its numbers (`numbers_of`).
    numbers: Vec<String>,
    /// Folded letters only.
    letters: String,
    /// Folded letters and digits of each spoken part (`useEffect` gives `use`, `effect`).
    parts: Vec<String>,
    /// `parts` with one part split where letters meet digits (`digit_splits`).
    split_parts: Vec<Vec<String>>,
    /// The term ends in `'s`, so a possessive in the text is part of what it matches.
    possessive: bool,
    /// English Double Metaphone keys of the spoken parts, joined.
    keys: (String, String),
    /// A single rare word long enough that several spoken words with exactly its letters are
    /// that word, split by the transcriber ("Uni Sam" for `Unisam`). See `MIN_JOINED_TERM`.
    joinable: bool,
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

/// Which rule wrote a replacement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// Same letters and digits as the term: only the form changed ("Use Effect" to
    /// `useEffect`, "ZYPHREX" to `Zyphrex`).
    SameLetters,
    /// A sound-alike: the letters changed ("Xyphrex" to `Zyphrex`).
    Phonetic,
}

struct Candidate {
    score: f64,
    tokens: usize,
    first: usize,
    term: usize,
    /// Put the text's `'s` back after the term (the term did not match it).
    keep_suffix: bool,
    rule: Rule,
}

/// Where a span sits.
struct Context {
    /// Tokens in the span.
    n: usize,
    /// Index of its first token, and whether that token is an ordinary word.
    first: usize,
    first_common: bool,
    /// Whether the first token has at most `MAX_ONSET_LETTERS` letters.
    first_short: bool,
    /// Every token is an ordinary or a known word, and at least one is known: the decoder
    /// wrote real words here, so the phonetic rule leaves the span alone.
    real_words: bool,
    /// The transcriber wrote a name here: a token after the first is capitalized ("Uni Sam")
    /// or a token is not an ordinary word ("un ISAM"). Ordinary lowercase words ("a lot to")
    /// are never joined into a term that merely has their letters.
    name_like: bool,
}

/// A transcriber often writes a name's first sound as a short word ("PR Zybilski" for
/// Przybylski, "Tu Bizarreta" for Zubizarreta). A common first word this short may start a
/// phonetic span when the rest is not common and the whole is this close in spelling.
const MAX_ONSET_LETTERS: usize = 2;
const MAX_ONSET_SPELLING_DISTANCE: f64 = 0.2;

/// What a span says, for one reading of its last token (with or without its possessive).
struct View {
    alnum: String,
    numbers: Vec<String>,
    letters: String,
    joined: String,
    /// Folded letters and digits of each token.
    parts: Vec<String>,
    /// Whether the last token is an ordinary word (`token_is_ordinary`).
    last_common: bool,
}

impl View {
    fn new(prefix: &[&str], last: &str, last_common: bool) -> View {
        let mut view = View {
            alnum: String::new(),
            numbers: Vec::new(),
            letters: String::new(),
            joined: String::new(),
            parts: Vec::with_capacity(prefix.len() + 1),
            last_common,
        };
        for piece in prefix.iter().copied().chain([last]) {
            let alnum = alnum_of(piece);
            view.alnum.push_str(&alnum);
            view.parts.push(alnum);
            view.numbers.extend(numbers_of(piece));
            view.letters.push_str(&letters_of(piece));
            view.joined.push_str(piece);
        }
        view
    }
}

/// Whether a token is a common word. Curly apostrophes count as straight ones, since the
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

/// What the phonetic rule treats as an ordinary word: a common token, or two common words of
/// at least `MIN_JOINED_WORD` letters run together ("Superbase" for "super base"), which the
/// transcriber writes for two spoken words.
fn token_is_ordinary(token: &str) -> bool {
    token_is_common(token) || is_two_common_words(token)
}

/// Fewest letters a one-word term needs before several tokens with exactly its letters may
/// be joined into it. Shorter terms are too easily ordinary phrases ("de los" is `Delos`, "en
/// el" is `Enel`, "to be" is `Tobe`).
const MIN_JOINED_TERM: usize = 6;

/// Shortest word `is_two_common_words` splits off. Shorter ones split too many names ("Versal"
/// is Spanish "ver" and "sal").
const MIN_JOINED_WORD: usize = 4;

/// Whether `token`, all letters, is two common words of at least `MIN_JOINED_WORD` letters.
fn is_two_common_words(token: &str) -> bool {
    two_word_splits(token).next().is_some()
}

/// Every way to cut `token`, all letters, into two common words of the same language, each of
/// at least `MIN_JOINED_WORD` letters. A transcriber runs together two words of one language
/// ("Superbase"); "Fachabore" is Spanish "facha" and English "bore", so it is a name.
fn two_word_splits(token: &str) -> impl Iterator<Item = (&str, &str)> {
    let chars: Vec<(usize, char)> = token.char_indices().collect();
    let cuts = if chars.len() < 2 * MIN_JOINED_WORD || !chars.iter().all(|(_, c)| c.is_alphabetic())
    {
        Vec::new()
    } else {
        chars[MIN_JOINED_WORD..=chars.len() - MIN_JOINED_WORD]
            .iter()
            .map(|&(at, _)| at)
            .collect()
    };
    cuts.into_iter()
        .map(move |at| token.split_at(at))
        .filter(|(left, right)| {
            let (left_en, left_es) = common_languages(left);
            let (right_en, right_es) = common_languages(right);
            (left_en && right_en) || (left_es && right_es)
        })
}

/// Fewest Spanish-only common words a sentence needs to count as Spanish.
const MIN_SPANISH_WORDS: usize = 2;

/// Whether the words read as Spanish: at least `MIN_SPANISH_WORDS` common only in Spanish,
/// and more than twice as many as those common only in English. In a Spanish sentence an
/// English-only word is not protected as ordinary: the transcriber writes "choose" for a
/// spoken `CHUS` it doesn't know, and the speaker didn't say the English word.
fn is_spanish(words: &[&str]) -> bool {
    let spanish = words.iter().filter(|w| is_common_spanish_only(w)).count();
    let english = words.iter().filter(|w| is_common_english_only(w)).count();
    spanish >= MIN_SPANISH_WORDS && spanish > 2 * english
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

/// Each run of digits with the letters right after it, folded: `GPT-4o` gives `4o`, `RTX 5070`
/// gives `5070`, `Gemma 2B` gives `2b`. A sound-alike must have the same numbers, so "GPT-4" is
/// never `GPT-4o` and "GPT 5" never `GPT-4`.
fn numbers_of(s: &str) -> Vec<String> {
    let mut numbers = Vec::new();
    let mut current = String::new();
    // Whether `current` has reached the letters after its digits.
    let mut in_letters = false;
    for c in fold(s).chars() {
        if c.is_numeric() {
            if in_letters {
                numbers.push(std::mem::take(&mut current));
                in_letters = false;
            }
            current.push(c);
        } else if c.is_alphabetic() && !current.is_empty() {
            current.push(c);
            in_letters = true;
        } else if !current.is_empty() {
            numbers.push(std::mem::take(&mut current));
            in_letters = false;
        }
    }
    if !current.is_empty() {
        numbers.push(current);
    }
    numbers
}

/// `parts` with one part split where letters meet digits, once per such place, unless a side
/// made of letters is a common word. So `Qwen3` also lines up with "Qwen 3", while `A4` never
/// lines up with "a 4" and `GPT-4o` never with "GPT 4 o".
fn digit_splits(parts: &[String]) -> Vec<Vec<String>> {
    let mut splits = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let chars: Vec<(usize, char)> = part.char_indices().collect();
        for pair in chars.windows(2) {
            let ((_, a), (at, b)) = (pair[0], pair[1]);
            if a.is_numeric() == b.is_numeric() {
                continue;
            }
            let (left, right) = part.split_at(at);
            let common_letters =
                |side: &str| side.chars().all(char::is_alphabetic) && is_common(side);
            if common_letters(left) || common_letters(right) {
                continue;
            }
            let mut split = parts[..i].to_vec();
            split.push(left.to_string());
            split.push(right.to_string());
            split.extend_from_slice(&parts[i + 1..]);
            splits.push(split);
        }
    }
    splits
}

/// Edit distance over the longer length.
/// Edit distance over the longer length. `x` counts as the `ks` it sounds like, so "Islux"
/// is as close to `Izluks` as its sound is.
fn spelling_distance(a: &str, b: &str) -> f64 {
    let (a, b) = (a.replace('x', "ks"), b.replace('x', "ks"));
    let longest = a.chars().count().max(b.chars().count());
    if longest == 0 {
        return 1.0;
    }
    strsim::levenshtein(&a, &b) as f64 / longest as f64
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
            let parts: Vec<String> = spoken.iter().map(|p| alnum_of(p)).collect();
            let letters = letters_of(&text);
            let one_rare_word = parts.len() == 1
                && parts[0] == letters
                && letters.chars().count() >= MIN_JOINED_TERM
                && !token_is_common(&text)
                && known_word_tenths(&letters).is_none();
            let joinable = one_rare_word && !is_two_common_words(&text);
            let mut split_parts = digit_splits(&parts);
            // A rare word made of two common words lines up with those two words said
            // apart: "facha pobre" is `Fachapobre`.
            if one_rare_word {
                for (left, right) in two_word_splits(&letters) {
                    split_parts.push(vec![left.to_string(), right.to_string()]);
                }
            }
            infos.push(TermInfo {
                joinable,
                numbers: numbers_of(&text),
                letters,
                split_parts,
                parts,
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

    /// Whether the token is a known word (`known_words.txt`, beyond the common lists) at the
    /// guard's thresholds. Tokens with digits never are, and short ones ("QN", "quen") are list
    /// noise, so they stay correctable.
    fn is_known(&self, token: &str) -> bool {
        if token.chars().any(|c| c.is_ascii_digit()) {
            return false;
        }
        let letters = letters_of(token);
        letters.chars().count() >= self.params.min_known_letters
            && known_word_tenths(&letters)
                .is_some_and(|tenths| f64::from(tenths) / 10.0 >= self.params.min_known_zipf - 1e-9)
    }

    /// The smallest key distance over the four primary/alternate pairings, when it passes the
    /// key gate: within `max_key_distance_long` if a pair achieving it has a key at least
    /// `min_long_key` long, equal otherwise.
    fn key_gate(&self, span: &(String, String), term: &(String, String)) -> Option<usize> {
        if span.0.is_empty() || term.0.is_empty() {
            return None;
        }
        let mut pairs: Vec<(usize, bool)> = Vec::with_capacity(4);
        for s in [&span.0, &span.1] {
            for t in [&term.0, &term.1] {
                let long = s.chars().count().max(t.chars().count()) >= self.params.min_long_key;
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
                // so "in a" is never "Ina" and "a 4" is never "A4". A part may split where
                // letters meet digits ("Qwen 3" is `Qwen3`). A long rare word may be rebuilt
                // from any split the transcriber wrote as a name ("Uni Sam" is `Unisam`).
                let aligned = term.parts == view.parts
                    || term.split_parts.contains(&view.parts)
                    || (term.joinable && ctx.name_like);
                if !eligible(term) || (n > 1 && !aligned) {
                    continue;
                }
                same.push(t);
                // A single common word that differs from the term only in case or accents
                // is the ordinary word, not the name.
                if n == 1 && fold(&view.joined) == fold(&term.text) && token_is_common(&view.joined)
                {
                    continue;
                }
                out.push(Candidate {
                    score: 0.0,
                    tokens: n,
                    first: ctx.first,
                    term: t,
                    keep_suffix,
                    rule: Rule::SameLetters,
                });
            }
        }

        let first_common = if n == 1 {
            view.last_common
        } else {
            ctx.first_common
        };
        let onset = n > 1 && ctx.first_common && ctx.first_short;
        if (first_common && !onset) || view.last_common || view.letters.is_empty() || ctx.real_words
        {
            return;
        }
        let max_spelling = if onset {
            MAX_ONSET_SPELLING_DISTANCE.min(self.params.max_spelling_distance)
        } else {
            self.params.max_spelling_distance
        };
        let mut span_keys: Option<(String, String)> = None;
        for (t, term) in self.terms.iter().enumerate() {
            if !eligible(term) || term.numbers != view.numbers || same.contains(&t) {
                continue;
            }
            let spelling = spelling_distance(&view.letters, &term.letters);
            if spelling > max_spelling {
                continue;
            }
            let keys = span_keys.get_or_insert_with(|| english_keys(&view.joined));
            let Some(distance) = self.key_gate(keys, &term.keys) else {
                continue;
            };
            if distance == 0 || spelling <= self.params.max_spelling_distance_near_key {
                out.push(Candidate {
                    score: distance as f64 + spelling,
                    tokens: n,
                    first: ctx.first,
                    term: t,
                    keep_suffix,
                    rule: Rule::Phonetic,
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
        self.replacements_by_rule(text)
            .into_iter()
            .map(|(range, written, _)| (range, written))
            .collect()
    }

    /// [`replacements`](Self::replacements), each with the rule that wrote it. Learning needs
    /// this: a phonetic fix is not evidence that the person said the term (spec 5.6).
    pub fn replacements_by_rule(&self, text: &str) -> Vec<(Range<usize>, String, Rule)> {
        if self.terms.is_empty() {
            return Vec::new();
        }
        let tokens = tokenize(text);
        if tokens.is_empty() {
            return Vec::new();
        }
        let core = |t: &Token| &text[t.start..t.core_end];
        let cores: Vec<&str> = tokens.iter().map(core).collect();
        let spanish = is_spanish(&cores);
        let common: Vec<bool> = cores
            .iter()
            .map(|w| token_is_ordinary(w) && !(spanish && is_common_english_only(w)))
            .collect();
        let known: Vec<bool> = tokens.iter().map(|t| self.is_known(core(t))).collect();
        let capitalized: Vec<bool> = tokens
            .iter()
            .map(|t| core(t).chars().next().is_some_and(char::is_uppercase))
            .collect();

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
                let span = first..=last;
                let ctx = Context {
                    n,
                    first,
                    first_common: common[first],
                    first_short: letters_of(core(&tokens[first])).chars().count()
                        <= MAX_ONSET_LETTERS,
                    real_words: span.clone().all(|i| common[i] || known[i])
                        && span.clone().any(|i| known[i]),
                    name_like: span.clone().any(|i| !common[i])
                        || (first + 1..=last).any(|i| capitalized[i]),
                };
                let core_view = View::new(&prefix, core(tok), common[last]);
                if tok.core_end == tok.end {
                    self.consider(&core_view, &ctx, None, false, &mut candidates);
                } else {
                    // A term that ends in `'s` matches the token whole; any other term
                    // matches it without the possessive, which goes back after the term.
                    self.consider(&core_view, &ctx, Some(false), true, &mut candidates);
                    let full = &text[tok.start..tok.end];
                    let full_view =
                        View::new(&prefix, full, common[last] || token_is_ordinary(full));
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
                (head.start..tail.end, replacement, c.rule)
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
    fn a_term_part_splits_where_letters_meet_digits() {
        // Task 6 benchmark: "Qwen 3" with `Qwen3` listed stayed as it was, because one term
        // part met two tokens.
        assert_eq!(
            correct("We switched to Qwen 3 today.", &list(&["Qwen3"])),
            "We switched to Qwen3 today."
        );
        assert_eq!(correct("GPT 4", &list(&["GPT4"])), "GPT4");
        assert_eq!(correct("rtx 5070", &list(&["RTX5070"])), "RTX5070");
        // Not when the letters are a common word, or the digits differ.
        assert_eq!(correct("a 4", &list(&["A4"])), "a 4");
        assert_eq!(correct("Qwen 2", &list(&["Qwen3"])), "Qwen 2");
        assert_eq!(numbers_of("GPT-4o"), ["4o"]);
        assert_eq!(numbers_of("RTX 5070 and 2B"), ["5070", "2b"]);
        assert_eq!(digit_splits(&list(&["qwen3"])), [list(&["qwen", "3"])]);
        assert!(digit_splits(&list(&["a4"])).is_empty());
    }

    #[test]
    fn numbers_with_letters_must_agree() {
        // Task 6 benchmark: the boost turned "GPT-5" into "GPT-4", and the phonetic rule then
        // completed it to the listed `GPT-4o` (same digits, same key).
        let terms = list(&["GPT-4o"]);
        assert_eq!(
            correct("We tested GPT-4 today.", &terms),
            "We tested GPT-4 today."
        );
        assert_eq!(
            correct("We tested GPT-5 today.", &terms),
            "We tested GPT-5 today."
        );
        // Its own numbers still match: same letters, or a sound-alike with them.
        assert_eq!(correct("GPT 4o", &terms), "GPT-4o");
        assert_eq!(correct("GPT-4O wrote it", &terms), "GPT-4o wrote it");
        assert_eq!(
            correct("We used QN3 today.", &list(&["Qwen3"])),
            "We used Qwen3 today."
        );
    }

    #[test]
    fn a_key_one_edit_away_needs_a_closer_spelling() {
        // Task 6 corpus (tune half): uncommon Spanish and English words one key edit from a
        // listed name, at spelling distances 0.44 to 0.5, were rewritten.
        for (sentence, term) in [
            ("Yo siempre mantuve mis promesas.", "Quantivo"),
            ("Parece como si te faltara el resuello.", "Malhotra"),
            ("Se derriten hasta las ideas.", "Veridyn"),
            ("El juzgado pidió un informe pericial.", "Vercel"),
            ("My name there is Ryck Vernaut.", "Fernwave"),
            ("Este departamento es demasiado espacioso.", "Esposito"),
        ] {
            assert_eq!(correct(sentence, &list(&[term])), sentence, "{term}");
        }
        // Close spellings one key edit away still apply (spike and benchmark cases).
        assert_eq!(
            correct("a Nubexa antes", &list(&["Nuvexa"])),
            "a Nuvexa antes"
        );
        assert_eq!(
            correct("Subimos la página a Bercel.", &list(&["Vercel"])),
            "Subimos la página a Vercel."
        );
        assert_eq!(
            correct("Tregisoft mandó", &list(&["Trellisoft"])),
            "Trellisoft mandó"
        );
    }

    #[test]
    fn two_common_words_run_together_are_common() {
        // Task 6 benchmark (gate half): "super base" was written "Superbase", then corrected
        // to the listed `Supabase`.
        assert!(token_is_ordinary("Superbase"));
        assert!(token_is_ordinary("Brightloom"));
        assert!(!token_is_ordinary("Versal"));
        assert!(!token_is_ordinary("Zyphrex"));
        // A listed compound name still gets its spelling back.
        assert_eq!(correct("brightloom", &list(&["Brightloom"])), "Brightloom");
        assert_eq!(
            correct("The Superbase model is cheaper.", &list(&["Supabase"])),
            "The Superbase model is cheaper."
        );
        assert_eq!(
            correct("We deployed to Versal.", &list(&["Vercel"])),
            "We deployed to Vercel."
        );
    }

    #[test]
    fn keys_one_edit_apart_may_be_short_on_one_side() {
        // Task 6 benchmark (gate half): a three-letter key one edit from a four-letter one
        // ("Angozi" ANKS for Ngozi NKS, "ICIAR" ASR for Itziar ATSR) had to be equal.
        assert_eq!(
            correct("Angozi is presenting today.", &list(&["Ngozi"])),
            "Ngozi is presenting today."
        );
        assert_eq!(
            correct("manda el documento a ICIAR.", &list(&["Itziar"])),
            "manda el documento a Itziar."
        );
        // Two short keys still must be equal.
        assert_eq!(
            correct("Decane enviará", &list(&["Nekane"])),
            "Decane enviará"
        );
    }

    #[test]
    fn a_short_common_onset_joins_a_close_span() {
        // Task 6 benchmark: the transcriber wrote a name's first sound as a short word.
        assert_eq!(
            correct("PR Zybilski joined the team.", &list(&["Przybylski"])),
            "Przybylski joined the team."
        );
        assert_eq!(
            correct("Tu Bizarreta y Nekane llegan.", &list(&["Zubizarreta"])),
            "Zubizarreta y Nekane llegan."
        );
        assert_eq!(
            correct("Su papase gestiona el inicio.", &list(&["Supabase"])),
            "Supabase gestiona el inicio."
        );
        // Not when the onset is longer, the rest is common, or the spelling is not close.
        for (input, term) in [
            ("Ed Sterberg wrote it.", "Achterberg"),
            ("There is a lot to do.", "Alotto"),
            ("to be", "Tobe"),
            ("and Wachiku will present", "Nwachukwu"),
        ] {
            assert_eq!(correct(input, &list(&[term])), input, "{term}");
        }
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
    fn replacements_name_their_rule() {
        let terms = base_terms();
        let corrector = Corrector::new(&terms, DEFAULT_PARAMS);
        let rules: Vec<(String, Rule)> = corrector
            .replacements_by_rule("founders of Xyphrex and ZYPHREX, the Use Effect hook")
            .into_iter()
            .map(|(_, written, rule)| (written, rule))
            .collect();
        assert_eq!(
            rules,
            vec![
                ("Zyphrex".to_string(), Rule::Phonetic),
                ("Zyphrex".to_string(), Rule::SameLetters),
                ("useEffect".to_string(), Rule::SameLetters),
            ]
        );
        // The plain list is the same replacements without the rule.
        let text = "copy Akonquo on";
        let plain: Vec<_> = corrector.replacements(text);
        let ruled: Vec<_> = corrector
            .replacements_by_rule(text)
            .into_iter()
            .map(|(range, written, _)| (range, written))
            .collect();
        assert_eq!(plain, ruled);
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

    /// Chosen on the tune half of the S1 benchmark: the best tune recall with no wrong
    /// insertion and at most 1 false change per 2,000 corpus sentences, keeping these tests
    /// green. The known-word guard (Zipf 2.0, 5 letters) was chosen the same way on the tune
    /// and gate halves: full recall, fewest corpus changes. See docs/benchmarks/vocabulary.md
    /// before changing them.
    #[test]
    fn thresholds_are_the_benchmarked_ones() {
        assert_eq!(
            DEFAULT_PARAMS,
            Params {
                max_key_distance_long: 1,
                min_long_key: 4,
                max_spelling_distance: 0.5,
                max_spelling_distance_near_key: 0.4,
                min_known_zipf: 2.0,
                min_known_letters: 5,
            }
        );
    }

    #[test]
    fn known_words_are_not_respelled() {
        let terms = list(&["Vukovic", "Dagenais", "Qwen", "Kirkegaard", "Zyphrex"]);
        for text in [
            "Vukovar is a town in eastern Croatia.",
            "No se lo digáis a nadie.",
            "Vosotros no ganáis nada.",
            "Kierkegaard wrote about faith.",
        ] {
            assert_eq!(correct(text, &terms), text, "{text}");
        }
        // Short tokens are list noise and stay correctable, and non-words still are.
        assert_eq!(correct("The QN model", &terms), "The Qwen model");
        assert_eq!(
            correct("I met Xyphrex today", &terms),
            "I met Zyphrex today"
        );
        // A span of two tokens is left alone when both are real words, and corrected when
        // one of them is not a word.
        let pair = list(&["Vukovic Kirkegaard"]);
        assert_eq!(
            correct("Vukovar Kierkegaard spoke", &pair),
            "Vukovar Kierkegaard spoke"
        );
        assert_eq!(
            correct("Vukovar Kirkegart spoke", &pair),
            "Vukovic Kirkegaard spoke"
        );
        // The guard is a threshold: off, the old behavior comes back.
        let off = Params {
            min_known_zipf: f64::INFINITY,
            ..DEFAULT_PARAMS
        };
        assert_eq!(
            Corrector::new(&terms, off).apply("Vukovar is a town"),
            "Vukovic is a town"
        );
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

    #[test]
    fn a_long_rare_word_is_rebuilt_from_its_pieces() {
        let terms = list(&["Unisam", "Delos", "Enel"]);
        assert_eq!(
            correct("see if Uni Sam is captured", &terms),
            "see if Unisam is captured"
        );
        assert_eq!(correct("si un ISAM funciona", &terms), "si Unisam funciona");
        // Ordinary lowercase words are not a name, even with the term's letters.
        assert_eq!(
            correct("there is a lot to do", &list(&["Alotto"])),
            "there is a lot to do"
        );
        assert_eq!(
            correct("see if uni sam works", &terms),
            "see if uni sam works"
        );
        // Short terms keep the one-to-one rule: these are ordinary phrases.
        assert_eq!(correct("uno de los dos", &terms), "uno de los dos");
        assert_eq!(correct("en el centro", &terms), "en el centro");
        // Known words and two common words are never rebuilt this way.
        let terms = list(&["Notable", "Sunflower"]);
        assert_eq!(correct("not able to come", &terms), "not able to come");
        assert_eq!(correct("a sun flower", &terms), "a sun flower");
    }

    #[test]
    fn x_spells_like_ks() {
        // Seen in real use: the repository Izluks-Media-Engine, said as "Islux".
        let terms = list(&["Izluks"]);
        assert_eq!(
            correct("see if Islux is captured", &terms),
            "see if Izluks is captured"
        );
        assert_eq!(
            correct("y Slux es capturado", &terms),
            "y Izluks es capturado"
        );
    }

    #[test]
    fn an_english_word_in_a_spanish_sentence_is_not_protected() {
        // Seen in real use: the term CHUS, said in Spanish, came out as "choose".
        let terms = list(&["CHUS"]);
        assert_eq!(
            correct(
                "Esto es una prueba para ver si choose es capturado.",
                &terms
            ),
            "Esto es una prueba para ver si CHUS es capturado."
        );
        // In English the word is the speaker's.
        assert_eq!(
            correct("You can choose the color.", &terms),
            "You can choose the color."
        );
        // A sentence with as much English as Spanish is not Spanish.
        assert_eq!(
            correct("choose una option please", &terms),
            "choose una option please"
        );
    }

    #[test]
    fn a_rare_word_of_two_common_words_lines_up_with_them() {
        // Seen in real use: `fachapobre` on a Reddit page, heard as "facha pobre" in Spanish
        // and as "Fachabore" in English.
        let terms = list(&["fachapobre"]);
        assert_eq!(
            correct("Vamos a ver si la palabra facha pobre es captada.", &terms),
            "Vamos a ver si la palabra fachapobre es captada."
        );
        assert_eq!(
            correct("Let's see if the word Fachabore is captured.", &terms),
            "Let's see if the word fachapobre is captured."
        );
        // Only the split into those two words, and never for a common or known word.
        assert_eq!(correct("la facha y pobre", &terms), "la facha y pobre");
        assert_eq!(
            correct("I was not able to", &list(&["Notable"])),
            "I was not able to"
        );
        assert_eq!(
            correct("a sun flower", &list(&["Sunflower"])),
            "a sun flower"
        );
    }

    #[test]
    fn two_common_words_run_together_are_one_language() {
        assert!(is_two_common_words("Superbase"));
        assert!(!is_two_common_words("Fachabore"));
    }
}
