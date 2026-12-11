//! The sound tagger (spec §5.4 "Sound tags", revision 3): CED-mini, an AudioSet classifier, names
//! the sounds of the first 30 s with AudioSet's 527 labels, and the best go to the description
//! model as hints ([`super::request::tags_line`]).
//!
//! Why: alone, the description model names everyday sounds badly (a whip's crack was "an
//! explosion", a siren "singing"); with the tagger's labels it names them (13 of 15 clips, from
//! 12, the whip among them).
//!
//! Rules enforced here:
//! - CED-mini runs on the CPU through the ONNX Runtime read-aloud downloads, loaded by path
//!   (`ort` load-dynamic); its graph takes the 16 kHz waveform and gives 527 probabilities (its
//!   output is named `logits`, but the export ends in a sigmoid: every value is 0 to 1).
//! - The graph takes at most about 10 s (longer fails in its position embedding), so the first
//!   30 s are cut into equal windows of at most 10 s ([`windows`]: no short tail window, whose
//!   scores are noise) and each label keeps its best score over them: a sound anywhere counts.
//! - Its labels come from the model's own `config.json` (`id2label`), downloaded and verified
//!   beside it: no label list is copied into the app.
//! - Tags are hints: without the tagger (not downloaded, failed to load or to run) a
//!   description goes on without them.
//! - Logs hold fixed reasons and timings, never a label of a user's sound.

use std::path::Path;
use std::sync::{Mutex, OnceLock};

use ort::environment::Environment;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::TensorRef;

use super::request::{Tag, AUDIO_SECS};

/// CED-mini's sample rate.
const SAMPLE_RATE: usize = 16_000;
/// CPU threads for one run: the run is short and the GPU holds the models.
const THREADS: usize = 2;
/// The longest window CED-mini takes, in samples (10 s).
const WINDOW: usize = 10 * SAMPLE_RATE;

/// A loaded tagger.
pub(crate) struct Tagger {
    session: Session,
    labels: Vec<String>,
}

impl Tagger {
    /// Loads the model with the ONNX Runtime at `runtime` (its `onnxruntime.dll`) and the labels
    /// from `config`. `Err` holds a fixed reason.
    pub(crate) fn load(runtime: &Path, model: &Path, config: &Path) -> Result<Self, &'static str> {
        let config = std::fs::read_to_string(config).map_err(|_| "the labels can't be read")?;
        let labels = labels_from_config(&config).ok_or("the labels are malformed")?;
        let env = environment(runtime)?;
        let refused = |_| "the session options were refused";
        let session = Session::builder(env)
            .map_err(|_| "the session options were refused")?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(refused)?
            .with_intra_op_spinning(false)
            .map_err(refused)?
            .with_intra_threads(THREADS)
            .map_err(refused)?
            .commit_from_file(model)
            .map_err(|_| "the model can't be loaded")?;
        Ok(Self { session, labels })
    }

    /// Every label with its score for the first [`AUDIO_SECS`] seconds of `samples` (16 kHz mono),
    /// best first.
    pub(crate) fn tags(&mut self, samples: &[f32]) -> Result<Vec<Tag>, &'static str> {
        let first = &samples[..samples.len().min(AUDIO_SECS * SAMPLE_RATE)];
        if first.is_empty() {
            return Ok(Vec::new());
        }
        let mut scores = vec![0f32; self.labels.len()];
        for window in windows(first.len()) {
            let part = &first[window];
            let input = TensorRef::from_array_view(([1usize, part.len()], part))
                .map_err(|_| "the input was refused")?;
            let output = self
                .session
                .run(ort::inputs!["waveform" => input])
                .map_err(|_| "the run failed")?;
            let (_, these) = output[0]
                .try_extract_tensor::<f32>()
                .map_err(|_| "the output is not scores")?;
            if these.len() != scores.len() {
                return Err("the output does not match the labels");
            }
            for (score, this) in scores.iter_mut().zip(these) {
                *score = score.max(*this);
            }
        }
        // Every label: which say something is the request's choice (`request::tags_line`), and
        // ten best could be broad ones only (a pet in a room: Animal, Domestic animals, Inside...).
        Ok(best(&scores, &self.labels, self.labels.len()))
    }
}

/// `len` samples cut into the fewest equal windows of at most [`WINDOW`], in order, covering
/// every sample once.
pub(crate) fn windows(len: usize) -> Vec<std::ops::Range<usize>> {
    let count = len.div_ceil(WINDOW).max(1);
    (0..count)
        .map(|i| (len * i / count)..(len * (i + 1) / count))
        .collect()
}

/// ONNX Runtime, loaded once in this process; a failure is not kept.
fn environment(runtime: &Path) -> Result<&'static Environment, &'static str> {
    static ENV: OnceLock<Environment> = OnceLock::new();
    static INIT: Mutex<()> = Mutex::new(());
    if let Some(env) = ENV.get() {
        return Ok(env);
    }
    let _init = INIT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(env) = ENV.get() {
        return Ok(env);
    }
    let env = ort::init_from(runtime)
        .map_err(|_| "ONNX Runtime can't be loaded")?
        .with_name("local-voice-describe")
        // ort turns ONNX Runtime's telemetry (Windows ETW events, which the diagnostics
        // service can upload) on by default; nothing of ours may leave the machine.
        .with_telemetry(false)
        .build()
        .map_err(|_| "ONNX Runtime can't start")?;
    Ok(ENV.get_or_init(|| env))
}

