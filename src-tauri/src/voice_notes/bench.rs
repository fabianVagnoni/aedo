//! On-device benchmark of voice notes: does Parakeet's accuracy hold on Ogg Opus at WhatsApp's bit
//! rate, and how long does a 2-minute note take. Results and method: docs/benchmarks/voice-notes.md.
//! Test-only and ignored, because it needs the generated audio and the GPU. Three ignored tests,
//! each run alone with `--exact`: accuracy, the 2-minute note's timing, and Silero's cuts (which
//! need a process of their own).
//!
//! Setup: `scripts/make_vocab_fixtures.py` (the WAV clips, into `.bench/vocab/clips/`), then
//! `scripts/make_voice_note_fixtures.py` (the Opus files and `long_2min.ogg`, into
//! `.bench/voicenotes/`). Environment:
//!
//! - `LOCAL_VOICE_MODEL`: the Parakeet GGUF (read only).
//! - `LOCAL_VOICE_VOCAB_DIR`: the WAV clips' folder, default `../.bench/vocab`.
//! - `LOCAL_VOICE_VOICENOTES_DIR`: the Opus files' folder, default `../.bench/voicenotes`.
//! - `LOCAL_VOICE_DEVICE`: a GPU key, as for the vocabulary bench (the NVIDIA GPU otherwise).
//!
//! Run: `cargo test --lib -j 6 -- --ignored --exact --nocapture
//! voice_notes::bench::voice_note_accuracy_on_device`.

use crate::audio_toolkit::chunking::{Chunker, MakeScorer};
use crate::audio_toolkit::{decode_audio_file, EarshotVad, SileroVad};
use crate::vocabulary::bench::{load_model, manifest, read_wav, run, vocab_dir, word_errors};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The clips: the vocabulary bench's `dev` set (halves `tune` and `gate`) and `holdout2`.
const HALVES: [&str; 3] = ["tune", "gate", "holdout2"];
const LANGS: [&str; 2] = ["en", "es"];
/// The gate: Opus WER at most this many points above the WAV WER, per language.
const GATE_POINTS: f64 = 1.0;
/// Timed runs of the 2-minute note.
const LONG_RUNS: usize = 3;
/// The detector thresholds `managers::audio` gives Silero and Earshot. Chunking reads the speech
/// probabilities, not these; they are the same for fidelity.
const SILERO_THRESHOLD: f32 = 0.3;
const EARSHOT_THRESHOLD: f32 = 0.5;

