//! On-device benchmark of the description model (spec §7 gates): accuracy and timing through the
//! app's own request code (`request::requests`, `request::parse`, `request::compose`, `request::cut_words`) and the real
//! description server (`server::start`). Results and method: docs/benchmarks/voice-notes.md,
//! section "Descriptions". Test-only and ignored: it needs the clips, the models and the GPU.
//!
//! One run does everything, once, and is not a loop:
//!
//! 1. Parakeet transcribes each clip (the model is dropped before the server starts, so the two
//!    never share the GPU's memory), and the sound tagger tags it, as the app does.
//! 2. The description server starts (health and warm-up, as the app does).
//! 3. One request right after the warm-up is the cold timing; then, per language, every clip
//!    with its three frames (the gate's answers, `answers-en.txt` and `answers-es.txt`), and every
//!    clip with its sound only (`answers-en-noframes.txt`, `answers-es-noframes.txt`).
//!
//! The answers are for scoring by a person, 0 to 2 per clip as in the spike
//! (`.bench/describe/REPORT.md`), so they go to files next to the clips (git-ignored), never to
//! the output. The output holds milliseconds and counts only. A request's time covers what the
//! app does once it has the words: the body (WAV, base64), the request and the answer.
//!
//! Environment:
//!
//! - `LOCAL_VOICE_DATA`: the app's data directory (read only: the server binary, the tagger and
//!   ONNX Runtime come from it; without the tagger the clips go untagged, as in the app).
//! - `LOCAL_VOICE_DESCRIBE_CLIPS` (optional): another clips folder, such as the eval's mismatched
//!   sounds and pictures; its answers go beside it.
//! - `LOCAL_VOICE_DESCRIBE_DIR`: the folder with the two GGUFs; the clips are in `clips/` beside
//!   it, and the answers go beside `clips/`.
//! - `LOCAL_VOICE_MODEL`: the Parakeet GGUF (read only).
//! - `LOCAL_VOICE_GPU`, `LOCAL_VOICE_DEVICE`: the description server's and Parakeet's GPU, as for
//!   the other on-device tests (the NVIDIA GPU otherwise).
//!
//! Run: `cargo test --lib -j 6 voice_notes::describe::bench::description_gate_on_device --
//! --ignored --exact --nocapture`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::request::{self, DescribeInput, Lang, Tag};
use super::server::{start, REQUEST_TIMEOUT};
use crate::cleanup::server::{http_client, Running};
use crate::vocabulary::bench::{load_model, read_wav, run};
use crate::voice_notes::frames::{self, Png};

const SAMPLE_RATE: f32 = 16_000.0;
/// The gate's timings (spec §7), in ms: a description after the words, warm and cold.
const WARM_GATE_MS: f64 = 3_000.0;
const COLD_GATE_MS: f64 = 15_000.0;

/// One clip: its name, sound, frames, Parakeet's words (for the whole sound) and its tags.
struct Clip {
    name: String,
    samples: Vec<f32>,
    frames: Vec<Png>,
    words: String,
    tags: Vec<Tag>,
}

/// The clips in `dir`, sorted by name: `<name>.wav` with `<name>_f0/f1/f2.jpg`.
fn read_clips(dir: &Path) -> Vec<Clip> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            (path.extension()? == "wav").then(|| path.file_stem()?.to_str().map(String::from))?
        })
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| Clip {
            samples: read_wav(&dir.join(format!("{name}.wav"))),
            frames: (0..3)
                .map(|n| frame_png(&dir.join(format!("{name}_f{n}.jpg"))))
                .collect(),
            words: String::new(),
            tags: Vec::new(),
            name,
        })
        .collect()
}

/// A JPG frame as the app hands it on: decoded to pixels, then `frames::to_png` (which scales
/// to at most 512 px on the long side).
fn frame_png(path: &Path) -> Png {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut decoder = zune_jpeg::JpegDecoder::new(&bytes);
    let rgb = decoder
        .decode()
        .unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
    let info = decoder.info().expect("the frame's size");
    let bgra: Vec<u8> = rgb
        .chunks_exact(3)
        .flat_map(|p| [p[2], p[1], p[0], 255])
        .collect();
    frames::to_png(&bgra, u32::from(info.width), u32::from(info.height)).expect("a frame")
}

