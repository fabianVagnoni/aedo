//! On-device evaluation of the custom vocabulary (spec 7). Results and method:
//! docs/benchmarks/vocabulary.md. Test-only; every test here is ignored, because each needs the
//! generated clips, the Tatoeba corpus or the GPU:
//!
//! - `vocabulary_bench_on_device`: decodes every clip of `scripts/vocab_fixtures.json` once
//!   without a list and once per list size (25, 50, 100, 200) with the decoder boost, then
//!   sweeps the corrector thresholds over those decodes. Prints recall (with Wilson 95%
//!   intervals), wrong insertions, non-term WER, repaired and damaged words and corrector time,
//!   and writes `results.csv`.
//! - `overcorrection_on_device`: the corrector alone over the Tatoeba sentences; every change
//!   is a false one unless the sentence holds a listed term spelled differently.
//! - `learning_replay_on_device`: S4. Every near-collision clip, 5 times, through decode,
//!   correct and the typed hook with the colliding term on screen in a new window each time;
//!   nothing may be learned.
//! - `vocabulary_pipeline_on_device`: end to end, boost and corrector output through the real
//!   cleanup server and the second pass; scores both stages, and cleanup must keep the terms.
//! - `allowed_chars_tokenize_on_device`: every allowed non-ASCII letter through Parakeet's
//!   tokenizer.
//!
//! Setup: `scripts/make_vocab_fixtures.py` (clips) and `scripts/get_overcorrection_corpus.py`
//! (corpus), both into `.bench/vocab/`. Environment:
//!
//! - `LOCAL_VOICE_MODEL`: the Parakeet GGUF (read only).
//! - `LOCAL_VOICE_VOCAB_DIR`: default `../.bench/vocab` (relative to `src-tauri`).
//! - `LOCAL_VOICE_VOCAB_HALF`: `tune`, `gate`, `dev` (tune and gate), `holdout`, `holdout2`,
//!   `real` (recordings made with `scripts/record_real_voice.ps1`, see [`real_clips`]) or `all`
//!   (every synthetic clip; the default for the bench; the corpus and pipeline runs default to
//!   `gate`).
//!   Thresholds are chosen on `dev`; a holdout is run once, with them frozen
//!   (docs/benchmarks/vocabulary.md).
//! - `LOCAL_VOICE_DEVICE`: a GPU key as `bench_stt --list-devices` prints it. Without it the
//!   GPU whose name contains "NVIDIA" is used; there is no fallback to another device.
//! - `LOCAL_VOICE_VOCAB_REDECODE=1`: ignore `decodes.json`, the cache of decoded text.
//! - `LOCAL_VOICE_VOCAB_PARAMS=grid`: sweep the grid in the corpus run too. The grid is the
//!   known-word guard's; `LOCAL_VOICE_VOCAB_GRID=thresholds` sweeps the other thresholds.
//! - `LOCAL_VOICE_VOCAB_LISTS=<file>`: corpus run with these lists, one per line, terms
//!   separated by tabs or commas (S2 uses lists from real captures).
//! - `LOCAL_VOICE_VOCAB_LEARNED=<n>`: corpus run with `n` learned words beside the 100-term list
//!   (S4): as the app assembles them, learned words alone, and all of them uncapped.
//!
//! Run: `cargo test --lib vocabulary::bench::<name> -- --ignored --nocapture`.

use super::active::boost_terms;
use super::active::{second_pass, Ticket};
use super::correct::{Corrector, Params, DEFAULT_PARAMS};
use super::terms::{fold, is_common, normalize_term, spoken_parts};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;
use transcribe_cpp::{Backend, Device, DeviceType, Model, ModelOptions, RunOptions, Session};

/// List sizes the bench decodes with.
const SIZES: [usize; 4] = [25, 50, 100, 200];
/// The size the S1 gates read.
pub(crate) const GATE_SIZE: usize = 100;
const SEED: u64 = 7;

/// Clip id to its list at each size.
pub(crate) type Lists = HashMap<String, BTreeMap<usize, Vec<String>>>;
/// Config, params, list size and language (`all` pools both).
type AggKey = (String, String, usize, String);

#[derive(Deserialize)]
pub(crate) struct Manifest {
    terms: Vec<TermEntry>,
    distractors: Vec<String>,
    pub(crate) clips: Vec<Clip>,
}

#[derive(Deserialize)]
struct TermEntry {
    term: String,
    half: String,
    /// Sounds like a common word by design (Tadhg, Xabier): reported apart, and out of the
    /// Spanish recall gate (spec 7.6).
    #[serde(default)]
    homophone: bool,
}

/// A clip. The manifest's `voice`, `kokoro_lang`, `say` and `screen` are for the generator.
#[derive(Deserialize, Clone)]
pub(crate) struct Clip {
    pub(crate) id: String,
    pub(crate) lang: String,
    pub(crate) half: String,
    class: String,
    pub(crate) text: String,
    /// Listed terms the clip says.
    pub(crate) terms: Vec<String>,
    /// Listed terms the clip does not say (the near-collision term of a neutral clip).
    #[serde(default)]
    listed: Vec<String>,
    /// A real-voice clip's fixture clip: same sentence, terms and lists ([`real_clips`]).
    #[serde(skip)]
    source: Option<String>,
}

pub(crate) fn manifest() -> Manifest {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/vocab_fixtures.json");
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let manifest: Manifest = serde_json::from_str(&raw).expect("the manifest parses");
    let half_of: HashMap<&str, &str> = manifest
        .terms
        .iter()
        .map(|t| (t.term.as_str(), t.half.as_str()))
        .collect();
    for clip in &manifest.clips {
        for term in &clip.terms {
            assert_eq!(
                half_of.get(term.as_str()),
                Some(&clip.half.as_str()),
                "{}",
                clip.id
            );
        }
        // A listed term the clip does not say is from its own half too, so no half's terms
        // leak into another's lists. The others are near-collision words from the corrector
        // tests ("Handy", "README"), in no half.
        for term in &clip.listed {
            if let Some(half) = half_of.get(term.as_str()) {
                assert_eq!(half, &clip.half.as_str(), "{}: {term}", clip.id);
            }
        }
    }
    let mut manifest = manifest;
    let recorded = std::fs::read_dir(vocab_dir().join("clips"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            name.strip_suffix(".wav").map(str::to_string)
        });
    let real = real_clips(&manifest.clips, &real_voice_sources(), recorded);
    manifest.clips.extend(real);
    manifest
}

