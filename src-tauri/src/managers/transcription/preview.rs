//! Aedo: live preview for a chunked decode (spec §5.3). A model that
//! doesn't stream (Parakeet v3) shows each chunk's text once it is decoded,
//! and, [`PREVIEW_INTERVAL`] after each decode, the audio after the last cut
//! decoded again as tentative text. The final text never uses the preview.

use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use log::debug;
use transcribe_cpp::{Transcript, Word};

use super::chunked::ChunkSetup;
use super::{RunSetup, StreamCmd, TranscriptionManager};
use crate::engine_supervisor::CancelMark;

/// How long after a tail decode finishes the next one starts. A refresh
/// takes this plus the decode (about 100 to 200 ms for a tail of 8 s or
/// less), so it stays near the spec's "at least every ~600 ms" (§5.8).
pub(super) const PREVIEW_INTERVAL: Duration = Duration::from_millis(400);

/// A shorter tail isn't worth a decode.
const MIN_TAIL_SAMPLES: usize = 16_000 / 2;

/// A longer tail is cut at a pause: decode time grows with the tail (about
/// 10 ms per second of audio) and must stay well inside the interval
/// (docs/benchmarks/stt.md, "Task 5 tail-decode budget").
const MAX_TAIL_SAMPLES: usize = 8 * 16_000;

/// With no pause to cut at, a tail this long keeps only its last
/// [`MAX_TAIL_SAMPLES`].
const HARD_TAIL_SAMPLES: usize = 12 * 16_000;

/// A gap between two words at least this long is a pause.
const PAUSE_MS: i64 = 200;

/// When the next tail decode may start: `interval` after the last one
/// finished, and never while one is running, so a decode slower than the
/// interval never starts the next one at once and falls behind the audio.
pub(super) struct PreviewClock {
    interval: Duration,
    /// When the last tail decode finished.
    last: Option<Instant>,
    in_flight: bool,
}

impl PreviewClock {
    pub(super) fn new(interval: Duration) -> Self {
        Self {
            interval,
            last: None,
            in_flight: false,
        }
    }

    /// Whether a tail decode starts at `now`. `true` marks it running until
    /// [`done`](Self::done).
    pub(super) fn due(&mut self, now: Instant) -> bool {
        let waiting = self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < self.interval);
        if self.in_flight || waiting {
            return false;
        }
        self.in_flight = true;
        true
    }

    /// The running tail decode finished: the next is due `interval` from now.
    pub(super) fn done(&mut self) {
        self.in_flight = false;
        self.last = Some(Instant::now());
    }
}

/// Commands from `rx` as they arrive, with the audio frames already queued
/// behind each feed merged into it. A live decode that fell behind (a slow
/// tail decode, a model load) then catches up in one step, and the next
/// tick sees all the audio so far. Other commands keep their place.
pub(super) fn coalesce_feeds(rx: &Receiver<StreamCmd>) -> impl Iterator<Item = StreamCmd> + '_ {
    let mut held: Option<StreamCmd> = None;
    std::iter::from_fn(move || {
        let cmd = match held.take() {
            Some(cmd) => cmd,
            None => rx.recv().ok()?,
        };
        let StreamCmd::Feed(mut pcm) = cmd else {
            return Some(cmd);
        };
        while let Ok(next) = rx.try_recv() {
            match next {
                StreamCmd::Feed(more) => pcm.extend_from_slice(&more),
                other => {
                    held = Some(other);
                    break;
                }
            }
        }
        Some(StreamCmd::Feed(pcm))
    })
}

/// Where preview text goes: the overlay in the app, a recorder in a test.
/// Called with `(committed, tentative)`.
pub(super) type PreviewSink = Box<dyn FnMut(&str, &str) + Send>;

/// The text a chunked decode shows while recording.
///
/// Below 45 s nothing is cut into chunks, so the tail would be the whole
/// utterance and its decode would grow with it. Instead the preview settles
/// what two decodes in a row agree on (LocalAgreement-2): once the tail
/// passes [`MAX_TAIL_SAMPLES`], it is cut at a pause inside the agreed
/// words, their text is shown as settled, and later decodes start at the
/// cut. Before any cut, the agreed words are shown solid too, only not
/// kept: so an utterance under 8 s doesn't stay dimmed. Once solid, words
/// stay solid while later decodes still begin with them. The final text
/// never uses any of this.
pub(super) struct ChunkPreview {
    /// Each decoded chunk's text, in order.
    committed: Vec<String>,
    /// Text the preview settled since the last chunk, in order.
    settled: Vec<String>,
    /// Where the tail starts in the audio after the last chunk, in samples:
    /// the audio before it is settled.
    offset: usize,
    /// The words of the last decode of the tail from `offset`.
    previous: Vec<Word>,
    /// The words of the tail last shown solid: they stay solid while later
    /// decodes still begin with them.
    solid: Vec<Word>,
    sink: PreviewSink,
    /// Whether the recording is still going; see [`while_open`](Self::while_open).
    open: Box<dyn Fn() -> bool + Send>,
    clock: PreviewClock,
    /// What tail decodes run with before the first chunk resolves the
    /// decode's own setup.
    setup: Option<RunSetup>,
}

impl ChunkPreview {
    pub(super) fn new(sink: PreviewSink) -> Self {
        Self {
            committed: Vec::new(),
            settled: Vec::new(),
            offset: 0,
            previous: Vec::new(),
            solid: Vec::new(),
            sink,
            open: Box::new(|| true),
            clock: PreviewClock::new(PREVIEW_INTERVAL),
            setup: None,
        }
    }

    /// Decodes and shows text only while `open` holds: the recording is
    /// still going. A tail decode started after the release would only delay
    /// the final text. And one is never cancelled, so one still running when
    /// the recording is cancelled finishes after it, maybe once the next
    /// recording owns the overlay.
    pub(super) fn while_open(mut self, open: impl Fn() -> bool + Send + 'static) -> Self {
        self.open = Box::new(open);
        self
    }

    /// A chunk was decoded: its text is settled, in place of what the
    /// preview settled before its cut. Shows it with nothing tentative,
    /// since the audio after its cut is not decoded yet.
    pub(super) fn commit(&mut self, text: &str) {
        self.committed.push(text.to_string());
        self.settled.clear();
        self.offset = 0;
        self.previous.clear();
        self.solid.clear();
        self.show("", "");
    }

