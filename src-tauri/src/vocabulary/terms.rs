//! Term rules and the English/Spanish common-word lists (spec 5.1).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// The lists under `resources/` are the source of truth (`scripts/make_common_words.py`
/// writes them). They are embedded, about 250 KB each, and parsed once on first use.
static EN_WORDS: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| parse_list(include_str!("../../resources/common_words_en.txt")));
static ES_WORDS: LazyLock<HashSet<&'static str>> =
    LazyLock::new(|| parse_list(include_str!("../../resources/common_words_es.txt")));

/// Rarer real words (`scripts/make_known_words.py`, about 1 MB embedded), folded, with their
/// Zipf frequency in tenths. The corrector's known-word guard reads them.
static KNOWN_WORDS: LazyLock<HashMap<&'static str, u8>> =
    LazyLock::new(|| parse_known(include_str!("../../resources/known_words.txt")));

/// `@27` starts a group of words with Zipf 2.7; `#` lines are comments.
fn parse_known(raw: &'static str) -> HashMap<&'static str, u8> {
    let mut words = HashMap::new();
    let mut tenths = 0u8;
    for line in raw.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        match line.strip_prefix('@') {
            Some(group) => tenths = group.parse().unwrap_or(0),
            None => {
                words.insert(line, tenths);
            }
        }
    }
    words
}

/// The Zipf frequency (in tenths, the higher of English and Spanish) of a real word too rare
/// for the common lists, or `None`. `letters` must be folded.
pub(crate) fn known_word_tenths(letters: &str) -> Option<u8> {
    KNOWN_WORDS.get(letters).copied()
}

/// Parses the embedded word lists now (the common lists and `known_words.txt`), so the first
/// dictation does not pay for it. Returns how many common and known words are loaded.
pub fn load_word_lists() -> (usize, usize) {
    (EN_WORDS.len() + ES_WORDS.len(), KNOWN_WORDS.len())
}

