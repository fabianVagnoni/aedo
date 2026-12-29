//! Aedo: speech the model skipped, found and decoded again.
//!
//! Parakeet TDT 0.6B v3 sometimes leaves out whole sentences and gives no sign of it, mostly when
//! the language changes inside a piece (`docs/benchmarks/skipped-speech.md`). Its words carry
//! their times, so a hole shows: the voice detector hears speech where no word is. That stretch,
//! decoded on its own, comes out. Now and then it gives nothing either, or a long one comes out in
//! the wrong language, and then its halves do: where a piece is cut decides it.
//!
//! The detector only hears the gaps between words, and only gaps of [`MIN_HOLE`] or more once
//! [`WORD_MARGIN`] is taken off both sides. With voice detection on, a recording has its long
//! silences cut out, so a dictation read without a stop has no such gap and pays nothing.

use std::ops::Range;

use log::{info, warn};
use transcribe_cpp::{RunOptions, Token, Transcript, Word};

use super::TranscriptionManager;
use crate::audio_toolkit::constants;
use crate::engine_supervisor::{CancelMark, EngineError, LoadedInfo};
use crate::managers::audio::create_detector;
use crate::settings::get_settings;

const RATE: usize = constants::WHISPER_SAMPLE_RATE as usize;

/// Audio this close to a word belongs to it: word times are not exact.
const WORD_MARGIN: usize = 300 * RATE / 1000;
/// The shortest speech worth decoding again.
const MIN_HOLE: usize = 800 * RATE / 1000;
/// A silence up to this long doesn't split a hole.
const MAX_SILENCE: usize = 500 * RATE / 1000;
/// Decoded on each side of a hole. Less than [`WORD_MARGIN`], so never a neighbouring word.
const PAD: usize = 250 * RATE / 1000;
/// What the detector hears before a gap, to have some context when it starts.
const LEAD_IN: usize = RATE;
/// A frame this likely to be speech is speech, as in long-form chunking.
const SPEECH: f32 = 0.5;
/// The mean confidence a stretch decoded again needs for its words to count. Sentences the model
/// skipped mostly come back above it; what it makes of a crowd or of reversed speech stays below
/// (measured in the benchmark above). A stretch refused stays skipped, as it was.
const SURE: f32 = 0.95;
/// An unsure stretch this long is tried in halves: the model often drifts into the wrong language in
/// a long one, and not in its halves. In a short one that mostly gives background talk more chances.
const LONG: usize = 6 * RATE;
/// What a decode leaves out is decoded again, this many times over.
const ROUNDS: usize = 3;

/// Speech probabilities, one per frame of this many samples.
struct Heard {
    frame: usize,
    probs: Vec<f32>,
}

impl TranscriptionManager {
    /// [`run_batch`](Self::run_batch), with the speech the model skipped decoded again and put
    /// where it was said. For text that stays; the live preview's doesn't need it.
    pub(super) fn run_checked(
        &self,
        mark: CancelMark,
        pcm: Vec<f32>,
        run_options: &RunOptions,
        echo_words: &[String],
        active_model: &str,
    ) -> Result<Transcript, EngineError> {
        let decode = |pcm| self.run_batch(mark, pcm, run_options, echo_words, active_model);
        if !self.engine.loaded().as_ref().is_some_and(skips_speech) {
            return decode(pcm);
        }
        let mut transcript = decode(pcm.clone())?;
        if !rebuilds(&transcript) {
            return Ok(transcript);
        }

        let mut detector = None;
        let mut hear = |pcm: &[f32]| {
            let detector = match &mut detector {
                Some(detector) => detector,
                none => none.insert(create_detector(
                    get_settings(&self.app_handle).vad_backend,
                    &self.app_handle,
                )?),
            };
            detector.reset();
            let frame = detector.frame_samples();
            let probs = detector.score(&pcm[..pcm.len() / frame * frame])?;
            Ok(Heard { frame, probs })
        };
        let (mut pieces, mut samples) = (0, 0);
        let mut decode_again = |pcm: Vec<f32>| {
            pieces += 1;
            samples += pcm.len();
            decode(pcm)
        };
        let found = recover(&pcm, &transcript, 1, &mut hear, &mut decode_again)?;
        if pieces > 0 {
            info!(
                "Speech without words: decoded {pieces} stretches ({:.1}s) again, {} words found",
                samples as f64 / RATE as f64,
                found.len()
            );
        }
        insert(&mut transcript, found);
        Ok(transcript)
    }
}

