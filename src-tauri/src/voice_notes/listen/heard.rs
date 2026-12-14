//! Whether a copy of an Instagram message is the message being heard: the copy's loudness,
//! 20 ms window by window, against the capture's at the place in the message Instagram's
//! slider showed. Used for a copy the browser cached long before the press
//! ([`super::cached`]), which could be another message of the same length.
//!
//! - **What is compared.** The windows heard since the first sound, the last [`MAX_WINDOWS`]
//!   of them (at least [`MIN_WINDOWS`], [`MIN_LOUD`] of them louder than silence), as dBFS
//!   floored at [`FLOOR`], against the copy's windows at every offset within [`SEARCH`]
//!   windows of where the slider put them. Pearson correlation; the copy is the message at
//!   [`MATCH`] or more.
//! - **Calibrated** (2026-12-14) on 458 speech clips joined into 30 s messages, 1 to 2 s heard
//!   at a random place, the right message against another: the right one scored 0.86 or more,
//!   another scored 0.8 or more in about one case in ten. So this is a guard, not proof: what
//!   picks the copy is still its length, and a recent copy wins.
//! - **Decoding** ([`levels_of`]) is the copy's first sound track, in memory, only as far as
//!   the comparison needs; nothing of it is kept.

use std::io::Cursor;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use super::capture::rms_dbfs;
use super::stop::SILENCE_DBFS;

/// The fewest windows heard to compare (1 s).
pub(crate) const MIN_WINDOWS: usize = 50;
/// The most windows heard compared, the latest (3 s).
const MAX_WINDOWS: usize = 150;
/// Of the windows compared, how many must be louder than silence.
const MIN_LOUD: usize = 25;
/// How far from where the slider puts them the windows are looked for, each way (0.5 s): the
/// slider lags the sound, and a reading is up to 100 ms old.
const SEARCH: usize = 25;
/// The level below which windows count as equal: room noise and the codec's floor.
const FLOOR: f32 = -60.0;
/// The correlation at which the copy is the message.
pub(crate) const MATCH: f32 = 0.8;
/// A window: 20 ms.
const WINDOW_SECONDS: f64 = 0.02;

/// What the capture heard so far: each 20 ms window's level since it started, and the latest
/// reading of the slider while it moved, as the window it came at and its value (seconds).
pub(crate) struct Heard<'a> {
    pub levels: &'a [f32],
    pub at: Option<(usize, f64)>,
}

impl Heard<'_> {
    /// The windows to compare, and where in the message the first of them should be (in
    /// windows); `None` when too little was heard, or the slider was never seen moving.
    fn segment(&self) -> Option<(&[f32], i64)> {
        let (window, value) = self.at?;
        // From the first sound: before it the message wasn't playing yet.
        let first = self.levels.iter().position(|l| *l > SILENCE_DBFS)?;
        let from = first.max(self.levels.len().saturating_sub(MAX_WINDOWS));
        let segment = &self.levels[from..];
        if segment.len() < MIN_WINDOWS {
            return None;
        }
        if segment.iter().filter(|l| **l > SILENCE_DBFS).count() < MIN_LOUD {
            return None;
        }
        let at = (value / WINDOW_SECONDS).round() as i64 + from as i64 - window as i64;
        Some((segment, at))
    }

    /// How many of the copy's windows [`score`] needs: up to the end of the search.
    pub(crate) fn needs(&self) -> Option<usize> {
        let (segment, at) = self.segment()?;
        Some((at + (SEARCH + segment.len()) as i64).max(0) as usize)
    }
}

/// How well the copy's window levels (`message`) match what was heard: the best correlation
/// near where the slider puts it. `None` when there is too little to compare.
pub(crate) fn score(heard: &Heard, message: &[f32]) -> Option<f32> {
    let (segment, at) = heard.segment()?;
    let n = segment.len();
    let floor = |l: &f32| l.max(FLOOR) as f64;
    let h: Vec<f64> = segment.iter().map(floor).collect();
    let mean = h.iter().sum::<f64>() / n as f64;
    let hz: Vec<f64> = h.iter().map(|x| x - mean).collect();
    let h_norm = hz.iter().map(|x| x * x).sum::<f64>().sqrt();
    if h_norm < 1e-6 {
        return None;
    }
    let m: Vec<f64> = message.iter().map(floor).collect();
    let first = (at - SEARCH as i64).max(0) as usize;
    let last = (at + SEARCH as i64).min(m.len() as i64 - n as i64);
    let mut best: Option<f64> = None;
    for k in first as i64..=last {
        let k = k as usize;
        let s = &m[k..k + n];
        let s_mean = s.iter().sum::<f64>() / n as f64;
        let (mut dot, mut s_norm) = (0.0, 0.0);
        for (x, y) in hz.iter().zip(s) {
            let y = y - s_mean;
            dot += x * y;
            s_norm += y * y;
        }
        if s_norm > 1e-6 {
            let r = dot / (h_norm * s_norm.sqrt());
            best = Some(best.map_or(r, |b| b.max(r)));
        }
    }
    best.map(|b| b as f32)
}

