//! Streaming playback for read aloud: speaks text chunk by chunk as it is
//! synthesized, and stops at once.
//!
//! [`ReadAloud::start`] splits the text ([`split_for_speech`]), picks the
//! voice ([`pick_voice`]) and runs a synth thread that keeps at most
//! [`MAX_AHEAD`] chunks synthesized but not yet heard, appending each to one
//! rodio [`Player`], so the chunks play back to back. Each chunk fades in and
//! out over [`EDGE_FADE`]. [`ReadAloud::stop`] fades out what is playing
//! within [`STOP_FADE`], drops the queued chunks and cancels this read's
//! synthesis in flight without waiting for it.

use super::{pick_voice, split_for_speech, TtsEngine, TtsError, SAMPLE_RATE};
use rodio::{ChannelCount, Player, SampleRate, Source};
use std::fmt;
use std::num::NonZero;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

/// Text to speech, one chunk at a time.
pub trait Synth: Send + Sync {
    /// Mono samples at [`SAMPLE_RATE`] for `text`. May end early, with any
    /// error, once `cancelled` returns `true`; the result is dropped then.
    fn synth(
        &self,
        text: &str,
        voice: &str,
        speed: f32,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<f32>, TtsError>;
}

impl Synth for TtsEngine {
    fn synth(
        &self,
        text: &str,
        voice: &str,
        speed: f32,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Vec<f32>, TtsError> {
        self.synthesize_cancellable(text, voice, speed, cancelled)
    }
}

/// Why a read ended before every chunk played (see [`ReadAloud::wait`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    /// A synthesis failed; the chunks before it played.
    Synthesis(TtsError),
    /// The output took nothing for the chunk's length plus [`STALL_GRACE`].
    OutputStopped,
    /// The read's threads could not be started.
    Start(String),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Synthesis(e) => e.fmt(f),
            Self::OutputStopped => write!(f, "audio output stopped"),
            Self::Start(e) => write!(f, "could not start reading aloud: {e}"),
        }
    }
}

/// Chunks synthesized but not yet played, at most. The first chunk is
/// short (about 5 words, 250 ms on the GPU), so audio starts quickly, and
/// each later one is synthesized while the one before it plays.
pub const MAX_AHEAD: usize = 2;
/// Fade in and out at each chunk's edges, so chunk boundaries don't click.
pub const EDGE_FADE: Duration = Duration::from_millis(30);
/// Fade out on [`ReadAloud::stop`], short enough to sound instant but
/// without a click.
pub const STOP_FADE: Duration = Duration::from_millis(10);
/// The output counts as stalled once nothing has played for this long
/// beyond the length of the chunk it should be playing.
pub const STALL_GRACE: Duration = Duration::from_secs(2);
/// How often the watchdog checks that the output is playing.
const WATCH_EVERY: Duration = Duration::from_millis(100);

