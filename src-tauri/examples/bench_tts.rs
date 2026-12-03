//! Text-to-speech benchmark: loads [`TtsEngine`] the way the app does (in
//! its worker process) and times `synthesize` (phonemization plus synthesis:
//! the time to the first audio of a chunk) for the sentences of
//! `docs/benchmarks/tts.md`.
//!
//! ```text
//! cargo run --release --example bench_tts -- --assets .bench/tts-assets [--cpu] [--threads 4] \
//!     [--runs 10] [--mode worker|in-process|compare] [--wav-dir .bench/tts-out/rust] [--hold-secs N]
//! ```
//!
//! `--assets` is a directory laid out like the app data directory (the
//! `dest` of each asset in `src/tts/mod.rs`). `--cpu` skips the GPU;
//! `--threads` sets the CPU execution provider's intra-op threads.
//!
//! `--mode worker` (the default) goes through the worker process, as the
//! app does; this executable is the worker (it dispatches on
//! `tts::WORKER_FLAG` like the app's `main`). `--mode in-process` runs
//! Kokoro in this process, as Task 9 did. `--mode compare` loads both and
//! alternates the two run by run, reporting what the worker adds.
//!
//! One line per sentence: `id, words, audio_s, first_ms, ttfa_p50_ms,
//! min-max, cpu_ms`, where `cpu_ms` is this process's CPU time per
//! synthesis (all threads; in worker mode that is the app's share only).
//! The first synthesis of each sentence is reported apart (`first_ms`); the
//! engine has already synthesized one short sentence per voice at load. In
//! compare mode: `id, words, audio_s, in_process_p50_ms, worker_p50_ms,
//! added_p50_ms, worker min-max`, where `added` is the median of the paired
//! differences.
//!
//! `--wav-dir` also writes each sentence as a 16 kHz WAV with its text in a
//! sibling `.txt`, ready for `bench_stt` (round-trip WER). `--hold-secs`
//! waits that long after loading (to kill this process from outside and
//! watch the worker go with it).

use anyhow::{anyhow, Result};
use handy_app_lib::tts::{self, kokoro_files, LoadOptions, TtsEngine, SAMPLE_RATE};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tts_rs::engines::kokoro::KokoroEngine;

const SENTENCES: &[(&str, &str, &str)] = &[
    ("en5", "af_heart", "Here is the first sentence."),
    (
        "en12",
        "af_heart",
        "Here is the first sentence of the article you selected, read aloud.",
    ),
    ("es5", "ef_dora", "Esta es la primera frase."),
    (
        "es12",
        "ef_dora",
        "Esta es la primera frase del texto elegido, leída en voz alta.",
    ),
    (
        "en-v01",
        "af_heart",
        "The committee published its annual report on renewable energy last Tuesday morning.",
    ),
    (
        "en-v02",
        "af_heart",
        "Please remember to close the window before you leave the office tonight.",
    ),
    (
        "en-v03",
        "af_heart",
        "Scientists discovered a new species of frog living high in the mountains.",
    ),
    (
        "en-v04",
        "af_heart",
        "Our flight to Madrid was delayed almost three hours because of fog.",
    ),
    (
        "en-v05",
        "af_heart",
        "He opened the old wooden box and found a handwritten letter inside.",
    ),
    (
        "en-v06",
        "af_heart",
        "The recipe calls for two cups of flour, one egg, and milk.",
    ),
    (
        "en-v07",
        "af_heart",
        "Local officials announced that the bridge will reopen to traffic next month.",
    ),
    (
        "en-v08",
        "af_heart",
        "She practiced the piano every evening until the whole piece felt effortless.",
    ),
    (
        "en-v09",
        "af_heart",
        "A small bakery on the corner sells the best bread in town.",
    ),
    (
        "en-v10",
        "af_heart",
        "The new software update fixes several bugs and improves overall battery life.",
    ),
    (
        "es-v01",
        "ef_dora",
        "El comité publicó su informe anual sobre energías renovables el martes pasado.",
    ),
    (
        "es-v02",
        "ef_dora",
        "Por favor, recuerda cerrar la ventana antes de salir de la oficina.",
    ),
    (
        "es-v03",
        "ef_dora",
        "Unos científicos descubrieron una nueva especie de rana en la alta montaña.",
    ),
    (
        "es-v04",
        "ef_dora",
        "Nuestro vuelo a Madrid se retrasó casi tres horas por la niebla.",
    ),
    (
        "es-v05",
        "ef_dora",
        "Abrió la vieja caja de madera y encontró dentro una carta manuscrita.",
    ),
    (
        "es-v06",
        "ef_dora",
        "La receta lleva dos tazas de harina, un huevo y mucha leche.",
    ),
    (
        "es-v07",
        "ef_dora",
        "Las autoridades anunciaron que el puente reabrirá al tráfico el mes próximo.",
    ),
    (
        "es-v08",
        "ef_dora",
        "Ella practicaba el piano cada tarde hasta que la pieza sonara bien.",
    ),
    (
        "es-v09",
        "ef_dora",
        "Una pequeña panadería de la esquina vende el mejor pan del barrio.",
    ),
    (
        "es-v10",
        "ef_dora",
        "La nueva actualización corrige varios errores y mejora la autonomía del portátil.",
    ),
];