/// The level of each 20 ms window of `mp4`'s first sound track, mono, from its start and for
/// at most `windows` windows. `None` when it can't be decoded.
pub(crate) fn levels_of(mp4: &[u8], windows: usize) -> Option<Vec<f32>> {
    let source = MediaSourceStream::new(Box::new(Cursor::new(mp4.to_vec())), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("mp4");
    let mut format = symphonia::default::get_probe()
        .format(
            &hint,
            source,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .ok()?
        .format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.sample_rate.is_some())?;
    let (id, rate) = (track.id, track.codec_params.sample_rate?);
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .ok()?;
    let size = (rate / 50).max(1) as usize;
    let mut levels = Vec::new();
    let mut pending: Vec<f32> = Vec::with_capacity(size);
    while levels.len() < windows {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(_) => break,
        };
        if packet.track_id() != id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(_) => break,
        };
        let channels = decoded.spec().channels.count().max(1);
        let mut buffer = SampleBuffer::<f32>::new(decoded.capacity() as u64, *decoded.spec());
        buffer.copy_interleaved_ref(decoded);
        for frame in buffer.samples().chunks(channels) {
            pending.push(frame.iter().sum::<f32>() / channels as f32);
            if pending.len() == size {
                levels.push(rms_dbfs(&pending));
                pending.clear();
            }
        }
    }
    (!levels.is_empty()).then(|| {
        levels.truncate(windows);
        levels
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Speech-like levels: syllables of random loudness and length between pauses.
    pub(crate) fn speech(seed: u64, windows: usize) -> Vec<f32> {
        let mut state = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let mut next = move || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 33) as f32 / (1u64 << 31) as f32
        };
        let mut levels = Vec::with_capacity(windows);
        while levels.len() < windows {
            let loud = -35.0 + 25.0 * next();
            for _ in 0..(5.0 + 15.0 * next()) as usize {
                levels.push(loud + 4.0 * next());
            }
            for _ in 0..(2.0 + 10.0 * next()) as usize {
                levels.push(-70.0 + 10.0 * next());
            }
        }
        levels.truncate(windows);
        levels
    }

    /// What the capture heard of `message` played from its window `start` for `heard` windows,
    /// after `before` windows of silence, 6 dB quieter.
    pub(crate) fn heard_of(message: &[f32], start: usize, before: usize, heard: usize) -> Vec<f32> {
        let mut levels = vec![-120.0; before];
        levels.extend(message[start..start + heard].iter().map(|l| l - 6.0));
        levels
    }

    #[test]
    fn the_message_heard_matches_and_another_does_not() {
        let message = speech(1, 3000);
        let other = speech(2, 3000);
        // Played from 12 s in (Instagram resumes where it was left), heard for 1.5 s after
        // 0.3 s of nothing; the slider read 1 s in showed 12.9 s (100 ms behind the sound).
        let levels = heard_of(&message, 600, 15, 75);
        let heard = Heard {
            levels: &levels,
            at: Some((65, 12.9)),
        };
        let right = score(&heard, &message).unwrap();
        assert!(right > 0.99, "{right}");
        let wrong = score(&heard, &other).unwrap();
        assert!(wrong < MATCH, "{wrong}");
        assert!(heard.needs().unwrap() >= 600 + 75);
    }

    #[test]
    fn too_little_or_no_slider_is_no_score() {
        let message = speech(3, 1000);
        let levels = heard_of(&message, 0, 10, MIN_WINDOWS - 1);
        let heard = Heard {
            levels: &levels,
            at: Some((20, 0.2)),
        };
        assert_eq!(score(&heard, &message), None);
        let levels = heard_of(&message, 0, 10, 100);
        let unanchored = Heard {
            levels: &levels,
            at: None,
        };
        assert_eq!(score(&unanchored, &message), None);
        // Silence heard: nothing to compare.
        let quiet = vec![-120.0; 100];
        let heard = Heard {
            levels: &quiet,
            at: Some((50, 1.0)),
        };
        assert_eq!(score(&heard, &message), None);
    }

    #[test]
    fn a_copy_shorter_than_the_place_heard_is_no_score() {
        let message = speech(4, 2000);
        let levels = heard_of(&message, 1500, 0, 100);
        let heard = Heard {
            levels: &levels,
            at: Some((50, 31.0)),
        };
        assert_eq!(score(&heard, &message[..1000]), None);
    }

    #[test]
    fn an_aac_track_decodes_to_window_levels() {
        let mp4 = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests")
                .join("fixtures")
                .join("video_3s_h264_aac.mp4"),
        )
        .unwrap();
        let levels = levels_of(&mp4, 10_000).unwrap();
        assert!((140..=160).contains(&levels.len()), "{}", levels.len());
        assert!(levels.iter().all(|l| l.is_finite()));
        assert_eq!(levels_of(&mp4, 20).unwrap().len(), 20);
        assert_eq!(levels_of(b"not an mp4", 20), None);
    }
}
