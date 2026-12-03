//! Local Voice: live preview for a chunked decode (spec §5.3). A model that
//! doesn't stream (Parakeet v3) shows each chunk's text once it is decoded,
//! and, [`PREVIEW_INTERVAL`] after each decode, the audio after the last cut
//! decoded again as tentative text. The final text never uses the preview.

use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use log::debug;
use transcribe_cpp::RunOptions;

use super::chunked::ChunkSetup;
use super::{StreamCmd, TranscriptionManager};
use crate::engine_supervisor::CancelMark;

/// How long after a tail decode finishes the next one starts. A refresh
/// takes this plus the decode (about 100 to 200 ms for a tail of 8 s or
/// less), so it stays near the spec's "at least every ~600 ms" (§5.8).
pub(super) const PREVIEW_INTERVAL: Duration = Duration::from_millis(400);

/// A shorter tail isn't worth a decode.
const MIN_TAIL_SAMPLES: usize = 16_000 / 2;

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
pub(super) struct ChunkPreview {
    /// Each decoded chunk's text, in order.
    committed: Vec<String>,
    sink: PreviewSink,
    clock: PreviewClock,
    /// What tail decodes run with before the first chunk resolves the
    /// decode's own setup.
    run_options: Option<RunOptions>,
}

impl ChunkPreview {
    pub(super) fn new(sink: PreviewSink) -> Self {
        Self {
            committed: Vec::new(),
            sink,
            clock: PreviewClock::new(PREVIEW_INTERVAL),
            run_options: None,
        }
    }

    /// A chunk was decoded: its text is settled. Shows it with nothing
    /// tentative, since the audio after its cut is not decoded yet.
    pub(super) fn commit(&mut self, text: &str) {
        self.committed.push(text.to_string());
        let (committed, _) = assemble(&self.committed, "");
        (self.sink)(&committed, "");
    }

    /// Decodes `tail`, the audio after the last cut, as tentative text when
    /// it is due, with the decode's `setup` once resolved. It runs on the
    /// recording's thread, so a key release waits for it to finish: it is
    /// never cancelled (that kills the worker), and the final text doesn't
    /// use it.
    pub(super) fn tick(
        &mut self,
        tm: &TranscriptionManager,
        mark: CancelMark,
        setup: &ChunkSetup,
        model_id: &str,
        tail: &[f32],
    ) {
        if !self.tail_due(Instant::now(), tail.len()) {
            return;
        }
        let run_options = match setup {
            ChunkSetup::Ready(setup) => setup.run_options.clone(),
            // The first chunk picks the final text's language; until then
            // the preview picks its own.
            ChunkSetup::Pending(pending) => self.run_options(|| {
                tm.setup_for(&pending.info, &pending.settings, &pending.plan, tail)
                    .run_options
            }),
        };
        let decoded = tm.run_batch(mark, tail.to_vec(), &run_options, model_id);
        if let Err(e) = &decoded {
            debug!("Preview tail decode stopped: {}", e);
        }
        self.show_tail(decoded.ok().map(|t| t.text).as_deref());
    }

    /// Whether to decode the `tail_samples` after the last cut now. `true`
    /// must be followed by [`show_tail`](Self::show_tail).
    pub(super) fn tail_due(&mut self, now: Instant, tail_samples: usize) -> bool {
        tail_samples >= MIN_TAIL_SAMPLES && self.clock.due(now)
    }

    /// Shows the tail's decoded text as tentative; `None` if its decode
    /// failed.
    pub(super) fn show_tail(&mut self, text: Option<&str>) {
        self.clock.done();
        if let Some(text) = text {
            let (committed, tentative) = assemble(&self.committed, text);
            (self.sink)(&committed, &tentative);
        }
    }

    /// The run options tail decodes use until the decode's own setup is
    /// resolved: `resolve`d once, so the language is picked once.
    pub(super) fn run_options(&mut self, resolve: impl FnOnce() -> RunOptions) -> RunOptions {
        self.run_options.get_or_insert_with(resolve).clone()
    }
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
    use std::sync::{Arc, Mutex};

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

    #[test]
    fn a_tail_under_half_a_second_is_not_decoded() {
        let (mut preview, _) = recording();
        let t0 = Instant::now();
        assert!(!preview.tail_due(t0, MIN_TAIL_SAMPLES - 1));
        assert!(preview.tail_due(t0, MIN_TAIL_SAMPLES));
    }