/// The fixture clips the real-voice kit asks for (`scripts/vocab_real_voice.json`).
fn real_voice_sources() -> Vec<String> {
    #[derive(Deserialize)]
    struct Kit {
        clips: Vec<String>,
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/vocab_real_voice.json");
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str::<Kit>(&raw)
        .expect("the real-voice kit parses")
        .clips
}

/// Real-voice clips (spec 7.5): each recording `real_<speaker>_<clip id>` of a kit clip becomes a
/// clip of the half `real`, saying what its fixture clip says. `speaker` is letters and digits.
fn real_clips(
    fixtures: &[Clip],
    sources: &[String],
    recorded: impl Iterator<Item = String>,
) -> Vec<Clip> {
    let mut real: Vec<Clip> = recorded
        .filter_map(|id| {
            let (speaker, source) = id.strip_prefix("real_")?.split_once('_')?;
            if speaker.is_empty() || !speaker.chars().all(|c| c.is_ascii_alphanumeric()) {
                return None;
            }
            if !sources.iter().any(|s| s == source) {
                return None;
            }
            let fixture = fixtures.iter().find(|c| c.id == source)?;
            Some(Clip {
                id: id.clone(),
                half: "real".to_string(),
                source: Some(source.to_string()),
                ..fixture.clone()
            })
        })
        .collect();
    real.sort_by(|a, b| a.id.cmp(&b.id));
    real
}

pub(crate) fn vocab_dir() -> PathBuf {
    std::env::var_os("LOCAL_VOICE_VOCAB_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("../.bench/vocab"))
}

pub(crate) fn half_filter(default: &str) -> String {
    let half = std::env::var("LOCAL_VOICE_VOCAB_HALF").unwrap_or_else(|_| default.to_string());
    assert!(
        ["tune", "gate", "dev", "holdout", "holdout2", "real", "all"].contains(&half.as_str()),
        "LOCAL_VOICE_VOCAB_HALF is tune, gate, dev, holdout, holdout2, real or all"
    );
    half
}

/// Whether a clip of `half` is in the `filter` half. `dev` is the tune and gate halves together:
/// the data thresholds may be chosen on. `all` is every synthetic clip: real-voice recordings come
/// only with `real`, so earlier `all` results stay reproducible.
pub(crate) fn in_half(half: &str, filter: &str) -> bool {
    (filter == "all" && half != "real")
        || half == filter
        || (filter == "dev" && matches!(half, "tune" | "gate"))
}

/// The known-word guard grid (Task 6, fix round 2): the guard off, then a Zipf floor and a
/// minimum length, with the other thresholds at `DEFAULT_PARAMS`.
/// `LOCAL_VOICE_VOCAB_GRID=thresholds` sweeps the iteration 1-4 threshold grid instead.
fn grid() -> Vec<Params> {
    if std::env::var("LOCAL_VOICE_VOCAB_GRID").as_deref() == Ok("thresholds") {
        return threshold_grid();
    }
    let mut grid = vec![Params {
        min_known_zipf: f64::INFINITY,
        ..DEFAULT_PARAMS
    }];
    for min_known_zipf in [1.5, 2.0, 2.5, 3.0] {
        for min_known_letters in [4, 5, 6] {
            grid.push(Params {
                min_known_zipf,
                min_known_letters,
                ..DEFAULT_PARAMS
            });
        }
    }
    grid
}

/// `max_key_distance_long` 0 or 1, four spelling bounds, and with keys one edit apart, three
/// tighter spelling bounds (never looser than the main one). The known-word guard is off, as it
/// was in iterations 1-4, so the grid reproduces them.
fn threshold_grid() -> Vec<Params> {
    let mut grid = Vec::new();
    for max_key_distance_long in [0, 1] {
        for max_spelling_distance in [0.34, 0.4, 0.5, 0.55] {
            let near: &[f64] = if max_key_distance_long == 0 {
                &[0.4]
            } else {
                &[0.34, 0.4, 0.45]
            };
            for &near in near {
                if near > max_spelling_distance && max_key_distance_long == 1 {
                    continue;
                }
                grid.push(Params {
                    max_key_distance_long,
                    max_spelling_distance,
                    max_spelling_distance_near_key: near.min(max_spelling_distance),
                    min_known_zipf: f64::INFINITY,
                    ..DEFAULT_PARAMS
                });
            }
        }
    }
    grid
}

fn params_label(p: &Params) -> String {
    let guard = if p.min_known_zipf.is_finite() {
        format!("z{:.1}/l{}", p.min_known_zipf, p.min_known_letters)
    } else {
        "z-".to_string()
    };
    format!(
        "k{}/s{:.2}/n{:.2}/{guard}",
        p.max_key_distance_long, p.max_spelling_distance, p.max_spelling_distance_near_key
    )
}

/// SplitMix64: a small, fixed generator so the lists never change with a dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            items.swap(i, j);
        }
    }
}

/// `must`, then distractors not already in it, up to `size`, in random order.
fn make_list(must: &[String], distractors: &[String], size: usize, rng: &mut Rng) -> Vec<String> {
    let mut list: Vec<String> = Vec::with_capacity(size);
    for term in must {
        if !list.iter().any(|l| fold(l) == fold(term)) {
            list.push(term.clone());
        }
    }
    let mut pool: Vec<&String> = distractors
        .iter()
        .filter(|d| !list.iter().any(|l| fold(l) == fold(d)))
        .collect();
    rng.shuffle(&mut pool);
    let need = size.saturating_sub(list.len());
    assert!(
        pool.len() >= need,
        "{} distractors, {need} needed",
        pool.len()
    );
    list.extend(pool.into_iter().take(need).cloned());
    rng.shuffle(&mut list);
    list
}

/// Every clip's list at every size: the clip's terms and listed terms plus distractors, drawn
/// in manifest order from one seed-7 stream, so a list does not depend on the half that runs.
pub(crate) fn clip_lists(manifest: &Manifest) -> Lists {
    let mut rng = Rng(SEED);
    // Real-voice clips get their fixture clip's lists, so the two compare like for like, and
    // draw nothing: the fixture clips' lists don't depend on what was recorded.
    let mut lists: Lists = manifest
        .clips
        .iter()
        .filter(|clip| clip.source.is_none())
        .map(|clip| {
            let must: Vec<String> = clip.terms.iter().chain(&clip.listed).cloned().collect();
            let lists = SIZES
                .iter()
                .map(|&size| {
                    (
                        size,
                        make_list(&must, &manifest.distractors, size, &mut rng),
                    )
                })
                .collect();
            (clip.id.clone(), lists)
        })
        .collect();
    for clip in &manifest.clips {
        if let Some(source) = &clip.source {
            let copied = lists[source].clone();
            lists.insert(clip.id.clone(), copied);
        }
    }
    lists
}

// ---------------------------------------------------------------------------------------------
// The model

fn label(device: &Device) -> &str {
    if device.description.is_empty() {
        &device.name
    } else {
        &device.description
    }
}

/// The key `bench_stt --list-devices` prints (`engine_supervisor::protocol::device_key`).
fn key_of(device: &Device) -> String {
    let identity = match device.device_id.as_deref() {
        Some(id) => ("id", id),
        None => ("name", device.name.as_str()),
    };
    serde_json::to_string(&(&device.kind, identity.0, identity.1)).expect("a device key")
}

/// Loads Parakeet on the NVIDIA GPU (or `LOCAL_VOICE_DEVICE`), the way `bench_stt` does for a
/// saved GPU choice: `Backend::Auto` plus that exact device. Panics rather than fall back.
pub(crate) fn load_model() -> Model {
    let path = std::env::var("LOCAL_VOICE_MODEL").expect("set LOCAL_VOICE_MODEL to the GGUF");
    transcribe_cpp::init_backends_default().expect("transcribe.cpp backends initialize");
    let gpus: Vec<Device> = transcribe_cpp::devices()
        .into_iter()
        .filter(|d| matches!(d.device_type, DeviceType::Gpu | DeviceType::Igpu))
        .collect();
    let device = match std::env::var("LOCAL_VOICE_DEVICE") {
        Ok(key) => gpus
            .into_iter()
            .find(|d| key_of(d) == key)
            .unwrap_or_else(|| panic!("no GPU has the key {key}; see bench_stt --list-devices")),
        Err(_) => {
            let mut nvidia: Vec<Device> = gpus
                .into_iter()
                .filter(|d| label(d).contains("NVIDIA"))
                .collect();
            assert_eq!(
                nvidia.len(),
                1,
                "expected exactly one NVIDIA GPU; set LOCAL_VOICE_DEVICE to a key"
            );
            nvidia.pop().unwrap()
        }
    };
    let wanted = label(&device).to_string();
    println!("device: {wanted} key={}", key_of(&device));
    let started = Instant::now();
    let model = Model::load_with(
        &path,
        &ModelOptions {
            backend: Backend::Auto,
            device: Some(device),
            ..Default::default()
        },
    )
    .expect("the model loads");
    let bound = model.device().expect("the model reports its device");
    assert_eq!(label(&bound), wanted, "the model is not on the chosen GPU");
    println!(
        "bound: {} [{}], load {} ms",
        label(&bound),
        model.backend(),
        started.elapsed().as_millis()
    );
    model
}

pub(crate) fn read_wav(path: &Path) -> Vec<f32> {
    let mut reader = hound::WavReader::open(path).unwrap_or_else(|e| {
        panic!(
            "{}: {e}; run scripts/make_vocab_fixtures.py first",
            path.display()
        )
    });
    let spec = reader.spec();
    assert_eq!(
        (spec.sample_rate, spec.channels),
        (16_000, 1),
        "{}",
        path.display()
    );
    reader
        .samples::<i16>()
        .map(|s| s.expect("a 16-bit sample") as f32 / 32768.0)
        .collect()
}

