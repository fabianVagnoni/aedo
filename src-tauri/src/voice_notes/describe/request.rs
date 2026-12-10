//! The requests to the description server (spec §5.4 "Request" and "Prompts", revision 3): the
//! sound and the frames go in two requests, and the answers are joined. Pure: no I/O.
//!
//! Why two: asked about the sound and the frames at once, the model describes the sound the
//! picture suggests (a dog's bark heard over a police car came out as "a siren"; a whip's crack
//! over a cat as "a meow"). Asked apart, it says what it hears.
//!
//! Rules enforced here:
//! - "What is heard" is asked with the sound alone, Parakeet's words and the sound tagger's
//!   labels; "what is seen" with the frames alone. Silence is never asked about: its line is
//!   fixed ([`Heard::Silent`]). The answer is the two, heard first ([`compose`]).
//! - The prompts are in the app's language (Spanish when `app_language` starts with `es`,
//!   English otherwise), and never name WhatsApp.
//! - The sound is the first [`AUDIO_SECS`] seconds as 16 kHz mono 16-bit WAV; below
//!   [`SILENCE_DBFS`] RMS it is silent.
//! - The words are cut to the share of the text matching the first 30 s, at a word boundary,
//!   at most [`MAX_WORDS_CHARS`] characters.
//! - The tagger's labels are hints, at most [`MAX_TAGS`] at [`MIN_TAG_SCORE`] or more, without
//!   the ones too broad to name anything ([`BROAD_TAGS`]).
//! - The fields are pinned: `temperature 0`, `max_tokens 120`, `cache_prompt false`,
//!   `chat_template_kwargs.enable_thinking false`.
//! - An answer that hit `max_tokens` ends at its last whole sentence (`…` when it has none),
//!   never mid-sentence: long quoted words make it happen.

use std::io::Cursor;

use base64::Engine as _;
use serde_json::{json, Value};

use crate::voice_notes::frames::Png;

/// The language of the prompts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lang {
    En,
    Es,
}

impl Lang {
    /// Spanish when the app's language (`settings.app_language`) starts with `es`.
    pub(crate) fn from_app_language(app_language: &str) -> Self {
        if app_language.starts_with("es") {
            Lang::Es
        } else {
            Lang::En
        }
    }
}

pub(crate) const HEARD_PROMPT_EN: &str = "You describe the sound of a sticker or short video. Listen to the audio only. Answer in English with one or two short sentences starting with \"You can hear\": what makes each sound and how it sounds (for example: a voice, laughter, a bark, a crack, a knock, a whistle, a siren, applause, music). If someone says one short sentence, quote it exactly in the language it is spoken, without translating it; if they say more, say in a few words what they talk about, without quoting it. Also mention the music and any other sounds before, during or after the voice. If you are not sure of the source, describe how it sounds instead of guessing. No preamble.";
pub(crate) const HEARD_PROMPT_ES: &str = "Describes el sonido de un sticker o vídeo corto. Escucha solo el audio. Responde en español con una o dos frases cortas que empiecen por «Se oye»: qué produce cada sonido y cómo suena (por ejemplo: voz, risa, ladrido, chasquido, golpe, silbido, sirena, aplausos, música). Si alguien dice una frase corta, cítala exacta entre comillas, en el idioma en que se dice, sin traducirla; si habla más, di en pocas palabras de qué habla, sin citarlo. Menciona también la música y los demás sonidos que haya antes, durante o después de la voz. Si no estás seguro de la fuente, describe cómo suena en vez de adivinar. Sin introducciones.";
pub(crate) const SEEN_PROMPT_EN: &str = "You describe what is seen in a few frames of an animated sticker or short video. Answer in English with one short sentence starting with \"You can see\": who or what appears and what it does, what it holds in its hands or paws only if it really holds something, and any written text that can be seen, quoted exactly. Name objects precisely. Do not describe sounds. No preamble.";
pub(crate) const SEEN_PROMPT_ES: &str = "Describes lo que se ve en unos fotogramas de un sticker animado o vídeo corto. Responde en español con una frase corta que empiece por «Se ve»: quién o qué aparece y qué hace, lo que sostenga en las manos o patas solo si de verdad sostiene algo, y todo texto escrito que se vea, citado tal cual entre comillas. Nombra los objetos con precisión. No describas sonidos. Sin introducciones.";

