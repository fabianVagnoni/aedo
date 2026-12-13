//! Aedo: turns steady background noise down before a file or a voice message is transcribed.
//!
//! Parakeet TDT 0.6B v3 picks the language itself and can't be told it. On noisy speech that
//! mixes in English words, it slides into translating the rest into English: about 30 dB of noise
//! is enough for a share of the pieces (`docs/benchmarks/noise-drift.md`). Taking the steady noise
//! out first keeps most of them in the language spoken. On clean audio the transcripts stay the
//! same (measured with Parakeet; other models get the filter too, unmeasured).
//!
//! Spectral subtraction: a short-time Fourier transform (512-sample periodic Hann frames, a
//! 128-sample hop, zero-padded at both ends), each frequency's noise estimated as the 10th
//! percentile of its magnitude over the clip, each frame's bins scaled by
//! `max(1 - 1.5 * noise / magnitude, 0.1)`, and the frames overlap-added back. This is the
//! prototype the benchmark measured (SciPy's `stft`/`istft` with the same settings), with two
//! differences: a clip longer than about 160 s estimates its noise from an even spread of 20,000
//! frames, and frames of digital silence (a capture before playback starts) are left out of the
//! estimate, which would otherwise read the silence as the noise and turn the filter off.
//!
//! The clip is filtered in place: frames are read from it as if padded, and each output sample is
//! written back once no later frame needs the input under it.

use std::time::Instant;

use log::info;
use rustfft::{num_complex::Complex32, Fft, FftPlanner};

const FRAME: usize = 512;
const HOP: usize = 128;
const BINS: usize = FRAME / 2 + 1;
/// Zeros before the clip, so its first sample sits mid-frame.
const LEAD: usize = FRAME / 2;
/// A frequency's noise is this percentile of its magnitude over the clip: the quiet moments.
const NOISE_PERCENTILE: f32 = 0.10;
/// How much of the noise estimate each bin loses.
const OVER_SUBTRACTION: f32 = 1.5;
/// No bin is turned down below this gain (-20 dB), so speech under the noise isn't cut out.
const FLOOR: f32 = 0.1;
/// The noise estimate reads at most this many frames, evenly spread, so a long file doesn't hold
/// every frame's magnitudes (an hour has about 450,000 frames).
const MAX_NOISE_FRAMES: usize = 20_000;
/// A frame whose samples are all below this (zero in 16-bit audio) is digital silence.
const SILENT: f32 = 0.5 / 32_768.0;
/// SciPy's 1e-9 floor on a magnitude, which it measures divided by the window's sum (256).
const MIN_MAGNITUDE: f32 = 1e-9 * (FRAME / 2) as f32;

/// `samples` (16 kHz mono) with steady noise turned down, the same length. A clip shorter than one
/// frame, or with a sample that isn't finite, is returned as it is.
pub fn denoise(mut samples: Vec<f32>) -> Vec<f32> {
    if samples.len() < FRAME || !samples.iter().all(|s| s.is_finite()) {
        return samples;
    }
    let started = Instant::now();
    let transform = Transform::new(samples.len());
    let noise = transform.noise(&samples, transform.frames.div_ceil(MAX_NOISE_FRAMES));
    transform.subtract(&mut samples, &noise);
    info!(
        "Turned down the noise in {:.1}s of audio in {} ms",
        samples.len() as f64 / 16_000.0,
        started.elapsed().as_millis()
    );
    samples
}

/// The short-time transform of a clip of `len` samples.
struct Transform {
    len: usize,
    frames: usize,
    window: Vec<f32>,
    forward: std::sync::Arc<dyn Fft<f32>>,
    inverse: std::sync::Arc<dyn Fft<f32>>,
}