pub(crate) fn run(session: &mut Session, pcm: &[f32], vocabulary: &[String]) -> String {
    let options = RunOptions {
        vocabulary: vocabulary.to_vec(),
        ..Default::default()
    };
    session
        .run(pcm, &options)
        .expect("decode")
        .text
        .trim()
        .to_string()
}

fn fnv(parts: &[&[u8]]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for part in parts {
        for byte in part.iter().chain(&[0xff]) {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// A clip's decodes: without a list, and with the boost at each size.
struct Decoded {
    base: String,
    boosted: BTreeMap<usize, String>,
}

/// Decodes `clips`, reusing `decodes.json` where the clip audio and the list are unchanged.
/// The model loads only if something is missing.
fn decode_clips(clips: &[&Clip], lists: &Lists) -> HashMap<String, Decoded> {
    let dir = vocab_dir();
    let cache_path = dir.join("decodes.json");
    let mut cache: BTreeMap<String, String> = match std::fs::read_to_string(&cache_path) {
        Ok(raw) if std::env::var_os("LOCAL_VOICE_VOCAB_REDECODE").is_none() => {
            serde_json::from_str(&raw).expect("decodes.json parses")
        }
        _ => BTreeMap::new(),
    };
    let mut session: Option<(Model, Session)> = None;
    let mut times_ms: Vec<f64> = Vec::new();
    let mut out = HashMap::new();
    for clip in clips {
        let wav = dir.join("clips").join(format!("{}.wav", clip.id));
        let pcm = read_wav(&wav);
        let audio: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut decode = |list: &[String]| -> String {
            let joined = list.join("\n");
            let key = format!(
                "{}|{}|{:016x}",
                clip.id,
                list.len(),
                fnv(&[&audio, joined.as_bytes()])
            );
            if let Some(text) = cache.get(&key) {
                return text.clone();
            }
            let (_, s) = session.get_or_insert_with(|| {
                let model = load_model();
                let mut s = model.session().expect("a session");
                run(&mut s, &pcm, &[]); // warm-up
                (model, s)
            });
            let started = Instant::now();
            let text = run(s, &pcm, list);
            times_ms.push(started.elapsed().as_secs_f64() * 1000.0);
            cache.insert(key, text.clone());
            text
        };
        let base = decode(&[]);
        let boosted = lists[&clip.id]
            .iter()
            .map(|(&size, list)| (size, decode(&boost_terms(list.clone()))))
            .collect();
        out.insert(clip.id.clone(), Decoded { base, boosted });
    }
    if !times_ms.is_empty() {
        times_ms.sort_by(f64::total_cmp);
        println!(
            "decoded {} runs: p50 {:.0} ms, max {:.0} ms",
            times_ms.len(),
            times_ms[times_ms.len() / 2],
            times_ms[times_ms.len() - 1]
        );
        std::fs::write(&cache_path, serde_json::to_string_pretty(&cache).unwrap())
            .expect("decodes.json writes");
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Scoring

/// Occurrences of `term` exactly as spelled, with no letter or digit right before or after.
pub(crate) fn count_term(text: &str, term: &str) -> usize {
    let mut count = 0;
    let mut from = 0;
    while let Some(i) = text[from..].find(term) {
        let start = from + i;
        let end = start + term.len();
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        if !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric) {
            count += 1;
        }
        from = start + term.chars().next().map_or(1, char::len_utf8);
    }
    count
}

/// Byte ranges of the occurrences `count_term` counts.
fn term_spans(text: &str, term: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut from = 0;
    while let Some(i) = text[from..].find(term) {
        let start = from + i;
        let end = start + term.len();
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        if !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric) {
            spans.push((start, end));
        }
        from = start + term.chars().next().map_or(1, char::len_utf8);
    }
    spans
}

/// A word for WER: lowercase, letters, digits and apostrophes, with its byte range.
struct Word {
    norm: String,
    start: usize,
    end: usize,
}

fn words(text: &str) -> Vec<Word> {
    let is_word = |c: char| c.is_alphanumeric() || c == '\'' || c == '’';
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    let push = |s: usize, e: usize, out: &mut Vec<Word>| {
        let raw = text[s..e].replace('’', "'");
        let norm = raw.trim_matches('\'').to_lowercase();
        if !norm.is_empty() {
            out.push(Word {
                norm,
                start: s,
                end: e,
            });
        }
    };
    for (i, c) in text.char_indices() {
        if is_word(c) {
            start.get_or_insert(i);
        } else if let Some(s) = start.take() {
            push(s, i, &mut out);
        }
    }
    if let Some(s) = start {
        push(s, text.len(), &mut out);
    }
    out
}

/// A word alignment of a hypothesis against the reference (Levenshtein, with backtrace).
struct Alignment {
    /// Reference word recognized exactly.
    ok: Vec<bool>,
    /// The hypothesis word a reference word was matched or substituted with.
    to_hyp: Vec<Option<usize>>,
    /// Per inserted word, the index of the reference word it comes before.
    insertions: Vec<usize>,
}

fn align(r: &[Word], h: &[Word]) -> Alignment {
    let (n, m) = (r.len(), h.len());
    let mut d = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=n {
        for j in 1..=m {
            let sub = d[i - 1][j - 1] + usize::from(r[i - 1].norm != h[j - 1].norm);
            d[i][j] = sub.min(d[i - 1][j] + 1).min(d[i][j - 1] + 1);
        }
    }
    let mut a = Alignment {
        ok: vec![false; n],
        to_hyp: vec![None; n],
        insertions: Vec::new(),
    };
    let (mut i, mut j) = (n, m);
    while i > 0 || j > 0 {
        if i > 0 && j > 0 {
            let same = r[i - 1].norm == h[j - 1].norm;
            if d[i][j] == d[i - 1][j - 1] + usize::from(!same) {
                a.ok[i - 1] = same;
                a.to_hyp[i - 1] = Some(j - 1);
                i -= 1;
                j -= 1;
                continue;
            }
        }
        if i > 0 && d[i][j] == d[i - 1][j] + 1 {
            i -= 1;
        } else {
            a.insertions.push(i);
            j -= 1;
        }
    }
    a
}

/// Word errors of `hypothesis` against `reference` (substitutions, deletions and insertions of
/// the same normalisation the vocabulary bench scores with) and the reference's word count.
pub(crate) fn word_errors(reference: &str, hypothesis: &str) -> (usize, usize) {
    let (r, h) = (words(reference), words(hypothesis));
    let a = align(&r, &h);
    let errors = a.ok.iter().filter(|&&ok| !ok).count() + a.insertions.len();
    (errors, r.len())
}

/// A listed term's occurrence in a clip's reference.
struct Occurrence {
    term: String,
    /// Which of this term's occurrences it is (0 for the first).
    nth: usize,
    homophone: bool,
    /// The baseline decode lacks the term's first two folded letters at its place.
    first_sound: bool,
    /// The baseline decode has a common word at the start or end of its place, in another
    /// spelling than the term's (what the phonetic rule never matches).
    collision: bool,
}

/// What a clip's reference says, and how the baseline decode heard it.
struct PreparedClip<'a> {
    clip: &'a Clip,
    reference: Vec<Word>,
    /// Reference words that belong to a listed term the clip says.
    term_word: Vec<bool>,
    occurrences: Vec<Occurrence>,
    base_ok: Vec<bool>,
    base_text: &'a str,
}

fn letters(s: &str) -> String {
    fold(s).chars().filter(|c| c.is_alphabetic()).collect()
}

fn alnum(s: &str) -> String {
    fold(s).chars().filter(|c| c.is_alphanumeric()).collect()
}

fn prepare<'a>(clip: &'a Clip, base: &'a str, homophones: &[&str]) -> PreparedClip<'a> {
    let reference = words(&clip.text);
    let base_words = words(base);
    let base_alignment = align(&reference, &base_words);
    let mut term_word = vec![false; reference.len()];
    let mut occurrences = Vec::new();
    for term in &clip.terms {
        for (nth, (s, e)) in term_spans(&clip.text, term).into_iter().enumerate() {
            let covered: Vec<usize> = (0..reference.len())
                .filter(|&w| reference[w].start < e && reference[w].end > s)
                .collect();
            for &w in &covered {
                term_word[w] = true;
            }
            let heard: Vec<&Word> = covered
                .iter()
                .filter_map(|&w| base_alignment.to_hyp[w].map(|j| &base_words[j]))
                .collect();
            let heard_text: String = heard.iter().map(|w| w.norm.as_str()).collect();
            let prefix: String = letters(term).chars().take(2).collect();
            let first_sound = !letters(&heard_text).starts_with(&prefix);
            let collision = match (heard.first(), heard.last()) {
                (Some(first), Some(last)) => {
                    (is_common(&first.norm) || is_common(&last.norm))
                        && alnum(&heard_text) != alnum(term)
                }
                _ => false,
            };
            occurrences.push(Occurrence {
                term: term.clone(),
                nth,
                homophone: homophones.contains(&term.as_str()),
                first_sound,
                collision,
            });
        }
    }
    PreparedClip {
        clip,
        reference,
        term_word,
        occurrences,
        base_ok: base_alignment.ok,
        base_text: base,
    }
}

/// One output's score against its clip.
#[derive(Default)]
struct Score {
    /// Per occurrence of a term the clip says: whether the output has it, spelled as listed.
    hits: Vec<bool>,
    /// Listed terms in the output more often than in the reference and in the baseline decode.
    insertions: usize,
    /// Of those, the ones that are by design rather than wrong: a My-word compound of common
    /// words ("local storage" as `localStorage`), said as its words. Not in `insertions`.
    by_design: usize,
    nonterm_errors: usize,
    nonterm_words: usize,
    repaired: usize,
    damaged: usize,
}

fn score(p: &PreparedClip, out: &str, list: &[String]) -> Score {
    let hyp = words(out);
    let a = align(&p.reference, &hyp);
    let hits = p
        .occurrences
        .iter()
        .map(|o| o.nth < count_term(out, &o.term))
        .collect();
    let mut s = Score {
        hits,
        ..Default::default()
    };
    for t in list {
        let allowed = count_term(&p.clip.text, t).max(count_term(p.base_text, t));
        let extra = count_term(out, t).saturating_sub(allowed);
        if extra > 0 && said_as_common_words(&p.clip.text, t) {
            s.by_design += extra;
        } else {
            s.insertions += extra;
        }
    }
    for (i, &term) in p.term_word.iter().enumerate() {
        if !term {
            s.nonterm_words += 1;
            s.nonterm_errors += usize::from(!a.ok[i]);
        }
        s.repaired += usize::from(!p.base_ok[i] && a.ok[i]);
        s.damaged += usize::from(p.base_ok[i] && !a.ok[i]);
    }
    // An inserted word next to a term word belongs to the term ("Hal Cyra" for Halcyra).
    for &before in &a.insertions {
        let next_is_term = p.term_word.get(before).copied().unwrap_or(false);
        let prev_is_term = before > 0 && p.term_word[before - 1];
        if !next_is_term && !prev_is_term {
            s.nonterm_errors += 1;
        }
    }
    s
}

/// Whether `term` is a compound of common words (`localStorage`) and `text` says those words
/// in a row: the corrector's same-letters rule then writes the term by design (a listed My
/// word applies as listed).
fn said_as_common_words(text: &str, term: &str) -> bool {
    let parts: Vec<String> = spoken_parts(term).iter().map(|p| fold(p)).collect();
    if parts.len() < 2 || !parts.iter().all(|p| is_common(p)) {
        return false;
    }
    let said: Vec<String> = words(text).iter().map(|w| fold(&w.norm)).collect();
    said.windows(parts.len()).any(|w| w == parts.as_slice())
}

/// The manifest's own checks: every clip's terms, said or only listed, keep to its half.
#[test]
fn the_manifest_keeps_its_halves_apart() {
    let manifest = manifest();
    assert!(manifest.clips.iter().any(|c| !c.listed.is_empty()));
}

/// The real-voice kit asks for 40 holdout2 clips, and a recording becomes a clip only when its
/// name is `real_<speaker>_<kit clip>` with a plain speaker name.
#[test]
fn real_voice_recordings_say_their_kit_clips() {
    let fixtures = manifest().clips;
    let sources = real_voice_sources();
    assert_eq!(sources.len(), 40);
    for source in &sources {
        let clip = fixtures.iter().find(|c| &c.id == source).expect(source);
        assert_eq!(clip.half, "holdout2", "{source}");
    }
    let not_in_kit = fixtures
        .iter()
        .find(|c| c.half == "holdout2" && !sources.contains(&c.id))
        .unwrap();
    let recorded = [
        "real_owner_h2_term_en_01".to_string(),
        "real_friend2_h2_term_en_01".to_string(),
        format!("real_owner_{}", not_in_kit.id),
        "real_owner_no_such_clip".to_string(),
        "real__h2_term_en_01".to_string(),
        "real_ow-ner_h2_term_en_01".to_string(),
        "h2_term_en_01".to_string(),
    ];
    let real = real_clips(&fixtures, &sources, recorded.into_iter());
    let ids: Vec<&str> = real.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        ["real_friend2_h2_term_en_01", "real_owner_h2_term_en_01"]
    );
    let fixture = fixtures.iter().find(|c| c.id == "h2_term_en_01").unwrap();
    for clip in &real {
        assert_eq!(clip.half, "real");
        assert_eq!(clip.source.as_deref(), Some("h2_term_en_01"));
        assert_eq!(
            (&clip.text, &clip.terms, &clip.listed, &clip.lang),
            (
                &fixture.text,
                &fixture.terms,
                &fixture.listed,
                &fixture.lang
            )
        );
    }
}

/// A recording gets its fixture clip's lists and leaves every other clip's lists as they were;
/// `all` stays synthetic.
#[test]
fn real_clips_get_their_fixture_lists_and_stay_out_of_all() {
    let mut manifest = manifest();
    manifest.clips.retain(|c| c.source.is_none());
    let before = clip_lists(&manifest);
    let fixture = manifest
        .clips
        .iter()
        .find(|c| c.id == "h2_term_en_01")
        .unwrap()
        .clone();
    manifest.clips.push(Clip {
        id: "real_owner_h2_term_en_01".to_string(),
        half: "real".to_string(),
        source: Some(fixture.id.clone()),
        ..fixture
    });
    let after = clip_lists(&manifest);
    assert_eq!(after["real_owner_h2_term_en_01"], after["h2_term_en_01"]);
    for (id, lists) in &before {
        assert_eq!(&after[id], lists, "{id}");
    }
    assert!(in_half("real", "real"));
    assert!(!in_half("real", "all"));
    assert!(in_half("holdout2", "all"));
    assert!(!in_half("real", "holdout2"));
}

#[test]
fn compounds_said_as_their_words_are_by_design() {
    assert!(said_as_common_words(
        "Local storage units are cheap.",
        "localStorage"
    ));
    assert!(!said_as_common_words(
        "Local units are cheap.",
        "localStorage"
    ));
    assert!(!said_as_common_words("Vukovar is a town.", "Vukovic"));
    // Not all parts common: an ordinary insertion.
    assert!(!said_as_common_words("Run bench stt now.", "bench_stt"));
}

fn wilson(hits: usize, n: usize) -> (f64, f64) {
    if n == 0 {
        return (0.0, 0.0);
    }
    let (h, n) = (hits as f64, n as f64);
    let z = 1.96f64;
    let p = h / n;
    let denom = 1.0 + z * z / n;
    let center = (p + z * z / (2.0 * n)) / denom;
    let half = z * (p * (1.0 - p) / n + z * z / (4.0 * n * n)).sqrt() / denom;
    ((center - half).max(0.0), (center + half).min(1.0))
}

fn pct(hits: usize, n: usize) -> String {
    if n == 0 {
        return "-".to_string();
    }
    let (lo, hi) = wilson(hits, n);
    format!(
        "{hits}/{n} {:.1}% [{:.1}-{:.1}]",
        100.0 * hits as f64 / n as f64,
        100.0 * lo,
        100.0 * hi
    )
}

fn p95(values: &mut [u64]) -> u64 {
    if values.is_empty() {
        return 0;
    }
    values.sort_unstable();
    values[((values.len() as f64 * 0.95).ceil() as usize).saturating_sub(1)]
}

/// Totals over a group of clips for one configuration.
#[derive(Default)]
struct Agg {
    hits: usize,
    total: usize,
    /// Recall without the homophone terms.
    hits_nh: usize,
    total_nh: usize,
    homophone: (usize, usize),
    first_sound: (usize, usize),
    collision: (usize, usize),
    /// Neither a first-sound error nor a collision in the baseline.
    rest: (usize, usize),
    /// Wrong insertions in clips that say no listed term (neutral and control).
    ins_neutral: usize,
    /// By-design compound insertions (`Score::by_design`) in those clips.
    design_neutral: usize,
    ins_all: usize,
    nonterm_errors: usize,
    nonterm_words: usize,
    repaired: usize,
    damaged: usize,
    correct_us: Vec<u64>,
}

impl Agg {
    fn add(&mut self, p: &PreparedClip, s: &Score, us: Option<u64>) {
        for (o, &hit) in p.occurrences.iter().zip(&s.hits) {
            let h = usize::from(hit);
            self.hits += h;
            self.total += 1;
            if o.homophone {
                self.homophone.0 += h;
                self.homophone.1 += 1;
            } else {
                self.hits_nh += h;
                self.total_nh += 1;
            }
            if o.first_sound {
                self.first_sound.0 += h;
                self.first_sound.1 += 1;
            }
            if o.collision {
                self.collision.0 += h;
                self.collision.1 += 1;
            }
            if !o.first_sound && !o.collision {
                self.rest.0 += h;
                self.rest.1 += 1;
            }
        }
        if p.clip.terms.is_empty() {
            self.ins_neutral += s.insertions;
            self.design_neutral += s.by_design;
        }
        self.ins_all += s.insertions;
        self.nonterm_errors += s.nonterm_errors;
        self.nonterm_words += s.nonterm_words;
        self.repaired += s.repaired;
        self.damaged += s.damaged;
        if let Some(us) = us {
            self.correct_us.push(us);
        }
    }

    fn wer(&self) -> f64 {
        100.0 * self.nonterm_errors as f64 / self.nonterm_words.max(1) as f64
    }
}

fn csv_field(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// Spec 7.2: decode, sweep and score. See the module docs.
#[test]
#[ignore]
fn vocabulary_bench_on_device() {
    let manifest = manifest();
    let half = half_filter("all");
    let lists = clip_lists(&manifest);
    let clips: Vec<&Clip> = manifest
        .clips
        .iter()
        .filter(|c| in_half(&c.half, &half))
        .collect();
    let homophones: Vec<&str> = manifest
        .terms
        .iter()
        .filter(|t| t.homophone)
        .map(|t| t.term.as_str())
        .collect();
    println!("half: {half}, {} clips", clips.len());
    let decoded = decode_clips(&clips, &lists);
    let prepared: Vec<PreparedClip> = clips
        .iter()
        .map(|c| prepare(c, &decoded[&c.id].base, &homophones))
        .collect();

    // (config, params, size, lang) -> totals; "all" pools both languages.
    let mut aggs: BTreeMap<AggKey, Agg> = BTreeMap::new();
    let mut csv = String::from(
        "config,params,size,clip,class,text,recall_hits,recall_total,wrong_insertions,\
         nonterm_wer,repaired,damaged,correct_us\n",
    );
    let mut failures: Vec<String> = Vec::new();
    let grid = grid();
    let focus = params_label(&DEFAULT_PARAMS);
    for p in &prepared {
        let clip = p.clip;
        let d = &decoded[&clip.id];
        for &size in &SIZES {
            let list = &lists[&clip.id][&size];
            let boosted = &d.boosted[&size];
            let mut rows: Vec<(&str, String, String, Option<u64>)> = vec![
                ("none", "-".into(), d.base.clone(), None),
                ("boost", "-".into(), boosted.clone(), None),
            ];
            for params in &grid {
                for (config, input) in [("correct", &d.base), ("boost+correct", boosted)] {
                    let started = Instant::now();
                    let out = Corrector::new(list, *params).apply(input);
                    let us = started.elapsed().as_micros() as u64;
                    rows.push((config, params_label(params), out, Some(us)));
                }
            }
            for (config, plabel, out, us) in rows {
                let s = score(p, &out, list);
                for lang in [clip.lang.as_str(), "all"] {
                    aggs.entry((config.to_string(), plabel.clone(), size, lang.to_string()))
                        .or_default()
                        .add(p, &s, us);
                }
                let hits = s.hits.iter().filter(|&&h| h).count();
                let _ = writeln!(
                    csv,
                    "{config},{plabel},{size},{},{},{},{hits},{},{},{:.4},{},{},{}",
                    clip.id,
                    clip.class,
                    csv_field(&out),
                    s.hits.len(),
                    s.insertions,
                    s.nonterm_errors as f64 / s.nonterm_words.max(1) as f64,
                    s.repaired,
                    s.damaged,
                    us.unwrap_or(0)
                );
                let watched = (config == "boost+correct" || config == "correct")
                    && plabel == focus
                    && (size == GATE_SIZE || (size == 200 && s.insertions > 0));
                if watched && (hits < s.hits.len() || s.insertions > 0 || s.by_design > 0) {
                    let missed: Vec<&str> = p
                        .occurrences
                        .iter()
                        .zip(&s.hits)
                        .filter(|(_, &h)| !h)
                        .map(|(o, _)| o.term.as_str())
                        .collect();
                    failures.push(format!(
                        "{config} size {size} {} [{} {}] missed {:?} insertions {} by design {}\n    ref:   {}\n    base:  {}\n    boost: {}\n    out:   {}",
                        clip.id, clip.class, clip.lang, missed, s.insertions, s.by_design,
                        clip.text, d.base, boosted, out
                    ));
                }
            }
        }
    }
    let csv_path = vocab_dir().join("results.csv");
    std::fs::write(&csv_path, csv).expect("results.csv writes");

    println!(
        "\n{:<14} {:<24} {:>4} {:<4} {:<26} {:<26} {:>5} {:>5} {:>7} {:>5} {:>5} {:>7}",
        "config",
        "params",
        "size",
        "lang",
        "recall [Wilson 95%]",
        "recall w/o homophones",
        "insN",
        "insA",
        "ntWER%",
        "rep",
        "dmg",
        "p95 us"
    );
    for ((config, plabel, size, lang), agg) in aggs.iter_mut() {
        println!(
            "{config:<14} {plabel:<24} {size:>4} {lang:<4} {:<26} {:<26} {:>5} {:>5} {:>7.2} {:>5} {:>5} {:>7}",
            pct(agg.hits, agg.total),
            pct(agg.hits_nh, agg.total_nh),
            agg.ins_neutral,
            agg.ins_all,
            agg.wer(),
            agg.repaired,
            agg.damaged,
            p95(&mut agg.correct_us)
        );
    }

    println!("\nRecall by baseline error type (size {GATE_SIZE}, all languages):");
    println!(
        "{:<14} {:<24} {:<22} {:<22} {:<22} {:<22}",
        "config",
        "params",
        "first-sound error",
        "common-word collision",
        "neither",
        "homophone terms"
    );
    for ((config, plabel, size, lang), agg) in &aggs {
        if *size == GATE_SIZE && lang == "all" {
            println!(
                "{config:<14} {plabel:<24} {:<22} {:<22} {:<22} {:<22}",
                pct(agg.first_sound.0, agg.first_sound.1),
                pct(agg.collision.0, agg.collision.1),
                pct(agg.rest.0, agg.rest.1),
                pct(agg.homophone.0, agg.homophone.1)
            );
        }
    }

    // The S1 gates (spec 7.6) at size 100, boost plus corrector, for every grid point.
    println!("\nS1 gate view (size {GATE_SIZE}; half {half}):");
    let key = |config: &str, plabel: &str, size: usize, lang: &str| -> AggKey {
        (
            config.to_string(),
            plabel.to_string(),
            size,
            lang.to_string(),
        )
    };
    let base_wer = aggs[&key("none", "-", GATE_SIZE, "all")].wer();
    for config in ["boost+correct", "correct"] {
        for params in &grid {
            let plabel = params_label(params);
            let en = &aggs[&key(config, &plabel, GATE_SIZE, "en")];
            let es = &aggs[&key(config, &plabel, GATE_SIZE, "es")];
            let all = &aggs[&key(config, &plabel, GATE_SIZE, "all")];
            let ins200 = aggs[&key(config, &plabel, 200, "all")].ins_neutral;
            println!(
                "{config:<14} {plabel}: EN {} | ES w/o homophones {} | all {} | ins neutral {} (200 terms: {}), by design {} | ntWER {:.2}% vs base {:.2}%{}",
                pct(en.hits, en.total),
                pct(es.hits_nh, es.total_nh),
                pct(all.hits, all.total),
                all.ins_neutral,
                ins200,
                all.design_neutral,
                all.wer(),
                base_wer,
                if plabel == focus { "  <- DEFAULT_PARAMS" } else { "" }
            );
        }
    }

    println!("\nFailures with DEFAULT_PARAMS ({focus}):");
    for f in &failures {
        println!("{f}");
    }
    println!("\nwrote {}", csv_path.display());
}

/// The corrector's changes to `sentence` that are false: the replaced span and what was
/// written there. Times the corrector into `times_us`.
fn false_changes(
    corrector: &Corrector,
    sentence: &str,
    times_us: &mut Vec<u64>,
) -> Vec<(String, String)> {
    let started = Instant::now();
    let replacements = corrector.replacements(sentence);
    times_us.push(started.elapsed().as_micros() as u64);
    replacements
        .into_iter()
        .filter_map(|(range, written)| {
            let span = &sentence[range];
            // Same letters and digits: the sentence holds the term in another form.
            (alnum(span) != alnum(&written)).then(|| (span.to_string(), written))
        })
        .collect()
}

/// Spec 7.3: the corrector over 5,000 English and 5,000 Spanish Tatoeba sentences with a
/// 100-term list (the half's terms plus distractors), or with `LOCAL_VOICE_VOCAB_LISTS`.
#[test]
#[ignore]
fn overcorrection_on_device() {
    let manifest = manifest();
    let dir = vocab_dir();
    let half = half_filter("gate");
    let from_file = std::env::var("LOCAL_VOICE_VOCAB_LISTS").ok();
    let lists: Vec<Vec<String>> = match &from_file {
        Some(path) => std::fs::read_to_string(path)
            .unwrap_or_else(|e| panic!("{path}: {e}"))
            .lines()
            .map(|line| {
                line.split(['\t', ','])
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(str::to_string)
                    .collect::<Vec<_>>()
            })
            .filter(|list| !list.is_empty())
            .collect(),
        None => {
            let must: Vec<String> = manifest
                .terms
                .iter()
                .filter(|t| in_half(&t.half, &half))
                .map(|t| t.term.clone())
                .collect();
            vec![make_list(
                &must,
                &manifest.distractors,
                GATE_SIZE.max(must.len()),
                &mut Rng(SEED),
            )]
        }
    };
    // S4: learned words beside the list. Labeled lists are gated one by one.
    let learned_count: usize = std::env::var("LOCAL_VOICE_VOCAB_LEARNED")
        .map(|n| n.parse().expect("LOCAL_VOICE_VOCAB_LEARNED is a count"))
        .unwrap_or(0);
    let labeled: Vec<(String, Vec<String>)> = if learned_count > 0 && from_file.is_none() {
        learned_lists(&manifest, &lists[0], learned_count)
    } else {
        lists
            .iter()
            .enumerate()
            .map(|(i, list)| (format!("list {}", i + 1), list.clone()))
            .collect()
    };
    let params_set = match std::env::var("LOCAL_VOICE_VOCAB_PARAMS").as_deref() {
        Ok("grid") => grid(),
        _ => vec![DEFAULT_PARAMS],
    };
    let corpora: Vec<(&str, Vec<String>)> = ["en", "es"]
        .into_iter()
        .map(|lang| {
            let path = dir.join(format!("corpus_{lang}.txt"));
            let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
                panic!(
                    "{}: {e}; run scripts/get_overcorrection_corpus.py",
                    path.display()
                )
            });
            (lang, text.lines().map(str::to_string).collect())
        })
        .collect();
    println!(
        "{} list(s) of {} terms ({}), {} + {} sentences",
        labeled.len(),
        labeled.iter().map(|(_, l)| l.len()).max().unwrap_or(0),
        if from_file.is_some() {
            "from file".to_string()
        } else if learned_count > 0 {
            format!("{half} half + distractors, {learned_count} learned")
        } else {
            format!("{half} half + distractors")
        },
        corpora[0].1.len(),
        corpora[1].1.len()
    );
    for params in &params_set {
        let mut total_false = 0;
        let mut total_sentences = 0;
        let mut times_us = Vec::new();
        for (label, list) in &labeled {
            let corrector = Corrector::new(list, *params);
            let mut list_false = 0;
            let mut list_sentences = 0;
            for (lang, sentences) in &corpora {
                let mut false_count = 0;
                for sentence in sentences {
                    for (span, written) in false_changes(&corrector, sentence, &mut times_us) {
                        false_count += 1;
                        // Terms from real captures are the owner's: print only the span.
                        if from_file.is_some() {
                            println!("  FALSE {lang}: {span:?} | {sentence}");
                        } else {
                            println!("  FALSE {lang}: {span:?} -> {written:?} | {sentence}");
                        }
                    }
                }
                println!(
                    "{} {lang}: {false_count} false changes in {} sentences = {:.2} per 2,000",
                    params_label(params),
                    sentences.len(),
                    false_count as f64 * 2000.0 / sentences.len() as f64
                );
                total_false += false_count;
                total_sentences += sentences.len();
                list_false += false_count;
                list_sentences += sentences.len();
            }
            if labeled.len() > 1 {
                let rate = list_false as f64 * 2000.0 / list_sentences as f64;
                println!(
                    "{label} ({} terms): {list_false} false changes in {list_sentences} sentences = \
                     {rate:.2} per 2,000 (gate <= 1: {})",
                    list.len(),
                    if rate <= 1.0 { "PASS" } else { "FAIL" }
                );
            }
        }
        let rate = total_false as f64 * 2000.0 / total_sentences as f64;
        println!(
            "{}: {total_false} false changes in {total_sentences} sentence runs = {rate:.2} per 2,000 \
             (gate <= 1: {}); corrector p95 {} us per sentence",
            params_label(params),
            if rate <= 1.0 { "PASS" } else { "FAIL" },
            p95(&mut times_us)
        );
    }
}

