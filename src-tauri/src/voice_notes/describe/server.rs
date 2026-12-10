//! The description server (spec §5.4 "Server"): a second `llama-server`, from the binary
//! cleanup downloads, on Gemma 4 E4B with its audio and vision projector.
//!
//! Rules enforced here:
//! - The arguments are the spec's, verbatim and in order, plus `--device VulkanN` from cleanup's
//!   `choose_vulkan_device`; its own port and API key come from cleanup's [`launch`].
//! - `/health` gets [`HEALTH_TIMEOUT`] and one warm-up request [`WARM_UP_TIMEOUT`]: 180 s each,
//!   for the one-time Vulkan pipeline compile of a new architecture (84-130 s in the spike).
//! - The warm-up has the largest shapes a description sends: 30 s of sound and three 512 px
//!   frames. A long sound needs Vulkan pipelines a short one doesn't: their first compile took
//!   15.8 s on the owner's RTX 5070 (0.3 s once compiled), more than [`REQUEST_TIMEOUT`] leaves
//!   the first real request.
//! - A start that fails its warm-up fails: a server that can't answer silence would not answer
//!   a sticker either.
//! - Nothing here logs a path, an argument, a prompt, an answer or the key: milliseconds and
//!   fixed reasons only.
//!
//! Nothing here needs the app, so the on-device test drives it directly; [`super`] adds the
//! assets, the device choice and the lifecycle.

use std::io::Cursor;
use std::path::Path;
use std::time::{Duration, Instant};

use base64::Engine as _;

use super::request::{self, Lang};
use crate::cleanup::server::{http_client, launch, Running, StartFailure};

/// How long the model may take to load, the first Vulkan compile included.
pub(crate) const HEALTH_TIMEOUT: Duration = Duration::from_secs(180);
/// How long the warm-up request may take: the first use of the architecture compiles its Vulkan
/// pipelines.
pub(crate) const WARM_UP_TIMEOUT: Duration = Duration::from_secs(180);
/// How long one description request may take.
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// The server stops after this long without a request.
pub(crate) const IDLE_STOP: Duration = Duration::from_secs(120);

/// The warm-up's answer only has to start.
const WARM_UP_MAX_TOKENS: u32 = 8;
/// The longest sound a description sends (spec §5.4: the first 30 s).
const WARM_UP_SOUND: Duration = Duration::from_secs(30);
/// The most frames a description sends, each at most 512 px on its long side.
const WARM_UP_FRAMES: usize = 3;
const WARM_UP_FRAME_SIDE: u32 = 512;
/// The sample rate the description's sound is sent at.
const SAMPLE_RATE: u32 = 16_000;

