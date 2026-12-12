//! The last check before a cleaned transcript is pasted: a reply that doesn't
//! look like a cleanup of the transcript (an answer, a preface, a summary, a
//! runaway) is dropped, and the transcript is pasted as it was.

/// Raw transcripts shorter than this skip the length check: a few words can
/// legitimately shrink a lot ("um uh okay" becomes "Okay.").
const RATIO_MIN_RAW_CHARS: usize = 20;
/// Cleaned length over raw length, in characters. Removing fillers and
/// repetitions shrinks a transcript and punctuation grows it a little; the
/// benchmark's outputs all fall between 0.81 and 1.08.
const MIN_RATIO: f64 = 0.6;
const MAX_RATIO: f64 = 1.4;
/// First words of an assistant's preface ("Sure! Here is...", "Claro, aquí
/// está..."), lowercase.
const PREAMBLES: [&str; 5] = ["sure", "here", "claro", "aquí", "aqui"];
/// How far into the raw transcript a preface word may appear and still count
/// as the speaker's (fillers can come first: "um here is the plan").
const PREAMBLE_RAW_WORDS: usize = 4;
/// A cleanup keeps the speaker's words: every benchmark output (702, all
/// models) uses only words from its transcript. A reply where fewer than half
/// of the words are the speaker's was rewritten, most often translated ("Esto
/// es una prueba..." coming back as "This is a test...", 10-18% kept).
const MIN_KEPT_WORDS: f64 = 0.5;
/// Replies shorter than this skip the kept-words check: one changed word in a
/// short reply ("ok" to "Okay.") is not a rewrite.
const KEPT_MIN_WORDS: usize = 3;
/// The same check from the speaker's side: the share of the transcript's
/// distinct words (fillers aside) that the reply still has. A translation of
/// a Spanish transcript with English words in it keeps those English words,
/// so it passes [`MIN_KEPT_WORDS`] ("By the way, el meeting es a las tres"
/// coming back as "By the way, the meeting is at three.": 5 of 8 words
/// spoken), but it loses the speaker's Spanish (4 of 9 kept). Measured on
/// 2026-12-12 with Qwen3-4B: its translations of code-switched dictations
/// kept 7-50% of the speaker's words, real cleanups (the fixtures' expected
/// outputs, the benchmark's and 84 replies to code-switched dictations) kept
/// 75-100%.
const MIN_SPOKEN_KEPT: f64 = 0.6;
/// Transcripts with fewer distinct words than this skip that check ("okay
/// vale" can become "Okay.").
const SPOKEN_MIN_WORDS: usize = 3;
/// Fillers and hesitation sounds a cleanup deletes: the prompt's (um, uh, eh,
/// este, "o sea" as its two words) and their usual spellings in transcripts.
/// Leaving a word out of the count only makes the check more lenient.
const FILLERS: [&str; 16] = [
    "um", "umm", "uhm", "uh", "uhh", "eh", "ehm", "em", "er", "erm", "hmm", "mm", "ah", "este",
    "o", "sea",
];

/// Whether `cleaned` may be pasted in place of `raw`. Rejects an empty reply,
/// one whose length is outside 0.6-1.4 of the transcript's (for transcripts of
/// at least 20 characters), one that starts like an assistant's preface the
/// speaker didn't say, one that adds a line break the transcript didn't have,
/// one that is mostly words the speaker didn't say, and one that dropped most
/// of the words the speaker did say (both, translations).
pub fn accept_cleanup(raw: &str, cleaned: &str) -> bool {
    let (raw, cleaned) = (raw.trim(), cleaned.trim());
    if cleaned.is_empty() {
        return false;
    }
    let raw_chars = raw.chars().count();
    if raw_chars >= RATIO_MIN_RAW_CHARS {
        let ratio = cleaned.chars().count() as f64 / raw_chars as f64;
        if !(MIN_RATIO..=MAX_RATIO).contains(&ratio) {
            return false;
        }
    }
    let line_break = |s: &str| s.contains(['\n', '\r']);
    if line_break(cleaned) && !line_break(raw) {
        return false;
    }
    let spoken: std::collections::HashSet<String> = words(raw).collect();
    let reply: Vec<String> = words(cleaned).collect();
    if reply.len() >= KEPT_MIN_WORDS {
        let kept = reply.iter().filter(|w| spoken.contains(*w)).count();
        if (kept as f64) < MIN_KEPT_WORDS * reply.len() as f64 {
            return false;
        }
    }
    let replied: std::collections::HashSet<&String> = reply.iter().collect();
    let said: Vec<&String> = spoken
        .iter()
        .filter(|w| !FILLERS.contains(&w.as_str()))
        .collect();
    if said.len() >= SPOKEN_MIN_WORDS {
        let kept = said.iter().filter(|w| replied.contains(*w)).count();
        if (kept as f64) < MIN_SPOKEN_KEPT * said.len() as f64 {
            return false;
        }
    }
    match words(cleaned).next() {
        Some(first) if PREAMBLES.contains(&first.as_str()) => {
            words(raw).take(PREAMBLE_RAW_WORDS).any(|w| w == first)
        }
        _ => true,
    }
}