/// One description, timed from the words (already in `clip`) to the parsed answer. `None` for
/// the answer when the server gave none.
async fn describe(
    running: &Running,
    client: &reqwest::Client,
    clip: &Clip,
    lang: Lang,
    with_frames: bool,
) -> (Option<String>, Duration) {
    let started = Instant::now();
    let secs = clip.samples.len() as f32 / SAMPLE_RATE;
    let input = DescribeInput {
        samples: clip.samples.clone(),
        words: request::cut_words(&clip.words, secs),
        frames: if with_frames {
            clip.frames.clone()
        } else {
            Vec::new()
        },
        tags: clip.tags.clone(),
    };
    let requests = request::requests(&input, lang);
    let ask = |body: serde_json::Value| async move {
        match client
            .post(format!("{}/chat/completions", running.base_url()))
            .bearer_auth(running.api_key())
            .json(&body)
            .send()
            .await
        {
            Ok(response) if response.status().is_success() => response
                .json::<serde_json::Value>()
                .await
                .ok()
                .and_then(|reply| request::parse(&reply)),
            _ => None,
        }
    };
    let heard = match requests.heard {
        request::Heard::Silent(line) => Some(line.to_string()),
        request::Heard::Ask(body) => ask(body).await,
    };
    let seen = match requests.seen {
        Some(body) => ask(body).await,
        None => None,
    };
    let answer = heard.map(|heard| request::compose(&heard, seen.as_deref()));
    (answer, started.elapsed())
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted[sorted.len() / 2]
}

/// Every clip once in `lang`, with or without frames: the answers' file text and each clip's ms.
async fn run_set(
    running: &Running,
    client: &reqwest::Client,
    clips: &[Clip],
    lang: Lang,
    with_frames: bool,
) -> (String, Vec<(String, f64)>) {
    let mut file = String::new();
    let mut times = Vec::new();
    for clip in clips {
        let (answer, elapsed) = describe(running, client, clip, lang, with_frames).await;
        let _ = writeln!(file, "## {}", clip.name);
        let _ = writeln!(file, "words: {}", clip.words);
        let tags: Vec<String> = clip
            .tags
            .iter()
            .take(10)
            .map(|t| format!("{} {:.2}", t.label, t.score))
            .collect();
        let _ = writeln!(file, "tags: {}", tags.join(", "));
        let _ = writeln!(file, "answer: {}\n", answer.as_deref().unwrap_or("(none)"));
        times.push((clip.name.clone(), ms(elapsed)));
    }
    (file, times)
}