/// S4's corpus lists: `count` learned words (distractors and terms of any half that the 100-term
/// `list` doesn't hold, in a seeded shuffle) beside `list`, three ways: as the app assembles them
/// (My words first, capped at 100, so the learned words get no room), learned words alone (the
/// newest 100 make the list), and all of them uncapped (what a raised cap would correct toward).
fn learned_lists(manifest: &Manifest, list: &[String], count: usize) -> Vec<(String, Vec<String>)> {
    use super::active::{assemble, Sources};
    let mut pool: Vec<String> = manifest
        .distractors
        .iter()
        .chain(manifest.terms.iter().map(|t| &t.term))
        .filter(|t| !list.iter().any(|l| fold(l) == fold(t)))
        .cloned()
        .collect();
    pool.sort();
    pool.dedup_by(|a, b| fold(a) == fold(b));
    Rng(SEED + 1).shuffle(&mut pool);
    assert!(
        pool.len() >= count,
        "{} words for {count} learned",
        pool.len()
    );
    let learned: Vec<String> = pool.into_iter().take(count).collect();
    let assembled = assemble(&Sources {
        screen: &[],
        recent: &[],
        my_words: list,
        learned: &learned,
    });
    let alone = assemble(&Sources {
        screen: &[],
        recent: &[],
        my_words: &[],
        learned: &learned,
    });
    let uncapped: Vec<String> = list.iter().chain(&learned).cloned().collect();
    vec![
        (
            format!("{} terms + {count} learned, as assembled", list.len()),
            assembled,
        ),
        (format!("{count} learned alone, as assembled"), alone),
        (
            format!("{} terms + {count} learned, uncapped", list.len()),
            uncapped,
        ),
    ]
}

