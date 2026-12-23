//! Picks up to 20 rare words and names from text captured off the screen (spec 5.4).
//!
//! Pure text in, terms out: no capture, no I/O, no logging of what was read. The cost is
//! linear in the size of the text. It tokenizes each part once, finds candidates in one pass,
//! counts them in a second pass with hash lookups, and sorts the candidates once.
//!
//! **Counting.** The score and the paste exclusion count occurrences of the emitted term as a
//! whole word, case-sensitive: a token (or a run of up to 3 capitalized tokens separated by
//! single spaces) that equals the term. Tokens are cut at anything that is not a letter,
//! digit, `_` or `-`, so `Zyphrex` counts inside `(Zyphrex)` and `Zyphrex, Inc`, but not
//! inside `Zyphrexa` or `Zyphrex-based`. Text inside an email address or URL is not counted.
//! Counting a part of a run ("Halcyra" inside "Halcyra Health") is deliberate: all its
//! occurrences count once `Halcyra` is a candidate, which it is when it stands alone somewhere
//! or when the run ends in a common word.
//!
//! **Names inside other words.** A run that ends in a common word gives its names too
//! (`Unisam` from "Unisam Admin"), and a compound token gives the rare word in it (`Unisam`
//! from `Unisam2025`, `UNISAM` from `UNISAM-MVP-Backend`): people say the name alone. These
//! count wherever the token or run shows.
//!
//! **Score across sources.** A term found in several parts keeps one entry. Its score is the
//! sum over parts of `weight * (1 + ln count in that part)`, not the max, so a word that shows
//! in both the field and the window outranks one that shows in the field alone.
//!
//! **Case.** Terms differing only in case or accents (`Cifrex`, `cifrex`) keep the better
//! ranked one.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use super::terms::{fold, is_all_common_compound, is_common, normalize_term};

/// The most terms returned.
pub const MAX_TERMS: usize = 20;
/// Tokens longer than this, in chars, are noise (hashes, tokens, paths).
const MAX_TOKEN_CHARS: usize = 30;
/// Most capitalized tokens in one name ("Halcyra Health").
const MAX_RUN: usize = 3;
/// A rare lowercase word, or one at the start of a sentence, needs this many letters.
const MIN_RARE_LETTERS: usize = 4;
/// Top-level domains that make a bare `name.tld` token a link in any case (`Zyphrex.IO`).
const TLDS: [&str; 18] = [
    "com", "org", "net", "io", "dev", "app", "ai", "co", "es", "edu", "gov", "info", "me", "tv",
    "us", "uk", "de", "fr",
];
/// Endings of file names, which are lowercase letters like a top-level domain but not hosts.
const FILE_EXTENSIONS: [&str; 33] = [
    "js", "ts", "tsx", "jsx", "rs", "py", "md", "sh", "go", "rb", "pl", "cs", "cpp", "java",
    "json", "toml", "yaml", "yml", "html", "css", "txt", "pdf", "doc", "docx", "xls", "xlsx",
    "png", "jpg", "gif", "csv", "log", "exe", "dll",
];

/// Where a piece of captured text came from. The weight is its say in the ranking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The text field being dictated into.
    Field,
    /// The window title.
    Title,
    /// The rest of the window.
    Window,
}

impl Source {
    fn weight(self) -> f64 {
        match self {
            Source::Field | Source::Title => 2.0,
            Source::Window => 1.0,
        }
    }
}

/// Text read off the screen, in the order it was captured. Ties in the ranking go to the
/// earlier part, then the earlier position in the part.
#[derive(Clone, Default)]
pub struct Captured {
    pub parts: Vec<(Source, String)>,
    /// Which window it was read from: a hash of the window's handle and executable, for
    /// learning's count of separate windows (spec 5.6). Memory only, never logged, and not shown
    /// by `Debug`.
    pub window: Option<u64>,
    /// The window's handle, set when capture cleared it, so OCR can read it when UI Automation
    /// gave few words (issue #5). Memory only; used only while the capture's ticket is live.
    pub hwnd: Option<isize>,
}

/// Prints how many parts there are and how long each is, never what is in them: a stray
/// `{:?}` must not put the screen's text in a log.
impl std::fmt::Debug for Captured {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let parts: Vec<String> = self
            .parts
            .iter()
            .map(|(source, text)| format!("{source:?}: {} bytes", text.len()))
            .collect();
        f.debug_struct("Captured").field("parts", &parts).finish()
    }
}