#[derive(PartialEq)]
enum Mode {
    Worker,
    InProcess,
    Compare,
}

struct Args {
    assets: PathBuf,
    options: LoadOptions,
    runs: usize,
    mode: Mode,
    wav_dir: Option<PathBuf>,
    hold: Duration,
}

fn parse_args() -> Result<Args> {
    let mut args = Args {
        assets: PathBuf::from("../.bench/tts-assets"),
        options: LoadOptions::default(),
        runs: 10,
        mode: Mode::Worker,
        wav_dir: None,
        hold: Duration::ZERO,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut value = |name: &str| it.next().ok_or_else(|| anyhow!("{name} needs a value"));
        match arg.as_str() {
            "--assets" => args.assets = value("--assets")?.into(),
            "--cpu" => args.options.prefer_gpu = false,
            "--threads" => args.options.cpu_threads = value("--threads")?.parse()?,
            "--runs" => args.runs = value("--runs")?.parse()?,
            "--mode" => {
                args.mode = match value("--mode")?.as_str() {
                    "worker" => Mode::Worker,
                    "in-process" => Mode::InProcess,
                    "compare" => Mode::Compare,
                    other => return Err(anyhow!("unknown mode {other}")),
                }
            }
            "--wav-dir" => args.wav_dir = Some(value("--wav-dir")?.into()),
            "--hold-secs" => args.hold = Duration::from_secs(value("--hold-secs")?.parse()?),
            other => return Err(anyhow!("unknown argument {other}")),
        }
    }
    Ok(args)
}

/// User plus kernel CPU time of this process.
#[cfg(windows)]
fn cpu_time() -> Duration {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut c, mut e, mut k, mut u) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
    // SAFETY: the current-process pseudo handle and four valid out-pointers.
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) }.ok();
    Duration::from_nanos((ticks(k) + ticks(u)) * 100)
}

#[cfg(not(windows))]
fn cpu_time() -> Duration {
    Duration::ZERO
}

/// 24 kHz to 16 kHz with a windowed-sinc low-pass at 7.2 kHz.
fn to_16k(x: &[f32]) -> Vec<f32> {
    const TAPS: i64 = 24;
    let cutoff = 0.9 * 8_000.0 / SAMPLE_RATE as f64; // cycles per input sample
    let n_out = x.len() * 2 / 3;
    (0..n_out)
        .map(|n| {
            let t = n as f64 * 1.5;
            let center = t.floor() as i64;
            let mut acc = 0.0;
            for k in (center - TAPS + 1)..=(center + TAPS) {
                if k < 0 || k as usize >= x.len() {
                    continue;
                }
                let d = t - k as f64;
                let sinc = if d == 0.0 {
                    2.0 * cutoff
                } else {
                    (2.0 * std::f64::consts::PI * cutoff * d).sin() / (std::f64::consts::PI * d)
                };
                let w = 0.5 + 0.5 * (std::f64::consts::PI * d / TAPS as f64).cos();
                acc += x[k as usize] as f64 * sinc * w;
            }
            acc as f32
        })
        .collect()
}

fn write_wav(path: &PathBuf, samples: &[f32]) -> Result<()> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(path, spec)?;
    for s in samples {
        w.write_sample((s.clamp(-1.0, 1.0) * 32767.0) as i16)?;
    }
    w.finalize()?;
    Ok(())
}

/// Kokoro in this process, as the worker runs it.
fn load_in_process(args: &Args) -> Result<Mutex<KokoroEngine>> {
    let files = kokoro_files(&args.assets).map_err(|e| anyhow!("{e}"))?;
    let mut engine = KokoroEngine::load(&files, &args.options)?;
    engine.warm_up(&tts::WARM_VOICES)?;
    Ok(Mutex::new(engine))
}

