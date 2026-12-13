//! The last check before a cleaned transcript is pasted: a reply that doesn't
//! look like a cleanup of the transcript (an answer, a preface, a summary, a
//! runaway) is dropped, and the transcript is pasted as it was.

use std::collections::HashSet;

use crate::vocabulary::terms::{fold, is_common};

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
pub(super) const FILLERS: [&str; 16] = [
    "um", "umm", "uhm", "uh", "uhh", "eh", "ehm", "em", "er", "erm", "hmm", "mm", "ah", "este",
    "o", "sea",
];

/// Words a cleanup may write for a spoken one, besides changes of accent,
/// case and apostrophe and words joined or split.
const VARIANTS: [(&str, &str); 4] = [
    ("ok", "okay"),
    ("okay", "ok"),
    ("okey", "okay"),
    ("okey", "ok"),
];
/// Apostrophes, removed inside a word: ASCII, typographic, the modifier
/// letter, the acute accent and the backtick some keyboards give.
const APOSTROPHES: [char; 6] = ['\'', '\u{2019}', '\u{2018}', '\u{2BC}', '\u{B4}', '`'];
/// A misheard word the reply spells as the word it sounds like ("manajer" as
/// "manager") is at most this many letters away, and no further than half of
/// the longer word.
const MAX_SPELLING_EDITS: usize = 2;

/// Whether `cleaned` may be pasted in place of `raw`. Rejects an empty reply,
/// one whose length is outside 0.6-1.4 of the transcript's (for transcripts of
/// at least 20 characters), one that starts like an assistant's preface the
/// speaker didn't say, one that adds a line break the transcript didn't have,
/// one that is mostly words the speaker didn't say, one that dropped most of
/// the words the speaker did say (both, translations), and one with any word
/// the speaker didn't say (see [`only_spoken_words`]).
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
    let spoken: HashSet<String> = words(raw).collect();
    let reply: Vec<String> = words(cleaned).collect();
    if reply.len() >= KEPT_MIN_WORDS {
        let kept = reply.iter().filter(|w| spoken.contains(*w)).count();
        if (kept as f64) < MIN_KEPT_WORDS * reply.len() as f64 {
            return false;
        }
    }
    let replied: HashSet<&String> = reply.iter().collect();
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
    if !only_spoken_words(raw, cleaned) {
        return false;
    }
    match words(cleaned).next() {
        Some(first) if PREAMBLES.contains(&first.as_str()) => {
            words(raw).take(PREAMBLE_RAW_WORDS).any(|w| w == first)
        }
        _ => true,
    }
}

/// Whether every word of `cleaned` is one the speaker said. The prompt only
/// lets a cleanup delete words and fix punctuation, capitals and accents, but
/// the model sometimes swaps one phrase for a translation ("no big deal" for
/// "no es un gran problema", "call" for "llamado") or finishes a fragment from
/// its examples ("create a bash" as "Create a bash script."), and the other
/// checks let a single phrase through. A reply word counts as said when it is a
/// spoken word, two spoken words written as one ("front end" as "frontend"),
/// half of a spoken word written as two ("email" as "e-mail"), one of
/// [`VARIANTS`], or the spelling of a spoken word that is not a common English
/// or Spanish word, has no digit, and that the reply dropped: a misheard word
/// written as the word it sounds like ("chalenje" as "challenge"). A real word
/// changed into another ("creo" into "cree") or a number changed ("quince" into
/// "15", "3pm" into "4pm") changes what was said.
/// Measured on 2026-12-13 on 352 Qwen3-4B replies: it rejects every translation
/// and swap among them and none of the 125 replies labelled as good cleanups or
/// the 60 fixtures' expected outputs.
fn only_spoken_words(raw: &str, cleaned: &str) -> bool {
    explained_words(&folded_words(raw), &folded_words(cleaned))
        .into_iter()
        .all(|said| said)
}

/// For each word of `reply` (as [`folded_words`] gives them), whether
/// [`only_spoken_words`] counts it as one of `said`.
pub(super) fn explained_words(said: &[String], reply: &[String]) -> Vec<bool> {
    let spoken: HashSet<&str> = said.iter().map(String::as_str).collect();
    let replied: HashSet<&str> = reply.iter().map(String::as_str).collect();
    let joined: Vec<(String, bool)> = said
        .windows(2)
        .map(|pair| {
            let rare = !is_common(&pair[0]) || !is_common(&pair[1]);
            (format!("{}{}", pair[0], pair[1]), rare)
        })
        .collect();
    let misheard: Vec<&str> = spoken
        .iter()
        .copied()
        .filter(|w| !is_common(w))
        .chain(
            joined
                .iter()
                .filter(|(_, rare)| *rare)
                .map(|(j, _)| j.as_str()),
        )
        .filter(|w| !replied.contains(w) && !w.chars().any(|c| c.is_numeric()))
        .collect();
    let split = |i: usize| {
        let pair = |a: &String, b: &String| spoken.contains(format!("{a}{b}").as_str());
        (i > 0 && pair(&reply[i - 1], &reply[i]))
            || (i + 1 < reply.len() && pair(&reply[i], &reply[i + 1]))
    };
    reply
        .iter()
        .enumerate()
        .map(|(i, w)| {
            spoken.contains(w.as_str())
                || split(i)
                || joined.iter().any(|(j, _)| j == w)
                || VARIANTS
                    .iter()
                    .any(|(said, written)| written == w && spoken.contains(said))
                || misheard.iter().any(|m| spelling_of(w, m))
        })
        .collect()
}