/// What a token is for the purposes of candidates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    /// Dropped: common, too long, too many digits, single letter, ALL-CAPS over 6 letters, ...
    /// It still breaks a run of capitalized words.
    Skip,
    /// A capitalized common word ("Health"). Never a name, but a run may end in one.
    CommonCap,
    /// A capitalized word that is not common ("Zyphrex", "RTX5070").
    Name,
    /// A word that starts lowercase and is not common.
    Lower,
    /// snake_case, kebab-case, camelCase or PascalCase that is not an all-common compound.
    Ident,
}

#[derive(Clone, Copy)]
struct Tok<'a> {
    text: &'a str,
    class: Class,
    letters: usize,
    has_digits: bool,
    upper_first: bool,
    /// First token of the part, or after `.`, `!`, `?` or a newline.
    sentence_start: bool,
    /// Follows the previous token after exactly one space, with no punctuation between.
    glue: bool,
}

/// Up to 20 terms worth teaching the recognizer, best first. Every term passes
/// `normalize_term`. `recent_pastes` is the text this app pasted lately: a word that shows no
/// more often on screen than in them is the app's own output coming back, so it is dropped.
/// `blocked` says which terms the person turned down.
pub fn extract(
    captured: &Captured,
    recent_pastes: &[String],
    blocked: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let started = Instant::now();
    let parsed: Vec<(f64, Vec<Tok>)> = captured
        .parts
        .iter()
        .map(|(source, text)| (source.weight(), tokenize(text)))
        .collect();

    // Candidates, numbered in order of first occurrence.
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut terms: Vec<String> = Vec::new();
    for (_, toks) in &parsed {
        collect_candidates(toks, &mut |raw| {
            if index.contains_key(raw) {
                return;
            }
            if let Some(term) = normalize_term(raw) {
                if !index.contains_key(&term) {
                    index.insert(term.clone(), terms.len());
                    terms.push(term);
                }
            }
        });
    }

    // Occurrences per part (for the score) and in all parts (for the paste exclusion).
    let n = terms.len();
    let mut score = vec![0.0f64; n];
    let mut total = vec![0u32; n];
    let mut local = vec![0u32; n];
    let mut touched: Vec<usize> = Vec::new();
    for (weight, toks) in &parsed {
        for_each_ngram(toks, &mut |key| {
            if let Some(&k) = index.get(key) {
                if local[k] == 0 {
                    touched.push(k);
                }
                local[k] += 1;
            }
        });
        for k in touched.drain(..) {
            score[k] += weight * (1.0 + f64::from(local[k]).ln());
            total[k] += local[k];
            local[k] = 0;
        }
    }
    let mut pasted = vec![0u32; n];
    for paste in recent_pastes {
        for_each_ngram(&tokenize(paste), &mut |key| {
            if let Some(&k) = index.get(key) {
                pasted[k] += 1;
            }
        });
    }

    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| {
        score[b]
            .partial_cmp(&score[a])
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.cmp(&b))
    });
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for k in order {
        if out.len() >= MAX_TERMS {
            break;
        }
        let term = &terms[k];
        // Insert first: a term that is dropped below also keeps out its case and accent
        // variants (`cifrex` after a blocked `Cifrex`).
        let new_spelling = seen.insert(fold(term));
        if !new_spelling || total[k] <= pasted[k] || blocked(term) {
            continue;
        }
        out.push(term.clone());
    }
    log::debug!(
        "Screen words: {} parts, {} candidates, {} picked in {} ms",
        parsed.len(),
        n,
        out.len(),
        started.elapsed().as_millis()
    );
    out
}

