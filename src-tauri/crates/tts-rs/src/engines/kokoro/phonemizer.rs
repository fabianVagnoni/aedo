use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};

use super::model::KokoroError;

/// Map a voice name prefix to an espeak-ng language code.
///
/// Voice names follow the pattern `{prefix}_{name}` where the two-character
/// prefix encodes the language.
pub fn voice_lang(voice: &str) -> &'static str {
    let prefix = &voice[..voice.len().min(2)];
    match prefix {
        "af" | "am" => "en-us",
        "bf" | "bm" => "en-gb",
        "ef" | "em" => "es",
        "ff" => "fr",
        "hf" | "hm" => "hi",
        "if" | "im" => "it",
        "jf" | "jm" => "ja",
        "pf" | "pm" => "pt-br",
        "zf" | "zm" => "cmn",
        _ => "en-us",
    }
}

/// The espeak-ng executable, run as a separate process for every text.
///
/// espeak-ng is GPL-3.0, so it is never linked into the app: we only pipe
/// text to `espeak-ng.exe --ipa` and read the phonemes back.
///
/// A fresh espeak-ng process spends about 30 ms loading its voice and
/// dictionary before it reads any input. To keep that off the
/// time-to-first-audio, one idle process per language waits on its stdin
/// ([`Espeak::prepare`]); a text is written to it, and a replacement is
/// started in the background.
pub struct Espeak {
    exe: PathBuf,
    /// The directory that holds `espeak-ng-data`.
    data_root: PathBuf,
    spares: Arc<Mutex<HashMap<String, Child>>>,
}

impl Espeak {
    pub fn new(exe: PathBuf, data_root: PathBuf) -> Self {
        Self {
            exe,
            data_root,
            spares: Arc::default(),
        }
    }

    /// Starts an idle process for `lang` if none is waiting.
    pub fn prepare(&self, lang: &str) {
        let mut spares = self.spares.lock().unwrap_or_else(|e| e.into_inner());
        let alive = spares
            .get_mut(lang)
            .is_some_and(|c| matches!(c.try_wait(), Ok(None)));
        if !alive {
            match spawn(&self.exe, &self.data_root, lang) {
                Ok(child) => {
                    if let Some(mut old) = spares.insert(lang.to_string(), child) {
                        let _ = old.kill();
                    }
                }
                Err(e) => log::warn!("could not start espeak-ng for {lang}: {e}"),
            }
        }
    }

    fn take_spare(&self, lang: &str) -> Option<Child> {
        let mut spares = self.spares.lock().unwrap_or_else(|e| e.into_inner());
        let mut child = spares.remove(lang)?;
        matches!(child.try_wait(), Ok(None)).then_some(child)
    }

    /// Phonemizes `input` (segments separated by blank lines) and returns
    /// espeak-ng's IPA output.
    fn run(&self, input: &str, lang: &str) -> Result<String, KokoroError> {
        let child = match self.take_spare(lang) {
            Some(child) => child,
            None => spawn(&self.exe, &self.data_root, lang).map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    KokoroError::EspeakNotFound
                } else {
                    KokoroError::Io(e)
                }
            })?,
        };
        // The replacement loads while this one works.
        let (exe, root, spares, l) = (
            self.exe.clone(),
            self.data_root.clone(),
            self.spares.clone(),
            lang.to_string(),
        );
        std::thread::spawn(move || {
            if let Ok(next) = spawn(&exe, &root, &l) {
                let mut spares = spares.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(mut old) = spares.insert(l, next) {
                    let _ = old.kill();
                }
            }
        });
        finish(child, input)
    }
}