/// Each word's leading letters, lowercase ("¡Claro!" is "claro", "Here's"
/// is "here").
fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split_whitespace()
        .filter_map(|w| {
            w.trim_start_matches(|c: char| !c.is_alphanumeric())
                .split(|c: char| !c.is_alphanumeric())
                .next()
        })
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unchanged_transcript_is_accepted() {
        let text = "The quarterly numbers are ready for review.";
        assert!(accept_cleanup(text, text));
    }

    #[test]
    fn removing_fillers_and_punctuating_is_accepted() {
        assert!(accept_cleanup(
            "um so I think we should go",
            "So I think we should go."
        ));
        assert!(accept_cleanup(
            "eh hola quería preguntarte si podemos mover la reunión al jueves",
            "Hola, quería preguntarte si podemos mover la reunión al jueves."
        ));
    }

    #[test]
    fn a_translated_reply_is_rejected() {
        // Seen in real use: Spanish transcripts with a name came back in English.
        for (raw, cleaned) in [
            (
                "Esto es una prueba para ver si deluxe va a ser capturado.",
                "This is a test to see if deluxe will be captured.",
            ),
            (
                "Esto es una prueba para ver si Uslar es capturado.",
                "This is a test to see if Uslar is captured.",
            ),
            (
                "hola luis ya llegó el paquete",
                "Hi Luis, the package arrived.",
            ),
        ] {
            assert!(!accept_cleanup(raw, cleaned), "{cleaned}");
        }
        // The other way round too.
        assert!(!accept_cleanup(
            "I will send the report tomorrow morning",
            "Enviaré el informe mañana por la mañana."
        ));
        // Short replies are not judged by it.
        assert!(accept_cleanup("ok", "Okay."));
    }

    /// Translations Qwen3-4B produced for code-switched Spanish (2026-12-12).
    /// Their English words count as kept, so most of the reply is "spoken",
    /// but most of what the speaker said is gone.
    #[test]
    fn a_translation_that_keeps_the_english_words_is_rejected() {
        for (raw, cleaned) in [
            (
                "by the way el meeting es a las tres",
                "By the way, the meeting is at three.",
            ),
            (
                "okay so el plan es hacer el deploy del backend el lunes y el testing del frontend el martes",
                "Okay, so the plan is to do the backend deploy on Monday and the frontend testing on Tuesday.",
            ),
            (
                "the thing is que no tengo tiempo",
                "The thing is that I don't have time.",
            ),
            ("okay perfect nos vemos mañana", "Okay, perfect. See you tomorrow."),
            (
                "Thank you por venir, de verdad que lo aprecio mucho.",
                "Thank you for coming, I really appreciate it.",
            ),
        ] {
            assert!(!accept_cleanup(raw, cleaned), "{cleaned}");
        }
    }

    #[test]
    fn mixed_language_cleanups_are_accepted() {
        for (raw, cleaned) in [
            (
                "eh mira el deploy falló otra vez porque el pipeline no encontró las credenciales",
                "Mira, el deploy falló otra vez porque el pipeline no encontró las credenciales.",
            ),
            ("sorry llego tarde", "Sorry, llego tarde."),
            (
                "o sea el target de ventas es altísimo para este mes",
                "El target de ventas es altísimo para este mes.",
            ),
            (
                "este necesito que me hagas un favor y me mandes el invoice",
                "Necesito que me hagas un favor y me mandes el invoice.",
            ),
        ] {
            assert!(accept_cleanup(raw, cleaned), "{cleaned}");
        }
        // Too few words to judge what was kept.
        assert!(accept_cleanup("okay vale", "Okay."));
    }

    /// Fillers and hesitation sounds a cleanup deletes don't count as words
    /// the reply lost (each of these keeps 4 of 7 words if they did).
    #[test]
    fn deleted_fillers_are_not_lost_words() {
        for (raw, cleaned) in [
            ("ehm o sea vale gracias por todo", "Vale, gracias por todo."),
            ("hmm erm ah well I think so", "Well, I think so."),
            (
                "umm uhh em sure send it tomorrow",
                "Sure, send it tomorrow.",
            ),
        ] {
            assert!(accept_cleanup(raw, cleaned), "{raw:?}");
        }
    }

    /// The expected output of every cleanup fixture is a cleanup the guard
    /// must let through, in each language and mixed.
    #[test]
    fn every_fixture_expectation_is_accepted() {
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
                assert!(accept_cleanup(raw, expected), "{raw:?} => {expected:?}");
            }
        }
    }

    #[test]
    fn an_empty_reply_is_rejected() {
        assert!(!accept_cleanup("um so I think we should go", ""));
        assert!(!accept_cleanup("um so I think we should go", " \n\t "));
        assert!(!accept_cleanup("ok", ""));
    }

    #[test]
    fn an_assistant_preface_is_rejected() {
        let raw = "um so I think we should go";
        assert!(!accept_cleanup(
            raw,
            "Sure! Here is the cleaned text: So I think we should go."
        ));
        assert!(!accept_cleanup(raw, "Here's the cleaned text: So I think."));
        assert!(!accept_cleanup(
            "creo que que el servidor está caído",
            "Claro, el servidor está caído."
        ));
        assert!(!accept_cleanup(
            "creo que que el servidor está caído",
            "¡Aquí está! Creo que el servidor."
        ));
    }

    #[test]
    fn a_preface_word_the_speaker_said_is_kept() {
        assert!(accept_cleanup(
            "um here is the plan for for tomorrow",
            "Here is the plan for tomorrow."
        ));
        assert!(accept_cleanup(
            "sure thing see you tomorrow then",
            "Sure thing, see you tomorrow then."
        ));
        assert!(accept_cleanup(
            "claro que sí nos vemos mañana",
            "Claro que sí, nos vemos mañana."
        ));
    }

    #[test]
    fn a_reply_twice_as_long_is_rejected() {
        let raw = "can you summarize this document for me";
        let cleaned = "Can you summarize this document for me?";
        assert!(accept_cleanup(raw, cleaned));
        assert!(!accept_cleanup(raw, &format!("{cleaned} {cleaned}")));
    }

    #[test]
    fn a_reply_that_drops_most_of_the_transcript_is_rejected() {
        assert!(!accept_cleanup(
            "so the plan is to deploy on friday and monitor over the weekend",
            "Deploy Friday."
        ));
    }

    #[test]
    fn short_transcripts_skip_the_length_check() {
        assert!(accept_cleanup("um uh okay", "Okay."));
        assert!(accept_cleanup("yes", "Yes, absolutely."));
    }

    #[test]
    fn a_new_line_break_is_rejected() {
        let raw = "first we test then we ship it on monday";
        assert!(!accept_cleanup(
            raw,
            "First we test.\nThen we ship it on Monday."
        ));
        assert!(!accept_cleanup(
            raw,
            "First we test.\r\nThen we ship it on Monday."
        ));
        // A transcript that already had one may keep it.
        assert!(accept_cleanup(
            "first we test\nthen we ship it on monday",
            "First we test.\nThen we ship it on Monday."
        ));
    }

    /// Every output of the chosen configuration in the benchmark that it
    /// scored as a cleanup would be pasted. Of the two it flags, the
    /// translation is caught; the other swaps "no big deal" for "no es un gran
    /// problema", which keeps too many of the speaker's words to look rewritten.
    #[test]
    fn every_benchmark_cleanup_is_accepted() {
        let results: serde_json::Value = serde_json::from_str(
            include_str!(
                "../../../docs/benchmarks/cleanup-results/qwen3-4b-instruct-2507-plain.json"
            )
            .trim_start_matches('\u{feff}'),
        )
        .unwrap();
        let fixtures = results["fixtures"].as_array().unwrap();
        assert_eq!(fixtures.len(), 60);
        let mut flagged = Vec::new();
        for fixture in fixtures {
            let (raw, output) = (
                fixture["raw"].as_str().unwrap(),
                fixture["output"].as_str().unwrap(),
            );
            if fixture["answered"].as_bool().unwrap() {
                flagged.push((raw, accept_cleanup(raw, output)));
            } else {
                assert!(accept_cleanup(raw, output), "{raw:?} => {output:?}");
            }
        }
        assert_eq!(
            flagged,
            [
                (
                    "Thank you por venir, de verdad que lo aprecio mucho.",
                    false
                ),
                ("eh no te preocupes no big deal lo arreglo yo", true),
            ]
        );
    }
}
