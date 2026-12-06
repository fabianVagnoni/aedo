//! Phonetic keys for the custom vocabulary: how a term sounds, so the corrector can match a
//! misheard name to it. English Double Metaphone only; a separate Spanish key was tried on
//! paper and added false matches (see the plan).

use super::terms::fold;
use rphonetic::DoubleMetaphone;

/// Double Metaphone (primary, alternate) of `word` folded to lowercase letters, with every
/// non-letter removed (digits, spaces, hyphens, apostrophes). Full length: the default
/// 4-character truncation merges or splits names wrongly. Empty strings when no letters.
pub fn english_keys(word: &str) -> (String, String) {
    let letters: String = fold(word).chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() {
        return (String::new(), String::new());
    }
    let result = DoubleMetaphone::new(None).double_metaphone(&letters);
    (result.primary(), result.alternate())
}

/// Levenshtein distance between two keys, over chars.
pub fn key_distance(a: &str, b: &str) -> usize {
    strsim::levenshtein(a, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn min_pair_distance(a: &str, b: &str) -> usize {
        let (a1, a2) = english_keys(a);
        let (b1, b2) = english_keys(b);
        [(&a1, &b1), (&a1, &b2), (&a2, &b1), (&a2, &b2)]
            .iter()
            .map(|(x, y)| key_distance(x, y))
            .min()
            .unwrap()
    }

    #[test]
    fn english_keys_match_sound_alikes() {
        assert_eq!(english_keys("Xyphrex").0, english_keys("Zyphrex").0);
        assert_eq!(english_keys("Quen").0, english_keys("Qwen").0);
        assert!(key_distance(&english_keys("Akonquo").0, &english_keys("Okonkwo").0) <= 1);
        assert!(key_distance(&english_keys("Brictloum").0, &english_keys("Brightloom").0) <= 1);
        assert!(key_distance(&english_keys("Nubexa").0, &english_keys("Nuvexa").0) <= 1);
        assert!(min_pair_distance("Pagnoni", "Vagnoni") <= 1);
    }

    #[test]
    fn keys_are_full_length() {
        assert!(english_keys("Brightloom").0.len() > 4);
    }

    #[test]
    fn keys_keep_distance_from_unlisted_rare_names() {
        assert!(min_pair_distance("Bagnoli", "Vagnoni") > 1);
    }

    #[test]
    fn keys_ignore_digits_and_case() {
        assert_eq!(english_keys("GPT5"), english_keys("gpt"));
        assert_eq!(english_keys("12"), (String::new(), String::new()));
    }
}