type Synth<'a> = Box<dyn Fn(&str, &str) -> Result<Vec<f32>> + 'a>;

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn main() -> Result<()> {
    // This executable is also the worker that `TtsEngine` starts.
    if tts::is_worker_invocation() {
        std::process::exit(tts::run_worker());
    }
    let args = parse_args()?;

    let t = Instant::now();
    let worker = match args.mode {
        Mode::InProcess => None,
        _ => Some(TtsEngine::load_with(&args.assets, &args.options).map_err(|e| anyhow!("{e}"))?),
    };
    if let Some(worker) = &worker {
        println!(
            "worker loaded on {:?} in {} ms (spawn, session, warm-up of af_heart and ef_dora, espeak-ng)",
            worker.device(),
            t.elapsed().as_millis()
        );
    }
    let t = Instant::now();
    let local = match args.mode {
        Mode::Worker => None,
        _ => Some(load_in_process(&args)?),
    };
    if let Some(local) = &local {
        println!(
            "in-process engine loaded on {:?} in {} ms",
            local.lock().unwrap().device(),
            t.elapsed().as_millis()
        );
    }
    if !args.hold.is_zero() {
        println!("holding for {:?} (pid {})", args.hold, std::process::id());
        std::thread::sleep(args.hold);
    }

    let through_worker: Option<Synth> = worker.as_ref().map(|w| -> Synth {
        Box::new(move |text, voice| w.synthesize(text, voice, 1.0).map_err(|e| anyhow!("{e}")))
    });
    let in_process: Option<Synth> = local.as_ref().map(|l| -> Synth {
        Box::new(move |text, voice| Ok(l.lock().unwrap().synthesize(text, voice, 1.0)?))
    });

    if args.mode == Mode::Compare {
        let (local, worker) = (in_process.unwrap(), through_worker.unwrap());
        println!(
            "id, words, audio_s, in_process_p50_ms, worker_p50_ms, added_p50_ms, worker_min-max"
        );
        for (id, voice, text) in SENTENCES {
            local(text, voice)?;
            let audio = worker(text, voice)?;
            let (mut a, mut b, mut diff) = (Vec::new(), Vec::new(), Vec::new());
            for _ in 0..args.runs {
                let t = Instant::now();
                local(text, voice)?;
                let x = ms(t.elapsed());
                let t = Instant::now();
                worker(text, voice)?;
                let y = ms(t.elapsed());
                a.push(x);
                b.push(y);
                diff.push(y - x);
            }
            let p50 = |v: &mut Vec<f64>| {
                v.sort_by(f64::total_cmp);
                v[v.len() / 2]
            };
            let (pa, pb, pd) = (p50(&mut a), p50(&mut b), p50(&mut diff));
            println!(
                "{id}, {}, {:.2}, {pa:.0}, {pb:.0}, {pd:+.1}, {:.0}-{:.0}",
                text.split_whitespace().count(),
                audio.len() as f64 / SAMPLE_RATE as f64,
                b[0],
                b[b.len() - 1]
            );
        }
        return Ok(());
    }

    let synth = through_worker.or(in_process).expect("one engine");
    if let Some(dir) = &args.wav_dir {
        std::fs::create_dir_all(dir)?;
    }
    println!("id, words, audio_s, first_ms, ttfa_p50_ms, min-max, cpu_ms");
    for (id, voice, text) in SENTENCES {
        let t = Instant::now();
        let mut audio = synth(text, voice)?;
        let first = t.elapsed();
        let mut times = Vec::with_capacity(args.runs);
        let cpu0 = cpu_time();
        for _ in 0..args.runs {
            let t = Instant::now();
            audio = synth(text, voice)?;
            times.push(t.elapsed());
        }
        let cpu = (cpu_time() - cpu0) / args.runs.max(1) as u32;
        times.sort();
        println!(
            "{id}, {}, {:.2}, {:.0}, {:.0}, {:.0}-{:.0}, {:.0}",
            text.split_whitespace().count(),
            audio.len() as f64 / SAMPLE_RATE as f64,
            ms(first),
            ms(times[times.len() / 2]),
            ms(times[0]),
            ms(times[times.len() - 1]),
            ms(cpu)
        );
        if let Some(dir) = &args.wav_dir {
            write_wav(&dir.join(format!("{id}.wav")), &to_16k(&audio))?;
            std::fs::write(dir.join(format!("{id}.txt")), text)?;
        }
    }
    Ok(())
}