/// Spec 7.6 S4: every near-collision clip (one that says none of its listed terms: the
/// colliding term is on screen, the speech is the real word) replayed 5 times through what a
/// dictation does with "Use words on screen" on: the boost decode, the corrector and the typed
/// hook, with the colliding term as the ticket's screen word, the rest of the clip's 100-term list
/// as My words, and a new window every time. Each clip starts with an empty recently-seen memory;
/// sightings and learned words carry over. The first pass's phonetic fixes are noted on the
/// ticket as the app does, so they give no sighting (spec 5.6 rev 4). Prints the strict count
/// (the target is nothing learned) with what wrote each learned word, and asserts that no word was
/// learned through a phonetic fix, as a common word or as an all-common compound. Env as the
/// bench; `LOCAL_VOICE_VOCAB_HALF` defaults to `all`.
#[test]
#[ignore]
fn learning_replay_on_device() {
    use super::active::{correction_terms_from, decoder_terms_from, ModelKind, VocabularyState};
    use crate::settings::AppSettings;
    use std::time::SystemTime;
    const REPLAYS: usize = 5;

    let manifest = manifest();
    let half = half_filter("all");
    let lists = clip_lists(&manifest);
    let clips: Vec<&Clip> = manifest
        .clips
        .iter()
        .filter(|c| in_half(&c.half, &half) && c.terms.is_empty() && !c.listed.is_empty())
        .collect();
    println!(
        "half: {half}, {} near-collision clips, {REPLAYS} replays",
        clips.len()
    );
    let pcms: Vec<Vec<f32>> = clips
        .iter()
        .map(|c| read_wav(&vocab_dir().join("clips").join(format!("{}.wav", c.id))))
        .collect();
    let dir = tempfile::tempdir().expect("a temporary directory");
    let state = VocabularyState::with_data_dir(dir.path());
    let model = load_model();
    let mut session = model.session().expect("a session");
    run(&mut session, &pcms[0], &[]); // warm-up

    const WRITER_BOOST: &str = "boost";
    const WRITER_PHONETIC: &str = "corrector (phonetic)";
    const WRITER_SAME_LETTERS: &str = "corrector (same letters)";
    // Clip id to the replays whose paste said a listed term.
    let mut said: BTreeMap<String, Vec<String>> = BTreeMap::new();
    // Folded term to what wrote it in each paste that said it.
    let mut writers: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    let mut window = 0u64;
    let started = Instant::now();
    for replay in 1..=REPLAYS {
        for (clip, pcm) in clips.iter().zip(&pcms) {
            state.clear_recent_only();
            let listed: Vec<String> = clip.listed.iter().map(|t| fold(t)).collect();
            let settings = AppSettings {
                custom_words: lists[&clip.id][&GATE_SIZE]
                    .iter()
                    .filter(|t| !listed.contains(&fold(t)))
                    .cloned()
                    .collect(),
                screen_words_enabled: true,
                ..Default::default()
            };
            let ticket = state.begin();
            *ticket.screen.lock().unwrap() = Some(clip.listed.clone());
            window += 1;
            ticket.window.set(window).unwrap();
            let boost = decoder_terms_from(
                Some(&state),
                Some(&ticket),
                &settings,
                ModelKind::PhraseBoost,
            );
            let decoded = run(&mut session, pcm, &boost);
            let terms = correction_terms_from(Some(&state), Some(&ticket), &settings);
            super::active::note_first_pass(Some(&ticket), &decoded, &terms);
            let pasted = super::correct::correct(&decoded, &terms);
            let outcome = state.on_typed_with(
                Some(&ticket),
                &pasted,
                &settings.custom_words,
                Instant::now(),
                SystemTime::now(),
                &|| true,
            );
            let hits: Vec<&String> = clip
                .listed
                .iter()
                .filter(|t| count_term(&fold(&pasted), &fold(t)) > 0)
                .collect();
            if !hits.is_empty() {
                let phonetic = ticket.phonetic.lock().unwrap().clone();
                let mut by = Vec::new();
                for term in &hits {
                    let key = fold(term);
                    let writer = if count_term(&fold(&decoded), &key) > 0 {
                        WRITER_BOOST
                    } else if phonetic.contains(&key) {
                        WRITER_PHONETIC
                    } else {
                        WRITER_SAME_LETTERS
                    };
                    writers.entry(key).or_default().push(writer);
                    by.push(writer);
                }
                said.entry(clip.id.clone()).or_default().push(format!(
                    "replay {replay}: {hits:?} written by the {by:?}; learned {}\n      decoded: {decoded}\n      pasted:  {pasted}",
                    outcome.learned
                ));
            }
        }
    }
    println!(
        "{} decodes in {:.0} s",
        REPLAYS * clips.len(),
        started.elapsed().as_secs_f64()
    );

    let learned = state.learned();
    println!("\nClips whose paste said a colliding term:");
    for clip in &clips {
        if let Some(lines) = said.get(&clip.id) {
            println!(
                "{} [{} {} {}] listed {:?}\n    ref: {}",
                clip.id, clip.class, clip.lang, clip.half, clip.listed, clip.text
            );
            for line in lines {
                println!("    {line}");
            }
        }
    }
    println!(
        "\n{} of {} clips said a colliding term at least once",
        said.len(),
        clips.len(),
    );
    // The strict gate (nothing learned) is reported, not asserted: a boost insertion is the
    // decoder's own residual (S1), and the person's remedy is removing the word, which blocks it
    // (docs/benchmarks/vocabulary.md, S4).
    println!("Strict gate: learned {} (target 0)", learned.len());
    let mut wrong = Vec::new();
    for word in &learned {
        let seen = writers.get(&fold(word)).cloned().unwrap_or_default();
        println!("    {word}: written by the {seen:?}");
        // What pins the mechanism: no sighting from a phonetic fix, so a learned word had two
        // pastes that something else wrote, and no common word or all-common compound.
        let sightings = seen.iter().filter(|w| **w != WRITER_PHONETIC).count();
        if sightings < 2 || is_common(word) || super::terms::is_all_common_compound(word) {
            wrong.push(format!("{word} ({seen:?})"));
        }
    }
    assert!(
        wrong.is_empty(),
        "learned through the phonetic, common-word or compound path: {wrong:?}"
    );
}