/// Whether `info` is a model known to skip speech: Parakeet's, except those that stream.
fn skips_speech(info: &LoadedInfo) -> bool {
    info.arch == "parakeet" && !info.capabilities.supports_streaming
}

/// The words of the speech in `pcm` that `first` leaves out, in `pcm`'s time. Only a cancel is an
/// error: after any other failure, what was found until then counts.
fn recover(
    pcm: &[f32],
    first: &Transcript,
    round: usize,
    hear: &mut dyn FnMut(&[f32]) -> anyhow::Result<Heard>,
    decode: &mut dyn FnMut(Vec<f32>) -> Result<Transcript, EngineError>,
) -> Result<Vec<Word>, EngineError> {
    let mut found = Vec::new();
    for gap in gaps(&first.tokens, pcm.len()) {
        let from = gap.start.saturating_sub(LEAD_IN);
        let heard = match hear(&pcm[from..gap.end]) {
            Ok(heard) => heard,
            Err(e) => {
                warn!("Can't look for skipped speech: {e:#}");
                return Ok(found);
            }
        };
        for hole in holes(&heard, from, &gap) {
            let hole = hole.start.saturating_sub(PAD)..(hole.end + PAD).min(pcm.len());
            // The whole piece again would be the same run, so its halves.
            let cut = if hole.len() * 100 > pcm.len() * 98 {
                quietest(&heard, from, &hole)
            } else {
                hole.end
            };
            for part in [hole.start..cut, cut..hole.end] {
                if part.len() < MIN_HOLE {
                    continue;
                }
                let start_ms = (part.start * 1000 / RATE) as i64;
                let piece = &pcm[part];
                let mut again = match decode(piece.to_vec()) {
                    Ok(again) if rebuilds(&again) && sure(&again) => again,
                    // Its halves may still do.
                    Ok(again)
                        if rebuilds(&again) && (again.words.is_empty() || piece.len() >= LONG) =>
                    {
                        Transcript::default()
                    }
                    Ok(_) => continue,
                    Err(EngineError::Cancelled) => return Err(EngineError::Cancelled),
                    Err(e) => {
                        warn!("Decoding skipped speech failed: {e}");
                        return Ok(found);
                    }
                };
                if round < ROUNDS {
                    let more = recover(piece, &again, round + 1, hear, decode)?;
                    again.words.extend(more);
                    again.words.sort_by_key(|word| word.t0_ms);
                }
                found.extend(again.words.into_iter().map(|word| Word {
                    t0_ms: word.t0_ms + start_ms,
                    t1_ms: word.t1_ms + start_ms,
                    ..word
                }));
            }
        }
    }
    Ok(found)
}

/// The stretches of a piece of `len` samples with no token within [`WORD_MARGIN`], from
/// [`MIN_HOLE`] on. Tokens, because a word that ends late spans what was skipped inside it.
fn gaps(tokens: &[Token], len: usize) -> Vec<Range<usize>> {
    let sample = |ms: i64| ms.max(0) as usize * RATE / 1000;
    let mut gaps = Vec::new();
    let mut from = 0;
    for token in tokens {
        let until = sample(token.t0_ms).saturating_sub(WORD_MARGIN).min(len);
        if until >= from + MIN_HOLE {
            gaps.push(from..until);
        }
        from = from.max(sample(token.t1_ms) + WORD_MARGIN);
    }
    if len >= from + MIN_HOLE {
        gaps.push(from..len);
    }
    gaps
}

