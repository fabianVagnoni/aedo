//! A message the browser played faster, brought back to its own speed before it is transcribed.
//!
//! Telegram Web plays a voice message or a round video at 2x when the listen asks it to (see
//! `run`), and Chrome keeps the pitch by WSOLA. Parakeet hears 2x speech much worse than speech at
//! its own pace, and stretching it back first recovers most of that (docs/benchmarks/voice-notes.md,
//! "Playback speed"). This is the same WSOLA as `scripts/make_speed_fixtures.py`, the one the
//! benchmark measured, at the capture's 16 kHz: a 20 ms Hann window overlap-added at half a window,
//! each frame taken where it best continues the frame before (highest normalised correlation),
//! within 30 ms of where the speed puts it. The search is coarse (every [`COARSE`] samples), then
//! fine around the best, so a long message takes a fraction of a second.

use super::capture::{RATE, WINDOW as CAPTURE_WINDOW};

/// The overlap-add window: 20 ms, as Chrome.
const WINDOW: usize = RATE as usize / 50;
/// How wide the search for the best match is: 30 ms, as Chrome.
const SEARCH: usize = RATE as usize * 3 / 100;
/// The coarse search's step, in samples.
const COARSE: usize = 4;

const _: () = assert!(WINDOW == CAPTURE_WINDOW);

/// `x` played `speed` times as fast (0.5 is half as fast), its pitch kept. Its length is
/// `x.len() / speed`, rounded. A speed of 1, a speed that isn't positive and finite, and an empty
/// `x` give `x` as it is.
pub(crate) fn wsola(x: &[f32], speed: f64) -> Vec<f32> {
    if x.is_empty() || !speed.is_finite() || speed <= 0.0 || speed == 1.0 {
        return x.to_vec();
    }
    let (n, hop, radius) = (WINDOW, WINDOW / 2, SEARCH / 2);
    let window: Vec<f32> = (0..n)
        .map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos()) as f32)
        .collect();
    let mut padded = x.to_vec();
    padded.resize(x.len() + n + hop + 2 * radius, 0.0);
    let last = padded.len() - n;
    // Running sums of squares, for each candidate's energy.
    let mut energy = Vec::with_capacity(padded.len() + 1);
    energy.push(0.0f64);
    for &s in &padded {
        energy.push(energy[energy.len() - 1] + f64::from(s) * f64::from(s));
    }
    let length = (x.len() as f64 / speed).round() as usize;
    let frames = (x.len() as f64 / speed / hop as f64).ceil() as usize + 1;
    let mut out = vec![0.0f32; frames * hop + n];
    let mut taken = 0;
    for k in 0..frames {
        let pos = if k == 0 {
            0
        } else {
            let nominal = (k as f64 * hop as f64 * speed).round() as usize;
            let (lo, hi) = (nominal.saturating_sub(radius), (nominal + radius).min(last));
            if hi <= lo {
                nominal.min(last)
            } else {
                // What followed the frame taken before: the best continuation of it.
                let from = (taken + hop).min(last);
                best_match(&padded, &energy, &padded[from..from + n], lo, hi)
            }
        };
        for (i, w) in window.iter().enumerate() {
            out[k * hop + i] += w * padded[pos + i];
        }
        taken = pos;
    }
    out.truncate(length);
    out
}

/// The start in `lo..=hi` whose window in `x` correlates best with `target`, normalised by the
/// window's energy: coarse, then fine around the coarse best.
fn best_match(x: &[f32], energy: &[f64], target: &[f32], lo: usize, hi: usize) -> usize {
    let n = target.len();
    let score = |at: usize| {
        let dot: f32 = x[at..at + n].iter().zip(target).map(|(a, b)| a * b).sum();
        let norm = (energy[at + n] - energy[at]).max(0.0).sqrt() + 1e-9;
        f64::from(dot) / norm
    };
    let pick = |range: &mut dyn Iterator<Item = usize>| {
        range
            .map(|at| (at, score(at)))
            .fold((lo, f64::NEG_INFINITY), |best, (at, s)| {
                if s > best.1 {
                    (at, s)
                } else {
                    best
                }
            })
            .0
    };
    let coarse = pick(&mut (lo..=hi).step_by(COARSE));
    let (from, to) = (
        coarse.saturating_sub(COARSE - 1).max(lo),
        (coarse + COARSE - 1).min(hi),
    );
    pick(&mut (from..=to))
}