/// Whether `written` is close enough to `heard` to be its spelling.
fn spelling_of(written: &str, heard: &str) -> bool {
    let edits = strsim::levenshtein(written, heard);
    let longest = written.chars().count().max(heard.chars().count());
    edits <= MAX_SPELLING_EDITS && 2 * edits <= longest
}

/// Each word's letters and digits, lowercase and without accents, with the
/// [`APOSTROPHES`] inside it removed ("Don't" is "dont", "¿Está?" is "esta").
/// Other marks split it ("front-end" is "front" and "end"). Folding comes
/// first, so an accent written as a separate mark doesn't split a word.
pub(super) fn folded_words(text: &str) -> Vec<String> {
    fold(text)
        .split_whitespace()
        .flat_map(|word| {
            let word: String = word.chars().filter(|c| !APOSTROPHES.contains(c)).collect();
            word.split(|c: char| !c.is_alphanumeric())
                .filter(|part| !part.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect()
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
        assert!(accept_cleanup("yes", "Yes!"));
    }

    /// Replies Qwen3-4B gave to code-switched dictations (2026-12-12/13): one
    /// phrase of the speaker's swapped for a translation. They keep enough of
    /// the speaker's words to pass the other checks.
    #[test]
    fn a_swapped_phrase_is_rejected() {
        for (raw, cleaned) in [
            (
                "eh no te preocupes no big deal lo arreglo yo",
                "No te preocupes, no es un gran problema, lo arreglo yo.",
            ),
            (
                "hoy no puedo porque tengo un call con el cliente a las cinco",
                "Hoy no puedo porque tengo un llamado con el cliente a las cinco.",
            ),
            (
                "eso es literally lo que te dije ayer",
                "Eso es literalmente lo que te dije ayer.",
            ),
            (
                "bueno by the way mañana no puedo ir",
                "Bueno, por el modo, mañana no puedo ir.",
            ),
            (
                "Fue un chalenje bastante grande, pero al final lo sacamos adelante.",
                "Fue un reto bastante grande, pero al final lo sacamos adelante.",
            ),
        ] {
            assert!(!accept_cleanup(raw, cleaned), "{cleaned}");
        }
    }

    /// A word changed into another real word changes what was said, even a
    /// close one, and so do digits for a spoken number.
    #[test]
    fn a_changed_word_is_rejected() {
        for (raw, cleaned) in [
            (
                "creo que el dashboard ya está listo",
                "Cree que el dashboard ya está listo.",
            ),
            (
                "has hecho el deploy del backend",
                "Ha hecho el deploy del backend.",
            ),
            (
                "el manager dijo que es el quince de diciembre",
                "El manager dijo que es el 15 de diciembre.",
            ),
            ("nos vemos a las 3pm", "Nos vemos a las 4pm."),
            ("usa la v2 del modelo", "Usa la v3 del modelo."),
        ] {
            assert!(!accept_cleanup(raw, cleaned), "{cleaned}");
        }
    }

    /// Fragments the model completed from its prompt's examples.
    #[test]
    fn a_completed_fragment_is_rejected() {
        for (raw, cleaned) in [
            ("create a bash", "Create a bash script."),
            ("explain how a hash", "Explain how a hash map works."),
            ("yes", "Yes, absolutely."),
        ] {
            assert!(!accept_cleanup(raw, cleaned), "{cleaned}");
        }
    }

    /// Spelling may change: accents, case, apostrophes, hyphens, "ok", and a
    /// misheard word that isn't a real one spelled as the word it sounds like.
    #[test]
    fn spelling_fixes_are_accepted() {
        for (raw, cleaned) in [
            ("ok", "Okay."),
            ("okay vamos", "Ok, vamos."),
            ("okey vamos", "Ok, vamos."),
            ("send me an email", "Send me an e-mail."),
            ("vamos aver que pasa", "Vamos a ver que pasa."),
            ("i don\u{2019}t know", "I don\u{B4}t know."),
            ("la canción nueva", "La cancio\u{301}n nueva."),
            (
                "el deploy esta listo para mañana",
                "El deploy está listo para mañana.",
            ),
            ("the front end is ready", "The frontend is ready."),
            ("i dont know", "I don't know."),
            ("the front-end is ready", "The front end is ready."),
            (
                "El manajer dijo que el de Adeline es el quince de diciembre.",
                "El manager dijo que el de Adeline es el quince de diciembre.",
            ),
            (
                "Fue un chalenje bastante grande, pero al final lo sacamos adelante.",
                "Fue un challenge bastante grande, pero al final lo sacamos adelante.",
            ),
            (
                "Estoy un poco burnet out con tanto trabajo, la verdad.",
                "Estoy un poco burnout con tanto trabajo, la verdad.",
            ),
        ] {
            assert!(accept_cleanup(raw, cleaned), "{cleaned}");
        }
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
    /// scored as a cleanup would be pasted, and both it flags are caught: a
    /// translation, and "no big deal" swapped for "no es un gran problema".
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
                ("eh no te preocupes no big deal lo arreglo yo", false),
            ]
        );
    }
}