/// The stretches of `gap` that hold at least [`MIN_HOLE`] of speech, as `heard` from sample
/// `from`. A frame counts when its middle is in the gap.
fn holes(heard: &Heard, from: usize, gap: &Range<usize>) -> Vec<Range<usize>> {
    let mut holes: Vec<(Range<usize>, usize)> = Vec::new();
    for (i, &prob) in heard.probs.iter().enumerate() {
        let start = from + i * heard.frame;
        let end = start + heard.frame;
        if prob < SPEECH || !gap.contains(&(start + heard.frame / 2)) {
            continue;
        }
        match holes.last_mut() {
            Some((hole, speech)) if start - hole.end <= MAX_SILENCE => {
                hole.end = end;
                *speech += heard.frame;
            }
            _ => holes.push((start..end, heard.frame)),
        }
    }
    holes
        .into_iter()
        .filter(|(_, speech)| *speech >= MIN_HOLE)
        .map(|(hole, _)| hole)
        .collect()
}

/// Where to cut `piece` in two: the quietest moment of its middle third, over five frames, so
/// between words if it can be. Its end if no frame is there.
fn quietest(heard: &Heard, from: usize, piece: &Range<usize>) -> usize {
    let third = piece.len() / 3;
    let middle = piece.start + third..piece.end - third;
    let loudness = |i: usize| {
        let near = &heard.probs[i.saturating_sub(2)..(i + 3).min(heard.probs.len())];
        near.iter().sum::<f32>() / near.len() as f32
    };
    (0..heard.probs.len())
        .map(|i| (i, from + i * heard.frame + heard.frame / 2))
        .filter(|(_, at)| middle.contains(at))
        .min_by(|(a, _), (b, _)| loudness(*a).total_cmp(&loudness(*b)))
        .map_or(piece.end, |(_, at)| at)
}

fn joined(words: &[Word]) -> String {
    let words: Vec<&str> = words.iter().map(|word| word.text.trim()).collect();
    words.join(" ")
}

/// Whether the words, joined, are the text: then a word added to them has its place in it. Not so
/// for a model without word or token times, or a text that was dropped as an echo.
fn rebuilds(transcript: &Transcript) -> bool {
    transcript.words.is_empty() == transcript.tokens.is_empty()
        && transcript
            .text
            .split_whitespace()
            .eq(joined(&transcript.words).split_whitespace())
}

/// Whether the model is sure of what it wrote. Never so without confidences (NaN) or tokens.
fn sure(transcript: &Transcript) -> bool {
    let tokens = &transcript.tokens;
    tokens.iter().map(|token| token.p).sum::<f32>() / tokens.len() as f32 >= SURE
}