/// One stage's totals in `vocabulary_pipeline_on_device`.
#[derive(Default)]
struct StageAgg {
    en: (usize, usize),
    es_nh: (usize, usize),
    ins_neutral: usize,
    by_design: usize,
    nonterm_errors: usize,
    nonterm_words: usize,
}

impl StageAgg {
    fn add(&mut self, p: &PreparedClip, s: &Score) {
        for (o, &hit) in p.occurrences.iter().zip(&s.hits) {
            let h = usize::from(hit);
            if p.clip.lang == "en" {
                self.en.0 += h;
                self.en.1 += 1;
            } else if !o.homophone {
                self.es_nh.0 += h;
                self.es_nh.1 += 1;
            }
        }
        if p.clip.terms.is_empty() {
            self.ins_neutral += s.insertions;
            self.by_design += s.by_design;
        }
        self.nonterm_errors += s.nonterm_errors;
        self.nonterm_words += s.nonterm_words;
    }
}

/// Spec 7.4, end to end: every clip of `LOCAL_VOICE_VOCAB_HALF` (default gate) through what the
/// user gets, boost plus corrector at 100 terms, then the real cleanup server (as
/// `cleanup_pipeline_on_device` starts it) and `second_pass`. Scores both stages, after the
/// first correction and after cleanup plus the second pass, and lists what cleanup recovered,
/// lost or inserted. Every term the corrected transcript has must still be there at the end.
/// Env as the bench, plus `LOCAL_VOICE_DATA` (app data dir with the cleanup assets) and
/// `LOCAL_VOICE_GPU`.
#[tokio::test]
#[ignore]
async fn vocabulary_pipeline_on_device() {
    use crate::assets::ensure_in;
    use crate::cleanup::dictation::{clean_with, cleanup_timeout, DictationCleanup, Prepared};
    use crate::cleanup::{CleanupEngine, CLEANUP_MODEL, LLAMA_SERVER};

    let half = half_filter("gate");
    let manifest = manifest();
    let lists = clip_lists(&manifest);
    let clips: Vec<&Clip> = manifest
        .clips
        .iter()
        .filter(|c| in_half(&c.half, &half))
        .collect();
    let homophones: Vec<&str> = manifest
        .terms
        .iter()
        .filter(|t| t.homophone)
        .map(|t| t.term.as_str())
        .collect();
    let decoded = decode_clips(&clips, &lists);

    let base = PathBuf::from(std::env::var("LOCAL_VOICE_DATA").expect("set LOCAL_VOICE_DATA"));
    let gpu = std::env::var("LOCAL_VOICE_GPU").ok();
    let server_dir = ensure_in(&base, &LLAMA_SERVER, |_, _| panic!("downloading"))
        .await
        .unwrap();
    let model = ensure_in(&base, &CLEANUP_MODEL, |_, _| panic!("downloading"))
        .await
        .unwrap();
    // The server log goes to the bench folder: the app data dir is only read.
    let log_path = vocab_dir().join("llama-server-vocabulary.log");
    let engine = CleanupEngine::new();
    let first = engine
        .start_with(&server_dir, &model, gpu.as_deref(), &log_path)
        .await
        .unwrap_or_else(|e| panic!("start failed: {e:?}"));
    drop(first);

    let (mut kept, mut checked, mut cleaned_count) = (0, 0, 0);
    let (mut corrected_stage, mut final_stage) = (StageAgg::default(), StageAgg::default());
    let (mut words_fixed, mut words_broken) = (0, 0);
    let mut lost: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    for clip in &clips {
        let list = &lists[&clip.id][&GATE_SIZE];
        let p = prepare(clip, &decoded[&clip.id].base, &homophones);
        let corrected =
            Corrector::new(list, DEFAULT_PARAMS).apply(&decoded[&clip.id].boosted[&GATE_SIZE]);
        let session = engine.running_session().expect("the server is up");
        let result = clean_with(
            std::future::ready(Prepared::Expected(Ok(session))),
            &corrected,
            "qwen3-4b-instruct-2507",
            cleanup_timeout(corrected.chars().count()),
        )
        .await;
        // As in the app: without a cleanup, the corrected transcript is what is pasted.
        let after = match result {
            DictationCleanup::Cleaned(cleaned) => {
                cleaned_count += 1;
                let ticket = Ticket {
                    generation: 1,
                    pressed_at: std::time::Instant::now(),
                    screen: Mutex::new(None),
                    stop_terms: Mutex::new(Some(list.clone())),
                    window: std::sync::OnceLock::new(),
                    phonetic: Mutex::new(Default::default()),
                };
                let mut final_text = corrected.clone();
                let mut post = Some(cleaned);
                second_pass(&ticket, &mut final_text, &mut post);
                post.expect("second pass keeps the cleaned text")
            }
            other => {
                notes.push(format!("{}: cleanup did not run ({other:?})", clip.id));
                corrected.clone()
            }
        };
        let (a, b) = (score(&p, &corrected, list), score(&p, &after, list));
        corrected_stage.add(&p, &a);
        final_stage.add(&p, &b);
        for ((o, &ha), &hb) in p.occurrences.iter().zip(&a.hits).zip(&b.hits) {
            if ha != hb {
                let what = if hb { "recovered" } else { "lost" };
                notes.push(format!(
                    "{}: cleanup {what} {:?}\n    corrected: {corrected}\n    final:     {after}",
                    clip.id, o.term
                ));
            }
        }
        if b.insertions > a.insertions && clip.terms.is_empty() {
            notes.push(format!(
                "{}: cleanup inserted a listed term\n    corrected: {corrected}\n    final:     {after}",
                clip.id
            ));
        }
        // Words outside the terms that cleanup made right or wrong.
        let ok_a = align(&p.reference, &words(&corrected)).ok;
        let ok_b = align(&p.reference, &words(&after)).ok;
        for (i, &term) in p.term_word.iter().enumerate() {
            if !term {
                words_fixed += usize::from(!ok_a[i] && ok_b[i]);
                words_broken += usize::from(ok_a[i] && !ok_b[i]);
            }
        }
        for term in list.iter().filter(|t| count_term(&corrected, t) > 0) {
            checked += 1;
            if count_term(&after, term) >= count_term(&corrected, term) {
                kept += 1;
            } else {
                lost.push(format!("{}: {term:?} | {corrected} => {after}", clip.id));
            }
        }
    }
    for note in &notes {
        println!("{note}");
    }
    println!(
        "\nEnd to end, half {half}, boost+correct at {GATE_SIZE} terms ({cleaned_count}/{} clips cleaned):",
        clips.len()
    );
    println!(
        "{:<28} {:<28} {:<28} {:>6} {:>10} {:>8}",
        "stage", "EN recall", "ES recall w/o homophones", "insN", "by design", "ntWER%"
    );
    for (name, s) in [
        ("after correct", &corrected_stage),
        ("after cleanup + 2nd pass", &final_stage),
    ] {
        println!(
            "{name:<28} {:<28} {:<28} {:>6} {:>10} {:>8.2}",
            pct(s.en.0, s.en.1),
            pct(s.es_nh.0, s.es_nh.1),
            s.ins_neutral,
            s.by_design,
            100.0 * s.nonterm_errors as f64 / s.nonterm_words.max(1) as f64
        );
    }
    println!(
        "non-term words cleanup fixed: {words_fixed}, broke: {words_broken}; {kept}/{checked} terms in the corrected text kept to the end"
    );
    assert!(lost.is_empty(), "terms lost:\n{}", lost.join("\n"));
}