/// The tagger's labels too broad to name a sound.
pub(crate) const BROAD_TAGS: [&str; 10] = [
    "Speech",
    "Animal",
    "Domestic animals",
    "Wild animals",
    "Sound effect",
    "Inside",
    "Outside",
    "Silence",
    "Noise",
    "Environmental noise",
];
/// A tag below this score is not sent.
pub(crate) const MIN_TAG_SCORE: f32 = 0.15;
/// The most tags sent.
pub(crate) const MAX_TAGS: usize = 5;

/// The longest sound sent, in seconds.
pub(crate) const AUDIO_SECS: usize = 30;
/// A sound whose RMS is below this is left out as silent.
pub(crate) const SILENCE_DBFS: f32 = -50.0;
/// The most characters of Parakeet's words sent.
pub(crate) const MAX_WORDS_CHARS: usize = 600;
/// Words past which the speech is long: the request then tells the model not to quote it. Told
/// only by the system prompt to judge the length itself, the model quoted a 60 s video's 82 words
/// in Spanish; a sticker's phrase is well under this.
pub(crate) const LONG_SPEECH_WORDS: usize = 20;

/// The score from which a tag that is no voice is named beside the words: told only by the system
/// prompt and the tags line to mention the other sounds, the model left out a glass breaking right
/// after a phrase (Breaking 0.61) in a 5 s video, every time.
pub(crate) const OTHER_SOUND_SCORE: f32 = 0.3;

/// The tagger's labels for the voice itself (speaking, singing, shouting): no sound beside it.
/// Laughter, crying and screaming are not here: said after words, they are worth naming.
pub(crate) const VOICE_TAGS: [&str; 27] = [
    "Speech",
    "Male speech",
    "Female speech",
    "Child speech",
    "Conversation",
    "Narration",
    "Babbling",
    "Speech synthesizer",
    "Whispering",
    "Chatter",
    "Singing",
    "Choir",
    "Yodeling",
    "Chant",
    "Mantra",
    "Male singing",
    "Female singing",
    "Child singing",
    "Synthetic singing",
    "Rapping",
    "Humming",
    "Shout",
    "Yell",
    "Bellow",
    "Whoop",
    "Battle cry",
    "Children shouting",
];

const SAMPLE_RATE: u32 = 16_000;
const MAX_TOKENS: u32 = 120;

/// What a description is made from.
pub(crate) struct DescribeInput {
    /// 16 kHz mono, the whole media.
    pub samples: Vec<f32>,
    /// Parakeet's words for the whole media, possibly empty.
    pub words: String,
    pub frames: Vec<Png>,
    /// The sound tagger's labels for the first 30 s, best first; empty without a tagger.
    pub tags: Vec<Tag>,
}

/// One label of the sound tagger (AudioSet's names, in English) and its score, 0 to 1.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tag {
    pub label: String,
    pub score: f32,
}

