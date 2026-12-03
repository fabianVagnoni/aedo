//! One throwaway decode right after a model loads.
//!
//! The first decode in a worker process pays the GPU pipeline and shader setup
//! (about 2.4 s on the RTX 5070, see `docs/benchmarks/stt.md`, "First-run
//! cost"); later decodes cost about 10 ms per second of audio. Doing that one
//! decode here, in the worker after it has answered the load, moves the cost
//! off the user's first dictation. A request that arrives meanwhile waits in
//! the worker's input queue, so it never runs concurrently with the warm-up
//! and never fails.

use log::{info, warn};
use std::fmt::Display;
use std::time::{Duration, Instant};

/// One second of 16 kHz mono audio.
const WARM_UP_SAMPLES: usize = 16_000;

/// A second of very quiet deterministic noise. Noise rather than zeros, so an
/// engine that short-circuits on silence still runs the whole graph.
pub(super) fn warm_up_pcm() -> Vec<f32> {
    let mut state = 0x2545_f491_u32;
    (0..WARM_UP_SAMPLES)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state as f32 / u32::MAX as f32 - 0.5) * 0.002
        })
        .collect()
}

/// Decode the warm-up clip once with `decode` and discard the result. A
/// failure is logged and ignored: it never fails the load. Returns how long
/// the decode took, `None` if it failed.
pub(super) fn warm_up<E: Display>(
    device: &str,
    decode: impl FnOnce(&[f32]) -> Result<(), E>,
) -> Option<Duration> {
    let pcm = warm_up_pcm();
    let started = Instant::now();
    match decode(&pcm) {
        Ok(()) => {
            let took = started.elapsed();
            info!("stt warm-up: {} ms on {}", took.as_millis(), device);
            Some(took)
        }
        Err(e) => {
            warn!("stt warm-up failed on {}: {}", device, e);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn decodes_one_second_of_audio_exactly_once() {
        let calls = Cell::new(0);
        let samples = Cell::new(0);
        let took = warm_up("test", |pcm| {
            calls.set(calls.get() + 1);
            samples.set(pcm.len());
            Ok::<(), String>(())
        });
        assert_eq!(calls.get(), 1);
        assert_eq!(samples.get(), 16_000);
        assert!(took.is_some());
    }

    #[test]
    fn one_warm_up_per_load() {
        let calls = Cell::new(0);
        for _load in 0..3 {
            warm_up("test", |_| {
                calls.set(calls.get() + 1);
                Ok::<(), String>(())
            });
        }
        assert_eq!(calls.get(), 3);
    }

    #[test]
    fn a_failed_warm_up_is_swallowed() {
        let calls = Cell::new(0);
        let took = warm_up("test", |_| {
            calls.set(calls.get() + 1);
            Err("backend lost")
        });
        assert_eq!(calls.get(), 1, "the decode still ran");
        assert!(took.is_none(), "a failure reports no time");
    }

    #[test]
    fn warm_up_audio_is_quiet_and_not_silence() {
        let pcm = warm_up_pcm();
        assert_eq!(pcm.len(), 16_000);
        assert!(pcm.iter().all(|s| s.abs() <= 0.001 + f32::EPSILON));
        assert!(pcm.iter().any(|s| *s != 0.0));
        assert_eq!(pcm, warm_up_pcm(), "deterministic");
    }
}