/// The spec's arguments, verbatim and in this order: the model and its projector, every layer on
/// the GPU (`-ngl 99`), a 4096-token context, one slot and no `/slots` endpoint (it would show
/// the last request), the model's own chat template with thinking off, no web UI, at most four
/// CPU threads, loopback only. `--device` pins the GPU cleanup chose; without it llama.cpp may
/// spread the model over every GPU, the integrated one included.
pub(crate) fn server_args(
    model: &Path,
    projector: &Path,
    port: u16,
    device: Option<u32>,
) -> Vec<String> {
    let mut args: Vec<String> = [
        "-m",
        &model.to_string_lossy(),
        "--mmproj",
        &projector.to_string_lossy(),
        "-ngl",
        "99",
        "-c",
        "4096",
        "-np",
        "1",
        "--no-slots",
        "--jinja",
        "--reasoning",
        "off",
        "--no-webui",
        "-t",
        "4",
        "--host",
        "127.0.0.1",
        "--port",
        &port.to_string(),
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if let Some(n) = device {
        args.push("--device".to_string());
        args.push(format!("Vulkan{n}"));
    }
    args
}

/// Starts the description server from `server_dir` on `model`, `projector` and the Vulkan device
/// `device`, waits for `/health` and sends one warm-up request (30 s of silence, three grey
/// frames and a short instruction) within [`WARM_UP_TIMEOUT`]. `log_path` receives the server's output. A failed
/// warm-up stops the server and fails the start.
pub(crate) async fn start(
    server_dir: &Path,
    model: &Path,
    projector: &Path,
    device: Option<u32>,
    log_path: &Path,
) -> Result<Running, StartFailure> {
    let args = |port| server_args(model, projector, port, device);
    let running = launch(server_dir, args, HEALTH_TIMEOUT, log_path).await?;
    let started = Instant::now();
    warm_up(&running).await.map_err(|reason| {
        StartFailure::new(format!("description server warm-up failed: {reason}"), None)
    })?;
    log::info!(
        "voice notes: describe: warm-up done in {} ms",
        started.elapsed().as_millis()
    );
    Ok(running)
}

/// One request as large as a description's, so the first description doesn't pay for the
/// Vulkan compile and the first long sound. `Err` holds a fixed reason.
async fn warm_up(running: &Running) -> Result<(), &'static str> {
    let b64 = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
    let frame = grey_frame().ok_or("no frame")?;
    let mut content = vec![serde_json::json!({
        "type": "input_audio",
        "input_audio": { "data": b64(&silent_wav(WARM_UP_SOUND)), "format": "wav" }
    })];
    let url = format!("data:image/png;base64,{}", b64(&frame));
    for _ in 0..WARM_UP_FRAMES {
        content.push(serde_json::json!({ "type": "image_url", "image_url": { "url": url } }));
    }
    // Sound and frames in one request: it is the compile that matters, not the answer.
    let (prompt, text) = request::seen_prompt(Lang::En);
    content.push(serde_json::json!({ "type": "text", "text": text }));
    let body = serde_json::json!({
        "messages": [
            { "role": "system", "content": prompt },
            { "role": "user", "content": content }
        ],
        "temperature": 0,
        "max_tokens": WARM_UP_MAX_TOKENS,
        "cache_prompt": false,
        "chat_template_kwargs": { "enable_thinking": false }
    });
    let client = http_client(WARM_UP_TIMEOUT).map_err(|_| "no http client")?;
    let response = client
        .post(format!("{}/chat/completions", running.base_url()))
        .bearer_auth(running.api_key())
        .json(&body)
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                "timed out"
            } else {
                "not sent"
            }
        })?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err("refused")
    }
}

/// A mid-grey square frame of the largest size, as a PNG.
fn grey_frame() -> Option<Vec<u8>> {
    let side = WARM_UP_FRAME_SIDE;
    super::super::frames::to_png(&vec![128; (side * side * 4) as usize], side, side)
}

