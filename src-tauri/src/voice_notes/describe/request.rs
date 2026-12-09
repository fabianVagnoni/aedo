//! The request to the description server (spec §5.4 "Request" and "Prompts"): the system
//! prompt, the sound, the frames and Parakeet's words, and the answer's text. Pure: no I/O.
//!
//! Rules enforced here:
//! - The prompts are the spec's text, in the app's language (Spanish when `app_language` starts
//!   with `es`, English otherwise), and never name WhatsApp. Without frames the vision parts are
//!   removed, or the model invents a picture.
//! - The sound is the first [`AUDIO_SECS`] seconds as 16 kHz mono 16-bit WAV, left out when its
//!   RMS is below [`SILENCE_DBFS`]; the text then says so.
//! - The words are cut to the share of the text matching the first 30 s, at a word boundary,
//!   at most [`MAX_WORDS_CHARS`] characters.
//! - The fields are pinned: `temperature 0`, `max_tokens 120`, `cache_prompt false`,
//!   `chat_template_kwargs.enable_thinking false`.
//! - An answer that hit `max_tokens` ends at its last whole sentence (`…` when it has none),
//!   never mid-sentence: long quoted words make it happen.

use std::io::Cursor;

use base64::Engine as _;
use serde_json::{json, Value};

use crate::voice_notes::files::Kind;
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

pub(crate) const PROMPT_EN: &str = "You describe animated stickers with sound and short videos for a dictation app. You get the audio and sometimes a few video frames. ALWAYS answer in English with one or two short sentences: first what is heard (speech, sounds, music, tone), then what is seen. If someone speaks, quote their words. If the audio is silent, say nothing can be heard. Do not invent words, sounds or objects that are not there. No preamble.";
pub(crate) const PROMPT_ES: &str = "Describes stickers animados con sonido y vídeos cortos para una app de dictado. Recibes el audio y, a veces, algunos fotogramas. Responde SIEMPRE en español con una o dos frases cortas: primero lo que se oye (voz, sonidos, música, tono) y después lo que se ve. Si alguien habla, cita sus palabras entre comillas. Si el audio está en silencio, di que no se oye nada. No inventes palabras, sonidos ni objetos que no estén. Sin introducciones.";

/// The parts of the prompts that only make sense with frames.
const VISION_PARTS_EN: [&str; 2] = [" and sometimes a few video frames", ", then what is seen"];
const VISION_PARTS_ES: [&str; 2] = [" y, a veces, algunos fotogramas", " y después lo que se ve"];

/// The longest sound sent, in seconds.
pub(crate) const AUDIO_SECS: usize = 30;
/// A sound whose RMS is below this is left out as silent.
pub(crate) const SILENCE_DBFS: f32 = -50.0;
/// The most characters of Parakeet's words sent.
pub(crate) const MAX_WORDS_CHARS: usize = 600;

const SAMPLE_RATE: u32 = 16_000;
const MAX_TOKENS: u32 = 120;

/// What a description is made from.
pub(crate) struct DescribeInput {
    pub kind: Kind,
    /// 16 kHz mono, the whole media.
    pub samples: Vec<f32>,
    /// Parakeet's words for the whole media, possibly empty.
    pub words: String,
    pub frames: Vec<Png>,
}

/// The system prompt; without `frames`, without the vision parts.
pub(crate) fn system_prompt(lang: Lang, frames: bool) -> String {
    let (prompt, parts) = match lang {
        Lang::En => (PROMPT_EN, VISION_PARTS_EN),
        Lang::Es => (PROMPT_ES, VISION_PARTS_ES),
    };
    parts.iter().fold(prompt.to_string(), |text, part| {
        if frames {
            text
        } else {
            text.replacen(part, "", 1)
        }
    })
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

/// The user's instruction: a video is a video; a sticker is one while its frames are there;
/// anything else is its sound alone.
pub(crate) fn instruction(lang: Lang, kind: Kind, has_frames: bool) -> &'static str {
    match (lang, kind, has_frames) {
        (Lang::En, Kind::Video, _) => "Describe this video.",
        (Lang::En, Kind::Sticker, true) => "Describe this sticker.",
        (Lang::En, _, _) => "Describe this audio.",
        (Lang::Es, Kind::Video, _) => "Describe este vídeo.",
        (Lang::Es, Kind::Sticker, true) => "Describe este sticker.",
        (Lang::Es, _, _) => "Describe este audio.",
    }
}