    /// Decodes the tail as tentative text when it is due, with the decode's
    /// `setup` once resolved. It runs on the recording's thread, so a key
    /// release waits for it to finish: it is never cancelled (that kills the
    /// worker), and the final text doesn't use it.
    pub(super) fn tick(
        &mut self,
        tm: &TranscriptionManager,
        mark: CancelMark,
        setup: &ChunkSetup,
        model_id: &str,
        pending: &[f32],
    ) {
        self.step(Instant::now(), pending, |tail, cached| {
            let setup: &RunSetup = match setup {
                ChunkSetup::Ready(setup) => setup,
                // The first chunk picks the final text's language; until
                // then the preview picks its own, once.
                ChunkSetup::Pending(pending) => cached.get_or_insert_with(|| {
                    let (info, settings, plan) = (&pending.info, &pending.settings, &pending.plan);
                    tm.setup_for(info, settings, plan, &tail, pending.vocab.as_deref())
                }),
            };
            tm.run_batch(mark, tail, &setup.run_options, &setup.echo_words, model_id)
                .inspect_err(|e| debug!("Preview tail decode stopped: {}", e))
                .ok()
        });
    }

    /// One preview tick over `pending`, the audio after the last chunk: when
    /// due, decodes the tail with `decode` and shows it. `decode` gets the
    /// tail and the run setup it cached, and returns `None` if it failed.
    pub(super) fn step(
        &mut self,
        now: Instant,
        pending: &[f32],
        decode: impl FnOnce(Vec<f32>, &mut Option<RunSetup>) -> Option<Transcript>,
    ) {
        let tail = &pending[self.offset.min(pending.len())..];
        // Once the recording is released, a decode would only delay the
        // final text.
        if tail.len() < MIN_TAIL_SAMPLES || !(self.open)() || !self.clock.due(now) {
            return;
        }
        let decoded = decode(tail.to_vec(), &mut self.setup);
        self.clock.done();
        if let Some(transcript) = decoded {
            let (solid, tentative) = self.settle(transcript, tail.len());
            self.show(&solid, &tentative);
        }
    }

    /// Settles what can be settled of a decode of the `tail_samples` from
    /// `offset`, and splits the rest into what this decode and the one
    /// before agree on, shown solid but not kept, and the tentative text.
    fn settle(&mut self, transcript: Transcript, tail_samples: usize) -> (String, String) {
        let words = transcript.words;
        let agreed = words
            .iter()
            .zip(&self.previous)
            .take_while(|(word, before)| same_word(word, before))
            .count();
        let tail_ms = (tail_samples / 16) as i64;
        let cut = if tail_samples <= MAX_TAIL_SAMPLES {
            None
        } else if let Some(cut) = pause_cut(&words, agreed) {
            Some(cut)
        } else if tail_samples > HARD_TAIL_SAMPLES {
            let keep_from_ms = tail_ms - (MAX_TAIL_SAMPLES / 16) as i64;
            // Without word times, all of it: the next tail starts after it.
            Some(window_cut(&words, keep_from_ms).unwrap_or((0, tail_ms)))
        } else {
            None
        };
        let Some((settled, at_ms)) = cut else {
            if words.is_empty() {
                // No words to compare: the agreement so far stands, and the
                // text keeps its solid start if it still begins with it.
                let solid = join_words(&self.solid);
                return match transcript.text.trim_start().strip_prefix(&solid) {
                    Some(rest) if !solid.is_empty() => (solid, rest.to_string()),
                    _ => {
                        self.solid.clear();
                        (String::new(), transcript.text)
                    }
                };
            }
            let kept = if begins_with(&words, &self.solid) {
                self.solid.len()
            } else {
                0
            };
            let solid = agreed.max(kept);
            self.solid = words[..solid].to_vec();
            // Nothing solid: the decode's own text, since joining its words
            // would put spaces into Chinese or Japanese.
            let split = if solid == 0 {
                (String::new(), transcript.text)
            } else {
                (join_words(&words[..solid]), join_words(&words[solid..]))
            };
            self.previous = words;
            return split;
        };
        let text = if words.is_empty() {
            transcript.text
        } else {
            join_words(&words[..settled])
        };
        self.settled.push(text);
        self.offset += (at_ms.clamp(0, tail_ms) * 16) as usize;
        // The rest is what the next decode, from the cut, starts with.
        self.previous = words[settled..].to_vec();
        let agreed = agreed.saturating_sub(settled).min(self.previous.len());
        self.solid = self.previous[..agreed].to_vec();
        (
            join_words(&self.previous[..agreed]),
            join_words(&self.previous[agreed..]),
        )
    }

    /// Shows the committed and settled text, then `solid` after it, then
    /// `tentative`.
    fn show(&mut self, solid: &str, tentative: &str) {
        let solid = [solid.to_string()];
        let shown = [
            self.committed.as_slice(),
            self.settled.as_slice(),
            solid.as_slice(),
        ]
        .concat();
        let (committed, tentative) = assemble(&shown, tentative);
        if (self.open)() {
            (self.sink)(&committed, &tentative);
        }
    }
}

/// `words` begins with `start`, word for word.
fn begins_with(words: &[Word], start: &[Word]) -> bool {
    words.len() >= start.len() && words.iter().zip(start).all(|(a, b)| same_word(a, b))
}