/// `length` of silence as a 16 kHz mono 16-bit WAV.
fn silent_wav(length: Duration) -> Vec<u8> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let samples = (u128::from(SAMPLE_RATE) * length.as_millis() / 1000) as u32;
    let mut wav = Cursor::new(Vec::new());
    // Writing to memory can't fail.
    if let Ok(mut writer) = hound::WavWriter::new(&mut wav, spec) {
        for _ in 0..samples {
            let _ = writer.write_sample(0i16);
        }
        let _ = writer.finalize();
    }
    wav.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describe_server_args_are_pinned() {
        let args = server_args(
            Path::new(r"C:\data\describe\gemma-4-E4B-it-Q4_0.gguf"),
            Path::new(r"C:\data\describe\mmproj-gemma-4-E4B-it-Q8_0.gguf"),
            51234,
            Some(1),
        );
        assert_eq!(
            args,
            [
                "-m",
                r"C:\data\describe\gemma-4-E4B-it-Q4_0.gguf",
                "--mmproj",
                r"C:\data\describe\mmproj-gemma-4-E4B-it-Q8_0.gguf",
                "-ngl",
                "99",
                "-c",
                "4096",
                "-np",
                "1",
                "--no-slots",
                "--jinja",
                "--reasoning",
                "off",
                "--no-webui",
                "-t",
                "4",
                "--host",
                "127.0.0.1",
                "--port",
                "51234",
                "--device",
                "Vulkan1",
            ]
        );
    }

    #[test]
    fn without_a_device_no_device_flag() {
        let args = server_args(Path::new("m.gguf"), Path::new("p.gguf"), 8080, None);
        assert!(!args.iter().any(|a| a.starts_with("--device")), "{args:?}");
        assert_eq!(args.len(), 21);
        assert_eq!(args.last().map(String::as_str), Some("8080"));
    }

    #[test]
    fn the_timeouts_match_the_spec() {
        assert_eq!(HEALTH_TIMEOUT, Duration::from_secs(180));
        assert_eq!(WARM_UP_TIMEOUT, Duration::from_secs(180));
        assert_eq!(REQUEST_TIMEOUT, Duration::from_secs(30));
        assert_eq!(IDLE_STOP, Duration::from_secs(120));
    }

    /// The warm-up's sound: 16 kHz mono silence, as a WAV.
    #[test]
    fn the_warm_up_sound_is_silence() {
        let wav = silent_wav(Duration::from_secs(1));
        let mut reader = hound::WavReader::new(std::io::Cursor::new(wav)).unwrap();
        let spec = reader.spec();
        assert_eq!((spec.sample_rate, spec.channels), (16_000, 1));
        assert_eq!(reader.duration(), 16_000);
        assert!(reader.samples::<i16>().all(|s| s.unwrap() == 0));
        assert_eq!(
            WARM_UP_SOUND,
            Duration::from_secs(30),
            "the longest sound sent"
        );
    }

    #[test]
    fn the_warm_up_frame_is_the_largest() {
        let png = grey_frame().unwrap();
        let frame = image::load_from_memory(&png).unwrap();
        assert_eq!((frame.width(), frame.height()), (512, 512));
        assert_eq!(WARM_UP_FRAMES, 3);
    }

    /// On-device: a start on a truncated copy of the projector fails and blames it; then the
    /// real server starts (health and warm-up), answers the largest request the app sends (30 s
    /// of sound, three 512 px frames, 600 characters of words) within [`REQUEST_TIMEOUT`], and
    /// stops. The server binary comes read-only from the app data directory, the two model
    /// files from the spike's folder, its clips from the folder next to it. Prints milliseconds
    /// only. Run with `LOCAL_VOICE_DATA=<app data dir>
    /// LOCAL_VOICE_DESCRIBE_DIR=<folder with the two GGUFs> [LOCAL_VOICE_GPU=<transcription GPU>]
    /// cargo test --lib voice_notes::describe::server::tests::describe_server_on_device --
    /// --ignored --exact --nocapture`.
    #[tokio::test]
    #[ignore]
    async fn describe_server_on_device() {
        use crate::assets::ensure_in;
        use crate::cleanup::server::{choose_vulkan_device, exe_path, list_devices, BadAsset};
        use crate::cleanup::LLAMA_SERVER;
        use crate::voice_notes::describe::{DESCRIBE_MODEL, DESCRIBE_PROJECTOR};
        use std::io::{Read, Write};
        use std::path::PathBuf;

        let base = PathBuf::from(std::env::var("LOCAL_VOICE_DATA").expect("set LOCAL_VOICE_DATA"));
        let models = PathBuf::from(
            std::env::var("LOCAL_VOICE_DESCRIBE_DIR").expect("set LOCAL_VOICE_DESCRIBE_DIR"),
        );
        let gpu = std::env::var("LOCAL_VOICE_GPU").ok();
        // A verified copy is already there, so this returns without a download.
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

        // A truncated projector, in a fresh temp folder: the start fails and blames it.
        let truncated = scratch.path().join("projector-truncated.gguf");
        {
            let mut head = Vec::new();
            std::fs::File::open(&projector)
                .unwrap()
                .take(64 << 20)
                .read_to_end(&mut head)
                .unwrap();
            std::fs::File::create(&truncated)
                .unwrap()
                .write_all(&head)
                .unwrap();
        }
        let timed = Instant::now();
        let failure = match start(&server_dir, &model, &truncated, Some(device), &log_path).await {
            Ok(_) => panic!("started on a truncated projector"),
            Err(failure) => failure,
        };
        println!(
            "truncated projector: failed in {} ms",
            timed.elapsed().as_millis()
        );
        if failure.bad_asset != Some(BadAsset::Projector) {
            let log = std::fs::read_to_string(&log_path).unwrap_or_default();
            for line in log.lines().filter(|l| {
                let l = l.to_ascii_lowercase();
                l.contains("multimodal") || l.contains("mtmd") || l.contains("clip")
            }) {
                println!("log: {line}");
            }
            panic!("blamed {:?}", failure.bad_asset);
        }
        std::fs::remove_file(&truncated).unwrap();

        // The real server.
        let timed = Instant::now();
        let running = start(&server_dir, &model, &projector, Some(device), &log_path)
            .await
            .unwrap_or_else(|f| panic!("start failed (blamed {:?})", f.bad_asset));
        println!(
            "start (health and warm-up): {} ms",
            timed.elapsed().as_millis()
        );
        let health = http_client(Duration::from_secs(5))
            .unwrap()
            .get(format!(
                "{}/health",
                running.base_url().trim_end_matches("/v1")
            ))
            .send()
            .await
            .unwrap();
        assert!(health.status().is_success());

        // The largest request (Task 14's body, built by hand until it exists), then a shorter
        // one with other shapes, which the warm-up must have covered too.
        let clip = models
            .parent()
            .unwrap()
            .join("clips")
            .join("c01_es_lunes.wav");
        let sound: Vec<i16> = hound::WavReader::open(clip)
            .unwrap()
            .samples::<i16>()
            .map(Result::unwrap)
            .collect();
        let b64 = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
        let wav_of = |seconds: usize| {
            let mut wav = Cursor::new(Vec::new());
            let spec = hound::WavSpec {
                channels: 1,
                sample_rate: SAMPLE_RATE,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut writer = hound::WavWriter::new(&mut wav, spec).unwrap();
            for &sample in sound.iter().cycle().take(SAMPLE_RATE as usize * seconds) {
                writer.write_sample(sample).unwrap();
            }
            writer.finalize().unwrap();
            b64(wav.get_ref())
        };
        let frames: Vec<String> = (0..3u32)
            .map(|n| {
                let (width, height) = (512u32, 288u32);
                let bgra: Vec<u8> = (0..width * height)
                    .flat_map(|i| {
                        let (x, y) = (i % width, i / width);
                        let noise = (i.wrapping_mul(2_654_435_761) >> 24) as u8;
                        [(x / 2) as u8, (y + n * 60) as u8, noise, 255]
                    })
                    .collect();
                let png = crate::voice_notes::frames::to_png(&bgra, width, height).unwrap();
                format!("data:image/png;base64,{}", b64(&png))
            })
            .collect();
        let client = http_client(REQUEST_TIMEOUT).unwrap();
        for (what, seconds, characters) in [("largest request", 30, 600), ("12 s sticker", 12, 240)]
        {
            let words: String = "otra vez lunes no quiero ir a trabajar "
                .chars()
                .cycle()
                .take(characters)
                .collect();
            let mut content = vec![serde_json::json!({
                "type": "input_audio",
                "input_audio": { "data": wav_of(seconds), "format": "wav" }
            })];
            for url in &frames {
                content
                    .push(serde_json::json!({ "type": "image_url", "image_url": { "url": url } }));
            }
            content.push(serde_json::json!({
                "type": "text",
                "text": format!("Automatic speech transcript: \"{words}\"\nDescribe this sticker.")
            }));
            let body = serde_json::json!({
                "messages": [
                    { "role": "system", "content": "You describe animated stickers with sound and short videos for a dictation app. You get the audio and sometimes a few video frames. ALWAYS answer in English with one or two short sentences: first what is heard (speech, sounds, music, tone), then what is seen. If someone speaks, quote their words. If the audio is silent, say nothing can be heard. Do not invent words, sounds or objects that are not there. No preamble." },
                    { "role": "user", "content": content }
                ],
                "temperature": 0,
                "max_tokens": 120,
                "cache_prompt": false,
                "chat_template_kwargs": { "enable_thinking": false }
            });
            let timed = Instant::now();
            let response = client
                .post(format!("{}/chat/completions", running.base_url()))
                .bearer_auth(running.api_key())
                .json(&body)
                .send()
                .await
                .unwrap_or_else(|e| panic!("{what}: no answer (timed out: {})", e.is_timeout()));
            assert!(
                response.status().is_success(),
                "{what}: {}",
                response.status()
            );
            let reply: serde_json::Value = response.json().await.unwrap();
            let elapsed = timed.elapsed();
            let answer = reply["choices"][0]["message"]["content"]
                .as_str()
                .unwrap_or_default();
            println!(
                "{what}: {} ms, answer of {} characters",
                elapsed.as_millis(),
                answer.chars().count()
            );
            assert!(!answer.trim().is_empty(), "{what}: an empty answer");
            assert!(elapsed < REQUEST_TIMEOUT, "{what}");
        }

        let timed = Instant::now();
        drop(running);
        println!("stopped in {} ms", timed.elapsed().as_millis());
    }
}