/// What is heard: a fixed line for silence, else the request that asks.
#[derive(Debug)]
pub(crate) enum Heard {
    Silent(&'static str),
    Ask(Value),
}

/// The two requests of one description.
#[derive(Debug)]
pub(crate) struct Requests {
    pub heard: Heard,
    /// What is seen; `None` without frames.
    pub seen: Option<Value>,
}

/// Whether the first 30 s (nothing at all counts) are below [`SILENCE_DBFS`] in RMS.
pub(crate) fn is_silent(first_30s: &[f32]) -> bool {
    if first_30s.is_empty() {
        return true;
    }
    let energy: f64 = first_30s.iter().map(|s| f64::from(*s).powi(2)).sum();
    let rms = (energy / first_30s.len() as f64).sqrt();
    rms < 10f64.powf(f64::from(SILENCE_DBFS) / 20.0)
}

/// The share of `words` that matches the media's first 30 s, by length ratio: the whole text
/// up to 30 s, else the first `len × 30 / media_secs` characters, at most [`MAX_WORDS_CHARS`],
/// cut back to a word boundary (a half word is worse than none).
pub(crate) fn cut_words(words: &str, media_secs: f32) -> String {
    let words = words.trim();
    let total = words.chars().count();
    let mut keep = if media_secs > AUDIO_SECS as f32 {
        (total as f64 * AUDIO_SECS as f64 / f64::from(media_secs)) as usize
    } else {
        total
    };
    keep = keep.min(MAX_WORDS_CHARS).min(total);
    if keep == total {
        return words.to_string();
    }
    let prefix: String = words.chars().take(keep).collect();
    // The cut is clean when the next character starts a new word.
    if words.chars().nth(keep).is_some_and(char::is_whitespace) {
        return prefix.trim_end().to_string();
    }
    match prefix.rfind(char::is_whitespace) {
        Some(at) => prefix[..at].trim_end().to_string(),
        None => String::new(),
    }
}

/// `samples` as a 16 kHz mono 16-bit PCM WAV.
pub(crate) fn wav_bytes(samples: &[f32]) -> Vec<u8> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut wav = Cursor::new(Vec::new());
    // Writing to memory can't fail.
    if let Ok(mut writer) = hound::WavWriter::new(&mut wav, spec) {
        for sample in samples {
            let _ = writer.write_sample((sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16);
        }
        let _ = writer.finalize();
    }
    wav.into_inner()
}

/// The line of the tagger's hints; `None` when no tag is left.
pub(crate) fn tags_line(lang: Lang, tags: &[Tag]) -> Option<String> {
    let kept: Vec<String> = tags
        .iter()
        .filter(|t| t.score >= MIN_TAG_SCORE && !BROAD_TAGS.contains(&t.label.as_str()))
        .take(MAX_TAGS)
        .map(|t| format!("{} {:.2}", t.label, t.score))
        .collect();
    if kept.is_empty() {
        return None;
    }
    let lead = match lang {
        Lang::En => "Tags from a sound detector (with their probability; they can be wrong): ",
        Lang::Es => {
            "Etiquetas de un detector de sonidos (en inglés, con su probabilidad; pueden fallar): "
        }
    };
    Some(format!("{lead}{}", kept.join(", ")))
}

/// The line added beside words for the strong tags of other sounds: those the tags line keeps, at
/// [`OTHER_SOUND_SCORE`] or more, that aren't the voice ([`VOICE_TAGS`]). `None` without any.
pub(crate) fn other_sounds_line(lang: Lang, tags: &[Tag]) -> Option<String> {
    let strong: Vec<&str> = tags
        .iter()
        .filter(|t| t.score >= MIN_TAG_SCORE && !BROAD_TAGS.contains(&t.label.as_str()))
        .take(MAX_TAGS)
        .filter(|t| t.score >= OTHER_SOUND_SCORE && !VOICE_TAGS.contains(&t.label.as_str()))
        .map(|t| t.label.as_str())
        .collect();
    if strong.is_empty() {
        return None;
    }
    let named = strong.join(", ");
    Some(match lang {
        Lang::En => {
            format!("Besides the voice, the detector hears: {named}. Say what that sound is too.")
        }
        Lang::Es => {
            format!("Además de la voz, el detector oye: {named}. Di también qué es ese sonido.")
        }
    })
}

/// The line added when the words are long ([`LONG_SPEECH_WORDS`]).
pub(crate) fn long_speech_line(lang: Lang) -> &'static str {
    match lang {
        Lang::En => "The voice says more than one short sentence: do not copy its words; say in a few words what it talks about.",
        Lang::Es => "La voz dice más de una frase corta: no copies sus palabras; di en pocas palabras de qué habla.",
    }
}

/// The line said for silence.
pub(crate) fn silent_line(lang: Lang) -> &'static str {
    match lang {
        Lang::En => "Nothing can be heard.",
        Lang::Es => "No se oye nada.",
    }
}

/// The system prompt and the instruction of the request about the frames.
pub(crate) fn seen_prompt(lang: Lang) -> (&'static str, &'static str) {
    match lang {
        Lang::En => (SEEN_PROMPT_EN, "Describe what is seen."),
        Lang::Es => (SEEN_PROMPT_ES, "Describe lo que se ve."),
    }
}

/// A chat completion request with the pinned fields.
fn chat(system: &str, content: Vec<Value>) -> Value {
    json!({
        "messages": [
            { "role": "system", "content": system },
            { "role": "user", "content": content }
        ],
        "temperature": 0,
        "max_tokens": MAX_TOKENS,
        "cache_prompt": false,
        "chat_template_kwargs": { "enable_thinking": false }
    })
}