/// Two decodes' words are the same word: case and punctuation aside, since
/// a decode ends its last word with a full stop.
fn same_word(a: &Word, b: &Word) -> bool {
    let bare = |w: &Word| -> String {
        w.text
            .chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    bare(a) == bare(b)
}

/// The latest pause after one of the first `agreed` words with a word after
/// it: how many words come before it, and its middle in ms.
fn pause_cut(words: &[Word], agreed: usize) -> Option<(usize, i64)> {
    (1..=agreed.min(words.len().saturating_sub(1)))
        .rev()
        .find(|&i| words[i].t0_ms - words[i - 1].t1_ms >= PAUSE_MS)
        .map(|i| (i, (words[i - 1].t1_ms + words[i].t0_ms) / 2))
}

/// The last gap between words at or before `from_ms`: how many words come
/// before it, and its middle in ms. With every word after `from_ms`, the
/// wordless audio before it; with only the first word before it, the gap
/// after that word. `None` only without words.
fn window_cut(words: &[Word], from_ms: i64) -> Option<(usize, i64)> {
    let first = words.first()?;
    if first.t0_ms > from_ms {
        return Some((0, from_ms));
    }
    let i = (1..words.len())
        .rev()
        .find(|&i| words[i].t0_ms <= from_ms)
        .unwrap_or(1);
    Some(match words.get(i) {
        Some(next) => (i, (words[i - 1].t1_ms + next.t0_ms) / 2),
        None => (1, first.t1_ms),
    })
}

fn join_words(words: &[Word]) -> String {
    let texts: Vec<&str> = words.iter().map(|w| w.text.trim()).collect();
    texts.join(" ")
}

/// The preview's `(committed, tentative)` text: the committed chunks joined
/// with single spaces, both trimmed.
pub(super) fn assemble(committed: &[String], tentative: &str) -> (String, String) {
    let committed = committed
        .iter()
        .map(|chunk| chunk.trim())
        .filter(|chunk| !chunk.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    (committed, tentative.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::language_detection::{LanguageDecision, LanguageSource};
    use std::sync::{Arc, Mutex};
    use transcribe_cpp::RunOptions;

    type Shown = Arc<Mutex<Vec<(String, String)>>>;

    fn recording() -> (ChunkPreview, Shown) {
        let shown: Shown = Arc::default();
        let sink = Arc::clone(&shown);
        let preview = ChunkPreview::new(Box::new(move |committed, tentative| {
            sink.lock()
                .unwrap()
                .push((committed.to_string(), tentative.to_string()));
        }));
        (preview, shown)
    }

    fn pair(committed: &str, tentative: &str) -> (String, String) {
        (committed.to_string(), tentative.to_string())
    }

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn first_call_is_due() {
        let mut clock = PreviewClock::new(ms(500));
        assert!(clock.due(Instant::now()));
    }

    #[test]
    fn second_call_within_500_ms_is_not_due() {
        let mut clock = PreviewClock::new(ms(500));
        let t0 = Instant::now();
        assert!(clock.due(t0));
        clock.done();
        assert!(!clock.due(t0 + ms(499)));
    }

    #[test]
    fn not_due_while_in_flight() {
        let mut clock = PreviewClock::new(ms(500));
        let t0 = Instant::now();
        assert!(clock.due(t0));
        assert!(!clock.due(t0 + ms(600)));
        assert!(!clock.due(t0 + ms(2000)));
    }

    #[test]
    fn due_again_500_ms_after_done() {
        let mut clock = PreviewClock::new(ms(500));
        assert!(clock.due(Instant::now()));
        clock.done();
        let after = Instant::now();
        assert!(clock.due(after + ms(500)));
    }

    /// A decode slower than the interval must not start the next one at
    /// once: that would decode again after every frame and fall behind.
    #[test]
    fn a_decode_longer_than_the_interval_waits_a_full_interval_after_done() {
        let mut clock = PreviewClock::new(ms(500));
        let started = Instant::now().checked_sub(ms(2000)).unwrap();
        assert!(clock.due(started));
        let before = Instant::now();
        clock.done();
        assert!(!clock.due(before + ms(499)));
        let after = Instant::now();
        assert!(clock.due(after + ms(500)));
    }

    /// Frames queued behind a slow decode are fed as one, so the next tick
    /// sees all the audio so far; other commands keep their place.
    #[test]
    fn queued_frames_are_fed_as_one() {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(StreamCmd::Feed(vec![1.0])).unwrap();
        tx.send(StreamCmd::Feed(vec![2.0, 3.0])).unwrap();
        tx.send(StreamCmd::Cancel).unwrap();
        tx.send(StreamCmd::Feed(vec![4.0])).unwrap();
        drop(tx);
        let got: Vec<Option<Vec<f32>>> = coalesce_feeds(&rx)
            .map(|cmd| match cmd {
                StreamCmd::Feed(pcm) => Some(pcm),
                _ => None,
            })
            .collect();
        assert_eq!(got, vec![Some(vec![1.0, 2.0, 3.0]), None, Some(vec![4.0])]);
    }

    const SECOND: usize = 16_000;

    fn word(text: &str, t0_ms: i64, t1_ms: i64) -> Word {
        Word {
            text: text.to_string(),
            t0_ms,
            t1_ms,
            ..Word::default()
        }
    }

    fn transcript(words: &[Word]) -> Transcript {
        let texts: Vec<&str> = words.iter().map(|w| w.text.as_str()).collect();
        Transcript {
            text: texts.join(" "),
            words: words.to_vec(),
            ..Transcript::default()
        }
    }

    /// Steps the preview over `samples` of audio with a decode that
    /// returns `decoded`, each step a second after the last so it is due.
    /// Returns the length of the tail it was given, if it decoded.
    fn step(
        preview: &mut ChunkPreview,
        samples: usize,
        decoded: Option<Transcript>,
    ) -> Option<usize> {
        let mut given = None;
        preview.step(
            Instant::now() + Duration::from_secs(1),
            &vec![0.0; samples],
            |tail, _| {
                given = Some(tail.len());
                decoded
            },
        );
        given
    }

    #[test]
    fn a_tail_under_half_a_second_is_not_decoded() {
        let (mut preview, _) = recording();
        assert_eq!(step(&mut preview, MIN_TAIL_SAMPLES - 1, None), None);
        assert_eq!(
            step(&mut preview, MIN_TAIL_SAMPLES, None),
            Some(MIN_TAIL_SAMPLES)
        );
    }

    #[test]
    fn a_tail_is_shown_as_tentative_after_the_committed_text() {
        let (mut preview, shown) = recording();
        preview.commit("Hello there.");
        let decoded = Transcript {
            text: " How are ".to_string(),
            ..Transcript::default()
        };
        step(&mut preview, SECOND, Some(decoded));
        assert_eq!(
            shown.lock().unwrap().last(),
            Some(&pair("Hello there.", "How are"))
        );
    }

    #[test]
    fn a_failed_tail_shows_nothing_and_frees_the_clock() {
        let (mut preview, shown) = recording();
        assert!(step(&mut preview, SECOND, None).is_some());
        assert!(shown.lock().unwrap().is_empty());
        assert!(step(&mut preview, SECOND, None).is_some());
    }

    #[test]
    fn tail_run_options_are_resolved_once() {
        let (mut preview, _) = recording();
        let mut resolved = 0;
        for k in 1..=3 {
            let now = Instant::now() + Duration::from_secs(k);
            preview.step(now, &vec![0.0; SECOND], |_, cached| {
                cached.get_or_insert_with(|| {
                    resolved += 1;
                    RunSetup {
                        run_options: RunOptions::default(),
                        echo_words: Vec::new(),
                        language: LanguageDecision {
                            language: None,
                            source: LanguageSource::Model,
                        },
                        languages: Vec::new(),
                        applied_language_hint: None,
                        output_was_translated: false,
                    }
                });
                None
            });
        }
        assert_eq!(resolved, 1);
    }

    /// "Hello there." then a 400 ms pause, then "How are you".
    fn hello() -> Vec<Word> {
        vec![
            word("Hello", 0, 400),
            word("there.", 450, 900),
            word("How", 1300, 1500),
            word("are", 1550, 1700),
            word("you", 1750, 1900),
        ]
    }

    #[test]
    fn a_tail_over_8_s_is_cut_at_a_pause_two_decodes_agree_on() {
        let (mut preview, shown) = recording();
        let mut first = hello();
        first[4] = word("you?", 1750, 1900);
        step(&mut preview, 9 * SECOND, Some(transcript(&first)));
        assert_eq!(
            shown.lock().unwrap().last(),
            Some(&pair("", "Hello there. How are you?"))
        );
        step(&mut preview, 9 * SECOND + 8_000, Some(transcript(&hello())));
        // Settled up to the cut, and the rest both decodes agree on is
        // solid too.
        assert_eq!(
            shown.lock().unwrap().last(),
            Some(&pair("Hello there. How are you", ""))
        );
        // The cut is mid-pause, at 1100 ms: later decodes start there.
        assert_eq!(
            step(&mut preview, 10 * SECOND, None),
            Some(10 * SECOND - 17_600)
        );
    }

    #[test]
    fn a_tail_under_8_s_is_not_cut() {
        let (mut preview, _) = recording();
        step(&mut preview, 7 * SECOND, Some(transcript(&hello())));
        step(&mut preview, 8 * SECOND, Some(transcript(&hello())));
        assert_eq!(step(&mut preview, 8 * SECOND, None), Some(8 * SECOND));
    }

    /// An utterance under 8 s is never cut, but what two decodes in a row
    /// agree on is shown solid, not dimmed with the rest.
    #[test]
    fn words_two_decodes_agree_on_show_solid_before_any_cut() {
        let (mut preview, shown) = recording();
        let mut first = hello();
        first[3] = word("were", 1550, 1700);
        step(&mut preview, 3 * SECOND, Some(transcript(&first)));
        assert_eq!(
            shown.lock().unwrap().last(),
            Some(&pair("", "Hello there. How were you"))
        );
        step(&mut preview, 3 * SECOND, Some(transcript(&hello())));
        assert_eq!(
            shown.lock().unwrap().last(),
            Some(&pair("Hello there. How", "are you"))
        );
        // Shown, not settled: the next decode still starts at the beginning.
        assert_eq!(step(&mut preview, 3 * SECOND, None), Some(3 * SECOND));
    }

    /// With nothing agreed yet the decode's own text is shown, not its
    /// words joined with spaces: Chinese and Japanese have none.
    #[test]
    fn a_first_decode_shows_its_own_text() {
        let (mut preview, shown) = recording();
        let words = [word("你好", 0, 400), word("世界", 400, 800)];
        let first = Transcript {
            text: "你好世界".to_string(),
            words: words.to_vec(),
            ..Transcript::default()
        };
        step(&mut preview, 3 * SECOND, Some(first));
        assert_eq!(shown.lock().unwrap().last(), Some(&pair("", "你好世界")));
    }

    /// Solid words don't go back to dim while the decodes still begin with
    /// them, even after a decode that has no word times to compare.
    #[test]
    fn solid_words_stay_solid_while_decodes_still_begin_with_them() {
        let (mut preview, shown) = recording();
        step(&mut preview, 3 * SECOND, Some(transcript(&hello())));
        step(&mut preview, 3 * SECOND, Some(transcript(&hello())));
        assert_eq!(
            shown.lock().unwrap().last(),
            Some(&pair("Hello there. How are you", ""))
        );
        // No words: the text still begins with them.
        let text_only = Transcript {
            text: "Hello there. How are you doing".to_string(),
            ..Transcript::default()
        };
        step(&mut preview, 3 * SECOND, Some(text_only));
        assert_eq!(
            shown.lock().unwrap().last(),
            Some(&pair("Hello there. How are you", "doing"))
        );
        let mut longer = hello();
        longer.push(word("doing", 1950, 2200));
        step(&mut preview, 3 * SECOND, Some(transcript(&longer)));
        assert_eq!(
            shown.lock().unwrap().last(),
            Some(&pair("Hello there. How are you", "doing"))
        );
        // A decode that changes one of them: they go back to dim from there.
        let mut changed = longer.clone();
        changed[3] = word("were", 1550, 1700);
        step(&mut preview, 3 * SECOND, Some(transcript(&changed)));
        assert_eq!(
            shown.lock().unwrap().last(),
            Some(&pair("Hello there. How", "were you doing"))
        );
    }

    #[test]
    fn decodes_that_disagree_settle_nothing() {
        let (mut preview, shown) = recording();
        let mut first = hello();
        first[0] = word("Yellow", 0, 400);
        step(&mut preview, 9 * SECOND, Some(transcript(&first)));
        step(&mut preview, 9 * SECOND, Some(transcript(&hello())));
        assert_eq!(
            shown.lock().unwrap().last(),
            Some(&pair("", "Hello there. How are you"))
        );
    }

    /// Words every 500 ms with no pause between them, over `secs` seconds.
    fn unpaused(secs: i64) -> Vec<Word> {
        (0..secs * 2)
            .map(|i| word(&format!("w{i}"), i * 500, i * 500 + 480))
            .collect()
    }

    #[test]
    fn with_no_pause_a_tail_over_12_s_keeps_its_last_8_s() {
        let (mut preview, shown) = recording();
        step(&mut preview, 13 * SECOND, Some(transcript(&unpaused(13))));
        // Words starting before 5 s (13 s - 8 s) are settled.
        let (settled, tentative) = shown.lock().unwrap().last().cloned().unwrap();
        assert!(
            settled.starts_with("w0 w1 ") && settled.ends_with(" w9"),
            "{settled}"
        );
        assert!(tentative.starts_with("w10 "), "{tentative}");
        // The cut is mid-gap between w9 (ends 4980 ms) and w10 (5000 ms).
        assert_eq!(
            step(&mut preview, 13 * SECOND, None),
            Some(13 * SECOND - 79_840)
        );
    }

    #[test]
    fn with_no_pause_a_tail_of_8_to_12_s_waits() {
        let (mut preview, shown) = recording();
        let mut first = unpaused(11);
        first[0] = word("other", 0, 480);
        step(&mut preview, 11 * SECOND, Some(transcript(&first)));
        step(&mut preview, 11 * SECOND, Some(transcript(&unpaused(11))));
        assert_eq!(shown.lock().unwrap().last().unwrap().0, "");
        assert_eq!(step(&mut preview, 11 * SECOND, None), Some(11 * SECOND));
    }

    #[test]
    fn with_no_pause_a_long_silence_before_the_words_is_dropped() {
        let (mut preview, shown) = recording();
        let late: Vec<Word> = unpaused(3)
            .into_iter()
            .map(|w| word(&w.text, w.t0_ms + 10_000, w.t1_ms + 10_000))
            .collect();
        step(&mut preview, 13 * SECOND, Some(transcript(&late)));
        assert_eq!(shown.lock().unwrap().last().unwrap().0, "");
        // Cut at 5 s (13 s - 8 s): nothing is said before it.
        assert_eq!(step(&mut preview, 13 * SECOND, None), Some(8 * SECOND));
    }

    #[test]
    fn with_no_pause_only_a_first_word_before_the_window_is_settled() {
        let (mut preview, shown) = recording();
        // 13 s tail, window from 5 s: "w0" starts before it, the rest after.
        let words = [
            word("w0", 4000, 4500),
            word("w1", 9000, 9500),
            word("w2", 10_000, 10_500),
        ];
        step(&mut preview, 13 * SECOND, Some(transcript(&words)));
        assert_eq!(shown.lock().unwrap().last(), Some(&pair("w0", "w1 w2")));
        // Cut mid-gap between w0 and w1, at 6750 ms.
        assert_eq!(
            step(&mut preview, 13 * SECOND, None),
            Some(13 * SECOND - 108_000)
        );
    }

    #[test]
    fn without_word_times_a_tail_over_12_s_is_settled_whole() {
        let (mut preview, shown) = recording();
        let decoded = Transcript {
            text: "No word times.".to_string(),
            ..Transcript::default()
        };
        step(&mut preview, 13 * SECOND, Some(decoded));
        assert_eq!(
            shown.lock().unwrap().last(),
            Some(&pair("No word times.", ""))
        );
        assert_eq!(step(&mut preview, 13 * SECOND + SECOND, None), Some(SECOND));
    }

    #[test]
    fn a_chunk_replaces_what_the_preview_settled() {
        let (mut preview, shown) = recording();
        step(&mut preview, 9 * SECOND, Some(transcript(&hello())));
        step(&mut preview, 9 * SECOND, Some(transcript(&hello())));
        assert_eq!(
            shown.lock().unwrap().last().unwrap().0,
            "Hello there. How are you"
        );
        preview.commit("Hello there. How are you?");
        assert_eq!(
            shown.lock().unwrap().last(),
            Some(&pair("Hello there. How are you?", ""))
        );
        // The tail starts at the chunk's cut again.
        assert_eq!(step(&mut preview, 2 * SECOND, None), Some(2 * SECOND));
    }

    /// A tail decode still running when the recording is cancelled must not
    /// show its text in the next recording's overlay.
    #[test]
    fn a_closed_session_shows_nothing() {
        let shown: Shown = Arc::default();
        let open = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let (sink, flag) = (Arc::clone(&shown), Arc::clone(&open));
        let mut preview = ChunkPreview::new(Box::new(move |committed, tentative| {
            sink.lock()
                .unwrap()
                .push((committed.to_string(), tentative.to_string()));
        }))
        .while_open(move || flag.load(std::sync::atomic::Ordering::Relaxed));
        preview.commit("Before.");
        open.store(false, std::sync::atomic::Ordering::Relaxed);
        preview.commit("After.");
        assert_eq!(*shown.lock().unwrap(), vec![pair("Before.", "")]);
    }

    /// A release closes the recording before it is queued: a tick after it
    /// starts no decode, so the release never waits behind one.
    #[test]
    fn a_tick_after_release_decodes_nothing() {
        let open = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let flag = Arc::clone(&open);
        let (preview, _) = recording();
        let mut preview =
            preview.while_open(move || flag.load(std::sync::atomic::Ordering::Relaxed));
        assert_eq!(step(&mut preview, SECOND, None), Some(SECOND));
        open.store(false, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(step(&mut preview, 2 * SECOND, None), None);
    }

    #[test]
    fn assemble_joins_committed_chunks_with_single_spaces() {
        let committed = ["Hello there.".to_string(), " How are".to_string()];
        assert_eq!(
            assemble(&committed, " you"),
            pair("Hello there. How are", "you")
        );
    }

    #[test]
    fn assemble_skips_empty_chunks() {
        let committed = ["One.".to_string(), "  ".to_string(), "Two.".to_string()];
        assert_eq!(assemble(&committed, ""), pair("One. Two.", ""));
    }

    #[test]
    fn each_committed_chunk_is_shown_with_the_ones_before() {
        let (mut preview, shown) = recording();
        preview.commit(" Hello there.");
        preview.commit("How are you?");
        assert_eq!(
            *shown.lock().unwrap(),
            vec![
                pair("Hello there.", ""),
                pair("Hello there. How are you?", "")
            ]
        );
    }

    /// On-device (spec §5.8): WAVs fed at real-time pace in 30 ms frames,
    /// over a channel to a worker loop as the recorder feeds the live worker
    /// (merged by [`coalesce_feeds`], the route closed at release), through
    /// the chunker and [`ChunkPreview::step`] on the real engine, on the
    /// discrete GPU as Auto picks it. Prints every emit, the refresh intervals, and release (the
    /// last frame) to final text. The chunk glue mirrors `ChunkedDecode`,
    /// which needs the app; decodes use default run options. Run `n` starts
    /// with `(n - 1) * 50` ms of silence, so the release lands at a different
    /// point of the preview cycle each run.
    ///
    /// `HANDY_TRANSCRIBE_WORKER_EXE=target/debug/handy HANDY_TEST_MODEL=<gguf>
    ///  [HANDY_TEST_WAV=<wav>[;<wav>...], joined with 0.3 s of silence; default
    ///  en_long] [HANDY_PREVIEW_RUNS=10]
    ///  cargo test --lib live_preview_on_device -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn live_preview_on_device() {
        use crate::audio_toolkit::chunking::{join_transcripts, Chunker};
        use crate::engine_supervisor::{DeviceSelector, EngineSupervisor, LoadSpec};
        use crate::managers::gpu_pick::preferred_gpu_key;
        use std::path::PathBuf;
        use std::sync::mpsc;
        use std::thread;
        use transcribe_cpp::Backend;

        const FRAME: usize = 480;
        fn pct(values: &[f64], p: f64) -> f64 {
            if values.is_empty() {
                return f64::NAN;
            }
            let mut sorted = values.to_vec();
            sorted.sort_by(f64::total_cmp);
            sorted[((sorted.len() - 1) as f64 * p).round() as usize]
        }
        fn millis(d: Duration) -> f64 {
            d.as_secs_f64() * 1000.0
        }

        let wavs = std::env::var("HANDY_TEST_WAV").unwrap_or_else(|_| {
            format!(
                "{}/tests/fixtures/speech/en_long.wav",
                env!("CARGO_MANIFEST_DIR")
            )
        });
        let mut pcm = Vec::new();
        for wav in wavs.split(';') {
            if !pcm.is_empty() {
                pcm.extend(std::iter::repeat_n(0.0, 3 * SECOND / 10));
            }
            pcm.extend(crate::audio_toolkit::read_wav_samples(wav).expect("read wav"));
        }
        let runs: usize = std::env::var("HANDY_PREVIEW_RUNS")
            .ok()
            .and_then(|runs| runs.parse().ok())
            .unwrap_or(10);

        let engine = EngineSupervisor::new(true);
        let key = preferred_gpu_key(&engine.devices().expect("devices")).expect("a discrete GPU");
        let model = std::env::var_os("HANDY_TEST_MODEL").expect("set HANDY_TEST_MODEL");
        let info = engine
            .load(LoadSpec {
                path: PathBuf::from(model),
                backend: Backend::Auto,
                device: DeviceSelector::Key(key),
            })
            .expect("load");
        // The app warms the model up once after it loads.
        engine
            .transcribe(pcm[..SECOND].to_vec(), RunOptions::default())
            .expect("warm-up");
        println!(
            "{wavs} ({:.2} s) on {} [{}], {runs} runs",
            pcm.len() as f64 / SECOND as f64,
            info.device,
            info.backend,
        );

        let (mut refresh, mut releases, mut waits, mut finals) = (vec![], vec![], vec![], vec![]);
        let (mut tail_ms, mut longest_tails) = (vec![], vec![]);
        for run in 1..=runs {
            let shown: Arc<Mutex<Vec<(Instant, String, String)>>> = Arc::default();
            let sink = Arc::clone(&shown);
            // The stream route: a release closes it before queueing the
            // finalize, as `finalize_live` does.
            let route = Arc::new(std::sync::atomic::AtomicBool::new(true));
            let open = Arc::clone(&route);
            let preview = ChunkPreview::new(Box::new(move |committed, tentative| {
                let emit = (Instant::now(), committed.to_string(), tentative.to_string());
                sink.lock().unwrap().push(emit);
            }));
            let mut preview =
                preview.while_open(move || open.load(std::sync::atomic::Ordering::Acquire));
            let mut chunker = Chunker::new(Box::new(|| anyhow::bail!("no VAD in this test")));
            let mark = engine.cancel_mark();
            let decode = |pcm: Vec<f32>| engine.transcribe_since(mark, pcm, RunOptions::default());
            let mut texts: Vec<String> = Vec::new();

            let (tx, rx) = mpsc::channel();
            let mut frames = vec![0.0; (run - 1) * 800];
            frames.extend_from_slice(&pcm);
            let released: Arc<Mutex<Option<Instant>>> = Arc::default();
            let release = Arc::clone(&released);
            let start = Instant::now();
            let feeder = thread::spawn(move || {
                for (i, frame) in frames.chunks(FRAME).enumerate() {
                    // A frame arrives once it has been recorded.
                    let at = start + Duration::from_secs_f64(((i + 1) * FRAME) as f64 / 16_000.0);
                    thread::sleep(at.saturating_duration_since(Instant::now()));
                    tx.send(StreamCmd::Feed(frame.to_vec())).unwrap();
                }
                *release.lock().unwrap() = Some(Instant::now());
                route.store(false, std::sync::atomic::Ordering::Release);
                let (reply, _) = mpsc::channel();
                tx.send(StreamCmd::Finalize { reply, samples: 0 }).unwrap();
            });

            let mut tails: Vec<(f64, Duration, usize)> = vec![];
            let mut ended = None;
            for cmd in coalesce_feeds(&rx) {
                match cmd {
                    StreamCmd::Feed(frame) => {
                        for chunk in chunker.push(frame) {
                            let text = decode(chunk).expect("chunk").text;
                            preview.commit(&text);
                            texts.push(text);
                        }
                        preview.step(Instant::now(), chunker.pending(), |tail, _| {
                            let (secs, began) = (tail.len() as f64 / 16_000.0, Instant::now());
                            let decoded = decode(tail).ok();
                            let words = decoded.as_ref().map_or(0, |t| t.words.len());
                            tails.push((secs, began.elapsed(), words));
                            decoded
                        });
                    }
                    StreamCmd::Finalize { .. } => {
                        let picked_up = Instant::now();
                        for chunk in chunker.finish() {
                            let text = decode(chunk).expect("final chunk").text;
                            preview.commit(&text);
                            texts.push(text);
                        }
                        ended = Some((picked_up, Instant::now(), join_transcripts(&texts)));
                        break;
                    }
                    StreamCmd::Cancel => unreachable!(),
                }
            }
            feeder.join().unwrap();
            let (picked_up, done, text) = ended.expect("finalized");
            let released = released.lock().unwrap().expect("released");

            let shown = shown.lock().unwrap();
            let live: Vec<_> = shown.iter().filter(|(at, ..)| *at <= released).collect();
            for (at, committed, tentative) in shown.iter() {
                let tail: Vec<char> = tentative.chars().rev().take(48).collect();
                let tail: String = tail.into_iter().rev().collect();
                println!(
                    "run {run} emit +{:.3}s committed={}ch tentative={}ch ..{:?}",
                    (*at - start).as_secs_f64(),
                    committed.len(),
                    tentative.len(),
                    tail
                );
            }
            let intervals: Vec<f64> = live.windows(2).map(|w| millis(w[1].0 - w[0].0)).collect();
            let run_tail_ms: Vec<f64> = tails.iter().map(|(_, d, _)| millis(*d)).collect();
            let longest = tails.iter().map(|(secs, ..)| *secs).fold(0.0, f64::max);
            let wordless = tails.iter().filter(|(.., words)| *words == 0).count();
            let (wait, last, total) = (
                millis(picked_up - released),
                millis(done - picked_up),
                millis(done - released),
            );
            println!(
                "run {run}: {} emits while recording, first at +{:.0} ms; refresh p50 {:.0} max {:.0} ms; \
                 {} tail decodes ({} without word times), p50 {:.0} max {:.0} ms, longest tail {:.1} s; \
                 settled {}ch by release; release: waited {:.0} ms for a tail, final decode {:.0} ms, \
                 release->final {:.0} ms",
                live.len(),
                live.first().map_or(f64::NAN, |(at, ..)| millis(*at - start)),
                pct(&intervals, 0.5),
                pct(&intervals, 1.0),
                tails.len(),
                wordless,
                pct(&run_tail_ms, 0.5),
                pct(&run_tail_ms, 1.0),
                longest,
                live.last().map_or(0, |(_, committed, _)| committed.len()),
                wait,
                last,
                total
            );
            if run == 1 {
                println!("final text: {text}");
            }
            assert!(!text.trim().is_empty(), "no final text");
            refresh.extend(intervals);
            tail_ms.extend(run_tail_ms);
            longest_tails.push(longest);
            waits.push(wait);
            finals.push(last);
            releases.push(total);
        }
        println!(
            "summary over {runs} runs: refresh p50 {:.0} p90 {:.0} max {:.0} ms ({} intervals); \
             tail decode p50 {:.0} max {:.0} ms; longest tail max {:.1} s; \
             release wait p50 {:.0} max {:.0} ms; final decode p50 {:.0} max {:.0} ms; \
             release->final p50 {:.0} max {:.0} ms",
            pct(&refresh, 0.5),
            pct(&refresh, 0.9),
            pct(&refresh, 1.0),
            refresh.len(),
            pct(&tail_ms, 0.5),
            pct(&tail_ms, 1.0),
            pct(&longest_tails, 1.0),
            pct(&waits, 0.5),
            pct(&waits, 1.0),
            pct(&finals, 0.5),
            pct(&finals, 1.0),
            pct(&releases, 0.5),
            pct(&releases, 1.0)
        );
    }

    /// Issue #6, on device: every clip of `LOCAL_VOICE_VOCAB_HALF` (default dev) through
    /// [`ChunkPreview::step`] fed in 30 ms frames, time advancing with the audio and each decode
    /// counted as 100 ms, so a tail is decoded every 500 ms of audio as in the app. The decodes run on the real
    /// model with the boost at 100 terms, as the app's preview does. Each frame is shown as
    /// decoded and through `vocabulary::preview::PreviewCorrector` with the clip's list, and
    /// both are scored: revisions of solid text (a frame whose solid words don't begin with the
    /// last frame's while the decoded solid text only grew), terms that vanish from one frame to
    /// the next, and the said terms the last frame spells right. Env as the vocabulary bench
    /// (`LOCAL_VOICE_MODEL`, `LOCAL_VOICE_VOCAB_DIR`).
    #[test]
    #[ignore]
    fn preview_correction_on_device() {
        use crate::vocabulary::bench::{
            clip_lists, count_term, half_filter, in_half, load_model, manifest, read_wav,
            vocab_dir, GATE_SIZE,
        };
        use crate::vocabulary::preview::PreviewCorrector;

        const FRAME: usize = 480;
        fn words(text: &str) -> Vec<&str> {
            text.split_whitespace().collect()
        }
        fn grew(before: &str, after: &str) -> bool {
            words(after).starts_with(&words(before))
        }
        #[derive(Default)]
        struct Tally {
            frames: usize,
            revisions: usize,
            vanished: usize,
            said: usize,
            spelled: usize,
            unsaid_shown: usize,
            unsaid_frames: usize,
        }
        fn tally(t: &mut Tally, frames: &[(String, String)], said: &[String], list: &[String]) {
            t.frames += frames.len();
            for pair in frames.windows(2) {
                t.revisions += usize::from(!grew(&pair[0].0, &pair[1].0));
            }
            let shown = |f: &(String, String)| format!("{} {}", f.0, f.1);
            for pair in frames.windows(2) {
                let (a, b) = (shown(&pair[0]), shown(&pair[1]));
                t.vanished += list
                    .iter()
                    .filter(|term| count_term(&a, term) > count_term(&b, term))
                    .count();
            }
            let unsaid = |text: &str| {
                list.iter()
                    .any(|term| !said.contains(term) && count_term(text, term) > 0)
            };
            t.unsaid_frames += frames.iter().filter(|f| unsaid(&shown(f))).count();
            let last = frames.last().map(shown).unwrap_or_default();
            t.said += said.len();
            t.spelled += said
                .iter()
                .filter(|term| count_term(&last, term) > 0)
                .count();
            t.unsaid_shown += list
                .iter()
                .filter(|term| !said.contains(term) && count_term(&last, term) > 0)
                .count();
        }

        let half = half_filter("dev");
        let manifest = manifest();
        let lists = clip_lists(&manifest);
        // The decoded frames are kept per half, so scoring can change without decoding again.
        let cache = vocab_dir().join(format!("preview-frames-{half}.json"));
        let mut cached: std::collections::BTreeMap<String, Vec<(String, String)>> =
            std::fs::read_to_string(&cache)
                .ok()
                .and_then(|raw| serde_json::from_str(&raw).ok())
                .unwrap_or_default();
        let mut session = None;
        let (mut raw, mut fixed) = (Tally::default(), Tally::default());
        let mut correct_ms: Vec<f64> = Vec::new();
        // Each clip's first frame builds its corrector, as a recording's first preview does.
        let mut first_ms: Vec<f64> = Vec::new();
        let mut notes = Vec::new();
        let clips: Vec<_> = manifest
            .clips
            .iter()
            .filter(|c| in_half(&c.half, &half))
            .collect();
        for clip in &clips {
            let list = lists[&clip.id][&GATE_SIZE].clone();
            let options = RunOptions {
                vocabulary: crate::vocabulary::active::boost_terms(list.clone()),
                ..Default::default()
            };
            let frames = cached
                .entry(clip.id.clone())
                .or_insert_with(|| {
                    let (_, session) = session.get_or_insert_with(|| {
                        let model = load_model();
                        let mut session = model.session().expect("a session");
                        session
                            .run(&vec![0.0; 16_000], &RunOptions::default())
                            .expect("warm-up");
                        (model, session)
                    });
                    let pcm = read_wav(&vocab_dir().join("clips").join(format!("{}.wav", clip.id)));
                    let shown: Shown = Arc::default();
                    let sink = Arc::clone(&shown);
                    let mut preview = ChunkPreview::new(Box::new(move |c, t| {
                        sink.lock().unwrap().push((c.to_string(), t.to_string()));
                    }));
                    let start = Instant::now();
                    let mut fed = 0;
                    while fed < pcm.len() {
                        fed = (fed + FRAME).min(pcm.len());
                        let now = start + Duration::from_secs_f64(fed as f64 / 16_000.0);
                        let before = shown.lock().unwrap().len();
                        preview.step(now, &pcm[..fed], |tail, _| {
                            session.run(&tail, &options).ok()
                        });
                        // The app's rhythm on audio time: a decode takes 100 ms (the measured
                        // p50 is 87 to 126 ms), then the interval runs.
                        if shown.lock().unwrap().len() > before {
                            preview.clock.last = Some(now + Duration::from_millis(100));
                        }
                    }
                    let frames = shown.lock().unwrap().clone();
                    frames
                })
                .clone();
            let terms = list.clone();
            let mut corrector = PreviewCorrector::new(move || terms);
            let corrected: Vec<(String, String)> = frames
                .iter()
                .enumerate()
                .map(|(i, (c, t))| {
                    let timed = Instant::now();
                    let out = corrector.apply(c, t);
                    let ms = timed.elapsed().as_secs_f64() * 1000.0;
                    if i == 0 {
                        first_ms.push(ms);
                    } else {
                        correct_ms.push(ms);
                    }
                    out
                })
                .collect();
            if let Some(last) = corrected.last() {
                let text = format!("{} {}", last.0, last.1);
                for term in list.iter().filter(|t| !clip.terms.contains(t)) {
                    if count_term(&text, term) > 0 {
                        notes.push(format!(
                            "{}: {term:?} unsaid at the end\n    {text:?}",
                            clip.id
                        ));
                    }
                }
            }
            tally(&mut raw, &frames, &clip.terms, &list);
            tally(&mut fixed, &corrected, &clip.terms, &list);
            let shown = |f: &(String, String)| format!("{} | {}", f.0, f.1);
            for (i, pair) in corrected.windows(2).enumerate() {
                if grew(&frames[i].0, &frames[i + 1].0) && !grew(&pair[0].0, &pair[1].0) {
                    notes.push(format!(
                        "{}: correction revised solid text\n    {:?}\n    {:?}",
                        clip.id, pair[0].0, pair[1].0
                    ));
                }
                let (raw_a, raw_b) = (shown(&frames[i]), shown(&frames[i + 1]));
                let (a, b) = (shown(&pair[0]), shown(&pair[1]));
                for term in &list {
                    let gone = count_term(&a, term) > count_term(&b, term);
                    let raw_gone = count_term(&raw_a, term) > count_term(&raw_b, term);
                    if gone && !raw_gone {
                        notes.push(format!(
                            "{}: {term:?} vanished after correction\n    {a:?} => {b:?}\n    decoded {raw_a:?} => {raw_b:?}",
                            clip.id
                        ));
                    }
                }
            }
        }
        if session.is_some() {
            std::fs::write(&cache, serde_json::to_string(&cached).unwrap())
                .expect("the frames cache writes");
        }
        for note in &notes {
            println!("{note}");
        }
        correct_ms.sort_by(f64::total_cmp);
        println!(
            "\nPreview, half {half}, {} clips, boost at {GATE_SIZE} terms:",
            clips.len()
        );
        println!(
            "{:<10} {:>7} {:>16} {:>15} {:>22} {:>20} {:>22}",
            "preview",
            "frames",
            "solid revisions",
            "terms vanished",
            "said terms at the end",
            "unsaid terms at end",
            "frames with an unsaid"
        );
        for (name, t) in [("decoded", &raw), ("corrected", &fixed)] {
            println!(
                "{name:<10} {:>7} {:>16} {:>15} {:>22} {:>20} {:>22}",
                t.frames,
                t.revisions,
                t.vanished,
                format!("{}/{}", t.spelled, t.said),
                t.unsaid_shown,
                t.unsaid_frames
            );
        }
        // The very first also parses the word lists; the app parses them at startup.
        let first_ms = &mut first_ms[1..];
        first_ms.sort_by(f64::total_cmp);
        println!(
            "first frame of a recording (builds the corrector): p50 {:.2} ms, max {:.2} ms",
            first_ms[first_ms.len() / 2],
            first_ms[first_ms.len() - 1]
        );
        println!(
            "later frames: p50 {:.3} ms, p95 {:.3} ms, max {:.3} ms",
            correct_ms[correct_ms.len() / 2],
            correct_ms[correct_ms.len() * 95 / 100],
            correct_ms[correct_ms.len() - 1]
        );
    }
}