#[tokio::test]
#[ignore]
async fn description_gate_on_device() {
    use crate::assets::ensure_in;
    use crate::cleanup::server::{choose_vulkan_device, exe_path, list_devices};
    use crate::cleanup::LLAMA_SERVER;
    use crate::voice_notes::describe::{DESCRIBE_MODEL, DESCRIBE_PROJECTOR};

    let base = PathBuf::from(std::env::var("LOCAL_VOICE_DATA").expect("set LOCAL_VOICE_DATA"));
    let models = PathBuf::from(
        std::env::var("LOCAL_VOICE_DESCRIBE_DIR").expect("set LOCAL_VOICE_DESCRIBE_DIR"),
    );
    let gpu = std::env::var("LOCAL_VOICE_GPU").ok();
    let clips_dir = match std::env::var("LOCAL_VOICE_DESCRIBE_CLIPS") {
        Ok(dir) => PathBuf::from(dir),
        Err(_) => models
            .parent()
            .expect("a folder beside the models")
            .join("clips"),
    };
    let out_dir = clips_dir.parent().expect("a folder beside the clips");
    let mut clips = read_clips(&clips_dir);
    println!("clips: {}", clips.len());

    // Parakeet's words for each clip; the model is gone before the server starts.
    {
        let model = load_model();
        let mut session = model.session().expect("a session");
        run(&mut session, &clips[0].samples, &[]); // warm-up
        for clip in &mut clips {
            let started = Instant::now();
            clip.words = run(&mut session, &clip.samples, &[]);
            println!(
                "words {}: {:.0} ms, {} characters",
                clip.name,
                ms(started.elapsed()),
                clip.words.chars().count()
            );
        }
    }

    // The tagger's labels, on the CPU, as the app gets them.
    let runtime = base
        .join(crate::tts::ONNX_RUNTIME.dest)
        .join("onnxruntime")
        .join("capi")
        .join("onnxruntime.dll");
    let tagger = super::tagger::Tagger::load(
        &runtime,
        &base.join(super::DESCRIBE_TAGGER.dest),
        &base.join(super::DESCRIBE_TAGGER_LABELS.dest),
    );
    match tagger {
        Ok(mut tagger) => {
            for clip in &mut clips {
                let started = Instant::now();
                clip.tags = tagger.tags(&clip.samples).expect("tags");
                println!("tags {}: {:.0} ms", clip.name, ms(started.elapsed()));
            }
        }
        Err(reason) => println!("no tagger ({reason}): the clips go untagged"),
    }

    let server_dir = ensure_in(&base, &LLAMA_SERVER, |_, _| panic!("downloading"))
        .await
        .unwrap();
    let file_of = |asset: &crate::assets::Asset| {
        let path = models.join(Path::new(asset.dest).file_name().unwrap());
        assert_eq!(
            std::fs::metadata(&path).unwrap().len(),
            asset.size,
            "{}",
            asset.id
        );
        path
    };
    let (model, projector) = (file_of(&DESCRIBE_MODEL), file_of(&DESCRIBE_PROJECTOR));
    let scratch = tempfile::TempDir::new().unwrap();
    let log_path = scratch.path().join("llama-server-describe.log");
    let listed = list_devices(&exe_path(&server_dir)).await;
    let device = choose_vulkan_device(&listed, gpu.as_deref()).expect("a GPU");

    let timed = Instant::now();
    let running = start(&server_dir, &model, &projector, Some(device), &log_path)
        .await
        .unwrap_or_else(|f| panic!("start failed (blamed {:?})", f.bad_asset));
    println!("start (health and warm-up): {:.0} ms", ms(timed.elapsed()));
    let client = http_client(REQUEST_TIMEOUT).unwrap();

    // Cold: the first request after the start and its warm-up, a typical sticker with frames.
    let cold = describe(&running, &client, &clips[0], Lang::En, true).await;
    assert!(cold.0.is_some(), "the cold request gave no answer");
    let cold_ms = ms(cold.1);
    println!("cold (first request after warm-up): {cold_ms:.0} ms");

    let mut worst_warm = 0f64;
    for (lang, tag) in [(Lang::En, "en"), (Lang::Es, "es")] {
        for (with_frames, suffix) in [(true, ""), (false, "-noframes")] {
            let (file, times) = run_set(&running, &client, &clips, lang, with_frames).await;
            let path = out_dir.join(format!("answers-{tag}{suffix}.txt"));
            std::fs::write(&path, file).unwrap();
            let values: Vec<f64> = times.iter().map(|(_, t)| *t).collect();
            // The 60 s limits clip is not a sticker: left out of the gate's maximum.
            let sticker_max = times
                .iter()
                .filter(|(name, _)| !name.contains("long"))
                .map(|(_, t)| *t)
                .fold(0.0, f64::max);
            if with_frames {
                worst_warm = worst_warm.max(sticker_max);
            }
            println!(
                "{tag}{suffix}: median {:.0} ms, max {sticker_max:.0} ms (stickers), all {}",
                median(&values),
                times
                    .iter()
                    .map(|(name, t)| format!("{}={t:.0}", &name[..3]))
                    .collect::<Vec<_>>()
                    .join(" ")
            );
        }
    }
    println!(
        "gate: warm max {worst_warm:.0} ms (<= {WARM_GATE_MS:.0}): {}; cold {cold_ms:.0} ms (<= {COLD_GATE_MS:.0}): {}",
        worst_warm <= WARM_GATE_MS,
        cold_ms <= COLD_GATE_MS
    );

    let stopped = Instant::now();
    drop(running);
    println!("stopped in {:.0} ms", ms(stopped.elapsed()));
}