/// A capture brought back to its own speed: `parts` are where each speed starts, in samples and
/// in order, the first at 0; each part is stretched by its speed (a part at 1 is kept as it is)
/// and the parts are joined. No parts, or one at 1, give `samples` as they are.
pub(crate) fn to_own_speed(samples: &[f32], parts: &[(usize, f64)]) -> Vec<f32> {
    if parts.iter().all(|&(_, speed)| speed == 1.0) {
        return samples.to_vec();
    }
    let mut out = Vec::with_capacity(samples.len() * 2);
    for (i, &(start, speed)) in parts.iter().enumerate() {
        let end = parts.get(i + 1).map_or(samples.len(), |&(next, _)| next);
        let (start, end) = (start.min(samples.len()), end.min(samples.len()));
        if start < end {
            out.extend(wsola(&samples[start..end], 1.0 / speed));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f64, seconds: f64) -> Vec<f32> {
        let n = (seconds * f64::from(RATE)) as usize;
        (0..n)
            .map(|i| (0.5 * (std::f64::consts::TAU * hz * i as f64 / f64::from(RATE)).sin()) as f32)
            .collect()
    }

    /// The frequency of a steady tone, from its rising zero crossings (the ends left out).
    fn frequency(x: &[f32]) -> f64 {
        let x = &x[x.len() / 10..x.len() * 9 / 10];
        let crossings = x.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        crossings as f64 / (x.len() as f64 / f64::from(RATE))
    }

    fn rms(x: &[f32]) -> f64 {
        let x = &x[x.len() / 10..x.len() * 9 / 10];
        (x.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
    }

    #[test]
    fn the_length_follows_the_speed() {
        let x = sine(220.0, 1.0);
        assert_eq!(wsola(&x, 2.0).len(), 8_000);
        assert_eq!(wsola(&x, 0.5).len(), 32_000);
        assert_eq!(wsola(&x, 1.5).len(), 10_667);
        assert_eq!(wsola(&x, 1.0 / 1.5).len(), 24_000);
    }

    #[test]
    fn the_pitch_and_the_loudness_are_kept() {
        for speed in [2.0, 0.5, 1.5, 1.0 / 1.5] {
            let y = wsola(&sine(440.0, 1.0), speed);
            let hz = frequency(&y);
            assert!((hz - 440.0).abs() < 440.0 * 0.02, "{speed}x: {hz:.1} Hz");
            let level = rms(&y) / rms(&sine(440.0, 1.0));
            assert!((level - 1.0).abs() < 0.05, "{speed}x: level {level:.3}");
        }
    }

    #[test]
    fn a_tone_played_fast_and_slowed_back_is_the_tone() {
        let x = sine(300.0, 1.0);
        let back = wsola(&wsola(&x, 2.0), 0.5);
        assert_eq!(back.len(), x.len());
        assert!((frequency(&back) - 300.0).abs() < 6.0);
        assert!((rms(&back) / rms(&x) - 1.0).abs() < 0.05);
    }

    #[test]
    fn speed_one_nothing_and_nonsense_change_nothing() {
        let x = sine(100.0, 0.1);
        assert_eq!(wsola(&x, 1.0), x);
        assert_eq!(wsola(&x, 0.0), x);
        assert_eq!(wsola(&x, f64::NAN), x);
        assert_eq!(wsola(&x, -2.0), x);
        assert!(wsola(&[], 2.0).is_empty());
        // Shorter than a window: still stretched to its length.
        assert_eq!(wsola(&x[..100], 0.5).len(), 200);
    }

    #[test]
    fn silence_stays_silent() {
        let y = wsola(&[0.0; 16_000], 0.5);
        assert_eq!(y.len(), 32_000);
        assert!(y.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn each_part_comes_back_by_its_own_speed() {
        // One second at 1x (before the speed was set), then two seconds of 2x.
        let mut x = sine(200.0, 1.0);
        x.extend(sine(400.0, 2.0));
        let y = to_own_speed(&x, &[(0, 1.0), (16_000, 2.0)]);
        assert_eq!(y.len(), 16_000 + 64_000);
        assert_eq!(&y[..16_000], &x[..16_000]);
        assert!((frequency(&y[16_000..]) - 400.0).abs() < 8.0);
        // A part past the end, and parts all at 1, change nothing.
        assert_eq!(to_own_speed(&x, &[(0, 1.0), (99_999, 2.0)]), x);
        assert_eq!(to_own_speed(&x, &[(0, 1.0)]), x);
        assert_eq!(to_own_speed(&x, &[]), x);
        // A user's own 1.5x before the switch to 2x.
        let z = to_own_speed(&x, &[(0, 1.5), (16_000, 2.0)]);
        assert_eq!(z.len(), 24_000 + 64_000);
    }

    #[test]
    #[ignore = "timing: run in release with --exact"]
    fn five_minutes_take_well_under_a_second() {
        // Five minutes of a message, played at 2x: 150 s captured.
        let x: Vec<f32> = (0..150 * 16_000)
            .map(|i| ((i as f32 * 0.07).sin() + (i as f32 * 0.013).sin()) * 0.3)
            .collect();
        let started = std::time::Instant::now();
        let y = to_own_speed(&x, &[(0, 2.0)]);
        let took = started.elapsed();
        println!(
            "{} s back to {} s in {took:?}",
            x.len() / 16_000,
            y.len() / 16_000
        );
        assert!(took < std::time::Duration::from_secs(1), "{took:?}");
    }
}
