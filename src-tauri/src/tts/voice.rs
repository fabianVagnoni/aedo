//! Which Kokoro voice reads a text: Spanish for Spanish, American English
//! for everything else.

use crate::audio_toolkit::detect_output_language;

/// Spanish voice (`ef_dora`); see `docs/architecture.md` ("Read aloud").
pub const SPANISH_VOICE: &str = "ef_dora";
/// Default voice (`af_heart`), also used when the language is in doubt.
pub const ENGLISH_VOICE: &str = "af_heart";

/// Picks the voice for `text`. Detection is limited to English and Spanish
/// and fails closed (the app's text language identification returns `None`
/// for short, mixed or non-prose text), so any doubt gives the English
/// voice.
pub fn pick_voice(text: &str) -> &'static str {
    let languages = ["en".to_string(), "es".to_string()];
    match detect_output_language(text, &languages).as_deref() {
        Some("es") => SPANISH_VOICE,
        _ => ENGLISH_VOICE,
    }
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

    #[test]
    fn code_and_empty_text_get_the_english_voice() {
        assert_eq!(pick_voice("fn main() {}"), "af_heart");
        assert_eq!(pick_voice(""), "af_heart");
    }
}
