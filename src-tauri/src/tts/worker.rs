//! The worker process: the only place ONNX Runtime and Dawn (WebGPU on
//! Direct3D 12) load. It gets the asset paths from the parent, loads Kokoro
//! once and serves [`Request`]s until the parent closes its stdin. It never
//! touches Tauri, downloads nothing and unpacks nothing.
//!
//! A dedicated thread reads stdin, so the worker exits the moment the parent
//! goes away, even while a synthesis hangs on the GPU.

use super::protocol::{read_message, write_message, Request, Response};
use super::WARM_VOICES;
use crate::engine_supervisor::{exit_now, init_logger, take_stdout_for_protocol};
use log::error;
use std::io::{self, BufReader};
use std::sync::mpsc;
use std::thread;
use tts_rs::engines::kokoro::{Device, KokoroEngine, LoadOptions};

pub fn run() -> i32 {
    // Claim the real stdout for the protocol before any native code runs,
    // and point fd 1 at stderr: a stray byte from ONNX Runtime or Dawn on
    // stdout would corrupt the protocol stream.
    let mut output = match take_stdout_for_protocol() {
        Ok(file) => file,
        Err(e) => {
            eprintln!("tts worker: failed to claim stdout: {e}");
            return 2;
        }
    };
    init_logger();

    let (requests_tx, requests) = mpsc::channel();
    if let Err(e) = thread::Builder::new()
        .name("tts-worker-in".into())
        .spawn(move || read_requests(requests_tx))
    {
        error!("Failed to start the request reader: {e}");
        return 2;
    }

    let mut engine: Option<KokoroEngine> = None;
    while let Ok(request) = requests.recv() {
        let (response, samples) = match request {
            Request::Load {
                files,
                prefer_gpu,
                cpu_threads,
            } => {
                engine = None;
                let options = LoadOptions {
                    prefer_gpu,
                    cpu_threads,
                };
                match load(&files.into(), &options) {
                    Ok(loaded) => {
                        let response = Response::Loaded {
                            on_gpu: loaded.device() == Device::Gpu,
                            graph_rewritten: loaded.graph_rewritten(),
                            cpu_reason: loaded.cpu_reason().map(str::to_owned),
                        };
                        engine = Some(loaded);
                        (response, None)
                    }
                    Err(e) => (Response::Error(e), None),
                }
            }
            Request::Synthesize { text, voice, speed } => match engine.as_mut() {
                Some(engine) => match engine.synthesize(&text, &voice, speed) {
                    Ok(samples) => (Response::Audio, Some(samples)),
                    Err(e) => (Response::Error(e.to_string()), None),
                },
                None => (Response::Error("no model loaded".into()), None),
            },
        };
        if let Err(e) = write_message(&mut output, &response, samples.as_deref()) {
            error!("Protocol write failed: {e}");
            exit_now(1);
        }
    }
    // Unreachable in practice: the reader exits the process on EOF.
    exit_now(0)
}

/// Loads Kokoro and warms it up (one short synthesis per voice), so the
/// first request is not slow.
fn load(
    files: &tts_rs::engines::kokoro::KokoroFiles,
    options: &LoadOptions,
) -> Result<KokoroEngine, String> {
    let mut engine = KokoroEngine::load(files, options).map_err(|e| e.to_string())?;
    engine.warm_up(&WARM_VOICES).map_err(|e| e.to_string())?;
    Ok(engine)
}

/// The stdin reader. Forwards requests to the main loop and ends the
/// process when the parent closes stdin (shutdown, or the parent died).
/// `_exit` skips ONNX Runtime's and Dawn's static destructors.
fn read_requests(requests: mpsc::Sender<Request>) -> ! {
    let mut input = BufReader::new(io::stdin().lock());
    loop {
        match read_message::<Request>(&mut input) {
            Ok(Some((request, _))) => {
                if requests.send(request).is_err() {
                    exit_now(1);
                }
            }
            Ok(None) => exit_now(0),
            Err(e) => {
                error!("Protocol read failed: {e}");
                exit_now(1);
            }
        }
    }
}