/// One word per line; lines starting with `#` are comments.
fn parse_list(raw: &'static str) -> HashSet<&'static str> {
    raw.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect()
}

/// Longest valid term, in chars (not bytes).
const MAX_TERM_CHARS: usize = 40;

/// Latin-1 and Latin Extended-A letters Parakeet's tokenizer has no piece for, so the decoder
/// would skip a term holding one (with a log line quoting it). Found by
/// `vocabulary::bench::allowed_chars_tokenize_on_device`. Sorted, for `binary_search`.
const UNWRITABLE: [char; 64] = [
    '\u{CB}', '\u{CF}', '\u{D0}', '\u{D1}', '\u{D2}', '\u{D9}', '\u{DB}', '\u{DE}', '\u{F0}',
    '\u{FE}', '\u{FF}', '\u{108}', '\u{109}', '\u{110}', '\u{114}', '\u{115}', '\u{11C}',
    '\u{11D}', '\u{11E}', '\u{11F}', '\u{124}', '\u{125}', '\u{128}', '\u{129}', '\u{12C}',
    '\u{12D}', '\u{130}', '\u{131}', '\u{132}', '\u{133}', '\u{134}', '\u{135}', '\u{138}',
    '\u{139}', '\u{13F}', '\u{140}', '\u{149}', '\u{14A}', '\u{14B}', '\u{14C}', '\u{14D}',
    '\u{14E}', '\u{14F}', '\u{154}', '\u{156}', '\u{157}', '\u{15C}', '\u{15D}', '\u{15E}',
    '\u{15F}', '\u{162}', '\u{163}', '\u{166}', '\u{167}', '\u{168}', '\u{169}', '\u{16C}',
    '\u{16D}', '\u{174}', '\u{175}', '\u{176}', '\u{177}', '\u{178}', '\u{17F}',
];

/// A letter a term may contain: ASCII, the Latin-1 Supplement letters (`À` to `ÿ`, which
/// leaves out `×` and `÷`) and Latin Extended-A, less the ones Parakeet cannot write.
fn is_term_letter(c: char) -> bool {
    let in_range = c.is_ascii_alphabetic()
        || (('\u{C0}'..='\u{FF}').contains(&c) && c != '×' && c != '÷')
        || ('\u{100}'..='\u{17F}').contains(&c);
    in_range && (c.is_ascii() || UNWRITABLE.binary_search(&c).is_err())
}

fn is_term_char(c: char) -> bool {
    is_term_letter(c) || c.is_ascii_digit() || matches!(c, ' ' | '-' | '_' | '.' | '\'')
}

/// Trims and collapses whitespace, then checks the term rules (spec 5.1): 1 to 40 chars,
/// only letters of Western European languages, digits, spaces and `- _ . '`, and at least one
/// letter. Returns `None` for anything else, so nothing odd reaches the engine.
pub fn normalize_term(raw: &str) -> Option<String> {
    let mut term = String::with_capacity(raw.len());
    for word in raw.split_whitespace() {
        if !term.is_empty() {
            term.push(' ');
        }
        term.push_str(word);
    }
    let chars = term.chars().count();
    if chars == 0 || chars > MAX_TERM_CHARS {
        return None;
    }
    if !term.chars().all(is_term_char) || !term.chars().any(is_term_letter) {
        return None;
    }
    Some(term)
}

/// Lowercase with accents removed. It matches `fold` in `scripts/make_common_words.py`
/// (NFKD, drop combining marks, lowercase) for ASCII, Latin-1 and Latin Extended-A, which is
/// all a valid term can hold; the list test checks every list entry against it.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii() {
            out.push(c.to_ascii_lowercase());
            continue;
        }
        match c {
            // Combining marks, as in text that arrives decomposed.
            '\u{300}'..='\u{36F}' => {}
            'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'Ā' | 'ā'
            | 'Ă' | 'ă' | 'Ą' | 'ą' => out.push('a'),
            'Ç' | 'ç' | 'Ć' | 'ć' | 'Ĉ' | 'ĉ' | 'Ċ' | 'ċ' | 'Č' | 'č' => out.push('c'),
            'Ď' | 'ď' => out.push('d'),
            'È' | 'É' | 'Ê' | 'Ë' | 'è' | 'é' | 'ê' | 'ë' | 'Ē' | 'ē' | 'Ĕ' | 'ĕ' | 'Ė' | 'ė'
            | 'Ę' | 'ę' | 'Ě' | 'ě' => out.push('e'),
            'Ĝ' | 'ĝ' | 'Ğ' | 'ğ' | 'Ġ' | 'ġ' | 'Ģ' | 'ģ' => out.push('g'),
            'Ĥ' | 'ĥ' => out.push('h'),
            'Ì' | 'Í' | 'Î' | 'Ï' | 'ì' | 'í' | 'î' | 'ï' | 'Ĩ' | 'ĩ' | 'Ī' | 'ī' | 'Ĭ' | 'ĭ'
            | 'Į' | 'į' | 'İ' => out.push('i'),
            'Ĳ' | 'ĳ' => out.push_str("ij"),
            'Ĵ' | 'ĵ' => out.push('j'),
            'Ķ' | 'ķ' => out.push('k'),
            'Ĺ' | 'ĺ' | 'Ļ' | 'ļ' | 'Ľ' | 'ľ' => out.push('l'),
            'Ŀ' | 'ŀ' => out.push_str("l·"),
            'Ñ' | 'ñ' | 'Ń' | 'ń' | 'Ņ' | 'ņ' | 'Ň' | 'ň' => out.push('n'),
            'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'Ō' | 'ō' | 'Ŏ' | 'ŏ'
            | 'Ő' | 'ő' => out.push('o'),
            'Ŕ' | 'ŕ' | 'Ŗ' | 'ŗ' | 'Ř' | 'ř' => out.push('r'),
            'Ś' | 'ś' | 'Ŝ' | 'ŝ' | 'Ş' | 'ş' | 'Š' | 'š' | 'ſ' => out.push('s'),
            'Ţ' | 'ţ' | 'Ť' | 'ť' => out.push('t'),
            'Ù' | 'Ú' | 'Û' | 'Ü' | 'ù' | 'ú' | 'û' | 'ü' | 'Ũ' | 'ũ' | 'Ū' | 'ū' | 'Ŭ' | 'ŭ'
            | 'Ů' | 'ů' | 'Ű' | 'ű' | 'Ų' | 'ų' => out.push('u'),
            'Ŵ' | 'ŵ' => out.push('w'),
            'Ý' | 'ý' | 'ÿ' | 'Ŷ' | 'ŷ' | 'Ÿ' => out.push('y'),
            'Ź' | 'ź' | 'Ż' | 'ż' | 'Ž' | 'ž' => out.push('z'),
            'ŉ' => out.push_str("ʼn"),
            // Letters with no decomposition (ß, æ, ø, ł, đ, þ, ...) just lowercase.
            _ => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// Whether `word` is among the 30,000 most frequent English or Spanish words, ignoring
/// case and accents.
pub fn is_common(word: &str) -> bool {
    let folded = fold(word);
    EN_WORDS.contains(folded.as_str()) || ES_WORDS.contains(folded.as_str())
}

/// Whether `word` is in the English list and in the Spanish list, ignoring case and accents.
pub fn common_languages(word: &str) -> (bool, bool) {
    let folded = fold(word);
    (
        EN_WORDS.contains(folded.as_str()),
        ES_WORDS.contains(folded.as_str()),
    )
}

/// Whether `word` is in the English list and not the Spanish one, ignoring case and accents.
pub fn is_common_english_only(word: &str) -> bool {
    let folded = fold(word);
    EN_WORDS.contains(folded.as_str()) && !ES_WORDS.contains(folded.as_str())
}

/// Whether `word` is in the Spanish list and not the English one, ignoring case and accents.
pub fn is_common_spanish_only(word: &str) -> bool {
    let folded = fold(word);
    ES_WORDS.contains(folded.as_str()) && !EN_WORDS.contains(folded.as_str())
}

/// The parts of a term as it would be spoken: split at spaces, `_`, `-` and `.`, and inside
/// words at camelCase and PascalCase boundaries. An acronym run stays whole
/// (`HTTPServer` gives `HTTP`, `Server`). Digits stay with the letters before them.
/// Parts keep their spelling.
pub fn spoken_parts(term: &str) -> Vec<String> {
    let mut parts = Vec::new();
    for chunk in term.split(|c: char| c.is_whitespace() || matches!(c, '_' | '-' | '.')) {
        let chars: Vec<char> = chunk.chars().collect();
        let mut start = 0;
        for i in 1..chars.len() {
            let (prev, cur) = (chars[i - 1], chars[i]);
            let boundary = cur.is_uppercase()
                && (prev.is_lowercase()
                    || prev.is_ascii_digit()
                    || (prev.is_uppercase() && chars.get(i + 1).is_some_and(|n| n.is_lowercase())));
            if boundary {
                parts.push(chars[start..i].iter().collect());
                start = i;
            }
        }
        if start < chars.len() {
            parts.push(chars[start..].iter().collect());
        }
    }
    parts
}

/// Whether every spoken part of `term` is a common word. A term of one common word counts
/// (`TODO`, `login`); one that is not in the lists, such as `README`, does not.
pub fn is_all_common_compound(term: &str) -> bool {
    let parts = spoken_parts(term);
    !parts.is_empty() && parts.iter().all(|p| is_common(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_term_rejects_invalid() {
        assert_eq!(normalize_term("  Zyphrex  "), Some("Zyphrex".to_string()));
        assert_eq!(normalize_term("a  b"), Some("a b".to_string()));
        assert_eq!(normalize_term(""), None);
        assert_eq!(normalize_term("123"), None);
        assert_eq!(normalize_term("名前"), None);
        assert_eq!(normalize_term(&"x".repeat(41)), None);
        assert_eq!(normalize_term("<|endoftext|>"), None);
        assert_eq!(normalize_term("hi🙂"), None);
    }

    #[test]
    fn normalize_term_accepts_the_allowed_characters() {
        // Latin-1 and Latin Extended-A letters, digits and `- _ . '`.
        for ok in [
            "Núñez",
            "Müller",
            "Çelik",
            "Łódź",
            "O'Brien",
            "foo-bar_baz.js",
            "RTX 5070",
        ] {
            assert_eq!(normalize_term(ok).as_deref(), Some(ok), "{ok}");
        }
        // Whitespace of any kind collapses to one space.
        assert_eq!(normalize_term("\ta \u{a0} b\n"), Some("a b".to_string()));
        // The limit counts chars, not bytes: 40 two-byte letters are fine, 41 are not.
        assert!(normalize_term(&"é".repeat(40)).is_some());
        assert!(normalize_term(&"é".repeat(41)).is_none());
        // `×` and `÷` are in Latin-1 but are not letters; other punctuation is out.
        for bad in ["a×b", "a÷b", "a/b", "a@b", "a,b", "a:b", "a\u{301}", "ß→"] {
            assert_eq!(normalize_term(bad), None, "{bad}");
        }
        // Letters Parakeet cannot write are out (Ñ, but not ñ; ğ, ı, ÿ, ſ).
        for bad in ["ESPAÑA", "Çağrı", "ÿ", "ſ", "Ŀ"] {
            assert_eq!(normalize_term(bad), None, "{bad}");
        }
        assert!(normalize_term("España").is_some());
        assert!(UNWRITABLE.windows(2).all(|w| w[0] < w[1]));
        // A term needs a letter, however long the rest is.
        assert_eq!(normalize_term("-_.'"), None);
        assert_eq!(normalize_term("5070 -"), None);
        assert!(normalize_term("5070x").is_some());
    }

    #[test]
    fn fold_strips_accents_and_case() {
        assert_eq!(fold("Núñez Ü"), "nunez u");
        assert_eq!(fold("Çelik Łódź İstanbul"), "celik łodz istanbul");
        // A decomposed accent (e + combining acute) folds like the composed letter.
        assert_eq!(fold("e\u{301}"), "e");
    }

    #[test]
    fn common_words_cover_both_languages() {
        for w in ["tag", "Data", "tiempo", "Rápido"] {
            assert!(is_common(w), "{w}");
        }
        for w in ["zyphrex", "okonkwo"] {
            assert!(!is_common(w), "{w}");
        }
    }

    #[test]
    fn common_word_lists_are_folded_and_sized() {
        for (name, list) in [("en", &*EN_WORDS), ("es", &*ES_WORDS)] {
            assert!(list.len() > 25_000, "{name} has {}", list.len());
            for w in list.iter() {
                assert_eq!(fold(w), *w, "{name}: {w} is not folded");
            }
        }
    }

    #[test]
    fn load_word_lists_loads_both() {
        let (common, known) = load_word_lists();
        assert!(common > 50_000, "{common} common words");
        assert!(known > 100_000, "{known} known words");
    }

    /// The first-use parse cost of each list (Task 6, fix round 3). Run alone, in release:
    /// `cargo test --release --lib vocabulary::terms::tests::word_list_parse_cost -- --ignored
    /// --nocapture`.
    #[test]
    #[ignore]
    fn word_list_parse_cost() {
        use std::time::Instant;
        let started = Instant::now();
        let en = EN_WORDS.len();
        let en_ms = started.elapsed().as_secs_f64() * 1000.0;
        let started = Instant::now();
        let es = ES_WORDS.len();
        let es_ms = started.elapsed().as_secs_f64() * 1000.0;
        let started = Instant::now();
        let known = KNOWN_WORDS.len();
        let known_ms = started.elapsed().as_secs_f64() * 1000.0;
        println!(
            "common en {en} words {en_ms:.1} ms, common es {es} words {es_ms:.1} ms, known {known} words {known_ms:.1} ms"
        );
    }

    #[test]
    fn known_words_are_rarer_real_words() {
        for w in ["vukovar", "ganais", "digais", "kierkegaard", "dagenham"] {
            assert!(known_word_tenths(w).is_some_and(|z| z >= 20), "{w}");
        }
        // Names that were misheard in the benchmark are not words.
        for w in [
            "xyphrex",
            "nubexa",
            "brictloum",
            "akonquo",
            "pagnoni",
            "superbase",
        ] {
            assert_eq!(known_word_tenths(w), None, "{w}");
        }
        for w in KNOWN_WORDS.keys() {
            assert_eq!(fold(w), *w, "{w} is not folded");
            assert!(!is_common(w), "{w} is common");
        }
    }

    #[test]
    fn spoken_parts_split_identifiers() {
        let parts = |t: &str| spoken_parts(t);
        assert_eq!(parts("useEffect"), ["use", "Effect"]);
        assert_eq!(parts("PanelApp"), ["Panel", "App"]);
        assert_eq!(parts("bench_stt"), ["bench", "stt"]);
        assert_eq!(parts("HTTPServer"), ["HTTP", "Server"]);
        assert_eq!(parts("Halcyra Health"), ["Halcyra", "Health"]);
        assert_eq!(parts("kebab-case.name"), ["kebab", "case", "name"]);
        assert_eq!(parts("README"), ["README"]);
        assert_eq!(parts("Web3Auth"), ["Web3", "Auth"]);
        assert_eq!(parts("don't"), ["don't"]);
        assert_eq!(parts("  a__b  "), ["a", "b"]);
        assert!(parts("-_.").is_empty());
    }

    #[test]
    fn all_common_compounds_are_recognized() {
        for t in ["getData", "TODO", "panel app", "isOpen"] {
            assert!(is_all_common_compound(t), "{t}");
        }
        for t in ["Brightloom", "useZyphrex", "Halcyra Health", ""] {
            assert!(!is_all_common_compound(t), "{t}");
        }
    }

    #[test]
    fn names_in_frequency_lists_are_common() {
        // The "leaves alone" Xavier case in the corrector relies on this.
        assert!(is_common("Xavier"));
    }
}
