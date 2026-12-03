//! Which Kokoro voice reads a text: Spanish for Spanish, American English
//! for everything else.

use crate::audio_toolkit::detect_output_language;

/// Spanish voice (`ef_dora`); see `docs/architecture.md` ("Read aloud").
pub const SPANISH_VOICE: &str = "ef_dora";
/// Default voice (`af_heart`), also used when the language is in doubt.
pub const ENGLISH_VOICE: &str = "af_heart";

/// Picks the voice for `text`. Detection is limited to English and Spanish
/// (the app's text language identification returns `None` for short, mixed
/// or non-prose text). When it is in doubt, text with a Spanish letter or
/// mark (`ñ`, `¿`, `¡`, an accented vowel) gets the Spanish voice and
/// anything else the English one.
pub fn pick_voice(text: &str) -> &'static str {
    let languages = ["en".to_string(), "es".to_string()];
    match detect_output_language(text, &languages).as_deref() {
        Some("es") => SPANISH_VOICE,
        Some(_) => ENGLISH_VOICE,
        None if looks_spanish(text) => SPANISH_VOICE,
        None => ENGLISH_VOICE,
    }
}

/// Whether `text` has a letter or mark only Spanish uses among the two.
fn looks_spanish(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c,
            'ñ' | 'Ñ' | '¿' | '¡' | 'á' | 'é' | 'í' | 'ó' | 'ú' | 'Á' | 'É' | 'Í' | 'Ó' | 'Ú'
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spanish_text_gets_the_spanish_voice() {
        assert_eq!(
            pick_voice("Hola, ¿cómo estás? Muy bien, gracias."),
            "ef_dora"
        );
    }

    #[test]
    fn english_text_gets_the_english_voice() {
        assert_eq!(pick_voice("Hello, how are you?"), "af_heart");
    }

    /// Review fix: detection is in doubt on short text, where Spanish
    /// letters and marks still tell.
    #[test]
    fn short_text_with_spanish_letters_gets_the_spanish_voice() {
        for text in ["¿Sí?", "¡Hola!", "Mañana.", "Está bien.", "Adiós."] {
            assert_eq!(pick_voice(text), "ef_dora", "{text}");
        }
        for text in ["OK.", "Thanks!", "Hello."] {
            assert_eq!(pick_voice(text), "af_heart", "{text}");
        }
    }

    #[test]
    fn code_and_empty_text_get_the_english_voice() {
        assert_eq!(pick_voice("fn main() {}"), "af_heart");
        assert_eq!(pick_voice(""), "af_heart");
    }
}