/// The requests of one description: the sound (with the words and the tags) and the frames.
pub(crate) fn requests(input: &DescribeInput, lang: Lang) -> Requests {
    let b64 = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
    let first = &input.samples[..input.samples.len().min(AUDIO_SECS * SAMPLE_RATE as usize)];

    let heard = if is_silent(first) {
        Heard::Silent(silent_line(lang))
    } else {
        let mut lines = Vec::new();
        let words = input.words.trim();
        if !words.is_empty() {
            lines.push(match lang {
                Lang::En => format!("Automatic speech transcript: \"{words}\""),
                Lang::Es => format!("Transcripción automática de la voz: \"{words}\""),
            });
        }
        lines.extend(tags_line(lang, &input.tags));
        if !words.is_empty() {
            lines.extend(other_sounds_line(lang, &input.tags));
        }
        if words.split_whitespace().count() > LONG_SPEECH_WORDS {
            lines.push(long_speech_line(lang).to_string());
        }
        lines.push(
            match lang {
                Lang::En => "Describe this audio.",
                Lang::Es => "Describe este audio.",
            }
            .to_string(),
        );
        let prompt = match lang {
            Lang::En => HEARD_PROMPT_EN,
            Lang::Es => HEARD_PROMPT_ES,
        };
        Heard::Ask(chat(
            prompt,
            vec![
                json!({
                    "type": "input_audio",
                    "input_audio": { "data": b64(&wav_bytes(first)), "format": "wav" }
                }),
                json!({ "type": "text", "text": lines.join("\n") }),
            ],
        ))
    };

    let seen = (!input.frames.is_empty()).then(|| {
        let (prompt, instruction) = seen_prompt(lang);
        let mut content: Vec<Value> = input
            .frames
            .iter()
            .map(|frame| {
                json!({
                    "type": "image_url",
                    "image_url": { "url": format!("data:image/png;base64,{}", b64(frame)) }
                })
            })
            .collect();
        content.push(json!({ "type": "text", "text": instruction }));
        chat(prompt, content)
    });
    Requests { heard, seen }
}

/// The description: what is heard, then what is seen.
pub(crate) fn compose(heard: &str, seen: Option<&str>) -> String {
    match seen.map(str::trim).filter(|s| !s.is_empty()) {
        Some(seen) => format!("{} {seen}", heard.trim()),
        None => heard.trim().to_string(),
    }
}

/// The answer's text: the first choice's content, trimmed; `None` when there is none. An answer
/// that stopped at the token limit (`finish_reason` "length", as one that quotes long words
/// does) is cut back to its last whole sentence by [`whole_sentences`].
pub(crate) fn parse(response: &Value) -> Option<String> {
    let choice = response.pointer("/choices/0")?;
    let text = choice.pointer("/message/content")?.as_str()?.trim();
    if text.is_empty() {
        return None;
    }
    let cut_off = choice.get("finish_reason").and_then(Value::as_str) == Some("length");
    Some(if cut_off {
        whole_sentences(text)
    } else {
        text.to_string()
    })
}