fn voicenotes_dir() -> PathBuf {
    std::env::var_os("LOCAL_VOICE_VOICENOTES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("../.bench/voicenotes"))
}

/// Word errors and reference words, for WAV and for Opus.
#[derive(Default, Clone, Copy)]
struct Tally {
    clips: usize,
    words: usize,
    wav_errors: usize,
    opus_errors: usize,
    /// Clips whose Opus transcript differs from the WAV one (after the WER normalisation, so
    /// case and punctuation alone do not count).
    changed: usize,
    /// Clips with more word errors from Opus than from WAV, and with fewer.
    worse: usize,
    better: usize,
}

impl Tally {
    fn add(&mut self, other: &Tally) {
        self.clips += other.clips;
        self.words += other.words;
        self.wav_errors += other.wav_errors;
        self.opus_errors += other.opus_errors;
        self.changed += other.changed;
        self.worse += other.worse;
        self.better += other.better;
    }

    /// One table row.
    fn row(&self, lang: &str, half: &str) -> String {
        format!(
            "{lang:<6} {half:<9} {:>6} {:>7} {:>9.2} {:>10.2} {:>+8.2} {:>8} {:>6} {:>6}",
            self.clips,
            self.words,
            self.wav_wer(),
            self.opus_wer(),
            self.opus_wer() - self.wav_wer(),
            self.changed,
            self.worse,
            self.better
        )
    }

    fn wav_wer(&self) -> f64 {
        100.0 * self.wav_errors as f64 / self.words.max(1) as f64
    }

    fn opus_wer(&self) -> f64 {
        100.0 * self.opus_errors as f64 / self.words.max(1) as f64
    }
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

fn percentile(values: &mut [f64], p: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    values[((values.len() as f64 * p).ceil() as usize).clamp(1, values.len()) - 1]
}

fn ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}

/// Cuts `pcm` at pauses as the app's long-form path does (`Chunker`), with Silero or Earshot.
/// Returns the chunks and the time it took in ms.
fn cut_at_pauses(pcm: Vec<f32>, silero: bool) -> (Vec<Vec<f32>>, f64) {
    let vad_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/models/silero-vad-v6.2-F32.gguf");
    let make: MakeScorer = if silero {
        Box::new(move || Ok(Box::new(SileroVad::new(&vad_path, SILERO_THRESHOLD)?)))
    } else {
        Box::new(|| Ok(Box::new(EarshotVad::new(EARSHOT_THRESHOLD)?)))
    };
    let mut chunker = Chunker::new(make);
    let started = Instant::now();
    let mut chunks = chunker.push(pcm);
    chunks.extend(chunker.finish());
    let cut = ms(started);
    // `Chunker` falls back to one uncut chunk, silently, when its detector fails to load or run
    // (a missing Silero model, say). A 2-minute note has to be cut, so fail loudly instead of
    // timing an uncut note. Both cut sites go through here.
    assert!(
        chunks.len() > 1,
        "the 2-minute note was not cut at pauses: the {} detector failed or the model is missing",
        if silero { "Silero" } else { "Earshot" }
    );
    (chunks, cut)
}

#[test]
fn word_errors_count_substitutions_deletions_and_insertions() {
    assert_eq!(word_errors("the cat sat", "the cat sat"), (0, 3));
    assert_eq!(word_errors("The cat, sat.", "the cat sat"), (0, 3));
    assert_eq!(word_errors("the cat sat", "the dog sat"), (1, 3));
    assert_eq!(word_errors("the cat sat", "the sat"), (1, 3));
    assert_eq!(word_errors("the cat sat", "the big cat sat"), (1, 3));
}

/// Transcribes every clip from WAV and from its Opus file with no vocabulary and scores both
/// against the manifest's text. Asserts the gate (Opus WER at most 1 point above WAV WER, per
/// language), after printing everything. The 2-minute note is timed by
/// `voice_note_timing_on_device`.
#[test]
#[ignore]
fn voice_note_accuracy_on_device() {
    let notes = voicenotes_dir();
    let manifest = manifest();
    let clips: Vec<_> = manifest
        .clips
        .iter()
        .filter(|c| HALVES.contains(&c.half.as_str()) && LANGS.contains(&c.lang.as_str()))
        .collect();
    assert!(
        !clips.is_empty(),
        "no clips in halves {HALVES:?}: check scripts/vocab_fixtures.json"
    );
    for half in HALVES {
        let n = clips.iter().filter(|c| c.half == half).count();
        println!("half {half}: {n} clips");
        assert!(n > 0, "no clips in half {half}");
    }

    // The model, cold: the first load in this process, backends and device included.
    let started = Instant::now();
    let model = load_model();
    println!("model load, cold: {:.0} ms", ms(started));
    let mut session = model.session().expect("a session");
    // Warm: one throwaway transcription, as the app does after a model loads.
    let warm_pcm = read_wav(
        &vocab_dir()
            .join("clips")
            .join(format!("{}.wav", clips[0].id)),
    );
    let started = Instant::now();
    run(&mut session, &warm_pcm, &[]);
    println!("first transcription (throwaway): {:.0} ms", ms(started));

    let mut tallies: BTreeMap<(String, String), Tally> = BTreeMap::new();
    let mut decode_ms = Vec::new();
    let (mut wav_run_ms, mut opus_run_ms) = (Vec::new(), Vec::new());
    for clip in &clips {
        let wav = read_wav(&vocab_dir().join("clips").join(format!("{}.wav", clip.id)));
        let ogg = notes.join(format!("{}.ogg", clip.id));
        let started = Instant::now();
        let opus = decode_audio_file(&ogg).unwrap_or_else(|e| {
            panic!("{}: {e}; run scripts/make_voice_note_fixtures.py", clip.id)
        });
        decode_ms.push(ms(started));

        let started = Instant::now();
        let from_wav = run(&mut session, &wav, &[]);
        wav_run_ms.push(ms(started));
        let started = Instant::now();
        let from_opus = run(&mut session, &opus, &[]);
        opus_run_ms.push(ms(started));

        let (wav_errors, words) = word_errors(&clip.text, &from_wav);
        let (opus_errors, _) = word_errors(&clip.text, &from_opus);
        let changed = usize::from(word_errors(&from_wav, &from_opus).0 > 0);
        let tally = Tally {
            clips: 1,
            words,
            wav_errors,
            opus_errors,
            changed,
            worse: usize::from(opus_errors > wav_errors),
            better: usize::from(opus_errors < wav_errors),
        };
        tallies
            .entry((clip.lang.clone(), clip.half.clone()))
            .or_default()
            .add(&tally);
    }

    println!(
        "\n{:<6} {:<9} {:>6} {:>7} {:>9} {:>10} {:>8} {:>8} {:>6} {:>6}",
        "lang",
        "half",
        "clips",
        "words",
        "WAV WER%",
        "Opus WER%",
        "delta",
        "changed",
        "worse",
        "better"
    );
    let mut per_lang: BTreeMap<String, Tally> = BTreeMap::new();
    let mut total = Tally::default();
    for ((lang, half), t) in &tallies {
        println!("{}", t.row(lang, half));
        per_lang.entry(lang.clone()).or_default().add(t);
        total.add(t);
    }
    let mut failures = Vec::new();
    for (lang, t) in &per_lang {
        let delta = t.opus_wer() - t.wav_wer();
        let pass = delta <= GATE_POINTS;
        println!(
            "{}  gate <= {GATE_POINTS:+.1}: {}",
            t.row(lang, "all"),
            if pass { "PASS" } else { "FAIL" }
        );
        if !pass {
            failures.push(format!(
                "{lang}: Opus WER {:.2}% vs WAV {:.2}%",
                t.opus_wer(),
                t.wav_wer()
            ));
        }
    }
    println!("{}", total.row("both", "all"));
    println!(
        "\nper clip, ms: decode Opus p50 {:.1} p95 {:.1}; transcribe WAV p50 {:.0} p95 {:.0}, \
         Opus p50 {:.0} p95 {:.0}",
        median(&mut decode_ms.clone()),
        percentile(&mut decode_ms, 0.95),
        median(&mut wav_run_ms.clone()),
        percentile(&mut wav_run_ms, 0.95),
        median(&mut opus_run_ms.clone()),
        percentile(&mut opus_run_ms, 0.95),
    );

    assert!(
        failures.is_empty(),
        "Opus WER is more than {GATE_POINTS} points above WAV: {failures:?}"
    );
}

/// Times a 2-minute Opus note through decode, cut at pauses and transcription, warm, with the
/// model load timed cold. Run 0 of the note is a throwaway, printed apart; the median of the
/// three runs after it is the figure. Fails if the note is not cut (`cut_at_pauses`).
#[test]
#[ignore]
fn voice_note_timing_on_device() {
    let notes = voicenotes_dir();
    let first = manifest().clips.into_iter().next().expect("a clip");
    let started = Instant::now();
    let model = load_model();
    println!("model load, cold: {:.0} ms", ms(started));
    let mut session = model.session().expect("a session");
    // Warm: one throwaway transcription of a short clip, as the app does after a model loads.
    let warm_pcm = read_wav(&vocab_dir().join("clips").join(format!("{}.wav", first.id)));
    let started = Instant::now();
    run(&mut session, &warm_pcm, &[]);
    println!("first transcription (throwaway): {:.0} ms", ms(started));

    // The 2-minute note, warm: decode, cut at pauses, transcribe every chunk in turn, as the
    // app's file jobs do. Silero is the app's detector, but it registers transcribe.cpp's CPU
    // backends and the model's GPU registration already took this process's one go (the app keeps
    // them in two processes), so the cuts here come from Earshot, a pure-Rust detector;
    // `voice_note_silero_cuts_on_device` times Silero apart.
    let long = notes.join("long_2min.ogg");
    let (mut decodes, mut runs) = (Vec::new(), Vec::new());
    let mut seconds = 0.0;
    // Run 0 is a throwaway, printed apart: the first long input after a load pays a one-off cost
    // (docs/benchmarks/stt.md, "First-run cost") that the timed runs must not include.
    for i in 0..=LONG_RUNS {
        let started = Instant::now();
        let pcm = decode_audio_file(&long)
            .unwrap_or_else(|e| panic!("{e}; run scripts/make_voice_note_fixtures.py"));
        let decode = ms(started);
        seconds = pcm.len() as f64 / 16_000.0;
        let (chunks, cut) = cut_at_pauses(pcm, false);
        let longest = chunks.iter().map(Vec::len).max().unwrap_or(0) as f64 / 16_000.0;
        let started = Instant::now();
        for chunk in &chunks {
            run(&mut session, chunk, &[]);
        }
        let transcribe = ms(started);
        let name = if i == 0 {
            "throwaway".to_string()
        } else {
            format!("run {i}")
        };
        println!(
            "2-min note {name}: decode {decode:.0} ms, transcribe {transcribe:.0} ms ({} chunks, longest {longest:.1} s); cuts with Earshot {cut:.0} ms, not counted",
            chunks.len()
        );
        if i > 0 {
            decodes.push(decode);
            runs.push(transcribe);
        }
    }
    let (decode, transcribe) = (median(&mut decodes), median(&mut runs));
    println!(
        "2-min note ({seconds:.1} s of audio), median of {LONG_RUNS}: decode {decode:.0} ms + \
         transcribe {transcribe:.0} ms = {:.0} ms, without the cuts ({:.1}x real time)",
        decode + transcribe,
        seconds * 1000.0 / (decode + transcribe)
    );
}

/// Silero's cost of cutting the 2-minute note, alone: no model is loaded, because Silero's CPU
/// backends and the speech model's GPU backends cannot both register in one process.
#[test]
#[ignore]
fn voice_note_silero_cuts_on_device() {
    let long = voicenotes_dir().join("long_2min.ogg");
    let pcm = decode_audio_file(&long)
        .unwrap_or_else(|e| panic!("{e}; run scripts/make_voice_note_fixtures.py"));
    let seconds = pcm.len() as f64 / 16_000.0;
    let mut times = Vec::new();
    // Run 0 is a throwaway (first load of the detector's files), printed apart.
    for i in 0..=LONG_RUNS {
        let (chunks, cut) = cut_at_pauses(pcm.clone(), true);
        let longest = chunks.iter().map(Vec::len).max().unwrap_or(0) as f64 / 16_000.0;
        println!(
            "Silero run {i}{}: {cut:.0} ms for {seconds:.1} s of audio, {} chunks, longest {longest:.1} s",
            if i == 0 { " (throwaway)" } else { "" },
            chunks.len()
        );
        if i > 0 {
            times.push(cut);
        }
    }
    println!(
        "Silero cuts, median of {LONG_RUNS}: {:.0} ms (each run loads the detector, as each note does in the app)",
        median(&mut times)
    );
}

/// Which playback speed of an Instagram voice message Parakeet still hears well. Transcribes every
/// clip at 1x (the WAV) and at each speed of `scripts/make_speed_fixtures.py` (the clip as Chrome
/// plays it faster: same pitch, shorter), and prints the WER per language and speed. No gate: the
/// result picks the speed (docs/benchmarks/voice-notes.md, "Playback speed").
///
/// Environment: as above, plus `LOCAL_VOICE_SPEED_DIR`, default `../.bench/speed`.
#[test]
#[ignore]
fn voice_note_speed_on_device() {
    const SPEEDS: [&str; 5] = ["x1.25", "x1.5", "x1.75", "x2.0", "x2.0-back"];
    // The app's own stretch (`listen::stretch`) on the 2x clips, against the script's `x2.0-back`.
    const APP_BACK: &str = "x2.0-app-back";
    let speed_dir = std::env::var_os("LOCAL_VOICE_SPEED_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("../.bench/speed"));
    let manifest = manifest();
    let clips: Vec<_> = manifest
        .clips
        .iter()
        .filter(|c| HALVES.contains(&c.half.as_str()) && LANGS.contains(&c.lang.as_str()))
        .collect();
    assert!(
        !clips.is_empty(),
        "no clips: check scripts/vocab_fixtures.json"
    );

    let model = load_model();
    let mut session = model.session().expect("a session");
    let clip_path = |id: &str| vocab_dir().join("clips").join(format!("{id}.wav"));
    run(&mut session, &read_wav(&clip_path(&clips[0].id)), &[]);

    // (lang, speed) -> (word errors, reference words, clips worse than at 1x)
    let mut tallies: BTreeMap<(String, &str), (usize, usize, usize)> = BTreeMap::new();
    let mut run_ms: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    for clip in &clips {
        let one_x = run(&mut session, &read_wav(&clip_path(&clip.id)), &[]);
        let (base, words) = word_errors(&clip.text, &one_x);
        let t = tallies.entry((clip.lang.clone(), "x1.0")).or_default();
        t.0 += base;
        t.1 += words;
        for speed in SPEEDS {
            let path = speed_dir.join(speed).join(format!("{}.wav", clip.id));
            let pcm = read_wav(&path);
            let started = Instant::now();
            let text = run(&mut session, &pcm, &[]);
            run_ms.entry(speed).or_default().push(ms(started));
            let (errors, _) = word_errors(&clip.text, &text);
            let t = tallies.entry((clip.lang.clone(), speed)).or_default();
            t.0 += errors;
            t.1 += words;
            t.2 += usize::from(errors > base);
        }
        let fast = read_wav(&speed_dir.join("x2.0").join(format!("{}.wav", clip.id)));
        let started = Instant::now();
        let back = crate::voice_notes::listen::stretch::to_own_speed(&fast, &[(0, 2.0)]);
        run_ms.entry("stretch back").or_default().push(ms(started));
        let text = run(&mut session, &back, &[]);
        let (errors, _) = word_errors(&clip.text, &text);
        let t = tallies.entry((clip.lang.clone(), APP_BACK)).or_default();
        t.0 += errors;
        t.1 += words;
        t.2 += usize::from(errors > base);
    }

    println!(
        "\n{:<5} {:<10} {:>7} {:>7} {:>7} {:>6}",
        "lang", "speed", "words", "errors", "WER%", "worse"
    );
    for ((lang, speed), (errors, words, worse)) in &tallies {
        println!(
            "{lang:<5} {speed:<10} {words:>7} {errors:>7} {:>7.2} {worse:>6}",
            100.0 * *errors as f64 / *words as f64
        );
    }
    for (speed, times) in &mut run_ms {
        println!("{speed}: p50 {:.1} ms", median(times));
    }
}