/// Puts `found` between the words said before and after it. Only the words' text and times are
/// kept right, not their segment and token rows.
fn insert(transcript: &mut Transcript, found: Vec<Word>) {
    if found.is_empty() {
        return;
    }
    transcript.words.extend(found);
    transcript.words.sort_by_key(|word| word.t0_ms);
    transcript.text = joined(&transcript.words);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn word(text: &str, t0_ms: i64, t1_ms: i64) -> Word {
        Word {
            text: text.to_string(),
            t0_ms,
            t1_ms,
            ..Word::default()
        }
    }

    fn token(p: f32, t0_ms: i64, t1_ms: i64) -> Token {
        Token {
            p,
            t0_ms,
            t1_ms,
            ..Token::default()
        }
    }

    /// What the model writes when it is sure.
    fn transcript(words: &[Word]) -> Transcript {
        written(words, 0.99)
    }

    fn written(words: &[Word], p: f32) -> Transcript {
        Transcript {
            text: joined(words),
            words: words.to_vec(),
            tokens: words.iter().map(|w| token(p, w.t0_ms, w.t1_ms)).collect(),
            ..Transcript::default()
        }
    }

    /// `secs` of silence with speech (samples at 1) in each of `speech`, in seconds.
    fn audio(secs: f64, speech: &[Range<f64>]) -> Vec<f32> {
        let at = |s: f64| (s * RATE as f64) as usize;
        let mut pcm = vec![0.0; at(secs)];
        for part in speech {
            pcm[at(part.start)..at(part.end)].fill(1.0);
        }
        pcm
    }

    /// Hears speech in every frame whose middle sample is one of `audio`'s speech samples.
    fn hear(pcm: &[f32]) -> anyhow::Result<Heard> {
        let probs = pcm.chunks_exact(512).map(|f| f[256]).collect();
        Ok(Heard { frame: 512, probs })
    }

    /// Runs the check with `answers` as what the decoder returns, in order. Returns the words
    /// found and the lengths (ms) of the pieces decoded.
    fn check(
        pcm: &[f32],
        words: &[Word],
        answers: Vec<Result<Transcript, EngineError>>,
    ) -> (Result<Vec<Word>, EngineError>, Vec<usize>) {
        let answers = RefCell::new(answers.into_iter());
        let pieces = RefCell::new(Vec::new());
        let found = recover(pcm, &transcript(words), 1, &mut hear, &mut |piece| {
            pieces.borrow_mut().push(piece.len() * 1000 / RATE);
            answers.borrow_mut().next().expect("one decode too many")
        });
        (found, pieces.into_inner())
    }

    fn texts(words: &[Word]) -> Vec<(&str, i64, i64)> {
        words
            .iter()
            .map(|w| (w.text.as_str(), w.t0_ms, w.t1_ms))
            .collect()
    }

    #[test]
    fn without_a_gap_the_detector_is_not_asked() {
        let pcm = audio(4.0, &[0.0..4.0]);
        // 1.3 s between the words: 0.7 s once both margins are off.
        let words = transcript(&[word("one", 200, 1200), word("two", 2500, 3700)]);
        let mut deaf = |_: &[f32]| -> anyhow::Result<Heard> { panic!("the detector was asked") };
        let found = recover(&pcm, &words, 1, &mut deaf, &mut |_| panic!("decoded"));
        assert!(found.unwrap().is_empty());
    }

    #[test]
    fn a_silent_gap_is_not_decoded() {
        let pcm = audio(10.0, &[0.0..1.0, 9.0..10.0]);
        let words = [word("one", 0, 1000), word("two", 9000, 10_000)];
        let (found, pieces) = check(&pcm, &words, vec![]);
        assert!(found.unwrap().is_empty());
        assert!(pieces.is_empty());
    }

    /// A cough or a chair is speech to the detector for a moment.
    #[test]
    fn a_short_sound_in_a_gap_is_not_decoded() {
        let pcm = audio(10.0, &[0.0..1.0, 4.0..4.7, 9.0..10.0]);
        let words = [word("one", 0, 1000), word("two", 9000, 10_000)];
        let (found, pieces) = check(&pcm, &words, vec![]);
        assert!(found.unwrap().is_empty());
        assert!(pieces.is_empty());
    }

    #[test]
    fn speech_without_words_is_decoded_alone_and_timed_in_the_piece() {
        let pcm = audio(10.0, &[0.0..1.0, 3.0..6.0, 9.0..10.0]);
        let words = [word("one", 0, 1000), word("two", 9000, 10_000)];
        let again = transcript(&[word("lost", 300, 900), word("words.", 1000, 3000)]);
        let (found, pieces) = check(&pcm, &words, vec![Ok(again)]);
        let found = found.unwrap();
        // 3 s of speech with 0.25 s on each side, give or take a frame.
        assert!((3450..=3560).contains(&pieces[0]), "{pieces:?}");
        assert_eq!(pieces.len(), 1);
        let found = texts(&found);
        assert_eq!((found[0].0, found[1].0), ("lost", "words."));
        assert!((3000..=3100).contains(&found[0].1), "{found:?}");
        assert!((5700..=5800).contains(&found[1].2), "{found:?}");
    }

    #[test]
    fn holes_before_the_first_word_and_after_the_last_are_found() {
        let pcm = audio(12.0, &[0.0..12.0]);
        let words = [word("middle", 4000, 8000)];
        let start = transcript(&[word("start", 0, 3600)]);
        let end = transcript(&[word("end", 0, 3600)]);
        let (found, pieces) = check(&pcm, &words, vec![Ok(start), Ok(end)]);
        let found = found.unwrap();
        assert_eq!(pieces.len(), 2);
        assert_eq!((found[0].text.as_str(), found[0].t0_ms), ("start", 0));
        assert_eq!(found[1].text, "end");
        assert!((8000..=8150).contains(&found[1].t0_ms), "{found:?}");
    }

    /// The pad never reaches into a word: its speech would come out twice.
    #[test]
    fn what_is_decoded_again_stays_clear_of_the_words_around_it() {
        let pcm = audio(10.0, &[0.0..10.0]);
        let words = [word("one", 0, 2000), word("two", 7000, 10_000)];
        let again = transcript(&[word("lost", 0, 4500)]);
        let (found, pieces) = check(&pcm, &words, vec![Ok(again)]);
        let start = found.unwrap()[0].t0_ms;
        assert!(start > 2000, "{start}");
        assert!(start + (pieces[0] as i64) < 7000, "{start} {pieces:?}");
    }

    #[test]
    fn a_short_silence_does_not_split_a_hole_and_a_long_one_does() {
        let words = [word("one", 0, 1000), word("two", 11_000, 12_000)];
        let unsure = || Ok(written(&[word("maybe", 0, 1000)], 0.5));
        let short = audio(12.0, &[3.0..4.5, 4.9..6.5]);
        let (_, pieces) = check(&short, &words, vec![unsure()]);
        assert_eq!(pieces.len(), 1);
        let long = audio(12.0, &[3.0..4.5, 5.5..7.0]);
        let (_, pieces) = check(&long, &words, vec![unsure(), unsure()]);
        assert_eq!(pieces.len(), 2);
    }

    /// What comes back is checked too, but a stretch the model can't hear is not tried for ever.
    #[test]
    fn a_hole_in_a_later_decode_is_tried_again_until_the_last_round() {
        let pcm = audio(20.0, &[0.0..20.0]);
        let words = [word("one", 0, 1000), word("two", 19_000, 20_000)];
        // Each decode writes only its first second.
        let some = |text: &str| Ok(transcript(&[word(text, 0, 1000)]));
        let answers = vec![some("three"), some("four"), some("five")];
        let (found, pieces) = check(&pcm, &words, answers);
        let found = found.unwrap();
        assert_eq!(pieces.len(), ROUNDS);
        assert!(pieces.is_sorted_by(|a, b| a > b), "{pieces:?}");
        assert_eq!(joined(&found), "three four five");
        assert!(found.is_sorted_by(|a, b| a.t1_ms < b.t0_ms), "{found:?}");
    }

    /// Now and then the model writes nothing at all for clear speech, and all of it for the same
    /// speech cut elsewhere.
    #[test]
    fn a_stretch_that_gives_no_word_is_decoded_in_halves() {
        let mut pcm = audio(12.0, &[0.0..1.0, 3.0..9.0, 11.0..12.0]);
        // Speech throughout, but softer for a moment at 5.6 s.
        pcm[56 * RATE / 10..58 * RATE / 10].fill(0.6);
        let words = [word("one", 0, 1000), word("two", 11_000, 12_000)];
        let answers = vec![
            Ok(Transcript::default()),
            Ok(transcript(&[word("first", 300, 2900)])),
            Ok(transcript(&[word("second", 100, 3300)])),
        ];
        let (found, pieces) = check(&pcm, &words, answers);
        let found = found.unwrap();
        assert_eq!(joined(&found), "first second");
        assert_eq!(pieces.len(), 3);
        assert!((2850..=3050).contains(&pieces[1]), "{pieces:?}");
        assert!(pieces[1] + pieces[2] + 40 > pieces[0], "{pieces:?}");
        assert!((5700..=5900).contains(&found[1].t0_ms), "{found:?}");
    }

    /// In a long stretch the model can drift into the wrong language; each half comes out right.
    #[test]
    fn a_long_stretch_the_model_is_not_sure_of_is_decoded_in_halves() {
        let pcm = audio(12.0, &[0.0..1.0, 3.0..9.0, 11.0..12.0]);
        let words = [word("one", 0, 1000), word("two", 11_000, 12_000)];
        let answers = vec![
            Ok(written(&[word("wrong", 0, 6000)], 0.9)),
            Ok(transcript(&[word("first", 0, 2100)])),
            Ok(transcript(&[word("second", 0, 4300)])),
        ];
        let (found, pieces) = check(&pcm, &words, answers);
        assert_eq!(joined(&found.unwrap()), "first second");
        assert_eq!(pieces.len(), 3);
    }

    /// Whatever fools the detector for good costs a few short decodes, and no word.
    #[test]
    fn halves_that_give_no_word_either_are_given_up() {
        let pcm = audio(14.0, &[0.0..1.0, 3.0..11.0, 13.0..14.0]);
        let words = [word("one", 0, 1000), word("two", 13_000, 14_000)];
        let answers = (0..7).map(|_| Ok(Transcript::default())).collect();
        let (found, pieces) = check(&pcm, &words, answers);
        assert!(found.unwrap().is_empty());
        assert_eq!(pieces.len(), 1 + 2 + 4);
        // Half a short one can be too short to try.
        let short = audio(10.0, &[0.0..1.0, 4.0..5.0, 9.0..10.0]);
        let words = [word("one", 0, 1000), word("two", 9000, 10_000)];
        let answers = (0..2).map(|_| Ok(Transcript::default())).collect();
        let (_, pieces) = check(&short, &words, answers);
        assert!(pieces.iter().all(|&ms| ms >= 800), "{pieces:?}");
    }

    /// A word that ends in a later piece of text ("equipped" ... "ra.") spans what was skipped.
    #[test]
    fn a_gap_inside_a_word_is_found() {
        let pcm = audio(10.0, &[0.0..10.0]);
        let mut first = transcript(&[word("equippedra.", 0, 10_000)]);
        first.tokens = vec![token(0.9, 0, 1000), token(0.9, 9000, 10_000)];
        let found = recover(&pcm, &first, 1, &mut hear, &mut |_| {
            Ok(transcript(&[word("lost", 0, 7000)]))
        });
        assert_eq!(joined(&found.unwrap()), "lost");
    }

    /// People talking in the background, laughter: the detector hears speech, and the model
    /// writes something it isn't sure of.
    #[test]
    fn what_the_model_is_not_sure_of_stays_out() {
        let pcm = audio(20.0, &[3.0..6.0, 12.0..15.0]);
        let words = [
            word("one", 0, 1000),
            word("two", 8000, 9000),
            word("three", 18_000, 19_000),
        ];
        let unsure = written(&[word("second", 300, 900)], 0.92);
        let sure = written(&[word("lost", 300, 3000)], 0.96);
        let (found, pieces) = check(&pcm, &words, vec![Ok(unsure), Ok(sure)]);
        assert_eq!(joined(&found.unwrap()), "lost");
        assert_eq!(
            pieces.len(),
            2,
            "a short unsure stretch isn't looked at again"
        );
        // A model that gives no confidence can't be sure.
        let silent = written(&[word("lost", 300, 3000)], f32::NAN);
        let unsure = written(&[word("second", 300, 900)], 0.92);
        let (found, _) = check(&pcm, &words, vec![Ok(silent), Ok(unsure)]);
        assert!(found.unwrap().is_empty());
    }

    /// The same audio would only give the same answer.
    #[test]
    fn a_piece_that_is_all_one_hole_is_decoded_in_halves() {
        let halves = [word("hello", 0, 1900), word("there", 0, 3900)];
        let answers = halves.map(|half| Ok(transcript(&[half]))).into();
        let (found, pieces) = check(&audio(6.0, &[0.0..6.0]), &[], answers);
        assert_eq!(joined(&found.unwrap()), "hello there");
        assert!(
            pieces.iter().all(|ms| (1900..=4100).contains(ms)),
            "{pieces:?}"
        );
        // With silence around the speech it is another run.
        let (found, pieces) = check(
            &audio(6.0, &[2.0..5.0]),
            &[],
            vec![Ok(transcript(&[word("hello", 300, 3000)]))],
        );
        assert_eq!(found.unwrap().len(), 1);
        assert_eq!(pieces.len(), 1);
    }

    #[test]
    fn a_cancel_stops_the_check_and_another_failure_keeps_what_was_found() {
        let pcm = audio(20.0, &[3.0..6.0, 12.0..15.0]);
        let words = [
            word("one", 0, 1000),
            word("two", 8000, 9000),
            word("three", 18_000, 19_000),
        ];
        let lost = || Ok(transcript(&[word("lost", 300, 3000)]));
        let (found, _) = check(&pcm, &words, vec![lost(), Err(EngineError::Cancelled)]);
        assert!(matches!(found, Err(EngineError::Cancelled)));
        let failed = Err(EngineError::Failed("gone".to_string()));
        let (found, _) = check(&pcm, &words, vec![lost(), failed]);
        assert_eq!(joined(&found.unwrap()), "lost");
    }

    #[test]
    fn without_a_detector_nothing_is_decoded_again() {
        let pcm = audio(10.0, &[0.0..10.0]);
        let mut broken = |_: &[f32]| -> anyhow::Result<Heard> { anyhow::bail!("no detector") };
        let found = recover(&pcm, &transcript(&[]), 1, &mut broken, &mut |_| {
            panic!("decoded")
        });
        assert!(found.unwrap().is_empty());
    }

    #[test]
    fn found_words_go_between_their_neighbours() {
        let mut first = transcript(&[word("Uno.", 0, 1000), word("Dos.", 9000, 9900)]);
        insert(
            &mut first,
            vec![word("In", 3000, 3300), word("between.", 3300, 4000)],
        );
        assert_eq!(first.text, "Uno. In between. Dos.");
        assert_eq!(first.words.len(), 4);
    }

    /// Nothing found leaves the model's own text as it is, spacing included.
    #[test]
    fn with_nothing_found_the_text_is_untouched() {
        let mut first = transcript(&[word("Uno.", 0, 1000)]);
        first.text = " Uno. ".to_string();
        insert(&mut first, vec![]);
        assert_eq!(first.text, " Uno. ");
    }

    #[test]
    fn only_words_that_rebuild_the_text_are_checked() {
        let mut first = transcript(&[word("Uno,", 0, 500), word("dos.", 500, 1000)]);
        assert!(rebuilds(&first));
        first.text = " Uno,  dos.\n".to_string();
        assert!(rebuilds(&first));
        assert!(rebuilds(&Transcript::default()));
        first.text = "Uno dos".to_string();
        assert!(!rebuilds(&first));
        // A model without word times, or an echo of the custom words that was dropped.
        first.text = "Uno, dos.".to_string();
        first.words.clear();
        assert!(!rebuilds(&first));
        first.text.clear();
        first.words = vec![word("Qwen", 0, 500)];
        assert!(!rebuilds(&first));
        // Without token times every word would look like a gap.
        first.text = "Qwen".to_string();
        first.tokens.clear();
        assert!(!rebuilds(&first));
    }
}