/// `text` up to its last sentence end: a `.`, `!`, `?` or `…` (with the closing quotes after it)
/// followed by a space or the end, so a number's point is not one. Without a sentence end the
/// text is kept and gets `…`. A quotation the cut leaves open is closed.
fn whole_sentences(text: &str) -> String {
    const ENDS: [char; 4] = ['.', '!', '?', '…'];
    const CLOSING_QUOTES: [char; 4] = ['"', '”', '»', '’'];
    let chars: Vec<char> = text.chars().collect();
    let mut kept = None;
    for (at, c) in chars.iter().enumerate() {
        if !ENDS.contains(c) {
            continue;
        }
        let mut end = at + 1;
        while chars.get(end).is_some_and(|q| CLOSING_QUOTES.contains(q)) {
            end += 1;
        }
        if chars.get(end).is_none_or(|next| next.is_whitespace()) {
            kept = Some(end);
        }
    }
    let mut out: String = match kept {
        Some(end) => chars[..end].iter().collect(),
        None => format!("{}…", text.trim_end()),
    };
    if out.matches('"').count() % 2 == 1 {
        out.push('"');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(secs: usize, amplitude: f32, words: &str, frames: usize) -> DescribeInput {
        DescribeInput {
            samples: vec![amplitude; secs * 16_000],
            words: words.to_string(),
            frames: vec![vec![1, 2, 3]; frames],
            tags: Vec::new(),
        }
    }

    fn tag(label: &str, score: f32) -> Tag {
        Tag {
            label: label.to_string(),
            score,
        }
    }

    fn parts(body: &Value) -> Vec<Value> {
        body["messages"][1]["content"].as_array().unwrap().clone()
    }

    fn kinds(body: &Value) -> Vec<String> {
        parts(body)
            .iter()
            .map(|p| p["type"].as_str().unwrap().to_string())
            .collect()
    }

    fn text_of(body: &Value) -> String {
        parts(body).last().unwrap()["text"]
            .as_str()
            .unwrap()
            .to_string()
    }

    fn heard(sent: &Requests) -> &Value {
        match &sent.heard {
            Heard::Ask(body) => body,
            Heard::Silent(line) => panic!("silent: {line}"),
        }
    }

    #[test]
    fn prompts_are_the_spec_text() {
        assert_eq!(HEARD_PROMPT_EN, "You describe the sound of a sticker or short video. Listen to the audio only. Answer in English with one or two short sentences starting with \"You can hear\": what makes each sound and how it sounds (for example: a voice, laughter, a bark, a crack, a knock, a whistle, a siren, applause, music). If someone says one short sentence, quote it exactly in the language it is spoken, without translating it; if they say more, say in a few words what they talk about, without quoting it. Also mention the music and any other sounds before, during or after the voice. If you are not sure of the source, describe how it sounds instead of guessing. No preamble.");
        assert_eq!(HEARD_PROMPT_ES, "Describes el sonido de un sticker o vídeo corto. Escucha solo el audio. Responde en español con una o dos frases cortas que empiecen por «Se oye»: qué produce cada sonido y cómo suena (por ejemplo: voz, risa, ladrido, chasquido, golpe, silbido, sirena, aplausos, música). Si alguien dice una frase corta, cítala exacta entre comillas, en el idioma en que se dice, sin traducirla; si habla más, di en pocas palabras de qué habla, sin citarlo. Menciona también la música y los demás sonidos que haya antes, durante o después de la voz. Si no estás seguro de la fuente, describe cómo suena en vez de adivinar. Sin introducciones.");
        assert_eq!(SEEN_PROMPT_EN, "You describe what is seen in a few frames of an animated sticker or short video. Answer in English with one short sentence starting with \"You can see\": who or what appears and what it does, what it holds in its hands or paws only if it really holds something, and any written text that can be seen, quoted exactly. Name objects precisely. Do not describe sounds. No preamble.");
        assert_eq!(SEEN_PROMPT_ES, "Describes lo que se ve en unos fotogramas de un sticker animado o vídeo corto. Responde en español con una frase corta que empiece por «Se ve»: quién o qué aparece y qué hace, lo que sostenga en las manos o patas solo si de verdad sostiene algo, y todo texto escrito que se vea, citado tal cual entre comillas. Nombra los objetos con precisión. No describas sonidos. Sin introducciones.");
    }

    #[test]
    fn prompts_never_name_whatsapp() {
        for prompt in [
            HEARD_PROMPT_EN,
            HEARD_PROMPT_ES,
            SEEN_PROMPT_EN,
            SEEN_PROMPT_ES,
        ] {
            assert!(!prompt.to_lowercase().contains("whatsapp"), "{prompt}");
        }
    }

    #[test]
    fn the_language_follows_the_app_language() {
        assert_eq!(Lang::from_app_language("es"), Lang::Es);
        assert_eq!(Lang::from_app_language("es-MX"), Lang::Es);
        assert_eq!(Lang::from_app_language("en"), Lang::En);
        assert_eq!(Lang::from_app_language("fr"), Lang::En);
        assert_eq!(Lang::from_app_language(""), Lang::En);
    }

    #[test]
    fn silence_is_below_minus_fifty_dbfs() {
        assert!(is_silent(&[]));
        assert!(is_silent(&vec![0.0; 16_000]));
        // -50 dBFS is an RMS of 0.003162.
        assert!(is_silent(&vec![0.003; 16_000]));
        assert!(!is_silent(&vec![0.0033; 16_000]));
        assert!(!is_silent(&vec![-0.5; 16_000]));
    }

    #[test]
    fn silence_is_never_asked_about() {
        let sent = requests(&input(2, 0.0, "", 3), Lang::En);
        assert!(matches!(sent.heard, Heard::Silent("Nothing can be heard.")));
        assert!(sent.seen.is_some(), "the frames are still described");
        let sent = requests(&input(2, 0.0, "", 0), Lang::Es);
        assert!(matches!(sent.heard, Heard::Silent("No se oye nada.")));
        assert!(sent.seen.is_none());
    }

    #[test]
    fn the_sound_is_asked_about_without_the_frames() {
        // The bug this split fixes: with frames in the same request, the model describes the
        // sound the picture suggests.
        let sent = requests(&input(2, 0.5, "", 3), Lang::En);
        let body = heard(&sent);
        assert_eq!(kinds(body), ["input_audio", "text"]);
        assert_eq!(body["messages"][0]["content"], HEARD_PROMPT_EN);
        assert_eq!(text_of(body), "Describe this audio.");
        assert_eq!(parts(body)[0]["input_audio"]["format"], "wav");
    }

    #[test]
    fn the_frames_are_asked_about_without_the_sound() {
        let sent = requests(&input(2, 0.5, "hola", 2), Lang::Es);
        let body = sent.seen.as_ref().unwrap();
        assert_eq!(kinds(body), ["image_url", "image_url", "text"]);
        assert_eq!(body["messages"][0]["content"], SEEN_PROMPT_ES);
        assert_eq!(text_of(body), "Describe lo que se ve.", "no words, no tags");
        assert_eq!(
            parts(body)[0]["image_url"]["url"],
            "data:image/png;base64,AQID",
            "the frame's bytes, base64"
        );
        assert!(requests(&input(2, 0.5, "", 0), Lang::En).seen.is_none());
    }

    #[test]
    fn words_line_only_with_words() {
        let with = requests(&input(2, 0.5, "hola que tal", 3), Lang::Es);
        assert_eq!(
            text_of(heard(&with)),
            "Transcripción automática de la voz: \"hola que tal\"\nDescribe este audio."
        );
        let with = requests(&input(2, 0.5, "hello there", 3), Lang::En);
        assert_eq!(
            text_of(heard(&with)),
            "Automatic speech transcript: \"hello there\"\nDescribe this audio."
        );
        for none in ["", "  \n "] {
            let without = requests(&input(2, 0.5, none, 3), Lang::En);
            assert_eq!(text_of(heard(&without)), "Describe this audio.");
        }
    }

    #[test]
    fn tags_are_hints_after_the_words() {
        let mut sound = input(2, 0.5, "hey", 0);
        sound.tags = vec![tag("Whip", 0.66), tag("Whoosh", 0.14)];
        assert_eq!(
            text_of(heard(&requests(&sound, Lang::En))),
            "Automatic speech transcript: \"hey\"\nTags from a sound detector (with their probability; they can be wrong): Whip 0.66\nBesides the voice, the detector hears: Whip. Say what that sound is too.\nDescribe this audio."
        );
        assert_eq!(
            text_of(heard(&requests(&sound, Lang::Es))),
            "Transcripción automática de la voz: \"hey\"\nEtiquetas de un detector de sonidos (en inglés, con su probabilidad; pueden fallar): Whip 0.66\nAdemás de la voz, el detector oye: Whip. Di también qué es ese sonido.\nDescribe este audio."
        );
    }

    #[test]
    fn long_words_are_to_be_summed_up_not_quoted() {
        let twenty = vec!["palabra"; LONG_SPEECH_WORDS].join(" ");
        let short = requests(&input(2, 0.5, &twenty, 0), Lang::Es);
        assert!(!text_of(heard(&short)).contains(long_speech_line(Lang::Es)));
        let long = format!("{twenty} más");
        for lang in [Lang::En, Lang::Es] {
            let text = text_of(heard(&requests(&input(2, 0.5, &long, 0), lang)));
            let lines: Vec<&str> = text.lines().collect();
            // After the words (and tags), just before the instruction.
            assert_eq!(lines.len(), 3);
            assert_eq!(lines[1], long_speech_line(lang));
        }
    }

    #[test]
    fn a_strong_sound_beside_the_words_is_named() {
        let with = |words: &str, tags: Vec<Tag>, lang| {
            let mut input = input(2, 0.5, words, 0);
            input.tags = tags;
            text_of(heard(&requests(&input, lang)))
        };
        let keys = || {
            vec![
                tag("Speech", 0.7),
                tag("Breaking", 0.61),
                tag("Speech synthesizer", 0.24),
                tag("Chink", 0.29),
            ]
        };
        // Words with a strong tag that is no voice: named, after the tags line.
        for lang in [Lang::En, Lang::Es] {
            let text = with("Oh no, I forgot my keys again.", keys(), lang);
            let lines: Vec<&str> = text.lines().collect();
            assert_eq!(lines.len(), 4);
            assert_eq!(lines[2], other_sounds_line(lang, &keys()).unwrap());
        }
        assert_eq!(
            other_sounds_line(Lang::En, &keys()).unwrap(),
            "Besides the voice, the detector hears: Breaking. Say what that sound is too."
        );
        assert_eq!(
            other_sounds_line(Lang::Es, &keys()).unwrap(),
            "Además de la voz, el detector oye: Breaking. Di también qué es ese sonido."
        );
        // No words: the tags line alone, as before.
        assert!(!with("", keys(), Lang::En).contains("Besides the voice"));
        // The voice's own labels, singing included, are no other sound; nor a weak or broad tag.
        let voice = vec![
            tag("Speech", 0.9),
            tag("Speech synthesizer", 0.8),
            tag("Singing", 0.7),
            tag("Female singing", 0.5),
            tag("Shout", 0.4),
            tag("Chink", 0.29),
            tag("Sound effect", 0.6),
        ];
        assert_eq!(other_sounds_line(Lang::En, &voice), None);
        assert!(!with("Hola a todos.", voice, Lang::Es).contains("Además de la voz"));
    }

    #[test]
    fn broad_weak_and_extra_tags_are_dropped() {
        let tags = [
            tag("Speech", 0.9),
            tag("Animal", 0.8),
            tag("Dog", 0.77),
            tag("Bark", 0.48),
            tag("Sound effect", 0.4),
            tag("Bow-wow", 0.33),
            tag("Growling", 0.3),
            tag("Howl", 0.2),
            tag("Whimper (dog)", 0.16),
            tag("Canidae", 0.149),
        ];
        assert_eq!(
            tags_line(Lang::En, &tags).unwrap(),
            "Tags from a sound detector (with their probability; they can be wrong): Dog 0.77, Bark 0.48, Bow-wow 0.33, Growling 0.30, Howl 0.20"
        );
        assert_eq!(
            tags_line(Lang::En, &[tag("Speech", 0.9), tag("Dog", 0.1)]),
            None
        );
        assert_eq!(tags_line(Lang::Es, &[]), None);
    }

    #[test]
    fn the_answers_are_joined_heard_first() {
        assert_eq!(
            compose(" Se oye un látigo. ", Some(" Se ve un gato. ")),
            "Se oye un látigo. Se ve un gato."
        );
        assert_eq!(compose("No se oye nada.", None), "No se oye nada.");
        assert_eq!(compose("No se oye nada.", Some("  ")), "No se oye nada.");
    }

    #[test]
    fn request_fields_are_pinned() {
        let sent = requests(&input(2, 0.5, "hi", 2), Lang::En);
        for body in [heard(&sent), sent.seen.as_ref().unwrap()] {
            assert_eq!(body["temperature"], 0);
            assert_eq!(body["max_tokens"], 120);
            assert_eq!(body["cache_prompt"], false);
            assert_eq!(
                body["chat_template_kwargs"],
                json!({ "enable_thinking": false })
            );
            assert_eq!(body["messages"][0]["role"], "system");
            assert_eq!(body["messages"][1]["role"], "user");
        }
    }

    #[test]
    fn short_media_keeps_its_words() {
        assert_eq!(cut_words("  hello there  ", 30.0), "hello there");
        assert_eq!(cut_words("hello there", 5.0), "hello there");
        assert_eq!(cut_words("", 120.0), "");
    }

    #[test]
    fn long_media_words_are_cut() {
        let words = "palabra ".repeat(125).trim_end().to_string(); // 999 chars
        let cut = cut_words(&words, 120.0);
        assert!(cut.chars().count() <= 250, "{}", cut.chars().count());
        assert!(cut.chars().count() > 230, "{}", cut.chars().count());
        assert!(
            cut.split(' ').all(|w| w == "palabra"),
            "a half word is left"
        );

        // Never more than 600, whatever the ratio.
        let huge = "word ".repeat(2_000);
        let cut = cut_words(&huge, 31.0);
        assert!(cut.chars().count() <= MAX_WORDS_CHARS);
        assert!(cut.split(' ').all(|w| w == "word"));

        // The cut lands on a boundary: nothing of the next word is kept.
        assert_eq!(cut_words("one two three four", 60.0), "one two");
        // Accents count as one character each.
        assert_eq!(cut_words("áé íó úü ñn", 60.0), "áé íó");
        // One long word has no boundary to cut back to.
        assert_eq!(cut_words(&"x".repeat(1_000), 120.0), "");
    }

    #[test]
    fn only_the_first_thirty_seconds_are_sent() {
        let sent = requests(&input(40, 0.5, "", 0), Lang::En);
        let data = parts(heard(&sent))[0]["input_audio"]["data"]
            .as_str()
            .unwrap()
            .to_string();
        let wav = base64::engine::general_purpose::STANDARD
            .decode(data)
            .unwrap();
        let reader = hound::WavReader::new(Cursor::new(wav)).unwrap();
        let spec = reader.spec();
        assert_eq!(
            (spec.sample_rate, spec.channels, spec.bits_per_sample),
            (16_000, 1, 16)
        );
        assert_eq!(reader.duration(), 30 * 16_000);
    }

    #[test]
    fn the_wav_holds_the_samples() {
        let wav = wav_bytes(&[0.0, 0.5, -0.5, 2.0, -2.0]);
        let mut reader = hound::WavReader::new(Cursor::new(wav)).unwrap();
        let samples: Vec<i16> = reader.samples::<i16>().map(Result::unwrap).collect();
        assert_eq!(samples, [0, 16383, -16383, 32767, -32767]);
    }

    #[test]
    fn empty_answer_is_none() {
        let answer = |content: Value| json!({ "choices": [{ "message": { "content": content } }] });
        assert_eq!(
            parse(&answer(json!("  A dog barks.\n"))),
            Some("A dog barks.".into())
        );
        assert_eq!(parse(&answer(json!("  \n"))), None);
        assert_eq!(parse(&answer(json!(""))), None);
        assert_eq!(parse(&answer(Value::Null)), None);
        assert_eq!(parse(&json!({ "choices": [] })), None);
        assert_eq!(parse(&json!({})), None);
    }

    fn finished(content: &str, reason: &str) -> Value {
        json!({ "choices": [{ "message": { "content": content }, "finish_reason": reason }] })
    }

    #[test]
    fn a_cut_off_answer_ends_at_its_last_sentence() {
        let cut = |content: &str| parse(&finished(content, "length")).unwrap();
        assert_eq!(
            cut("Se oye una voz. Se ve un gato. El tiempo hoy"),
            "Se oye una voz. Se ve un gato."
        );
        assert_eq!(cut("Is it? Yes! And then the"), "Is it? Yes!");
        assert_eq!(cut("Hay música… y luego"), "Hay música…");
        // A closing quote after the period stays with the sentence.
        assert_eq!(
            cut("Se oye \"Hola, qué tal.\" Se ve un gato que"),
            "Se oye \"Hola, qué tal.\""
        );
        assert_eq!(cut("He says “Hi.” and then"), "He says “Hi.”");
        assert_eq!(cut("Dice «Hola.» y luego"), "Dice «Hola.»");
        // A full stop inside a number or a word is not a sentence end.
        assert_eq!(
            cut("Suena a 3.5 veces. Luego 2.5 más"),
            "Suena a 3.5 veces."
        );
        // The cut falls inside a quotation: its quote is closed.
        assert_eq!(
            cut("Se oye \"Hola. Vamos a hablar. El tiempo hoy"),
            "Se oye \"Hola. Vamos a hablar.\""
        );
        // Already whole: unchanged.
        assert_eq!(cut("A dog barks."), "A dog barks.");
    }

    #[test]
    fn a_cut_off_answer_without_a_sentence_end_gets_an_ellipsis() {
        let cut = |content: &str| parse(&finished(content, "length")).unwrap();
        assert_eq!(cut("A dog barks and the"), "A dog barks and the…");
        assert_eq!(
            cut("  Se oye una voz diciendo, "),
            "Se oye una voz diciendo,…"
        );
    }

    #[test]
    fn a_finished_answer_is_unchanged() {
        for reason in ["stop", ""] {
            assert_eq!(
                parse(&finished("A dog barks. Then the", reason)),
                Some("A dog barks. Then the".into())
            );
        }
        // No finish reason at all.
        assert_eq!(
            parse(&json!({ "choices": [{ "message": { "content": "One. Two" } }] })),
            Some("One. Two".into())
        );
    }
}