fn samples_in(duration: Duration) -> usize {
    (u128::from(SAMPLE_RATE) * duration.as_millis() / 1000) as usize
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// One text being read aloud. Dropping it stops it.
pub struct ReadAloud {
    shared: Arc<Shared>,
}

struct Shared {
    sink: Player,
    synth: Arc<dyn Synth>,
    /// Set once by [`ReadAloud::stop`]. Each chunk checks it at every
    /// sample, so one appended just as the stop came never sounds, and the
    /// synthesis in flight polls it once the worker has it (a call still
    /// queued behind another read's checks it when its turn comes).
    stopped: Arc<AtomicBool>,
    progress: Arc<Progress>,
}

#[derive(Default)]
struct Progress {
    state: Mutex<State>,
    changed: Condvar,
    /// Samples the output has taken from the chunks, for the watchdog.
    pulled: AtomicU64,
    /// When the output took the first sample of the first chunk.
    first_audio: OnceLock<Instant>,
}

#[derive(Default)]
struct State {
    appended: usize,
    played: usize,
    /// Samples in each appended chunk.
    lengths: Vec<usize>,
    synth_done: bool,
    error: Option<ReadError>,
}

impl Progress {
    fn update(&self, change: impl FnOnce(&mut State)) {
        change(&mut lock(&self.state));
        self.changed.notify_all();
    }
}

impl ReadAloud {
    /// Starts reading `text` aloud at `speed` (1.0 is normal) through
    /// `sink`, which must play somewhere: a [`Player`] from
    /// `audio_feedback::open_output_sink`, whose stream the caller keeps
    /// alive until the read ends. Returns at once.
    pub fn start(synth: Arc<dyn Synth>, sink: Player, text: String, speed: f32) -> Self {
        Self::spawn(synth, sink, text, speed, STALL_GRACE)
    }

    fn spawn(
        synth: Arc<dyn Synth>,
        sink: Player,
        text: String,
        speed: f32,
        stall_grace: Duration,
    ) -> Self {
        let shared = Arc::new(Shared {
            sink,
            synth,
            stopped: Arc::new(AtomicBool::new(false)),
            progress: Arc::new(Progress::default()),
        });
        let worker = Arc::clone(&shared);
        let watchdog = Arc::clone(&shared);
        let spawned = thread::Builder::new()
            .name("read-aloud".into())
            .spawn(move || worker.run(&text, speed))
            .and_then(|_| {
                thread::Builder::new()
                    .name("read-aloud-watch".into())
                    .spawn(move || watchdog.watch(stall_grace))
            });
        if let Err(e) = spawned {
            shared.halt(Some(ReadError::Start(e.to_string())));
        }
        Self { shared }
    }

    /// Silences the audio within [`STOP_FADE`] and cancels the synthesis;
    /// returns at once, without waiting for a synthesis in flight.
    pub fn stop(&self) {
        self.shared.halt(None);
    }

    /// When the output took the first sample: the start of the audio, give
    /// or take the device's buffer. `None` until then.
    pub fn first_audio(&self) -> Option<Instant> {
        self.shared.progress.first_audio.get().copied()
    }

    /// Whether it is still speaking or about to: false once stopped or once
    /// every chunk has played.
    pub fn is_playing(&self) -> bool {
        !self.shared.stopped.load(Ordering::SeqCst) && !lock(&self.shared.progress.state).ended()
    }

    /// Blocks until the read ends: every chunk played, a stop, a failed
    /// synthesis (after the chunks before it played), or an output that
    /// stopped playing (nothing for a chunk's length plus [`STALL_GRACE`]).
    /// Returns those failures, for the caller to report. A stopped read
    /// ended well.
    pub fn wait(&self) -> Result<(), ReadError> {
        let progress = &self.shared.progress;
        let mut state = lock(&progress.state);
        while !self.shared.stopped.load(Ordering::SeqCst) && !state.ended() {
            state = progress
                .changed
                .wait(state)
                .unwrap_or_else(|e| e.into_inner());
        }
        state.error.clone().map_or(Ok(()), Err)
    }
}

impl Drop for ReadAloud {
    fn drop(&mut self) {
        self.stop();
    }
}

impl State {
    /// Every chunk synthesized and played (or synthesis failed and the
    /// chunks before it played).
    fn ended(&self) -> bool {
        self.synth_done && self.played >= self.appended
    }
}

/// Marks the synthesis done when the synth thread ends, even by a panic.
struct SynthDone<'a>(&'a Progress);

impl Drop for SynthDone<'_> {
    fn drop(&mut self) {
        self.0.update(|state| state.synth_done = true);
    }
}

impl Shared {
    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// Stops the read, keeping the first `error`. An error that comes after
    /// the read was stopped is not the read's: a stop ends it well. Checked
    /// under the lock that `halt` itself holds, so a stop and an error can't
    /// interleave. Wakes the synth thread if it waits for room, and `wait`.
    fn halt(&self, error: Option<ReadError>) {
        self.progress.update(|state| {
            if !self.stopped() {
                if let Some(error) = error {
                    state.error.get_or_insert(error);
                }
            }
            self.stopped.store(true, Ordering::SeqCst);
        });
    }

    /// The watchdog thread: ends the read with an error if the output takes
    /// no samples for the length of the chunk due plus `stall_grace` (a
    /// device that went away without an error, say), so it cannot hang.
    fn watch(&self, stall_grace: Duration) {
        let mut last_pulled = self.progress.pulled.load(Ordering::Relaxed);
        let mut since = Instant::now();
        loop {
            thread::sleep(WATCH_EVERY);
            if self.stopped() {
                return;
            }
            let (ended, due) = {
                let state = lock(&self.progress.state);
                let due = (state.played < state.appended).then(|| state.lengths[state.played]);
                (state.ended(), due)
            };
            if ended {
                return;
            }
            let pulled = self.progress.pulled.load(Ordering::Relaxed);
            let Some(due) = due.filter(|_| pulled == last_pulled) else {
                last_pulled = pulled;
                since = Instant::now();
                continue;
            };
            let limit = Duration::from_secs_f64(due as f64 / f64::from(SAMPLE_RATE)) + stall_grace;
            if since.elapsed() >= limit {
                log::error!(
                    "Read aloud stopped: the audio output played nothing for {:?}",
                    since.elapsed()
                );
                self.halt(Some(ReadError::OutputStopped));
                return;
            }
        }
    }