/// Collects warnings from transcribe.cpp's native log for `allowed_chars_tokenize_on_device`.
struct CaptureLog(Mutex<Vec<String>>);

impl log::Log for CaptureLog {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            self.0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(record.args().to_string());
        }
    }

    fn flush(&self) {}
}

static CAPTURE: CaptureLog = CaptureLog(Mutex::new(Vec::new()));

/// Spec 5.1: every non-ASCII letter a term may hold must be one Parakeet can write.
/// `Model::tokenize` is not implemented for Parakeet, so this boosts `a<letter>b` for every
/// such letter in one decode and watches for the engine's "has characters the model cannot
/// write" warning. Prints only the failing code points. The allowed ASCII punctuation is
/// probed too and reported without failing: `_` cannot be written, but snake_case terms stay
/// valid for the corrector and `active::boost_terms` keeps them from the decoder.
#[test]
#[ignore]
fn allowed_chars_tokenize_on_device() {
    log::set_logger(&CAPTURE).expect("no other logger in this test process");
    log::set_max_level(log::LevelFilter::Warn);
    transcribe_cpp::init_logging();
    let letters: Vec<char> = ('\u{80}'..='\u{17F}')
        .filter(|&c| {
            // Only letters a term keeps as they are (not spaces, which it collapses).
            let term = format!("a{c}b");
            normalize_term(&term).as_deref() == Some(term.as_str())
        })
        .collect();
    let punctuation = ['-', '_', '.', '\''];
    println!("{} allowed non-ASCII letters", letters.len());
    let probes: Vec<char> = letters.iter().chain(&punctuation).copied().collect();
    let vocabulary: Vec<String> = probes.iter().map(|c| format!("a{c}b")).collect();
    let model = load_model();
    let mut session = model.session().expect("a session");
    let pcm = read_wav(&vocab_dir().join("clips").join("control_01.wav"));
    run(&mut session, &pcm, &vocabulary);
    let warnings = CAPTURE.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let unwritable: Vec<char> = probes
        .iter()
        .copied()
        .filter(|c| {
            let needle = format!("'a{c}b' has characters the model cannot write");
            warnings.iter().any(|w| w.contains(&needle))
        })
        .collect();
    let other = warnings
        .iter()
        .filter(|w| w.contains("cannot"))
        .count()
        .saturating_sub(unwritable.len());
    for c in &unwritable {
        let kind = if c.is_ascii() {
            "punctuation"
        } else {
            "letter"
        };
        println!("cannot write U+{:04X} ({kind})", *c as u32);
    }
    let letters_failing = unwritable.iter().filter(|c| !c.is_ascii()).count();
    assert_eq!(other, 0, "unparsed tokenizer warnings");
    assert_eq!(letters_failing, 0, "letters Parakeet cannot write");
}