impl Transform {
    fn new(len: usize) -> Self {
        // Half a frame of zeros on both sides, then enough for whole hops (SciPy's `boundary` and
        // `padded`).
        let padded = len + FRAME;
        let padded = padded + (HOP - (padded - FRAME) % HOP) % HOP;
        let mut planner = FftPlanner::<f32>::new();
        Self {
            len,
            frames: 1 + (padded - FRAME) / HOP,
            window: (0..FRAME)
                .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / FRAME as f32).cos())
                .collect(),
            forward: planner.plan_fft_forward(FRAME),
            inverse: planner.plan_fft_inverse(FRAME),
        }
    }

    /// The padded clip's sample `at`: zero outside the clip.
    fn sample(&self, samples: &[f32], at: usize) -> f32 {
        at.checked_sub(LEAD)
            .and_then(|i| samples.get(i))
            .copied()
            .unwrap_or(0.0)
    }

    /// Whether every sample of `frame` is digital silence.
    fn silent(&self, samples: &[f32], frame: usize) -> bool {
        let start = frame * HOP;
        (start..start + FRAME).all(|at| self.sample(samples, at).abs() < SILENT)
    }

    /// `frame`'s spectrum, in `buffer`.
    fn spectrum(&self, samples: &[f32], frame: usize, buffer: &mut Vec<Complex32>) {
        let start = frame * HOP;
        buffer.clear();
        buffer.extend(
            self.window
                .iter()
                .enumerate()
                .map(|(i, w)| Complex32::new(self.sample(samples, start + i) * w, 0.0)),
        );
        self.forward.process(buffer);
    }

    /// Each bin's noise: the percentile of its magnitude over every `stride`th frame that isn't
    /// digital silence. Zero when every frame read is silent.
    fn noise(&self, samples: &[f32], stride: usize) -> Vec<f32> {
        let mut magnitudes: Vec<Vec<f32>> = (0..BINS)
            .map(|_| Vec::with_capacity(self.frames / stride + 1))
            .collect();
        let mut buffer = Vec::with_capacity(FRAME);
        for frame in (0..self.frames).step_by(stride) {
            if self.silent(samples, frame) {
                continue;
            }
            self.spectrum(samples, frame, &mut buffer);
            for (bin, values) in magnitudes.iter_mut().enumerate() {
                values.push(buffer[bin].norm());
            }
        }
        magnitudes
            .iter_mut()
            .map(|values| percentile(values, NOISE_PERCENTILE))
            .collect()
    }

    /// Scales every frame's bins down by `noise` and overlap-adds them back into `samples`. Output
    /// sample `at` (padded) is final once the frame starting past it is the next one, and that
    /// frame and every later one read only input from `at` on, so it is written straight back.
    fn subtract(&self, samples: &mut [f32], noise: &[f32]) {
        // The sums for the output samples one frame spans, indexed by padded position mod FRAME.
        let mut sums = Sums {
            value: [0.0; FRAME],
            weight: [0.0; FRAME],
        };
        let mut buffer = Vec::with_capacity(FRAME);
        for frame in 0..self.frames {
            self.spectrum(samples, frame, &mut buffer);
            for (bin, &noise) in noise.iter().enumerate() {
                let magnitude = buffer[bin].norm().max(MIN_MAGNITUDE);
                let gain = (1.0 - OVER_SUBTRACTION * noise / magnitude).max(FLOOR);
                buffer[bin] *= gain;
                if bin > 0 && bin < FRAME / 2 {
                    buffer[FRAME - bin] *= gain;
                }
            }
            self.inverse.process(&mut buffer);
            let start = frame * HOP;
            for (i, (value, w)) in buffer.iter().zip(&self.window).enumerate() {
                let slot = (start + i) % FRAME;
                sums.value[slot] += value.re / FRAME as f32 * w;
                sums.weight[slot] += w * w;
            }
            for at in start..start + HOP {
                sums.finish(samples, at, self.len);
            }
        }
        for at in self.frames * HOP..(self.frames - 1) * HOP + FRAME {
            sums.finish(samples, at, self.len);
        }
    }
}

/// Overlap-add sums for one frame's span of output samples.
struct Sums {
    value: [f32; FRAME],
    weight: [f32; FRAME],
}

