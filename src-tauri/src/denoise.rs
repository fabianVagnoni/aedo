//! Aedo: turns steady background noise down before a file or a voice message is transcribed.
//!
//! Parakeet TDT 0.6B v3 picks the language itself and can't be told it. On noisy speech that
//! mixes in English words, it slides into translating the rest into English: about 30 dB of noise
//! is enough for a share of the pieces (`docs/benchmarks/noise-drift.md`). Taking the steady noise
//! out first keeps most of them in the language spoken. Clean audio comes out practically as it
//! went in.
//!
//! Spectral subtraction: a short-time Fourier transform (512-sample periodic Hann frames, a
//! 128-sample hop, zero-padded at both ends), each frequency's noise estimated as the 10th
//! percentile of its magnitude over the clip, each frame's bins scaled by
//! `max(1 - 1.5 * noise / magnitude, 0.1)`, and the frames overlap-added back. This matches the
//! prototype the benchmark measured (SciPy's `stft`/`istft` with the same settings).

use std::time::Instant;

use log::info;
use rustfft::{num_complex::Complex32, FftPlanner};

const FRAME: usize = 512;
const HOP: usize = 128;
const BINS: usize = FRAME / 2 + 1;
/// A frequency's noise is this percentile of its magnitude over the clip: the quiet moments.
const NOISE_PERCENTILE: f32 = 0.10;
/// How much of the noise estimate each bin loses.
const OVER_SUBTRACTION: f32 = 1.5;
/// No bin is turned down below this gain (-20 dB), so speech under the noise isn't cut out.
const FLOOR: f32 = 0.1;
/// The noise estimate reads at most this many frames, evenly spread, so a long file doesn't hold
/// every frame's magnitudes (an hour has about 450,000 frames).
const MAX_NOISE_FRAMES: usize = 20_000;

/// `samples` (16 kHz mono) with steady noise turned down, the same length. A clip shorter than one
/// frame, or with a sample that isn't finite, is returned as it is.
pub fn denoise(samples: Vec<f32>) -> Vec<f32> {
    if samples.len() < FRAME || !samples.iter().all(|s| s.is_finite()) {
        return samples;
    }
    let started = Instant::now();
    let len = samples.len();
    let padded = pad(&samples);
    let frames = 1 + (padded.len() - FRAME) / HOP;
    let window: Vec<f32> = (0..FRAME)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / FRAME as f32).cos())
        .collect();
    let mut planner = FftPlanner::<f32>::new();
    let forward = planner.plan_fft_forward(FRAME);
    let inverse = planner.plan_fft_inverse(FRAME);
    let spectrum = |frame: usize, buffer: &mut Vec<Complex32>| {
        let start = frame * HOP;
        buffer.clear();
        buffer.extend(
            padded[start..start + FRAME]
                .iter()
                .zip(&window)
                .map(|(s, w)| Complex32::new(s * w, 0.0)),
        );
        forward.process(buffer);
    };

    // Each bin's noise, from an even spread of frames.
    let stride = frames.div_ceil(MAX_NOISE_FRAMES);
    let mut magnitudes: Vec<Vec<f32>> = (0..BINS)
        .map(|_| Vec::with_capacity(frames / stride + 1))
        .collect();
    let mut buffer = Vec::with_capacity(FRAME);
    for frame in (0..frames).step_by(stride) {
        spectrum(frame, &mut buffer);
        for (bin, values) in magnitudes.iter_mut().enumerate() {
            values.push(buffer[bin].norm());
        }
    }
    let noise: Vec<f32> = magnitudes
        .iter_mut()
        .map(|values| percentile(values, NOISE_PERCENTILE))
        .collect();
    drop(magnitudes);

    // Every frame, turned down and added back.
    let mut out = vec![0.0f32; padded.len()];
    let mut weight = vec![0.0f32; padded.len()];
    for frame in 0..frames {
        spectrum(frame, &mut buffer);
        for (bin, &noise) in noise.iter().enumerate() {
            let gain = (1.0 - OVER_SUBTRACTION * noise / buffer[bin].norm().max(1e-9)).max(FLOOR);
            buffer[bin] *= gain;
            if bin > 0 && bin < FRAME / 2 {
                buffer[FRAME - bin] *= gain;
            }
        }
        inverse.process(&mut buffer);
        let start = frame * HOP;
        for (i, (value, w)) in buffer.iter().zip(&window).enumerate() {
            out[start + i] += value.re / FRAME as f32 * w;
            weight[start + i] += w * w;
        }
    }
    let out: Vec<f32> = out
        .iter()
        .zip(&weight)
        .skip(FRAME / 2)
        .take(len)
        .map(|(value, weight)| {
            if *weight > 1e-10 {
                value / weight
            } else {
                *value
            }
        })
        .collect();
    info!(
        "Turned down the noise in {:.1}s of audio in {} ms",
        len as f64 / 16_000.0,
        started.elapsed().as_millis()
    );
    out
}

/// `samples` with half a frame of zeros before, and after enough zeros for whole hops.
fn pad(samples: &[f32]) -> Vec<f32> {
    let mut padded = vec![0.0f32; FRAME / 2];
    padded.extend_from_slice(samples);
    padded.resize(padded.len() + FRAME / 2, 0.0);
    let rest = (padded.len() - FRAME) % HOP;
    if rest != 0 {
        padded.resize(padded.len() + HOP - rest, 0.0);
    }
    padded
}

