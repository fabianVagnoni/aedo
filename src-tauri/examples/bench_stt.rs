//! Speech-to-text benchmark: loads a model with `transcribe_cpp` the way the
//! engine worker does (`engine_supervisor/worker.rs`: `init_backends_default`,
//! `Model::load_with(ModelOptions { backend, device })`, `Session::run` with
//! `RunOptions`), then times `Session::run` per WAV.
//!
//! ```text
//! cargo run --release --example bench_stt -- --list-devices
//! cargo run --release --example bench_stt -- --model .bench/models/parakeet-tdt-0.6b-v3-Q8_0.gguf \
//!     --device auto src-tauri/tests/fixtures/speech/en_med.wav ...
//! ```
//!
//! `--device` is `auto` (the app's default: `Backend::Auto`, no device),
//! `cpu` (`Backend::Cpu`), or a GPU key as `--list-devices` prints it
//! (`Backend::Auto` plus that exact device, as the app does for a saved GPU
//! choice). A unique case-insensitive substring of a GPU's name also works.
//!
//! One line per WAV: `file, audio_s, decode_ms, device, wer, text`.
//! `decode_ms` is the median of `--runs` timed runs (default 5) after one
//! untimed warm-up. `wer` is word error rate against the sibling `.txt`
//! reference (`-` when there is none). Fixtures: `scripts/make_fixtures.ps1`.
//!
//! `--vary` measures the first-run cost of a new input length instead: after one
//! warm-up on the shortest prefix it decodes prefixes of the first WAV, each once,
//! in increasing order, again in a fixed shuffled order, and finally at lengths
//! not seen before (offset by 37 ms). It prints one `vary` line per decode.
//!
//! `--each` also prints every timed run as it ends, to stderr:
//! `run <file> <i> end_unix_ms=<ms> ms=<decode ms>`, so a run that is slow can be
//! lined up with what else the machine was doing. `--gap-ms N` waits N ms before
//! every timed run, the way the app sits idle between dictations. `--vocab <file>`
//! decodes with the file's lines as the run's vocabulary (the boost the app gives
//! My words and the words from the screen, at most 100 terms there). `--threads N`
//! gives the session N CPU threads (0, the default, is the library's: every core).

use anyhow::{anyhow, bail, Context, Result};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Instant;
use transcribe_cpp::{Backend, Device, DeviceType, Model, ModelOptions, RunOptions};

struct Args {
    model: Option<PathBuf>,
    sha256: Option<String>,
    device: String,
    runs: usize,
    list_devices: bool,
    vary: bool,
    each: bool,
    gap_ms: u64,
    vocab: Option<PathBuf>,
    threads: i32,
    wavs: Vec<PathBuf>,
}

fn parse_args() -> Result<Args> {
    let mut args = Args {
        model: None,
        sha256: None,
        device: "auto".into(),
        runs: 5,
        list_devices: false,
        vary: false,
        each: false,
        gap_ms: 0,
        vocab: None,
        threads: 0,
        wavs: Vec::new(),
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().ok_or_else(|| anyhow!("{name} needs a value"));
        match arg.as_str() {
            "--model" => args.model = Some(value("--model")?.into()),
            "--sha256" => args.sha256 = Some(value("--sha256")?.to_lowercase()),
            "--device" => args.device = value("--device")?,
            "--runs" => args.runs = value("--runs")?.parse().context("--runs")?,
            "--list-devices" => args.list_devices = true,
            "--vary" => args.vary = true,
            "--each" => args.each = true,
            "--gap-ms" => args.gap_ms = value("--gap-ms")?.parse().context("--gap-ms")?,
            "--vocab" => args.vocab = Some(value("--vocab")?.into()),
            "--threads" => args.threads = value("--threads")?.parse().context("--threads")?,
            "-h" | "--help" => {
                println!(
                    "bench_stt --model <path.gguf> [--sha256 <hex>] [--device auto|cpu|<key>] \
                     [--runs N] [--each] [--gap-ms N] [--vocab <file>] [--threads N] <wav>...\nbench_stt ... --vary <wav>\nbench_stt --list-devices"
                );
                std::process::exit(0);
            }
            _ if arg.starts_with("--") => bail!("unknown flag {arg}"),
            _ => args.wavs.push(arg.into()),
        }
    }
    if args.runs == 0 {
        bail!("--runs must be at least 1");
    }
    Ok(args)
}

/// Same identity key the app stores in settings (`engine_supervisor::protocol::device_key`).
fn device_key(device: &Device) -> String {
    let (identity_kind, identity) = match device.device_id.as_deref() {
        Some(id) => ("id", id),
        None => ("name", device.name.as_str()),
    };
    serde_json::to_string(&(&device.kind, identity_kind, identity))
        .expect("device identity serializes")
}

fn label(device: &Device) -> &str {
    if device.description.is_empty() {
        &device.name
    } else {
        &device.description
    }
}

fn is_gpu(device: &Device) -> bool {
    matches!(device.device_type, DeviceType::Gpu | DeviceType::Igpu)
}