    /// The synth thread.
    fn run(&self, text: &str, speed: f32) {
        let _done = SynthDone(&self.progress);
        let chunks = split_for_speech(text);
        let voice = pick_voice(text);
        for (index, chunk) in chunks.iter().enumerate() {
            if !self.wait_for_room() {
                return;
            }
            let started = Instant::now();
            let result = self.synth.synth(chunk, voice, speed, &|| self.stopped());
            if index == 0 {
                log::debug!(
                    "[read-aloud] first chunk: {} words synthesized in {} ms",
                    chunk.split_whitespace().count(),
                    started.elapsed().as_millis()
                );
            }
            if self.stopped() {
                return;
            }
            match result {
                Ok(mut samples) if !samples.is_empty() => {
                    fade_edges(&mut samples);
                    self.progress.update(|state| {
                        state.appended += 1;
                        state.lengths.push(samples.len());
                    });
                    let stopped = Arc::clone(&self.stopped);
                    let progress = Arc::clone(&self.progress);
                    self.sink.append(Chunk::new(samples, stopped, progress));
                }
                Ok(_) => {}
                Err(e) => {
                    log::error!("Read aloud stopped: {e}");
                    // Not if a stop came after the check above.
                    self.progress.update(|state| {
                        if !self.stopped() {
                            state.error = Some(ReadError::Synthesis(e));
                        }
                    });
                    return;
                }
            }
        }
    }

    /// Waits until fewer than [`MAX_AHEAD`] chunks are waiting to be heard.
    /// False once stopped.
    fn wait_for_room(&self) -> bool {
        let mut state = lock(&self.progress.state);
        while !self.stopped() && state.appended - state.played >= MAX_AHEAD {
            state = self
                .progress
                .changed
                .wait(state)
                .unwrap_or_else(|e| e.into_inner());
        }
        !self.stopped()
    }
}

/// Fades the first and last [`EDGE_FADE`] of `samples` in and out, from
/// and to silence.
fn fade_edges(samples: &mut [f32]) {
    let len = samples.len();
    let fade = samples_in(EDGE_FADE).min(len / 2);
    for i in 0..fade {
        let gain = i as f32 / fade as f32;
        samples[i] *= gain;
        samples[len - 1 - i] *= gain;
    }
}

/// One synthesized chunk, playing. Fades out over [`STOP_FADE`] and ends
/// once `stopped` is set; counts itself played when it ends or is dropped.
struct Chunk {
    samples: Vec<f32>,
    position: usize,
    stopped: Arc<AtomicBool>,
    /// Samples left in the stop fade, once stopping.
    fading: Option<usize>,
    progress: Arc<Progress>,
    counted: bool,
}

impl Chunk {
    fn new(samples: Vec<f32>, stopped: Arc<AtomicBool>, progress: Arc<Progress>) -> Self {
        Self {
            samples,
            position: 0,
            stopped,
            fading: None,
            progress,
            counted: false,
        }
    }

    fn end(&mut self) -> Option<f32> {
        if !self.counted {
            self.counted = true;
            self.progress.update(|state| state.played += 1);
        }
        None
    }
}

impl Iterator for Chunk {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.fading.is_none() && self.stopped.load(Ordering::Relaxed) {
            // Not started yet: nothing to fade.
            self.fading = Some(if self.position == 0 {
                0
            } else {
                samples_in(STOP_FADE)
            });
        }
        let gain = match self.fading {
            None => 1.0,
            Some(0) => return self.end(),
            Some(left) => {
                self.fading = Some(left - 1);
                left as f32 / samples_in(STOP_FADE) as f32
            }
        };
        let Some(&sample) = self.samples.get(self.position) else {
            return self.end();
        };
        if self.position == 0 {
            self.progress.first_audio.get_or_init(Instant::now);
        }
        self.position += 1;
        self.progress.pulled.fetch_add(1, Ordering::Relaxed);
        Some(sample * gain)
    }
}