/// Calls `emit` with each candidate string. The same string may come more than once.
fn collect_candidates(toks: &[Tok], emit: &mut dyn FnMut(&str)) {
    let mut i = 0;
    while i < toks.len() {
        let tok = &toks[i];
        match tok.class {
            Class::Ident => {
                emit(tok.text);
                for_each_sub_term(tok, &mut |sub| emit(sub));
            }
            Class::Lower if tok.letters >= MIN_RARE_LETTERS => {
                emit(tok.text);
                for_each_sub_term(tok, &mut |sub| emit(sub));
            }
            Class::Name => {
                // A run of capitalized, not-common tokens, ending early at one common one.
                let mut end = i;
                while end + 1 < toks.len() && end - i + 1 < MAX_RUN && toks[end + 1].glue {
                    match toks[end + 1].class {
                        Class::Name => end += 1,
                        Class::CommonCap => {
                            end += 1;
                            break;
                        }
                        _ => break,
                    }
                }
                if end > i {
                    let run: Vec<&str> = toks[i..=end].iter().map(|t| t.text).collect();
                    emit(&run.join(" "));
                    // A run that ends in a common word ("Unisam Admin") is often said
                    // without it, so its names are a term too.
                    if toks[end].class == Class::CommonCap {
                        let names = &run[..run.len() - 1];
                        if names.len() > 1 || !tok.sentence_start || tok.letters >= MIN_RARE_LETTERS
                        {
                            emit(&names.join(" "));
                        }
                    }
                } else if !tok.sentence_start || tok.letters >= MIN_RARE_LETTERS || tok.has_digits {
                    emit(tok.text);
                    for_each_sub_term(tok, &mut |sub| emit(sub));
                }
                i = end;
            }
            _ => {}
        }
        i += 1;
    }
}

/// Calls `f` with every token that can be a candidate, and every run of 2 or 3 glued
/// capitalized tokens that starts with a name, joined by single spaces. These are the strings
/// that can equal a term.
fn for_each_ngram(toks: &[Tok], f: &mut dyn FnMut(&str)) {
    for (i, tok) in toks.iter().enumerate() {
        if !matches!(tok.class, Class::Name | Class::Lower | Class::Ident) {
            continue;
        }
        f(tok.text);
        for_each_sub_term(tok, &mut |sub| f(sub));
        if tok.class != Class::Name {
            continue;
        }
        let mut key = String::new();
        let mut j = i;
        while j + 1 < toks.len()
            && j - i + 1 < MAX_RUN
            && toks[j + 1].glue
            && toks[j + 1].upper_first
        {
            if key.is_empty() {
                key.push_str(tok.text);
            }
            key.push(' ');
            key.push_str(toks[j + 1].text);
            f(&key);
            j += 1;
        }
    }
}

/// Calls `f` with the names inside a compound token: the letters before a trailing number
/// (`Unisam` in `Unisam2025`) and the parts of a hyphenated word (`UNISAM` in
/// `UNISAM-MVP-Backend`). A person says the name, not the year or the repository suffix. Each
/// must be a rare word of at least `MIN_RARE_LETTERS` letters by the same rules as a token, so
/// `RTX` in `RTX5070` and `Backend` stay out.
fn for_each_sub_term(tok: &Tok, f: &mut dyn FnMut(&str)) {
    let rare = |word: &str| {
        let sub = classify(word);
        matches!(sub.class, Class::Name | Class::Lower)
            && !sub.has_digits
            && sub.letters >= MIN_RARE_LETTERS
    };
    if tok.has_digits {
        let stem = tok.text.trim_end_matches(|c: char| c.is_ascii_digit());
        if rare(stem) {
            f(stem);
        }
    }
    if tok.text.contains('-') {
        for part in tok.text.split('-') {
            if rare(part) {
                f(part);
            }
        }
    }
}

/// Splits a part into tokens and classifies them. Whitespace-separated chunks come first, so
/// an email or URL can be dropped whole, then each chunk is cut into words. One pass over the
/// characters finds the chunks, their words and whether a chunk could be a link.
fn tokenize(text: &str) -> Vec<Tok<'_>> {
    let mut state = Tokenizer {
        toks: Vec::new(),
        seen: HashMap::new(),
        sentence_start: true,
        can_glue: false,
    };
    // Word spans of the chunk being read, relative to its start.
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut chunk_start = 0;
    let mut in_chunk = false;
    let mut run_start: Option<usize> = None;
    let mut link_hint = false;
    let (mut gap_chars, mut gap_is_space, mut gap_newline) = (0usize, false, false);
    // A final space closes the last chunk.
    for (i, c) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
    {
        if c.is_whitespace() {
            if in_chunk {
                if let Some(s) = run_start.take() {
                    runs.push((s - chunk_start, i - chunk_start));
                }
                let single_space = gap_chars == 1 && gap_is_space;
                state.chunk(
                    &text[chunk_start..i],
                    &runs,
                    link_hint,
                    single_space,
                    gap_newline,
                );
                in_chunk = false;
                gap_chars = 0;
                gap_newline = false;
            }
            gap_chars += 1;
            gap_is_space = c == ' ';
            gap_newline |= c == '\n' || c == '\r';
            continue;
        }
        if !in_chunk {
            in_chunk = true;
            chunk_start = i;
            runs.clear();
            link_hint = false;
        }
        let word = if c.is_ascii() {
            c.is_ascii_alphanumeric() || c == '_' || c == '-'
        } else {
            c.is_alphanumeric()
        };
        if word {
            run_start.get_or_insert(i);
        } else {
            if let Some(s) = run_start.take() {
                runs.push((s - chunk_start, i - chunk_start));
            }
            link_hint |= matches!(c, '.' | '@' | ':');
        }
    }
    drop_code_groups(&mut state.toks);
    state.toks
}

