//! Wire protocol between the app and its read-aloud worker.
//!
//! The transcription worker's framing, reused as is
//! (`engine_supervisor`'s `write_message` and `read_message`): one frame per
//! message, `[u32 json_len][json][u32 pcm_len][pcm]`, lengths and samples
//! little-endian. Requests and replies are small JSON; synthesized audio
//! rides in the PCM section as raw f32 samples, never as JSON. Strict
//! request/response: every [`Request`] gets exactly one [`Response`].

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tts_rs::engines::kokoro::KokoroFiles;

pub(super) use crate::engine_supervisor::{read_message, write_message};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {
    /// First request to every worker: load Kokoro from these files and warm
    /// it up. Answered with [`Response::Loaded`] once it is ready.
    Load {
        files: Files,
        prefer_gpu: bool,
        cpu_threads: usize,
    },
    /// Answered with [`Response::Audio`] and the samples.
    Synthesize {
        text: String,
        voice: String,
        speed: f32,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Response {
    Loaded {
        on_gpu: bool,
        graph_rewritten: bool,
        /// Why it runs on the CPU although the GPU was preferred (the
        /// DLLs, the adapter or the session); `None` on the GPU.
        #[serde(default)]
        cpu_reason: Option<String>,
    },
    /// Mono samples at 24 kHz follow in the frame's PCM section.
    Audio,
    /// The load or the synthesis failed; the worker is still usable.
    Error(String),
}

/// The asset files the parent resolved (the worker never looks them up,
/// downloads or unpacks anything): [`KokoroFiles`], which has no serde.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Files {
    pub runtime: PathBuf,
    pub model: PathBuf,
    pub voices: PathBuf,
    pub espeak: PathBuf,
    pub espeak_data_root: PathBuf,
}

impl From<KokoroFiles> for Files {
    fn from(f: KokoroFiles) -> Self {
        Self {
            runtime: f.runtime,
            model: f.model,
            voices: f.voices,
            espeak: f.espeak,
            espeak_data_root: f.espeak_data_root,
        }
    }
}

impl From<Files> for KokoroFiles {
    fn from(f: Files) -> Self {
        Self {
            runtime: f.runtime,
            model: f.model,
            voices: f.voices,
            espeak: f.espeak,
            espeak_data_root: f.espeak_data_root,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_and_a_pcm_reply_round_trip() {
        let request = Request::Synthesize {
            text: "Hola, ¿cómo estás?".into(),
            voice: "ef_dora".into(),
            speed: 1.25,
        };
        let mut frame = Vec::new();
        write_message(&mut frame, &request, None).unwrap();
        let (got, pcm): (Request, Vec<f32>) = read_message(&mut frame.as_slice()).unwrap().unwrap();
        assert_eq!(got, request);
        assert!(pcm.is_empty());

        // Two seconds of audio, with values JSON would round or reject.
        let mut samples: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.01).sin()).collect();
        samples[..4].copy_from_slice(&[0.0, -1.0, f32::MIN_POSITIVE, 1.0e-7]);
        let mut frame = Vec::new();
        write_message(&mut frame, &Response::Audio, Some(&samples)).unwrap();
        let json_len = serde_json::to_vec(&Response::Audio).unwrap().len();
        assert_eq!(
            frame.len(),
            4 + json_len + 4 + samples.len() * 4,
            "samples go as raw f32"
        );
        let (got, pcm): (Response, Vec<f32>) =
            read_message(&mut frame.as_slice()).unwrap().unwrap();
        assert_eq!(got, Response::Audio);
        assert_eq!(pcm, samples, "bit-exact");
    }

    #[test]
    fn a_loaded_reply_says_why_it_is_on_the_cpu() {
        let reply = Response::Loaded {
            on_gpu: false,
            graph_rewritten: true,
            cpu_reason: Some("dxil.dll missing beside onnxruntime.dll".into()),
        };
        let mut frame = Vec::new();
        write_message(&mut frame, &reply, None).unwrap();
        let (got, _): (Response, Vec<f32>) = read_message(&mut frame.as_slice()).unwrap().unwrap();
        assert_eq!(got, reply);
    }

    #[test]
    fn a_load_request_carries_the_files_the_parent_resolved() {
        let files = Files {
            runtime: "C:/data/tts/ort/onnxruntime.dll".into(),
            model: "C:/data/tts/kokoro-v1.0.onnx".into(),
            voices: "C:/data/tts/voices-v1.0.bin".into(),
            espeak: "C:/data/tts/espeak/eSpeak NG/espeak-ng.exe".into(),
            espeak_data_root: "C:/data/tts/espeak/eSpeak NG".into(),
        };
        let request = Request::Load {
            files: files.clone(),
            prefer_gpu: false,
            cpu_threads: 4,
        };
        let mut frame = Vec::new();
        write_message(&mut frame, &request, None).unwrap();
        let (got, _): (Request, Vec<f32>) = read_message(&mut frame.as_slice()).unwrap().unwrap();
        assert_eq!(got, request);
        assert_eq!(Files::from(KokoroFiles::from(files.clone())), files);
    }
}