fn print_devices(devices: &[Device]) {
    for d in devices {
        println!(
            "index={} kind={} type={:?} name={} vram_mb={} key={}",
            d.index.map_or("-".to_string(), |i| i.to_string()),
            d.kind,
            d.device_type,
            label(d),
            d.memory_total / (1024 * 1024),
            device_key(d)
        );
    }
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Choose the backend and exact device like the app does for each accelerator
/// setting: Auto (`Backend::Auto`, no device), Cpu (`Backend::Cpu`), or an
/// exact saved GPU (`Backend::Auto` plus that device).
fn select(choice: &str, devices: Vec<Device>) -> Result<(Backend, Option<Device>)> {
    match choice {
        "auto" => return Ok((Backend::Auto, None)),
        "cpu" => return Ok((Backend::Cpu, None)),
        _ => {}
    }
    let gpus: Vec<Device> = devices.into_iter().filter(is_gpu).collect();
    if let Some(i) = gpus.iter().position(|d| device_key(d) == choice) {
        return Ok((Backend::Auto, gpus.into_iter().nth(i)));
    }
    let needle = choice.to_lowercase();
    let mut hits: Vec<Device> = gpus
        .into_iter()
        .filter(|d| label(d).to_lowercase().contains(&needle))
        .collect();
    match hits.len() {
        1 => Ok((Backend::Auto, hits.pop())),
        0 => bail!("no GPU matches --device {choice:?}; run with --list-devices"),
        _ => bail!("--device {choice:?} matches several GPUs; use a key from --list-devices"),
    }
}

fn read_wav(path: &Path) -> Result<Vec<f32>> {
    let mut reader = hound::WavReader::open(path).with_context(|| {
        format!(
            "cannot open {}; the fixtures are generated, run \
             `powershell -ExecutionPolicy Bypass -File scripts/make_fixtures.ps1`",
            path.display()
        )
    })?;
    let spec = reader.spec();
    if spec.sample_rate != 16_000 || spec.channels != 1 {
        bail!(
            "{}: expected 16 kHz mono, got {} Hz x {}",
            path.display(),
            spec.sample_rate,
            spec.channels
        );
    }
    match (spec.sample_format, spec.bits_per_sample) {
        (hound::SampleFormat::Int, 16) => reader
            .samples::<i16>()
            .map(|s| s.map(|v| v as f32 / 32768.0).map_err(Into::into))
            .collect(),
        (hound::SampleFormat::Float, 32) => reader
            .samples::<f32>()
            .map(|s| s.map_err(Into::into))
            .collect(),
        (format, bits) => bail!("{}: unsupported {format:?} {bits}-bit WAV", path.display()),
    }
}

/// Lowercase, strip everything but letters, digits and apostrophes, split on whitespace.
fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '\'' {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// Word error rate: word-level Levenshtein distance over the reference length.
fn wer(reference: &str, hypothesis: &str) -> f64 {
    let (r, h) = (words(reference), words(hypothesis));
    if r.is_empty() {
        return if h.is_empty() { 0.0 } else { 1.0 };
    }
    let mut prev: Vec<usize> = (0..=h.len()).collect();
    for (i, rw) in r.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, hw) in h.iter().enumerate() {
            let sub = prev[j] + usize::from(rw != hw);
            cur.push(sub.min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[h.len()] as f64 / r.len() as f64
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(|a, b| a.total_cmp(b));
    let n = values.len();
    if n % 2 == 1 {
        values[n / 2]
    } else {
        (values[n / 2 - 1] + values[n / 2]) / 2.0
    }
}

/// Decode prefixes of one clip at different lengths, each once, to see whether
/// the first-run cost is per input length, per longer-than-seen length, or a
/// one-off per process.
fn vary(
    session: &mut transcribe_cpp::Session,
    options: &RunOptions,
    wav: &Path,
    device: &str,
) -> Result<()> {
    let pcm = read_wav(wav)?;
    let full_s = pcm.len() as f64 / 16_000.0;
    let lengths = [2.0, 5.0, 8.0, 11.0, 14.0, 17.0, 20.0, full_s.min(24.0)];
    // Fixed shuffle of the same lengths (indices into `lengths`).
    let shuffled = [4, 1, 7, 0, 6, 2, 5, 3];
    let unseen: Vec<f64> = shuffled.iter().map(|&i| lengths[i] + 0.037).collect();
    let mut timed = |pass: &str, secs: f64| -> Result<()> {
        let n = ((secs * 16_000.0) as usize).min(pcm.len());
        let start = Instant::now();
        let transcript = session
            .run(&pcm[..n], options)
            .map_err(|e| anyhow!("{}: run failed: {e}", wav.display()))?;
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        println!(
            "vary pass={pass} len_s={:.3} decode_ms={ms:.0} words={} device={device}",
            n as f64 / 16_000.0,
            words(&transcript.text).len()
        );
        Ok(())
    };
    // The warm-up: the shortest prefix.
    timed("warmup", lengths[0])?;
    for &l in &lengths {
        timed("increasing", l)?;
    }
    for &i in &shuffled {
        timed("shuffled", lengths[i])?;
    }
    for &l in &unseen {
        timed("unseen_lengths", l)?;
    }
    Ok(())
}

fn main() -> Result<()> {
    let args = parse_args()?;

    // Same init as the worker (`worker::run`, non-CPU-only path).
    transcribe_cpp::init_logging();
    transcribe_cpp::init_backends_default()
        .map_err(|e| anyhow!("failed to initialize transcribe.cpp backends: {e}"))?;
    let devices = transcribe_cpp::devices();
    if args.list_devices {
        print_devices(&devices);
        return Ok(());
    }

    let model_path = args
        .model
        .as_deref()
        .ok_or_else(|| anyhow!("--model <path.gguf> is required"))?;
    if args.wavs.is_empty() {
        bail!("give at least one WAV file");
    }
    if let Some(expected) = &args.sha256 {
        let actual = sha256_file(model_path)?;
        if &actual != expected {
            bail!("model SHA-256 mismatch: expected {expected}, got {actual}");
        }
        eprintln!("model sha256 ok: {actual}");
    }

    eprintln!("devices:");
    for d in &devices {
        eprintln!(
            "  {} ({:?}, {} MB) key={}",
            label(d),
            d.device_type,
            d.memory_total / (1024 * 1024),
            device_key(d)
        );
    }

    let (backend, device) = select(&args.device, devices)?;
    let load_start = Instant::now();
    let model = Model::load_with(
        model_path,
        &ModelOptions {
            backend,
            device,
            ..Default::default()
        },
    )
    .map_err(|e| anyhow!("failed to load model: {e}"))?;
    let mut session = model
        .session_with(&transcribe_cpp::SessionOptions {
            n_threads: args.threads,
            ..Default::default()
        })
        .map_err(|e| anyhow!("failed to create session: {e}"))?;
    let bound = model
        .device()
        .ok()
        .map(|d| label(&d).to_string())
        .unwrap_or_else(|| "unknown".into());
    let bound_name = format!("{} [{}]", bound, model.backend());
    eprintln!(
        "requested {:?} {:?} -> bound {} (load {} ms)",
        backend,
        args.device,
        bound_name,
        load_start.elapsed().as_millis()
    );

    let mut options = RunOptions::default();
    if let Some(vocab) = &args.vocab {
        let terms = std::fs::read_to_string(vocab).context("--vocab")?;
        options.vocabulary = terms
            .lines()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(String::from)
            .collect();
        eprintln!("vocabulary: {} terms", options.vocabulary.len());
    }
    if args.vary {
        return vary(&mut session, &options, &args.wavs[0], &bound_name);
    }
    let mut warmed = false;
    for wav in &args.wavs {
        let pcm = read_wav(wav)?;
        let audio_s = pcm.len() as f64 / 16_000.0;
        if !warmed {
            session
                .run(&pcm, &options)
                .map_err(|e| anyhow!("warm-up run failed: {e}"))?;
            warmed = true;
        }
        let mut times = Vec::with_capacity(args.runs);
        let mut text = String::new();
        for i in 0..args.runs {
            if args.gap_ms > 0 {
                std::thread::sleep(std::time::Duration::from_millis(args.gap_ms));
            }
            let start = Instant::now();
            let transcript = session
                .run(&pcm, &options)
                .map_err(|e| anyhow!("{}: run failed: {e}", wav.display()))?;
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            times.push(ms);
            text = transcript.text;
            if args.each {
                let end = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis());
                eprintln!("run {} {i} end_unix_ms={end} ms={ms:.0}", wav.display());
            }
        }
        let text = text.trim().to_string();
        let all = times
            .iter()
            .map(|t| format!("{t:.0}"))
            .collect::<Vec<_>>()
            .join(" ");
        let wer_col = match std::fs::read_to_string(wav.with_extension("txt")) {
            // CRLF checkouts: trim the reference.
            Ok(reference) => format!("{:.3}", wer(reference.trim(), &text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => "-".to_string(),
            Err(e) => bail!("cannot read reference for {}: {e}", wav.display()),
        };
        let decode_ms = median(&mut times);
        let name = wav.file_name().map_or_else(
            || wav.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        eprintln!("  {name}: runs_ms = {all}");
        println!("{name}, {audio_s:.2}, {decode_ms:.0}, {bound_name}, {wer_col}, {text}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wer_ignores_case_punctuation_and_crlf() {
        assert_eq!(wer("Hello, world.\r\n".trim(), "hello world"), 0.0);
    }

    #[test]
    fn wer_counts_substitution_insertion_deletion() {
        assert_eq!(wer("a b c d", "a x c d"), 0.25);
        assert_eq!(wer("a b c d", "a b c d e"), 0.25);
        assert_eq!(wer("a b c d", "a b d"), 0.25);
        assert_eq!(wer("a", ""), 1.0);
    }
}