struct Tokenizer<'a> {
    toks: Vec<Tok<'a>>,
    /// Words repeat a lot, and classifying one costs two list lookups.
    seen: HashMap<&'a str, Tok<'a>>,
    sentence_start: bool,
    /// The previous chunk ended with a token and nothing after it.
    can_glue: bool,
}

impl<'a> Tokenizer<'a> {
    /// Adds the tokens of one chunk. `runs` are its word spans; `link_hint` says it holds a
    /// `.`, `@` or `:`, the only way a link can look.
    fn chunk(
        &mut self,
        chunk: &'a str,
        runs: &[(usize, usize)],
        link_hint: bool,
        single_space: bool,
        after_newline: bool,
    ) {
        if after_newline {
            self.sentence_start = true;
        }
        let ends_sentence = ends_sentence(chunk);
        if is_too_long(chunk) || (link_hint && is_link(chunk)) {
            self.can_glue = false;
            self.sentence_start |= ends_sentence;
            return;
        }
        let glue_first = self.can_glue && single_space;
        self.can_glue = false;
        let mut first = true;
        for &(s, e) in runs {
            let word = chunk[s..e].trim_matches('-');
            if word.is_empty() {
                continue;
            }
            let mut tok = *self.seen.entry(word).or_insert_with(|| classify(word));
            tok.sentence_start = self.sentence_start;
            tok.glue = first && glue_first && s == 0;
            self.sentence_start = false;
            first = false;
            self.can_glue = e == chunk.len();
            self.toks.push(tok);
        }
        self.sentence_start |= ends_sentence;
    }
}

/// Whether the chunk closes a sentence: `.`, `!`, `?` or `…`, maybe followed by closing
/// brackets or quotes.
fn ends_sentence(chunk: &str) -> bool {
    chunk
        .chars()
        .rev()
        .find(|c| {
            !matches!(
                c,
                ')' | ']' | '}' | '"' | '\'' | '\u{201D}' | '\u{2019}' | '\u{BB}' | '*'
            )
        })
        .is_some_and(|c| matches!(c, '.' | '!' | '?' | '\u{2026}'))
}

/// A chunk (whitespace to whitespace, punctuation trimmed) longer than 30 chars is a hash, a
/// key or a path, and goes whole: slicing it at `/` or `+` would leak the pieces.
fn is_too_long(chunk: &str) -> bool {
    // Bytes are never fewer than chars, so a short chunk needs no counting.
    chunk.len() > MAX_TOKEN_CHARS
        && chunk
            .trim_matches(|c: char| !c.is_alphanumeric())
            .chars()
            .count()
            > MAX_TOKEN_CHARS
}

/// Email addresses and URLs, whole (spec 5.4): anything with a scheme, `www.`, `mailto:`, an
/// `@` between two letters or digits, a host followed by a path, query, fragment or port
/// whatever its top-level domain, or a bare lowercase `name.tld`.
fn is_link(chunk: &str) -> bool {
    // Only called for chunks holding a `.`, `@` or `:`, which every link has.
    if chunk.contains("://") {
        return true;
    }
    // Without leading punctuation, so `(www.example.ch)` is seen as it is.
    let core = chunk.trim_start_matches(|c: char| !c.is_alphanumeric());
    let starts_with_ci = |prefix: &str| {
        core.get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    };
    if starts_with_ci("www.") || starts_with_ci("mailto:") {
        return true;
    }
    for (i, _) in chunk.match_indices('@') {
        let before = chunk[..i].chars().next_back();
        let after = chunk[i + 1..].chars().next();
        if before.is_some_and(char::is_alphanumeric) && after.is_some_and(char::is_alphanumeric) {
            return true;
        }
    }
    let host_end = core.find(['/', '?', '#', ':']).unwrap_or(core.len());
    let host = core[..host_end].trim_end_matches(|c: char| !c.is_alphanumeric());
    let mut labels = host.split('.').peekable();
    let mut count = 0;
    let mut last = "";
    while let Some(label) = labels.next() {
        if label.is_empty() || !label.chars().all(|c| c.is_alphanumeric() || c == '-') {
            return false;
        }
        count += 1;
        if labels.peek().is_none() {
            last = label;
        }
    }
    if count < 2 {
        return false;
    }
    let tail = &core[host_end..];
    let has_path = tail.starts_with(['/', '?', '#'])
        || tail
            .strip_prefix(':')
            .is_some_and(|port| port.starts_with(|c: char| c.is_ascii_digit()));
    if has_path || TLDS.iter().any(|tld| last.eq_ignore_ascii_case(tld)) {
        return true;
    }
    // A bare `halcyra.mx`. The last label must be lowercase letters, so `end.Next` (a missing
    // space), `e.g` and `v1.2` are not hosts, and not a file extension, so `Zyphrex.js` and
    // `main.rs` stay words.
    (2..=24).contains(&last.len())
        && last.bytes().all(|b| b.is_ascii_lowercase())
        && !FILE_EXTENSIONS.contains(&last)
}