impl Drop for Espeak {
    fn drop(&mut self) {
        let mut spares = self.spares.lock().unwrap_or_else(|e| e.into_inner());
        for (_, mut child) in spares.drain() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// An espeak-ng process for `lang` that waits for text on stdin.
fn spawn(exe: &Path, data_root: &Path, lang: &str) -> std::io::Result<Child> {
    let mut cmd = Command::new(exe);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    // espeak-ng keeps its data path in a fixed-size buffer, so run it from
    // the data's parent and pass a short relative path.
    cmd.current_dir(data_root)
        .args(["--ipa", "-q", "--stdin", "--path=.", "-v", lang])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
}

fn finish(mut child: Child, input: &str) -> Result<String, KokoroError> {
    if let Some(mut stdin) = child.stdin.take() {
        // espeak-ng reads stdin line by line; without a final newline the
        // last word can be under-processed. Dropping stdin sends EOF.
        let mut payload = input.to_string();
        if !payload.ends_with('\n') {
            payload.push('\n');
        }
        stdin
            .write_all(payload.as_bytes())
            .map_err(KokoroError::Io)?;
    }
    let output = child.wait_with_output().map_err(KokoroError::Io)?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(KokoroError::PhonemizerFailed(format!(
            "espeak-ng exited with code {:?}: {stderr}",
            output.status.code()
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Convert text to Kokoro phoneme token IDs via espeak-ng.
///
/// Follows kokoro-onnx (the `phonemizer` package with
/// `preserve_punctuation=True`): the text is split at punctuation, the
/// pieces between are phonemized, and the punctuation is put back with a
/// space after it. Characters outside the vocabulary are dropped, as the
/// Python reference does.
pub fn phonemize(
    text: &str,
    lang: &str,
    vocab: &HashMap<char, i64>,
    espeak: &Espeak,
) -> Result<Vec<i64>, KokoroError> {
    let parts = split_text_parts(text);
    let segments: Vec<&str> = parts
        .iter()
        .filter_map(|part| match part {
            TextPart::Text(segment) => Some(segment.as_str()),
            TextPart::Punct(_) => None,
        })
        .collect();
    if segments.is_empty() {
        return Ok(Vec::new());
    }
    let phonemes = phonemize_segments(&segments, lang, espeak)?;
    Ok(to_ids(&assemble(&parts, &phonemes), vocab))
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TextPart {
    Text(String),
    Punct(char),
}

fn split_text_parts(text: &str) -> Vec<TextPart> {
    let mut parts = Vec::new();
    let mut current = String::new();

    for (idx, ch) in text.char_indices() {
        let ch_len = ch.len_utf8();
        if let Some(punct) = map_boundary_punctuation(ch) {
            if !is_numeric_connector_between_digits(text, idx, ch_len, ch) {
                flush_text_part(&mut parts, &mut current);
                parts.push(TextPart::Punct(punct));
                continue;
            }
        }

        if ch.is_whitespace() {
            if !current.is_empty() && !current.ends_with(' ') {
                current.push(' ');
            }
            continue;
        }

        current.push(ch);
    }

    flush_text_part(&mut parts, &mut current);
    parts
}

fn flush_text_part(parts: &mut Vec<TextPart>, current: &mut String) {
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        parts.push(TextPart::Text(trimmed.to_string()));
    }
    current.clear();
}

/// The `phonemizer` package's default punctuation marks, plus line breaks
/// (read as a full stop).
fn map_boundary_punctuation(ch: char) -> Option<char> {
    match ch {
        ';' | ':' | ',' | '.' | '!' | '?' | '¡' | '¿' | '—' | '…' | '"' | '«' | '»' | '“' | '”'
        | '(' | ')' => Some(ch),
        '\n' | '\r' => Some('.'),
        _ => None,
    }
}

/// Marks that open a phrase: a space goes before them, none after.
fn is_opening(ch: char) -> bool {
    matches!(ch, '¡' | '¿' | '«' | '“' | '(')
}

fn is_numeric_connector_between_digits(text: &str, idx: usize, ch_len: usize, ch: char) -> bool {
    if !matches!(ch, '.' | ',') {
        return false;
    }

    let prev = text[..idx].chars().next_back();
    let next = text[idx + ch_len..].chars().next();

    matches!(
        (prev, next),
        (Some(left), Some(right)) if left.is_ascii_digit() && right.is_ascii_digit()
    )
}

/// Phonemizes each segment, in one espeak-ng run when it gives one line per
/// segment (a blank line between segments ends a clause), else one run per
/// segment.
fn phonemize_segments(
    segments: &[&str],
    lang: &str,
    espeak: &Espeak,
) -> Result<Vec<String>, KokoroError> {
    let output = espeak.run(&segments.join("\n\n"), lang)?;
    let lines: Vec<&str> = output.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.len() == segments.len() {
        return Ok(lines.iter().map(|l| clean_ipa(l)).collect());
    }
    segments
        .iter()
        .map(|segment| {
            let output = espeak.run(segment, lang)?;
            let joined: Vec<String> = output
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(clean_ipa)
                .collect();
            Ok(joined.join(" "))
        })
        .collect()
}

/// Trims a line of espeak-ng output and removes its language-switch flags
/// such as `(en)`, which would otherwise turn into the tokens for `(`, `e`,
/// `n` and `)`.
fn clean_ipa(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line.trim();
    while let Some(open) = rest.find('(') {
        let after = &rest[open + 1..];
        match after.find(')') {
            Some(close)
                if close > 0
                    && close <= 12
                    && after[..close]
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c == '-') =>
            {
                out.push_str(&rest[..open]);
                rest = &after[close + 1..];
            }
            _ => {
                out.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.replace('_', "")
}

/// Puts the punctuation back between the phonemized segments, the way the
/// `phonemizer` package does: no space before a closing mark, one after it,
/// none after an opening mark.
fn assemble(parts: &[TextPart], segments: &[String]) -> String {
    let mut out = String::new();
    let mut next = segments.iter();
    let needs_space = |s: &str| {
        s.chars()
            .next_back()
            .is_some_and(|c| c != ' ' && !is_opening(c))
    };
    for part in parts {
        match part {
            TextPart::Text(_) => {
                let Some(phonemes) = next.next() else { break };
                if phonemes.is_empty() {
                    continue;
                }
                if needs_space(&out) {
                    out.push(' ');
                }
                out.push_str(phonemes);
            }
            TextPart::Punct(ch) => {
                if is_opening(*ch) && needs_space(&out) {
                    out.push(' ');
                }
                out.push(*ch);
            }
        }
    }
    out.trim().to_string()
}

fn to_ids(phonemes: &str, vocab: &HashMap<char, i64>) -> Vec<i64> {
    phonemes
        .chars()
        .filter_map(|c| vocab.get(&c).copied())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engines::kokoro::vocab::hardcoded_vocab;

    #[test]
    fn splits_text_and_punctuation_parts() {
        let parts = split_text_parts("Hello, world. Testing!");
        assert_eq!(
            parts,
            vec![
                TextPart::Text("Hello".to_string()),
                TextPart::Punct(','),
                TextPart::Text("world".to_string()),
                TextPart::Punct('.'),
                TextPart::Text("Testing".to_string()),
                TextPart::Punct('!'),
            ]
        );
    }

    #[test]
    fn keeps_decimal_and_thousands_separators_inside_text() {
        let parts = split_text_parts("Version 2.0 reached 1,000 users.");
        assert_eq!(
            parts,
            vec![
                TextPart::Text("Version 2.0 reached 1,000 users".to_string()),
                TextPart::Punct('.'),
            ]
        );
    }

    #[test]
    fn puts_punctuation_back_like_phonemizer() {
        let parts = split_text_parts("Hola, ¿cómo estás?");
        let segs = vec!["ˈola".to_string(), "kˈomo estˈas".to_string()];
        assert_eq!(assemble(&parts, &segs), "ˈola, ¿kˈomo estˈas?");

        let parts = split_text_parts("you selected, read aloud.");
        let segs = vec!["juː sᵻlˈɛktᵻd".to_string(), "ɹˈiːd ɐlˈaʊd".to_string()];
        assert_eq!(assemble(&parts, &segs), "juː sᵻlˈɛktᵻd, ɹˈiːd ɐlˈaʊd.");
    }

    #[test]
    fn removes_language_switch_flags_but_keeps_real_parentheses() {
        assert_eq!(clean_ipa(" (en)wˈʌn(es) dˈos "), "wˈʌn dˈos");
        assert_eq!(clean_ipa("a (ˈbe) c"), "a (ˈbe) c");
        assert_eq!(clean_ipa("h_ə_l"), "həl");
    }

    /// The token ids kokoro-onnx 0.6.1 produced for the benchmark's 12-word
    /// English sentence (docs/benchmarks/tts.md), from its phoneme string.
    #[test]
    fn maps_phonemes_to_the_reference_tokens() {
        let ids = to_ids(
            "hˈɪɹ ɪz ðə fˈɜːst sˈɛntəns ʌvðɪ ˈɑːɹɾɪkəl juː sᵻlˈɛktᵻd, ɹˈiːd ɐlˈaʊd.",
            &hardcoded_vocab(),
        );
        assert_eq!(
            ids,
            [
                50, 156, 102, 123, 16, 102, 68, 16, 81, 83, 16, 48, 156, 87, 158, 61, 62, 16, 61,
                156, 86, 56, 62, 83, 56, 61, 16, 138, 64, 81, 102, 16, 156, 69, 158, 123, 125, 102,
                53, 83, 54, 16, 52, 63, 158, 16, 61, 177, 54, 156, 86, 53, 62, 177, 46, 3, 16, 123,
                156, 51, 158, 46, 16, 70, 54, 156, 43, 135, 46, 4
            ]
        );
    }
}