impl Source for Chunk {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        NonZero::<u16>::MIN
    }

    fn sample_rate(&self) -> SampleRate {
        NonZero::new(SAMPLE_RATE).expect("not zero")
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

impl Drop for Chunk {
    fn drop(&mut self) {
        self.end();
    }
}

#[cfg(test)]
pub(in crate::tts) mod tests {
    use super::*;
    use rodio::queue::SourcesQueueOutput;
    use std::sync::atomic::AtomicUsize;
    use std::time::Instant;

    /// One second of a constant tone per chunk: never zero inside, so the
    /// null sink can count chunks as runs of non-zero samples.
    const TONE: f32 = 0.5;

    #[derive(Default)]
    struct FakeSynth {
        /// Chunks the null sink has heard to the end.
        heard: Arc<AtomicUsize>,
        calls: AtomicUsize,
        /// Calls started minus chunks heard, at each call.
        ahead: Mutex<Vec<usize>>,
        first_call: Mutex<Option<Instant>>,
        /// A call saw its read stopped.
        saw_stop: AtomicBool,
        /// This call (1-based) fails.
        fail_on: Option<usize>,
        /// This call (1-based) blocks until `release`.
        block_on: Option<usize>,
        release: (Mutex<bool>, Condvar),
        /// How long each call works, ending early if cancelled.
        call_time: Option<Duration>,
    }

    impl FakeSynth {
        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }

        fn unblock(&self) {
            *lock(&self.release.0) = true;
            self.release.1.notify_all();
        }
    }

    impl Synth for FakeSynth {
        fn synth(
            &self,
            _text: &str,
            _voice: &str,
            _speed: f32,
            cancelled: &dyn Fn() -> bool,
        ) -> Result<Vec<f32>, TtsError> {
            lock(&self.first_call).get_or_insert_with(Instant::now);
            let call = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            let heard = self.heard.load(Ordering::SeqCst);
            lock(&self.ahead).push(call.saturating_sub(heard));
            if self.fail_on == Some(call) {
                return Err(TtsError::Synthesis("the fake failed".into()));
            }
            if self.block_on == Some(call) {
                let mut released = lock(&self.release.0);
                while !*released {
                    if cancelled() {
                        self.saw_stop.store(true, Ordering::SeqCst);
                    }
                    released = self
                        .release
                        .1
                        .wait_timeout(released, Duration::from_millis(2))
                        .unwrap()
                        .0;
                }
            }
            if let Some(call_time) = self.call_time {
                let started = Instant::now();
                while started.elapsed() < call_time {
                    if cancelled() {
                        self.saw_stop.store(true, Ordering::SeqCst);
                        return Err(TtsError::Cancelled);
                    }
                    thread::sleep(Duration::from_millis(2));
                }
            }
            Ok(vec![TONE; SAMPLE_RATE as usize])
        }
    }

    /// Stands in for the sound card: pulls `batch` samples every `every`
    /// from the player's queue and counts what it hears.
    struct NullSink {
        heard: Arc<AtomicUsize>,
        /// Synthesized chunks not yet heard, at most (calls finished minus
        /// chunks heard, checked at every batch).
        peak_queued: Arc<AtomicUsize>,
        last_sound: Arc<Mutex<Option<Instant>>>,
        /// Stops pulling, like a sound card that went away.
        paused: Arc<AtomicBool>,
        quit: Arc<AtomicBool>,
        thread: Option<thread::JoinHandle<()>>,
    }

    impl NullSink {
        fn start(
            mut output: SourcesQueueOutput,
            synth: &Arc<FakeSynth>,
            batch: usize,
            every: Duration,
        ) -> Self {
            let heard = Arc::clone(&synth.heard);
            let peak_queued = Arc::new(AtomicUsize::new(0));
            let last_sound = Arc::new(Mutex::new(None));
            let quit = Arc::new(AtomicBool::new(false));
            let paused = Arc::new(AtomicBool::new(false));
            let thread = {
                let (heard, peak_queued, last_sound, quit, paused) = (
                    Arc::clone(&heard),
                    Arc::clone(&peak_queued),
                    Arc::clone(&last_sound),
                    Arc::clone(&quit),
                    Arc::clone(&paused),
                );
                let synth = Arc::clone(synth);
                thread::spawn(move || {
                    let mut in_chunk = false;
                    while !quit.load(Ordering::SeqCst) {
                        if paused.load(Ordering::SeqCst) {
                            thread::sleep(every);
                            continue;
                        }
                        for _ in 0..batch {
                            let sample = output.next().unwrap_or(0.0);
                            if sample != 0.0 {
                                in_chunk = true;
                                *lock(&last_sound) = Some(Instant::now());
                            } else if in_chunk {
                                in_chunk = false;
                                heard.fetch_add(1, Ordering::SeqCst);
                            }
                        }
                        let finished = lock(&synth.ahead).len()
                            - usize::from(synth.fail_on.is_some_and(|n| synth.calls() >= n));
                        let queued = finished.saturating_sub(heard.load(Ordering::SeqCst));
                        peak_queued.fetch_max(queued, Ordering::SeqCst);
                        thread::sleep(every);
                    }
                })
            };
            Self {
                heard,
                peak_queued,
                last_sound,
                paused,
                quit,
                thread: Some(thread),
            }
        }

        fn heard(&self) -> usize {
            self.heard.load(Ordering::SeqCst)
        }
    }

    impl Drop for NullSink {
        fn drop(&mut self) {
            self.quit.store(true, Ordering::SeqCst);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    /// A sentence of `n` words.
    fn sentence(n: usize) -> String {
        let mut words = vec!["word"; n].join(" ");
        words.push('.');
        words
    }

    /// Text that [`split_for_speech`] cuts into `n` (at least 3) chunks.
    fn text_of_chunks(n: usize) -> String {
        let mut text = vec![sentence(5), sentence(12)];
        text.extend((2..n).map(|_| sentence(40)));
        let text = text.join(" ");
        assert_eq!(split_for_speech(&text).len(), n);
        text
    }

    /// Plays fast: 1 s of audio (one chunk) per 10 ms.
    const FAST: (usize, Duration) = (2_400, Duration::from_millis(1));
    /// Plays in real time.
    const REAL_TIME: (usize, Duration) = (240, Duration::from_millis(10));

    fn start(
        synth: &Arc<FakeSynth>,
        text: String,
        (batch, every): (usize, Duration),
    ) -> (ReadAloud, NullSink) {
        let (player, output) = Player::new();
        let sink = NullSink::start(output, synth, batch, every);
        let read = ReadAloud::start(Arc::clone(synth) as Arc<dyn Synth>, player, text, 1.0);
        (read, sink)
    }

    fn wait_until(what: &str, timeout: Duration, done: impl Fn() -> bool) {
        let deadline = Instant::now() + timeout;
        while !done() {
            assert!(Instant::now() < deadline, "timed out waiting until {what}");
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn plays_every_chunk_never_more_than_two_ahead() {
        let synth = Arc::new(FakeSynth::default());
        let (read, sink) = start(&synth, text_of_chunks(10), FAST);
        assert_eq!(read.wait(), Ok(()));
        assert!(!read.is_playing());
        assert_eq!(synth.calls(), 10);
        assert_eq!(sink.heard(), 10);
        let ahead = lock(&synth.ahead).clone();
        assert!(
            ahead.iter().all(|&a| a <= MAX_AHEAD),
            "synth calls ahead of playback: {ahead:?}"
        );
        assert!(sink.peak_queued.load(Ordering::SeqCst) <= MAX_AHEAD);
    }

    #[test]
    fn stop_silences_within_100_ms_and_synthesizes_no_more() {
        let synth = Arc::new(FakeSynth::default());
        let (read, sink) = start(&synth, text_of_chunks(10), REAL_TIME);
        wait_until("speech is heard", Duration::from_secs(2), || {
            lock(&sink.last_sound).is_some()
        });
        thread::sleep(Duration::from_millis(300));

        let stopping = Instant::now();
        read.stop();
        assert!(
            stopping.elapsed() < Duration::from_millis(20),
            "stop blocked"
        );
        assert!(!read.is_playing());
        let calls = synth.calls();

        thread::sleep(Duration::from_millis(400));
        let last_sound = lock(&sink.last_sound).expect("speech was heard");
        assert!(
            last_sound.saturating_duration_since(stopping) < Duration::from_millis(100),
            "still sounding {:?} after the stop",
            last_sound.saturating_duration_since(stopping)
        );
        assert_eq!(synth.calls(), calls, "synthesized after the stop");
        assert_eq!(read.wait(), Ok(()));
    }

    #[test]
    fn stop_returns_at_once_while_a_synthesis_is_blocked() {
        let synth = Arc::new(FakeSynth {
            block_on: Some(2),
            ..FakeSynth::default()
        });
        let (read, sink) = start(&synth, text_of_chunks(10), FAST);
        wait_until("the second synthesis", Duration::from_secs(2), || {
            synth.calls() == 2
        });

        let stopping = Instant::now();
        read.stop();
        assert!(
            stopping.elapsed() < Duration::from_millis(20),
            "stop blocked"
        );
        assert!(!read.is_playing());
        assert_eq!(read.wait(), Ok(()));
        wait_until(
            "the blocked synthesis sees the stop",
            Duration::from_secs(1),
            || synth.saw_stop.load(Ordering::SeqCst),
        );

        thread::sleep(Duration::from_millis(100)); // the stop fade plays out
        let heard = sink.heard();
        synth.unblock();
        thread::sleep(Duration::from_millis(200));
        assert_eq!(synth.calls(), 2, "synthesized after the stop");
        assert_eq!(
            sink.heard(),
            heard,
            "played a chunk finished after the stop"
        );
    }

    #[test]
    fn a_long_text_starts_at_once_and_queues_two_chunks_at_most() {
        let words = vec!["word"; 5_000].join(" ");
        let synth = Arc::new(FakeSynth::default());
        let started = Instant::now();
        let (read, sink) = start(&synth, words, FAST);
        wait_until("the first synthesis", Duration::from_secs(2), || {
            lock(&synth.first_call).is_some()
        });
        let first_call = lock(&synth.first_call).unwrap() - started;
        assert!(
            first_call < Duration::from_millis(100),
            "first synthesis after {first_call:?}"
        );
        wait_until("20 chunks are heard", Duration::from_secs(10), || {
            sink.heard() >= 20
        });
        read.stop();
        assert!(
            sink.peak_queued.load(Ordering::SeqCst) <= MAX_AHEAD,
            "{} chunks queued",
            sink.peak_queued.load(Ordering::SeqCst)
        );
        let ahead = lock(&synth.ahead).clone();
        assert!(ahead.iter().all(|&a| a <= MAX_AHEAD), "{ahead:?}");
    }

    #[test]
    fn a_failed_synthesis_ends_the_read_after_the_chunks_before_it() {
        let synth = Arc::new(FakeSynth {
            fail_on: Some(3),
            ..FakeSynth::default()
        });
        let (read, sink) = start(&synth, text_of_chunks(10), FAST);
        assert_eq!(
            read.wait(),
            Err(ReadError::Synthesis(TtsError::Synthesis(
                "the fake failed".into()
            )))
        );
        assert!(!read.is_playing());
        assert_eq!(sink.heard(), 2);
        thread::sleep(Duration::from_millis(100));
        assert_eq!(synth.calls(), 3, "synthesized after the failure");
    }

    #[test]
    fn dropping_a_finished_read_leaves_the_next_one_alone() {
        let synth = Arc::new(FakeSynth {
            call_time: Some(Duration::from_millis(100)),
            ..FakeSynth::default()
        });
        let (first, _first_sink) = start(&synth, sentence(5), FAST);
        assert_eq!(first.wait(), Ok(()));

        let (next, _next_sink) = start(&synth, text_of_chunks(3), FAST);
        wait_until("the next read synthesizes", Duration::from_secs(2), || {
            synth.calls() == 2
        });
        drop(first);
        assert_eq!(next.wait(), Ok(()));
        assert_eq!(synth.calls(), 4);
    }

    #[test]
    fn a_stalled_output_ends_the_read_with_an_error() {
        let synth = Arc::new(FakeSynth::default());
        let (player, output) = Player::new();
        let sink = NullSink::start(output, &synth, REAL_TIME.0, REAL_TIME.1);
        let grace = Duration::from_millis(200);
        let read = ReadAloud::spawn(
            Arc::clone(&synth) as Arc<dyn Synth>,
            player,
            text_of_chunks(10),
            1.0,
            grace,
        );
        wait_until("speech is heard", Duration::from_secs(2), || {
            lock(&sink.last_sound).is_some()
        });
        sink.paused.store(true, Ordering::SeqCst);
        let paused = Instant::now();

        // A 1 s chunk plus the grace, give or take the watchdog's tick.
        wait_until("the read ends", Duration::from_secs(3), || {
            !read.is_playing()
        });
        let ended = paused.elapsed();
        assert!(
            ended > grace && ended < Duration::from_secs(1) + grace + Duration::from_millis(400),
            "ended {ended:?} after the output stalled"
        );
        assert_eq!(read.wait(), Err(ReadError::OutputStopped));
        let calls = synth.calls();
        thread::sleep(Duration::from_millis(200));
        assert_eq!(synth.calls(), calls, "synthesized after the stall");
    }

    /// Review fix: a read the user stopped ended well, even if the watchdog
    /// or a failed synthesis reports an error just after the stop.
    #[test]
    fn an_error_after_a_stop_is_not_the_reads() {
        let synth = Arc::new(FakeSynth {
            block_on: Some(1),
            ..FakeSynth::default()
        });
        let (read, _sink) = start(&synth, text_of_chunks(3), FAST);
        wait_until("the first synthesis", Duration::from_secs(2), || {
            synth.calls() == 1
        });
        read.stop();
        read.shared.halt(Some(ReadError::OutputStopped));
        assert_eq!(read.wait(), Ok(()));
        synth.unblock();
    }

    /// The read-aloud action logs hotkey-to-first-audio from this.
    #[test]
    fn first_audio_is_when_the_output_takes_the_first_sample() {
        let synth = Arc::new(FakeSynth {
            call_time: Some(Duration::from_millis(50)),
            ..FakeSynth::default()
        });
        let started = Instant::now();
        let (read, _sink) = start(&synth, text_of_chunks(3), FAST);
        assert_eq!(read.wait(), Ok(()));
        let first_audio = read.first_audio().expect("audio was heard");
        let first_call = lock(&synth.first_call).expect("synthesized");
        assert!(first_audio >= started + Duration::from_millis(50));
        assert!(first_audio > first_call);
        assert!(first_audio - started < Duration::from_millis(500));

        let (silent, _sink) = start(&synth, "...".into(), FAST);
        assert_eq!(silent.wait(), Ok(()));
        assert_eq!(silent.first_audio(), None);
    }

    #[test]
    fn text_with_nothing_to_say_ends_at_once() {
        let synth = Arc::new(FakeSynth::default());
        let (read, _sink) = start(&synth, "  ... ".into(), FAST);
        assert_eq!(read.wait(), Ok(()));
        assert!(!read.is_playing());
        assert_eq!(synth.calls(), 0);
    }

    #[test]
    fn chunk_edges_fade_from_and_to_silence() {
        let mut samples = vec![1.0; SAMPLE_RATE as usize];
        fade_edges(&mut samples);
        let fade = samples_in(EDGE_FADE);
        assert_eq!(fade, 720);
        assert_eq!(samples[0], 0.0);
        assert_eq!(*samples.last().unwrap(), 0.0);
        assert!(
            (samples[fade / 2] - 0.5).abs() < 0.01,
            "{}",
            samples[fade / 2]
        );
        assert!(samples[fade..samples.len() - fade]
            .iter()
            .all(|&s| s == 1.0));
        assert!(samples.windows(2).take(fade).all(|w| w[0] <= w[1]));

        let mut short = vec![1.0; 10];
        fade_edges(&mut short);
        assert_eq!((short[0], short[9]), (0.0, 0.0));
    }

    #[test]
    fn a_stopped_chunk_fades_out_then_ends() {
        let stopped = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(Progress::default());
        let mut chunk = Chunk::new(
            vec![1.0; SAMPLE_RATE as usize],
            Arc::clone(&stopped),
            Arc::clone(&progress),
        );
        assert_eq!(chunk.next(), Some(1.0));
        stopped.store(true, Ordering::SeqCst);
        let tail: Vec<f32> = chunk.by_ref().collect();
        assert_eq!(tail.len(), samples_in(STOP_FADE));
        assert!(tail.windows(2).all(|w| w[0] > w[1]), "not a fade out");
        assert!(tail[0] <= 1.0 && *tail.last().unwrap() < 0.01);
        assert_eq!(lock(&progress.state).played, 1);
        drop(chunk);
        assert_eq!(lock(&progress.state).played, 1, "counted twice");

        let mut unplayed = Chunk::new(vec![1.0; 100], stopped, Arc::clone(&progress));
        assert_eq!(unplayed.next(), None, "a stopped chunk started");
    }

    /// Records what a player plays, in real time, as a sound card would
    /// pull it (never to the speakers).
    pub(in crate::tts) struct Recorder {
        pub samples: Arc<Mutex<Vec<f32>>>,
        pub first_sound: Arc<Mutex<Option<Instant>>>,
        quit: Arc<AtomicBool>,
    }

    impl Recorder {
        pub fn start(mut output: SourcesQueueOutput) -> Self {
            let samples = Arc::new(Mutex::new(Vec::new()));
            let first_sound = Arc::new(Mutex::new(None));
            let quit = Arc::new(AtomicBool::new(false));
            let (into, first, stop) = (
                Arc::clone(&samples),
                Arc::clone(&first_sound),
                Arc::clone(&quit),
            );
            thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    let batch: Vec<f32> = output.by_ref().take(240).collect();
                    if batch.iter().any(|&s| s != 0.0) {
                        lock(&first).get_or_insert_with(Instant::now);
                    }
                    lock(&into).extend(batch);
                    thread::sleep(Duration::from_millis(10));
                }
            });
            Self {
                samples,
                first_sound,
                quit,
            }
        }
    }

    impl Drop for Recorder {
        fn drop(&mut self) {
            self.quit.store(true, Ordering::SeqCst);
        }
    }

    /// Reads real speech through the worker into
    /// `.bench/tts-out/read-aloud.wav`, then stops a long read mid-way.
    #[test]
    #[ignore = "needs the TTS assets and the built app (docs/benchmarks/tts.md)"]
    fn reads_real_speech_and_stops_at_once() {
        let assets = super::super::engine::tests::assets_dir();
        let engine = Arc::new(TtsEngine::load_from(&assets).expect("load the engine"));

        let (player, output) = Player::new();
        let recorder = Recorder::start(output);
        let started = Instant::now();
        let text = "Read aloud is working. This sentence is synthesized while the first one \
                    plays, and the next one after it. Each chunk fades in and out, so the \
                    joins between them make no clicks.";
        let read = ReadAloud::start(
            Arc::clone(&engine) as Arc<dyn Synth>,
            player,
            text.into(),
            1.0,
        );
        read.wait().expect("read aloud");
        let first_audio = lock(&recorder.first_sound).expect("speech") - started;
        eprintln!("first audio after {first_audio:?}");
        assert!(first_audio < Duration::from_secs(1), "{first_audio:?}");

        let samples = lock(&recorder.samples).clone();
        let voiced = samples.iter().filter(|s| s.abs() > 0.01).count();
        assert!(
            voiced > SAMPLE_RATE as usize * 3,
            "only {voiced} voiced samples"
        );
        let out = assets.join("../tts-out");
        std::fs::create_dir_all(&out).unwrap();
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: SAMPLE_RATE,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut wav = hound::WavWriter::create(out.join("read-aloud.wav"), spec).unwrap();
        for sample in samples {
            wav.write_sample(sample).unwrap();
        }
        wav.finalize().unwrap();

        let (player, output) = Player::new();
        let recorder = Recorder::start(output);
        let read = ReadAloud::start(
            Arc::clone(&engine) as Arc<dyn Synth>,
            player,
            text.repeat(10),
            1.0,
        );
        thread::sleep(Duration::from_millis(1500));
        assert!(read.is_playing());
        let stopping = Instant::now();
        read.stop();
        assert!(
            stopping.elapsed() < Duration::from_millis(20),
            "stop blocked"
        );
        assert!(!read.is_playing());
        thread::sleep(Duration::from_millis(150));
        let silent_from = lock(&recorder.samples).len();
        thread::sleep(Duration::from_millis(300));
        let after = lock(&recorder.samples)[silent_from..].to_vec();
        assert!(
            after.iter().all(|&s| s == 0.0),
            "still sounding after the stop"
        );

        // The engine is free for the next read within the grace.
        let next = Instant::now();
        engine.synthesize("Hello.", "af_heart", 1.0).unwrap();
        assert!(
            next.elapsed() < super::super::supervisor::CANCEL_GRACE + Duration::from_secs(1),
            "{:?}",
            next.elapsed()
        );
    }
}