/// Groups of 4 letters or digits that stay alone are noise: an IBAN (`GB29 NWBK 6016 1331`)
/// or a card number (`4111 1111 1111 1111`). Drops a run of 3 or more glued 4-char groups
/// holding 2 or more all-digit groups, plus a shorter last group. `RTX 5070` is not one.
fn drop_code_groups(toks: &mut [Tok]) {
    let is_group = |t: &Tok, max: usize| {
        (1..=max).contains(&t.text.len()) && t.text.bytes().all(|b| b.is_ascii_alphanumeric())
    };
    let mut i = 0;
    while i < toks.len() {
        if !is_group(&toks[i], 4) || toks[i].text.len() != 4 {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < toks.len() && toks[j].glue && is_group(&toks[j], 4) && toks[j].text.len() == 4 {
            j += 1;
        }
        let digit_groups = toks[i..j]
            .iter()
            .filter(|t| t.text.bytes().all(|b| b.is_ascii_digit()))
            .count();
        let mut end = j;
        if j < toks.len() && toks[j].glue && is_group(&toks[j], 4) {
            end += 1;
        }
        if j - i >= 3 && digit_groups >= 2 {
            for tok in &mut toks[i..end] {
                tok.class = Class::Skip;
            }
        }
        i = end;
    }
}

/// Applies the drop rules (spec 5.4) and decides what kind of token this is.
fn classify(text: &str) -> Tok<'_> {
    let mut tok = Tok {
        text,
        class: Class::Skip,
        letters: 0,
        has_digits: false,
        upper_first: text.chars().next().is_some_and(char::is_uppercase),
        sentence_start: false,
        glue: false,
    };
    if text.chars().count() > MAX_TOKEN_CHARS {
        return tok;
    }
    // Five digits anywhere, or digits that are not a short run at the end, mark a code, an
    // account number or a password; `RTX5070` is a model name and stays.
    let digits = text.chars().filter(char::is_ascii_digit).count();
    if digits >= 5 {
        return tok;
    }
    let body = text.trim_end_matches(|c: char| c.is_ascii_digit());
    if body.chars().any(|c| c.is_ascii_digit()) {
        return tok;
    }
    let letters = body.chars().filter(|c| c.is_alphabetic()).count();
    if letters < 2 {
        return tok;
    }
    if letters > 6 && !body.chars().any(char::is_lowercase) {
        return tok;
    }
    tok.letters = letters;
    tok.has_digits = digits > 0;

    let mut after_first = body.chars().skip(1);
    let ident = body.contains(['_', '-'])
        || (body.chars().any(char::is_lowercase) && after_first.any(char::is_uppercase));
    if ident {
        if !is_all_common_compound(text) {
            tok.class = Class::Ident;
        }
        return tok;
    }
    let common = is_common(text);
    tok.class = match (tok.upper_first, common) {
        (true, true) => Class::CommonCap,
        (true, false) => Class::Name,
        (false, true) => Class::Skip,
        (false, false) => Class::Lower,
    };
    tok
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vocabulary::terms;

    fn window(text: &str) -> Captured {
        Captured {
            parts: vec![(Source::Window, text.to_string())],
            ..Default::default()
        }
    }

    fn pick(text: &str) -> Vec<String> {
        extract(&window(text), &[], &|_| false)
    }

    fn set(terms: Vec<String>) -> HashSet<String> {
        terms.into_iter().collect()
    }

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    const MEETING: &str =
        "Meeting notes: Zyphrex seed round with Okonkwo and Halcyra Health. The team will review.";

    #[test]
    fn picks_names_and_skips_common_words() {
        assert_eq!(
            set(pick(MEETING)),
            set(strings(&[
                "Zyphrex",
                "Okonkwo",
                "Halcyra Health",
                "Halcyra"
            ]))
        );
    }

    #[test]
    fn rare_words_count_even_at_sentence_start() {
        assert_eq!(pick("Brightloom raised money."), strings(&["Brightloom"]));
        assert_eq!(pick("Meeting at noon."), Vec::<String>::new());
    }

    #[test]
    fn drops_sensitive_and_noisy_tokens() {
        let text = "Card 4111111111111111 IBAN ES9121000418450200051332 pass Hunter2xyz \
                    mail me at ana@ejemplo.com https://brightloom.io CONFIDENTIAL";
        assert_eq!(pick(text), Vec::<String>::new());
    }

    #[test]
    fn keeps_trailing_digit_models() {
        assert_eq!(pick("We ordered the RTX5070 units"), strings(&["RTX5070"]));
    }

    #[test]
    fn drops_all_common_identifiers_but_keeps_rare_ones() {
        assert_eq!(
            pick("useEffect getData useZyphrex bench_stt"),
            strings(&["useZyphrex", "bench_stt"])
        );
    }

    #[test]
    fn own_pastes_are_excluded() {
        let captured = Captured {
            window: None,
            hwnd: None,
            parts: vec![(Source::Field, "Mañana con Cifrex".to_string())],
        };
        let pastes = strings(&["Mañana con Cifrex"]);
        assert_eq!(
            extract(&captured, &pastes, &|_| false),
            Vec::<String>::new()
        );
        // Without the paste it would be picked.
        assert_eq!(extract(&captured, &[], &|_| false), strings(&["Cifrex"]));
    }

    #[test]
    fn blocked_words_are_skipped() {
        let got = extract(&window(MEETING), &[], &|t| t == "Okonkwo");
        assert_eq!(
            set(got),
            set(strings(&["Zyphrex", "Halcyra Health", "Halcyra"]))
        );
    }

    /// Distinct letter-only names, 6 letters: `zq`, `x`, and three base-26 letters.
    fn fake_names(count: usize) -> Vec<String> {
        let letter = |n: usize| (b'a' + (n % 26) as u8) as char;
        let names: Vec<String> = (0..count)
            .map(|i| format!("zq{}x{}{}", letter(i), letter(i / 26), letter(i / 676)))
            .collect();
        assert!(count <= 26 * 26 * 26);
        for name in &names {
            assert!(name.chars().all(|c| c.is_ascii_lowercase()), "{name}");
        }
        names
    }

    #[test]
    fn caps_at_20_ranked_by_source() {
        let names = fake_names(30);
        for name in &names {
            assert!(name.chars().all(|c| c.is_ascii_lowercase()));
            assert!(name.len() >= 4 && !terms::is_common(name));
            assert_eq!(terms::normalize_term(name).as_deref(), Some(name.as_str()));
        }
        let favourite = names[25].clone();
        let captured = Captured {
            window: None,
            hwnd: None,
            parts: vec![
                (Source::Window, names.join(" ")),
                (
                    Source::Field,
                    format!("{favourite} {favourite} {favourite}"),
                ),
            ],
        };
        let got = extract(&captured, &[], &|_| false);
        assert_eq!(got.len(), 20);
        assert_eq!(got[0], favourite);
        // The rest keep their order of appearance: equal scores go to the first seen.
        let expected_rest: Vec<String> = names
            .iter()
            .filter(|n| **n != favourite)
            .take(19)
            .cloned()
            .collect();
        assert_eq!(got[1..], expected_rest[..]);
    }

    #[test]
    fn a_run_of_names_absorbs_its_parts() {
        // A run that ends in a common word also gives its name, which is said alone.
        assert_eq!(
            pick("We met Halcyra Health yesterday."),
            strings(&["Halcyra Health", "Halcyra"])
        );
        assert_eq!(pick("Unisam Admin"), strings(&["Unisam Admin", "Unisam"]));
        assert_eq!(
            pick("then Qxal Vroz Health"),
            strings(&["Qxal Vroz Health", "Qxal Vroz"])
        );
        // A run takes at most 3 capitalized tokens.
        let got = pick("then Qxal Vroz Mintu Brelk spoke");
        assert_eq!(got, strings(&["Qxal Vroz Mintu", "Brelk"]));
    }

    #[test]
    fn short_names_need_a_sentence_middle() {
        assert!(!terms::is_common("qux"));
        assert_eq!(pick("Qux went home."), Vec::<String>::new());
        assert_eq!(pick("Done. Qux went home."), Vec::<String>::new());
        assert_eq!(pick("Then Qux went home."), strings(&["Qux"]));
        assert_eq!(pick("Name: Qux went home."), strings(&["Qux"]));
        assert_eq!(pick("Name,\nQux went home."), Vec::<String>::new());
    }

    #[test]
    fn drops_letters_the_engine_cannot_write() {
        assert_eq!(pick("Then Ñoquis arrived"), Vec::<String>::new());
        assert_eq!(pick("Then Peñazqx arrived"), strings(&["Peñazqx"]));
    }

    #[test]
    fn drops_long_caps_single_letters_and_long_tokens() {
        let long = "x".repeat(31);
        let text = format!("Then ABCDEFG and QZ a {long} KUBERNETES abc12345 Zyphrex2");
        assert_eq!(pick(&text), strings(&["QZ", "Zyphrex2", "Zyphrex"]));
    }

    #[test]
    fn pastes_are_counted_by_whole_word() {
        let captured = Captured {
            window: None,
            hwnd: None,
            parts: vec![(Source::Field, "see Cifrex, Cifrex and Cifrex".to_string())],
        };
        // Three on screen, one pasted: kept. Three pasted: dropped. "Cifrexo" is another word.
        assert_eq!(
            extract(&captured, &strings(&["Cifrex"]), &|_| false),
            strings(&["Cifrex"])
        );
        assert_eq!(
            extract(&captured, &strings(&["Cifrex Cifrex (Cifrex)"]), &|_| false),
            Vec::<String>::new()
        );
        assert_eq!(
            extract(&captured, &strings(&["Cifrexo Cifrexo Cifrexo"]), &|_| {
                false
            }),
            strings(&["Cifrex"])
        );
    }

    #[test]
    fn urls_and_emails_are_dropped_whole() {
        let text = "Then see www.zyphrexcorp.com or zyphrexcorp.io/about or mail \
                    okonkwo.zyphrex@halcyra.es (https://halcyra.example/Brightloom?x=1) done";
        assert_eq!(pick(text), Vec::<String>::new());
    }

    #[test]
    fn a_term_in_two_sources_outranks_one_in_a_single_source() {
        let captured = Captured {
            window: None,
            hwnd: None,
            parts: vec![
                (Source::Title, "zqaxa".to_string()),
                (Source::Window, "zqbxb zqaxa".to_string()),
            ],
        };
        assert_eq!(
            extract(&captured, &[], &|_| false),
            strings(&["zqaxa", "zqbxb"])
        );
    }

    #[test]
    fn scheme_less_urls_are_dropped_whole() {
        let text = "Then app.halcyra.mx/reset?token=QwErTyUiOpAsDfGh and (www.zyphrex.ch)                     plus go.brightloom.xyz/a#Okonkwox and halcyra.cat:8080 and halcyra.mx.";
        assert_eq!(pick(text), Vec::<String>::new());
    }

    #[test]
    fn missing_spaces_and_file_names_are_not_urls() {
        // `Zyphrex.Next` (a missing space), `e.g.`, `Brightloom.js` and `main.rs` are text.
        let text =
            "Then Zyphrex.Next met e.g. Okonkwo, i.e. Halcyra, and Brightloom.js with main.rs";
        assert_eq!(
            set(pick(text)),
            set(strings(&["Zyphrex", "Okonkwo", "Halcyra", "Brightloom"]))
        );
    }

    #[test]
    fn long_chunks_are_dropped_whole() {
        let key = "kXbQmZpRtWvYnLsDfGhJ/aPoIuYtReWqAsDfGhJkLz+";
        assert_eq!(key.len(), 43);
        assert_eq!(pick(&format!("Then {key} was set")), Vec::<String>::new());
        assert_eq!(
            pick("Then (Zyphrex/Okonkwo/Halcyra/Brightloom) met"),
            Vec::<String>::new()
        );
        // Short chunks are still cut at the slash.
        assert_eq!(
            set(pick("Then Zyphrex/Okonkwo met")),
            set(strings(&["Zyphrex", "Okonkwo"]))
        );
    }

    #[test]
    fn iban_groups_are_dropped() {
        assert_eq!(
            pick("Then IBAN: ES91 2100 0418 4502 0005 1332 was set"),
            Vec::<String>::new()
        );
        assert_eq!(
            pick("Then GB29 NWBK 6016 1331 9268 19 was set"),
            Vec::<String>::new()
        );
        assert_eq!(
            pick("Then card 4111 1111 1111 1111 was set"),
            Vec::<String>::new()
        );
        // Model names with a space or without keep their words.
        assert_eq!(
            set(pick("We shipped RTX 5070 and RTX5070 units")),
            set(strings(&["RTX", "RTX5070"]))
        );
    }

    #[test]
    fn dropping_a_term_drops_its_case_variants() {
        let text = "Then Cifrex then cifrex then CIFREX and Zyphrex";
        let blocked = extract(&window(text), &[], &|t| t == "Cifrex");
        assert_eq!(blocked, strings(&["Zyphrex"]));
        let pastes = strings(&["Cifrex"]);
        let excluded = extract(&window(text), &pastes, &|_| false);
        assert_eq!(excluded, strings(&["Zyphrex"]));
    }

    #[test]
    fn debug_output_never_shows_the_text() {
        let captured = Captured {
            window: None,
            hwnd: None,
            parts: vec![(Source::Field, "Zyphrex secret".to_string())],
        };
        let shown = format!("{captured:?}");
        assert!(
            !shown.contains("Zyphrex") && !shown.contains("secret"),
            "{shown}"
        );
        assert!(shown.contains("14 bytes"), "{shown}");
    }

    #[test]
    fn large_windows_extract_quickly() {
        terms::load_word_lists();
        let common = [
            "the", "team", "will", "review", "notes", "meeting", "with", "about", "round", "money",
        ];
        let names = fake_names(300);
        let mut text = String::new();
        let mut i = 0usize;
        while text.len() < 100_000 {
            text.push_str(common[i % common.len()]);
            text.push(' ');
            if i.is_multiple_of(7) {
                text.push_str(&names[i % names.len()]);
                text.push(' ');
            }
            if i.is_multiple_of(11) {
                let name = &names[(i / 11) % names.len()];
                text.push_str(&format!(
                    "{}{} Health. ",
                    name[..1].to_uppercase(),
                    &name[1..]
                ));
            }
            if i.is_multiple_of(13) {
                text.push_str(&format!("use{}Thing get_{} 4111111{} ", i % 50, i % 40, i));
            }
            if i.is_multiple_of(17) {
                text.push_str(&format!(
                    "https://example.com/p/{i} user{i}@mail.example.org\n"
                ));
            }
            i += 1;
        }
        assert!(text.len() >= 100_000);
        let captured = window(&text);
        let started = Instant::now();
        let got = extract(&captured, &[], &|_| false);
        let elapsed = started.elapsed();
        println!(
            "extract: {} bytes, {} terms in {:?}",
            text.len(),
            got.len(),
            elapsed
        );
        assert_eq!(got.len(), MAX_TERMS);
        // 100 KB is four times the most a capture holds (20,000 walked characters plus 4,000
        // around the caret). The bound catches a quadratic rule, not machine speed: an
        // unoptimized build on a shared CI runner takes about 4x a release build here.
        let limit_ms = if cfg!(debug_assertions) { 250 } else { 50 };
        assert!(elapsed.as_millis() < limit_ms, "took {elapsed:?}");
    }

    #[test]
    fn names_inside_compound_tokens_are_terms() {
        // The repository and organisation names from a GitHub page: the person says "Unisam".
        let got = pick("Unisam2025 / UNISAM-MVP-Backend");
        assert!(got.contains(&"Unisam".to_string()), "{got:?}");
        assert!(got.contains(&"Unisam2025".to_string()), "{got:?}");
        assert!(got.contains(&"UNISAM-MVP-Backend".to_string()), "{got:?}");
        // `UNISAM` is the same word in other case, so only the better ranked spelling stays.
        assert_eq!(
            got.iter().filter(|t| fold(t) == "unisam").count(),
            1,
            "{got:?}"
        );
        // Short stems, common parts and model numbers give nothing more.
        assert_eq!(pick("We ordered the RTX5070 units"), strings(&["RTX5070"]));
        assert_eq!(
            pick("see the zyphrex-based build"),
            strings(&["zyphrex-based", "zyphrex"])
        );
        assert_eq!(pick("open the Windows11 page"), strings(&["Windows11"]));
    }
}