/// The body of the chat completion request.
pub(crate) fn body(input: &DescribeInput, lang: Lang) -> Value {
    let b64 = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
    let first = &input.samples[..input.samples.len().min(AUDIO_SECS * SAMPLE_RATE as usize)];
    let silent = is_silent(first);

    let mut content = Vec::new();
    if !silent {
        content.push(json!({
            "type": "input_audio",
            "input_audio": { "data": b64(&wav_bytes(first)), "format": "wav" }
        }));
    }
    for frame in &input.frames {
        content.push(json!({
            "type": "image_url",
            "image_url": { "url": format!("data:image/png;base64,{}", b64(frame)) }
        }));
    }

    let mut lines = Vec::new();
    let words = input.words.trim();
    if !words.is_empty() {
        lines.push(match lang {
            Lang::En => format!("Automatic speech transcript: \"{words}\""),
            Lang::Es => format!("Transcripción automática de la voz: \"{words}\""),
        });
    }
    if silent {
        lines.push(
            match lang {
                Lang::En => "The audio is silent.",
                Lang::Es => "El audio está en silencio.",
            }
            .to_string(),
        );
    }
    lines.push(instruction(lang, input.kind, !input.frames.is_empty()).to_string());
    content.push(json!({ "type": "text", "text": lines.join("\n") }));

    json!({
        "messages": [
            { "role": "system", "content": system_prompt(lang, !input.frames.is_empty()) },
            { "role": "user", "content": content }
        ],
        "temperature": 0,
        "max_tokens": MAX_TOKENS,
        "cache_prompt": false,
        "chat_template_kwargs": { "enable_thinking": false }
    })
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

    fn input(kind: Kind, secs: usize, amplitude: f32, words: &str, frames: usize) -> DescribeInput {
        DescribeInput {
            kind,
            samples: vec![amplitude; secs * 16_000],
            words: words.to_string(),
            frames: vec![vec![1, 2, 3]; frames],
        }
    }

    fn user_parts(body: &Value) -> Vec<Value> {
        body["messages"][1]["content"].as_array().unwrap().clone()
    }

    fn text_of(body: &Value) -> String {
        let parts = user_parts(body);
        parts.last().unwrap()["text"].as_str().unwrap().to_string()
    }

    fn has_audio(body: &Value) -> bool {
        user_parts(body).iter().any(|p| p["type"] == "input_audio")
    }

    #[test]
    fn prompts_are_the_spec_text() {
        assert_eq!(system_prompt(Lang::En, true), "You describe animated stickers with sound and short videos for a dictation app. You get the audio and sometimes a few video frames. ALWAYS answer in English with one or two short sentences: first what is heard (speech, sounds, music, tone), then what is seen. If someone speaks, quote their words. If the audio is silent, say nothing can be heard. Do not invent words, sounds or objects that are not there. No preamble.");
        assert_eq!(system_prompt(Lang::Es, true), "Describes stickers animados con sonido y vídeos cortos para una app de dictado. Recibes el audio y, a veces, algunos fotogramas. Responde SIEMPRE en español con una o dos frases cortas: primero lo que se oye (voz, sonidos, música, tono) y después lo que se ve. Si alguien habla, cita sus palabras entre comillas. Si el audio está en silencio, di que no se oye nada. No inventes palabras, sonidos ni objetos que no estén. Sin introducciones.");
        assert_eq!(PROMPT_EN, system_prompt(Lang::En, true));
        assert_eq!(PROMPT_ES, system_prompt(Lang::Es, true));
    }

    #[test]
    fn prompts_never_name_whatsapp() {
        for lang in [Lang::En, Lang::Es] {
            for frames in [true, false] {
                let prompt = system_prompt(lang, frames).to_lowercase();
                assert!(!prompt.contains("whatsapp"), "{lang:?} {frames}");
            }
        }
    }

    #[test]
    fn prompts_without_frames_drop_the_vision_parts() {
        assert_eq!(system_prompt(Lang::En, false), "You describe animated stickers with sound and short videos for a dictation app. You get the audio. ALWAYS answer in English with one or two short sentences: first what is heard (speech, sounds, music, tone). If someone speaks, quote their words. If the audio is silent, say nothing can be heard. Do not invent words, sounds or objects that are not there. No preamble.");
        assert_eq!(system_prompt(Lang::Es, false), "Describes stickers animados con sonido y vídeos cortos para una app de dictado. Recibes el audio. Responde SIEMPRE en español con una o dos frases cortas: primero lo que se oye (voz, sonidos, música, tono). Si alguien habla, cita sus palabras entre comillas. Si el audio está en silencio, di que no se oye nada. No inventes palabras, sonidos ni objetos que no estén. Sin introducciones.");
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
    fn silent_audio_is_left_out() {
        let silent = input(Kind::Sticker, 2, 0.0, "", 3);
        let sent = body(&silent, Lang::En);
        assert!(!has_audio(&sent));
        assert_eq!(
            text_of(&sent),
            "The audio is silent.\nDescribe this sticker."
        );
        let sent = body(&silent, Lang::Es);
        assert_eq!(
            text_of(&sent),
            "El audio está en silencio.\nDescribe este sticker."
        );

        let loud = input(Kind::Sticker, 2, 0.5, "", 3);
        let sent = body(&loud, Lang::En);
        assert!(has_audio(&sent));
        assert!(!text_of(&sent).contains("silent"));
    }

    #[test]
    fn words_line_only_with_words() {
        let with = body(&input(Kind::Video, 2, 0.5, "hola que tal", 3), Lang::Es);
        assert_eq!(
            text_of(&with),
            "Transcripción automática de la voz: \"hola que tal\"\nDescribe este vídeo."
        );
        let with = body(&input(Kind::Video, 2, 0.5, "hello there", 3), Lang::En);
        assert_eq!(
            text_of(&with),
            "Automatic speech transcript: \"hello there\"\nDescribe this video."
        );
        for none in ["", "  \n "] {
            let without = body(&input(Kind::Video, 2, 0.5, none, 3), Lang::En);
            assert_eq!(text_of(&without), "Describe this video.");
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
    fn sticker_video_and_audio_instructions() {
        for (lang, video, sticker, audio) in [
            (
                Lang::En,
                "Describe this video.",
                "Describe this sticker.",
                "Describe this audio.",
            ),
            (
                Lang::Es,
                "Describe este vídeo.",
                "Describe este sticker.",
                "Describe este audio.",
            ),
        ] {
            let text = |kind, frames| text_of(&body(&input(kind, 2, 0.5, "", frames), lang));
            assert_eq!(text(Kind::Video, 3), video);
            assert_eq!(text(Kind::Video, 0), video, "a video is still a video");
            assert_eq!(text(Kind::Sticker, 3), sticker);
            assert_eq!(text(Kind::Sticker, 0), audio, "no frames: its sound alone");
            assert_eq!(text(Kind::VoiceMessage, 0), audio);
        }
    }

    #[test]
    fn request_fields_are_pinned() {
        let sent = body(&input(Kind::Sticker, 2, 0.5, "hi", 2), Lang::En);
        assert_eq!(sent["temperature"], 0);
        assert_eq!(sent["max_tokens"], 120);
        assert_eq!(sent["cache_prompt"], false);
        assert_eq!(
            sent["chat_template_kwargs"],
            json!({ "enable_thinking": false })
        );
        assert_eq!(sent["messages"][0]["role"], "system");
        assert_eq!(
            sent["messages"][0]["content"],
            system_prompt(Lang::En, true)
        );
        assert_eq!(sent["messages"][1]["role"], "user");

        // Order: sound, frames, text.
        let parts = user_parts(&sent);
        let kinds: Vec<&str> = parts.iter().map(|p| p["type"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["input_audio", "image_url", "image_url", "text"]);
        assert_eq!(parts[0]["input_audio"]["format"], "wav");
        assert_eq!(
            parts[1]["image_url"]["url"], "data:image/png;base64,AQID",
            "the frame's bytes, base64"
        );

        // Without frames the system prompt has no vision parts.
        let sent = body(&input(Kind::Sticker, 2, 0.5, "", 0), Lang::Es);
        assert_eq!(
            sent["messages"][0]["content"],
            system_prompt(Lang::Es, false)
        );
    }

    #[test]
    fn only_the_first_thirty_seconds_are_sent() {
        let sent = body(&input(Kind::Video, 40, 0.5, "", 0), Lang::En);
        let data = user_parts(&sent)[0]["input_audio"]["data"]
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