/// The labels of a Hugging Face `config.json`: `id2label`, whose keys must be 0 to n-1.
pub(crate) fn labels_from_config(config: &str) -> Option<Vec<String>> {
    let value: serde_json::Value = serde_json::from_str(config).ok()?;
    let map = value.get("id2label")?.as_object()?;
    let mut labels = vec![None; map.len()];
    for (key, label) in map {
        let index: usize = key.parse().ok()?;
        *labels.get_mut(index)? = Some(label.as_str()?.to_string());
    }
    labels.into_iter().collect()
}

/// The `n` best scores with their labels, best first; ties keep the label order.
pub(crate) fn best(scores: &[f32], labels: &[String], n: usize) -> Vec<Tag> {
    let mut order: Vec<usize> = (0..scores.len().min(labels.len())).collect();
    order.sort_by(|&a, &b| scores[b].total_cmp(&scores[a]));
    order
        .into_iter()
        .take(n)
        .map(|i| Tag {
            label: labels[i].clone(),
            score: scores[i],
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_come_from_id2label_in_index_order() {
        let config = r#"{ "id2label": { "1": "Whip", "0": "Speech", "2": "Bark" }, "other": 1 }"#;
        assert_eq!(
            labels_from_config(config).unwrap(),
            ["Speech", "Whip", "Bark"]
        );
    }

    #[test]
    fn malformed_labels_are_refused() {
        for config in [
            "",
            "{}",
            r#"{ "id2label": [] }"#,
            r#"{ "id2label": { "0": "Speech", "2": "Bark" } }"#,
            r#"{ "id2label": { "x": "Speech" } }"#,
            r#"{ "id2label": { "0": 3 } }"#,
        ] {
            assert_eq!(labels_from_config(config), None, "{config}");
        }
    }

    #[test]
    fn long_sounds_are_cut_into_equal_windows_of_at_most_ten_seconds() {
        let sec = SAMPLE_RATE;
        assert_eq!(windows(5 * sec), vec![(0..5 * sec)]);
        assert_eq!(windows(10 * sec), vec![(0..10 * sec)]);
        // 10.5 s is two windows of 5.25 s, never 10 s and a 0.5 s tail.
        assert_eq!(windows(10 * sec + sec / 2), [0..84_000, 84_000..168_000]);
        assert_eq!(
            windows(30 * sec),
            [0..10 * sec, 10 * sec..20 * sec, 20 * sec..30 * sec]
        );
        for len in [1, 159_999, 160_001, 333_333, 480_000] {
            let cut = windows(len);
            assert_eq!(cut.first().unwrap().start, 0);
            assert_eq!(cut.last().unwrap().end, len);
            assert!(cut.windows(2).all(|w| w[0].end == w[1].start), "{len}");
            assert!(
                cut.iter().all(|w| !w.is_empty() && w.len() <= WINDOW),
                "{len}"
            );
        }
    }

    #[test]
    fn the_best_come_first() {
        let labels: Vec<String> = ["Speech", "Whip", "Bark", "Music"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let tags = best(&[0.1, 0.66, 0.3, 0.3], &labels, 3);
        let names: Vec<&str> = tags.iter().map(|t| t.label.as_str()).collect();
        assert_eq!(
            names,
            ["Whip", "Bark", "Music"],
            "a tie keeps the label order"
        );
        assert_eq!(tags[0].score, 0.66);
        assert_eq!(best(&[0.5], &labels, 3).len(), 1, "no more than the scores");
    }

    /// The real model on the eval's whip: `cargo test --lib tagger_names_the_whip -- --ignored`
    /// with LOCAL_VOICE_DATA (the app data folder) and LOCAL_VOICE_WHIP_WAV set.
    #[test]
    #[ignore = "needs the downloaded tagger, ONNX Runtime and a recording"]
    fn tagger_names_the_whip() {
        let base = std::path::PathBuf::from(std::env::var("LOCAL_VOICE_DATA").unwrap());
        let runtime = base
            .join(crate::tts::ONNX_RUNTIME.dest)
            .join("onnxruntime")
            .join("capi")
            .join("onnxruntime.dll");
        let mut tagger = Tagger::load(
            &runtime,
            &base.join(super::super::DESCRIBE_TAGGER.dest),
            &base.join(super::super::DESCRIBE_TAGGER_LABELS.dest),
        )
        .unwrap();
        let wav = std::env::var("LOCAL_VOICE_WHIP_WAV").unwrap();
        let samples = crate::audio_toolkit::read_wav_samples(std::path::Path::new(&wav)).unwrap();
        let tags = tagger.tags(&samples).unwrap();
        assert_eq!(tags[0].label, "Whip", "{tags:?}");
        // Longer than one window: the whip, then silence up to 25 s.
        let mut long = samples.clone();
        long.resize(25 * SAMPLE_RATE, 0.0);
        let tags = tagger.tags(&long).unwrap();
        assert_eq!(tags[0].label, "Whip", "{tags:?}");
    }
}