impl Sums {
    /// Writes padded output sample `at` into `samples` (when it falls in the clip of `len`) and
    /// frees its slot. Normalised by the window's summed square, as SciPy's `istft`.
    fn finish(&mut self, samples: &mut [f32], at: usize, len: usize) {
        let slot = at % FRAME;
        if let Some(i) = at.checked_sub(LEAD).filter(|i| *i < len) {
            samples[i] = if self.weight[slot] > 1e-10 {
                self.value[slot] / self.weight[slot]
            } else {
                self.value[slot]
            };
        }
        self.value[slot] = 0.0;
        self.weight[slot] = 0.0;
    }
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
                if (i / (RATE / 2)).is_multiple_of(2) {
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

    /// `clean` with white noise `below` dB under its tones' level.
    fn with_noise(clean: &[f32], below: f32) -> Vec<f32> {
        let level = rms(&tones(clean)) / 10f32.powf(below / 20.0);
        clean
            .iter()
            .zip(noise(clean.len(), level))
            .map(|(s, n)| s + n)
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
    fn it_matches_the_measured_scipy_prototype() {
        // 4096 samples: a tone for 1024, a pause for 1024, twice, under white noise of RMS 0.02.
        // The expected values are the prototype's (`scipy.signal.stft`/`istft`, nperseg 512,
        // noverlap 384, the 10th percentile, 1.5, 0.1) on the same input, in float64.
        let input: Vec<f32> = noise(4096, 0.02)
            .into_iter()
            .enumerate()
            .map(|(i, n)| {
                let tone = if (i / 1024).is_multiple_of(2) {
                    0.3 * (2.0 * std::f32::consts::PI * 440.0 * i as f32 / RATE as f32).sin()
                } else {
                    0.0
                };
                tone + n
            })
            .collect();
        assert!((input[0] - 0.026_290_2).abs() < 1e-6, "{}", input[0]);
        let out = denoise(input);
        for (at, expected) in [
            (0, 0.038_849_78),
            (100, -0.275_441_6),
            (511, 0.087_501_37),
            (1000, 0.017_559_27),
            (2047, 0.055_684_74),
            (3000, -0.025_312_32),
            (4000, -0.011_439_6),
            (4095, 0.005_041_564),
        ] {
            assert!(
                (out[at] - expected).abs() < 1e-4,
                "sample {at}: {} against {expected}",
                out[at]
            );
        }
        assert!((rms(&out) - 0.148_900_4).abs() < 1e-4, "{}", rms(&out));
    }

    #[test]
    fn short_silent_and_broken_clips_are_left_as_they_are() {
        for len in [0, 1, FRAME - 1] {
            let short = vec![0.5; len];
            assert_eq!(denoise(short.clone()), short, "{len}");
        }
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
        for len in [FRAME, FRAME + 1, FRAME + HOP - 1, RATE + 77, 3 * RATE] {
            assert_eq!(denoise(noise(len, 0.01)).len(), len, "{len}");
        }
    }

    #[test]
    fn steady_noise_is_turned_down_and_the_voice_kept() {
        let clean = bursts(10);
        let noisy = with_noise(&clean, 20.0);
        let out = denoise(noisy.clone());
        // The prototype turns this noise down by 4.65 dB: a mild filter.
        let quieter = db(rms(&pauses(&out)) / rms(&pauses(&noisy)));
        assert!(
            (-5.2..-4.2).contains(&quieter),
            "the pauses' noise changed by {quieter:.1} dB, not about -4.65 dB"
        );
        let tone = db(rms(&tones(&out)) / rms(&tones(&clean)));
        assert!(tone.abs() < 0.5, "the tone changed by {tone:.1} dB");
    }

    #[test]
    fn a_quiet_recording_keeps_its_voice() {
        // A clean recording still has a noise floor, here 50 dB under the voice.
        let clean = bursts(10);
        let out = denoise(with_noise(&clean, 50.0));
        let tone = db(rms(&tones(&out)) / rms(&tones(&clean)));
        assert!(tone.abs() < 0.5, "the tone changed by {tone:.1} dB");
    }

    #[test]
    fn digital_silence_is_left_out_of_the_noise() {
        // A capture's silence before playback starts: 4 s of exact zeros, 40% of the clip.
        let noisy = with_noise(&bursts(6), 20.0);
        let mut captured = vec![0.0; 4 * RATE];
        captured.extend_from_slice(&noisy);
        let out = denoise(captured);
        assert!(out[..4 * RATE - FRAME].iter().all(|s| *s == 0.0));
        let quieter = db(rms(&pauses(&out[4 * RATE..])) / rms(&pauses(&noisy)));
        assert!(
            quieter < -4.0,
            "the pauses' noise went down only {quieter:.1} dB"
        );
    }

    #[test]
    fn a_long_clip_reads_a_spread_of_frames_for_its_noise() {
        // Past MAX_NOISE_FRAMES frames (about 160 s), every second frame is read.
        let noisy = with_noise(&bursts(200), 20.0);
        let transform = Transform::new(noisy.len());
        let stride = transform.frames.div_ceil(MAX_NOISE_FRAMES);
        assert_eq!(stride, 2);
        let every = transform.noise(&noisy, 1);
        let spread = transform.noise(&noisy, stride);
        let apart = every
            .iter()
            .zip(&spread)
            .map(|(a, b)| db(b / a).abs())
            .fold(0.0, f32::max);
        assert!(apart < 0.5, "the estimates differ by up to {apart:.2} dB");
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
