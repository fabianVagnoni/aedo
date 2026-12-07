"""Generate the voice-note benchmark audio: mono Ogg Opus at WhatsApp's bit rate.

Reads the 16 kHz clips of scripts/vocab_fixtures.json from .bench/vocab/clips/ (made by
make_vocab_fixtures.py), upsamples them to 48 kHz, encodes each as Ogg Opus into
.bench/voicenotes/<id>.ogg and prints the average bit rate (it must be 18-24 kbit/s, the range of
WhatsApp voice notes). It also writes .bench/voicenotes/long_2min.ogg, a 2-minute note made of
clips with short silences, for the timing part of voice_notes::bench.

Clips: English and Spanish, halves tune and gate (the `dev` set of the vocabulary bench) and
holdout2. Resampling is band-limited: the clip's spectrum is zero-padded to three times its length
and transformed back (numpy FFT), which is exact for a 16 kHz signal and adds no aliasing. The
encoder is libsndfile's libopus; `compression_level` 0.95 gives about 20 kbit/s with Ogg framing.

Run (in a venv made from requirements-voice-notes.txt; it takes seconds):
  .bench\\venv-audio\\Scripts\\python.exe -I scripts\\make_voice_note_fixtures.py
"""

import json
import sys
from pathlib import Path

import numpy as np
import soundfile as sf

ROOT = Path(__file__).resolve().parent.parent
MANIFEST = ROOT / "scripts" / "vocab_fixtures.json"
CLIPS = ROOT / ".bench" / "vocab" / "clips"
OUT = ROOT / ".bench" / "voicenotes"

HALVES = {"tune", "gate", "holdout2"}
LANGS = {"en", "es"}
SRC_RATE = 16_000
OPUS_RATE = 48_000
# libsndfile maps this 0..1 value to the Opus bit rate (0 is the highest, 1 the lowest).
COMPRESSION_LEVEL = 0.95
BITRATE_RANGE_KBPS = (18.0, 24.0)
LONG_SECONDS = 120.0
LONG_GAP_S = 0.6


def upsample_3x(x: np.ndarray) -> np.ndarray:
    """16 kHz to 48 kHz: zero-pad the spectrum to 3x the length, transform back."""
    n = len(x)
    spectrum = np.fft.rfft(x)
    padded = np.zeros(3 * n // 2 + 1, dtype=complex)
    padded[: len(spectrum)] = spectrum
    return np.fft.irfft(padded, 3 * n) * 3.0


def write_opus(path: Path, x16: np.ndarray) -> float:
    """Encodes `x16` (16 kHz mono float) as mono Ogg Opus; returns the file's kbit/s."""
    y = np.clip(upsample_3x(x16), -1.0, 1.0)
    sf.write(
        path,
        y,
        OPUS_RATE,
        format="OGG",
        subtype="OPUS",
        compression_level=COMPRESSION_LEVEL,
    )
    return path.stat().st_size * 8 / (len(x16) / SRC_RATE) / 1000


def read_clip(clip_id: str) -> np.ndarray:
    x, rate = sf.read(CLIPS / f"{clip_id}.wav", dtype="float64")
    assert rate == SRC_RATE and x.ndim == 1, clip_id
    return x


def main() -> int:
    manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
    clips = [
        c for c in manifest["clips"] if c["half"] in HALVES and c["lang"] in LANGS
    ]
    OUT.mkdir(parents=True, exist_ok=True)
    total_bytes = 0
    total_seconds = 0.0
    for clip in clips:
        x = read_clip(clip["id"])
        path = OUT / f"{clip['id']}.ogg"
        write_opus(path, x)
        total_bytes += path.stat().st_size
        total_seconds += len(x) / SRC_RATE
    average = total_bytes * 8 / total_seconds / 1000
    print(
        f"{len(clips)} clips, {total_seconds:.0f} s of speech, "
        f"average {average:.1f} kbit/s (level {COMPRESSION_LEVEL})"
    )
    if not BITRATE_RANGE_KBPS[0] <= average <= BITRATE_RANGE_KBPS[1]:
        print(f"average outside {BITRATE_RANGE_KBPS} kbit/s: change COMPRESSION_LEVEL")
        return 1

    # The long note: clips in manifest order (English and Spanish as they come), with a gap
    # between them, until it is LONG_SECONDS long.
    gap = np.zeros(int(LONG_GAP_S * SRC_RATE))
    pieces: list[np.ndarray] = []
    length = 0.0
    for clip in clips:
        x = read_clip(clip["id"])
        pieces += [x, gap]
        length += len(x) / SRC_RATE + LONG_GAP_S
        if length >= LONG_SECONDS:
            break
    long_note = np.concatenate(pieces)
    long_path = OUT / "long_2min.ogg"
    rate = write_opus(long_path, long_note)
    print(
        f"long_2min.ogg: {len(long_note) / SRC_RATE:.1f} s, {rate:.1f} kbit/s, "
        f"{long_path.stat().st_size / 1024:.0f} KB"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