/// The `p` percentile of `values` (0 to 1), linearly interpolated as NumPy's default does.
/// Reorders `values`.
fn percentile(values: &mut [f32], p: f32) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let count = values.len();
    let position = p * (count - 1) as f32;
    let below = position.floor() as usize;
    let (_, &mut low, rest) = values.select_nth_unstable_by(below, f32::total_cmp);
    if below + 1 == count || position == below as f32 {
        return low;
    }
    let high = rest.iter().copied().fold(f32::INFINITY, f32::min);
    low + (high - low) * (position - below as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: usize = 16_000;

    /// A 440 Hz tone that sounds for half a second and stops for half a second, `seconds` long.
    fn bursts(seconds: usize) -> Vec<f32> {
        (0..seconds * RATE)
            .map(|i| {
                let on = (i / (RATE / 2)).is_multiple_of(2);
                if on {
                    0.3 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / RATE as f32).sin()
                } else {
                    0.0
                }
            })
            .collect()
    }

    /// Repeatable white noise of RMS `level`.
    fn noise(len: usize, level: f32) -> Vec<f32> {
        let mut state = 0x2545_f491_u32;
        (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                (state as f32 / u32::MAX as f32 * 2.0 - 1.0) * level * 3f32.sqrt()
            })
            .collect()
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    fn db(ratio: f32) -> f32 {
        20.0 * ratio.log10()
    }

    /// The samples of every pause (the second half of each second), skipping 50 ms at each edge.
    fn pauses(samples: &[f32]) -> Vec<f32> {
        samples
            .chunks(RATE)
            .flat_map(|second| second.get(RATE / 2 + 800..RATE - 800).unwrap_or(&[]))
            .copied()
            .collect()
    }

    /// The samples of every tone, skipping 50 ms at each edge.
    fn tones(samples: &[f32]) -> Vec<f32> {
        samples
            .chunks(RATE)
            .flat_map(|second| second.get(800..RATE / 2 - 800).unwrap_or(&[]))
            .copied()
            .collect()
    }

    #[test]
    fn short_silent_and_broken_clips_are_left_as_they_are() {
        let short = vec![0.5; FRAME - 1];
        assert_eq!(denoise(short.clone()), short);
        let silent = vec![0.0; 3 * RATE];
        assert_eq!(denoise(silent.clone()), silent);
        let mut broken = bursts(2);
        broken[100] = f32::NAN;
        let kept = denoise(broken.clone());
        assert!(kept[100].is_nan());
        assert_eq!(kept[..100], broken[..100]);
    }

    #[test]
    fn the_length_is_kept() {
        for len in [FRAME, FRAME + 1, RATE + 77, 3 * RATE] {
            assert_eq!(denoise(noise(len, 0.01)).len(), len, "{len}");
        }
    }

    #[test]
    fn steady_noise_is_turned_down_and_the_voice_kept() {
        let clean = bursts(10);
        // 20 dB below the tone's level. The prototype turns this noise down by 4.65 dB: a mild
        // filter, which is what keeps clean speech intact.
        let noisy: Vec<f32> = clean
            .iter()
            .zip(noise(clean.len(), rms(&tones(&clean)) / 10.0))
            .map(|(s, n)| s + n)
            .collect();
        let out = denoise(noisy.clone());
        let quieter = db(rms(&pauses(&out)) / rms(&pauses(&noisy)));
        assert!(
            (-5.2..-4.2).contains(&quieter),
            "the pauses' noise changed by {quieter:.1} dB, not about -4.65 dB"
        );
        let tone = db(rms(&tones(&out)) / rms(&tones(&clean)));
        assert!(tone.abs() < 0.5, "the tone changed by {tone:.1} dB");
    }

    #[test]
    fn clean_audio_is_practically_unchanged() {
        let clean = bursts(10);
        let out = denoise(clean.clone());
        let difference: Vec<f32> = out.iter().zip(&clean).map(|(a, b)| a - b).collect();
        let change = db(rms(&difference) / rms(&clean));
        assert!(change < -40.0, "clean audio changed: {change:.1} dB");
    }

    #[test]
    fn a_long_clip_reads_a_spread_of_frames_for_its_noise() {
        // Past MAX_NOISE_FRAMES frames (about 160 s): the estimate reads every few frames and
        // still turns the noise down.
        let clean = bursts(200);
        let noisy: Vec<f32> = clean
            .iter()
            .zip(noise(clean.len(), rms(&tones(&clean)) / 10.0))
            .map(|(s, n)| s + n)
            .collect();
        assert!(noisy.len() / HOP > MAX_NOISE_FRAMES);
        let out = denoise(noisy.clone());
        let quieter = db(rms(&pauses(&out)) / rms(&pauses(&noisy)));
        assert!(
            quieter < -4.0,
            "the pauses' noise went down only {quieter:.1} dB"
        );
    }

    #[test]
    fn percentile_interpolates_as_numpy_does() {
        assert_eq!(percentile(&mut [], 0.1), 0.0);
        assert_eq!(percentile(&mut [3.0], 0.1), 3.0);
        // np.percentile([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], 10) == 2.0
        let mut eleven: Vec<f32> = (1..=11).rev().map(|v| v as f32).collect();
        assert_eq!(percentile(&mut eleven, 0.1), 2.0);
        // np.percentile([4, 1, 3, 2], 10) == 1.3
        assert!((percentile(&mut [4.0, 1.0, 3.0, 2.0], 0.1) - 1.3).abs() < 1e-6);
    }
}