    #[test]
    fn a_tail_is_shown_as_tentative_after_the_committed_text() {
        let (mut preview, shown) = recording();
        preview.commit("Hello there.");
        assert!(preview.tail_due(Instant::now(), MIN_TAIL_SAMPLES));
        preview.show_tail(Some(" How are "));
        assert_eq!(
            shown.lock().unwrap().last(),
            Some(&pair("Hello there.", "How are"))
        );
    }

    #[test]
    fn a_failed_tail_shows_nothing_and_frees_the_clock() {
        let (mut preview, shown) = recording();
        let t0 = Instant::now();
        assert!(preview.tail_due(t0, MIN_TAIL_SAMPLES));
        preview.show_tail(None);
        assert!(shown.lock().unwrap().is_empty());
        let after = Instant::now();
        assert!(preview.tail_due(after + PREVIEW_INTERVAL, MIN_TAIL_SAMPLES));
    }

    #[test]
    fn tail_run_options_are_resolved_once() {
        let (mut preview, _) = recording();
        let mut resolved = 0;
        for _ in 0..3 {
            preview.run_options(|| {
                resolved += 1;
                RunOptions::default()
            });
        }
        assert_eq!(resolved, 1);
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

    /// On-device (spec §5.8): a WAV fed at real-time pace in 30 ms frames,
    /// over a channel to a worker thread as the recorder feeds the live
    /// worker, through the chunker and this preview on the real engine, on
    /// the discrete GPU as Auto picks it. Prints every emit, the refresh
    /// intervals, and release (the last frame) to final text. Mirrors
    /// `ChunkedDecode::push`/`finish` and [`ChunkPreview::tick`], which need
    /// the app; tail decodes use default run options. Run `n` starts with
    /// `(n - 1) * 50` ms of silence, so the release lands at a different point
    /// of the preview cycle each run.
    ///
    /// `HANDY_TRANSCRIBE_WORKER_EXE=target/debug/handy HANDY_TEST_MODEL=<gguf>
    ///  [HANDY_TEST_WAV=<wav>, default en_long] [HANDY_PREVIEW_RUNS=10]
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

        enum Cmd {
            Feed(Vec<f32>),
            Release(Instant),
        }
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

        let path = |name: &str| std::env::var_os(name).map(PathBuf::from);
        let wav = path("HANDY_TEST_WAV").unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/speech/en_long.wav")
        });
        let runs: usize = std::env::var("HANDY_PREVIEW_RUNS")
            .ok()
            .and_then(|runs| runs.parse().ok())
            .unwrap_or(10);
        let pcm = crate::audio_toolkit::read_wav_samples(&wav).expect("read wav");

        let engine = EngineSupervisor::new(true);
        let key = preferred_gpu_key(&engine.devices().expect("devices")).expect("a discrete GPU");
        let info = engine
            .load(LoadSpec {
                path: path("HANDY_TEST_MODEL").expect("set HANDY_TEST_MODEL"),
                backend: Backend::Auto,
                device: DeviceSelector::Key(key),
            })
            .expect("load");
        // The app warms the model up once after it loads.
        engine
            .transcribe(pcm[..16_000].to_vec(), RunOptions::default())
            .expect("warm-up");
        println!(
            "{} ({:.2} s) on {} [{}], {} runs",
            wav.display(),
            pcm.len() as f64 / 16_000.0,
            info.device,
            info.backend,
            runs
        );

        let (mut refresh, mut releases, mut waits, mut finals) = (vec![], vec![], vec![], vec![]);
        let mut tail_ms = vec![];
        for run in 1..=runs {
            let shown: Arc<Mutex<Vec<(Instant, String, String)>>> = Arc::default();
            let sink = Arc::clone(&shown);
            let mut preview = ChunkPreview::new(Box::new(move |committed, tentative| {
                let emit = (Instant::now(), committed.to_string(), tentative.to_string());
                sink.lock().unwrap().push(emit);
            }));
            let mut chunker = Chunker::new(Box::new(|| anyhow::bail!("no VAD in this test")));
            let mark = engine.cancel_mark();
            let mut texts: Vec<String> = Vec::new();
            let decode = |pcm: Vec<f32>| {
                engine
                    .transcribe_since(mark, pcm, RunOptions::default())
                    .map(|t| t.text)
            };

            let (tx, rx) = mpsc::channel();
            let mut frames = vec![0.0; (run - 1) * 800];
            frames.extend_from_slice(&pcm);
            let start = Instant::now();
            let feeder = thread::spawn(move || {
                for (i, frame) in frames.chunks(FRAME).enumerate() {
                    // A frame arrives once it has been recorded.
                    let at = start + Duration::from_secs_f64(((i + 1) * FRAME) as f64 / 16_000.0);
                    thread::sleep(at.saturating_duration_since(Instant::now()));
                    tx.send(Cmd::Feed(frame.to_vec())).unwrap();
                }
                tx.send(Cmd::Release(Instant::now())).unwrap();
            });

            let mut tails = vec![];
            let (released, picked_up, done, text) = loop {
                match rx.recv().expect("feeder ended") {
                    Cmd::Feed(frame) => {
                        for chunk in chunker.push(frame) {
                            let text = decode(chunk).expect("chunk");
                            preview.commit(&text);
                            texts.push(text);
                        }
                        let tail = chunker.pending();
                        if preview.tail_due(Instant::now(), tail.len()) {
                            let began = Instant::now();
                            let decoded = decode(tail.to_vec());
                            tails.push((tail.len() as f64 / 16_000.0, began.elapsed()));
                            preview.show_tail(decoded.ok().as_deref());
                        }
                    }
                    Cmd::Release(released) => {
                        let picked_up = Instant::now();
                        for chunk in chunker.finish() {
                            let text = decode(chunk).expect("final chunk");
                            preview.commit(&text);
                            texts.push(text);
                        }
                        break (
                            released,
                            picked_up,
                            Instant::now(),
                            join_transcripts(&texts),
                        );
                    }
                }
            };
            feeder.join().unwrap();

            let shown = shown.lock().unwrap();
            let live: Vec<_> = shown.iter().filter(|(at, ..)| *at <= released).collect();
            for (at, committed, tentative) in shown.iter() {
                let tail: String = tentative
                    .chars()
                    .rev()
                    .take(48)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                println!(
                    "run {run} emit +{:.3}s committed={}ch tentative={}ch ..{:?}",
                    (*at - start).as_secs_f64(),
                    committed.len(),
                    tentative.len(),
                    tail
                );
            }
            let intervals: Vec<f64> = live.windows(2).map(|w| millis(w[1].0 - w[0].0)).collect();
            let run_tail_ms: Vec<f64> = tails.iter().map(|(_, d)| millis(*d)).collect();
            let (wait, last, total) = (
                millis(picked_up - released),
                millis(done - picked_up),
                millis(done - released),
            );
            println!(
                "run {run}: {} emits while recording, first at +{:.0} ms; refresh p50 {:.0} max {:.0} ms; \
                 tail decode p50 {:.0} max {:.0} ms (longest tail {:.1} s); release: waited {:.0} ms for a tail, \
                 final decode {:.0} ms, release->final {:.0} ms",
                live.len(),
                live.first().map_or(f64::NAN, |(at, ..)| millis(*at - start)),
                pct(&intervals, 0.5),
                pct(&intervals, 1.0),
                pct(&run_tail_ms, 0.5),
                pct(&run_tail_ms, 1.0),
                tails.iter().map(|(secs, _)| *secs).fold(0.0, f64::max),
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
            waits.push(wait);
            finals.push(last);
            releases.push(total);
        }
        println!(
            "summary over {runs} runs: refresh p50 {:.0} p90 {:.0} max {:.0} ms ({} intervals); \
             tail decode p50 {:.0} max {:.0} ms; release wait p50 {:.0} max {:.0} ms; \
             final decode p50 {:.0} max {:.0} ms; release->final p50 {:.0} max {:.0} ms",
            pct(&refresh, 0.5),
            pct(&refresh, 0.9),
            pct(&refresh, 1.0),
            refresh.len(),
            pct(&tail_ms, 0.5),
            pct(&tail_ms, 1.0),
            pct(&waits, 0.5),
            pct(&waits, 1.0),
            pct(&finals, 0.5),
            pct(&finals, 1.0),
            pct(&releases, 0.5),
            pct(&releases, 1.0)
        );
    }
}
