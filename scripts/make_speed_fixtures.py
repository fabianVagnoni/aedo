"""Generate the playback-speed benchmark audio: the voice-note clips as a browser plays them faster.

A voice message the app listens to is played by the browser. At a speed above 1x, Chrome keeps the
pitch and drops time with WSOLA (media/filters/audio_renderer_algorithm.cc: a 20 ms overlap-add
window, hop of half a window, best match searched 30 ms wide). This script does the same to the
16 kHz clips of scripts/vocab_fixtures.json (halves tune, gate and holdout2, English and Spanish,
the voice-note bench's set) and writes 16 kHz mono 16-bit WAV files to
.bench/speed/<speed>/<id>.wav, one folder per speed in SPEEDS. A folder ending in "-back" holds the
clip played at that speed and then stretched back to its own length with the same algorithm, which
is what the app could do before transcribing.

Run (in a venv with numpy and scipy; it takes about a minute):
  .bench\\venv\\Scripts\\python.exe -I scripts\\make_speed_fixtures.py
"""

import json
import sys
from pathlib import Path

import numpy as np
from scipy.io import wavfile

ROOT = Path(__file__).resolve().parent.parent
MANIFEST = ROOT / "scripts" / "vocab_fixtures.json"
CLIPS = ROOT / ".bench" / "vocab" / "clips"
OUT = ROOT / ".bench" / "speed"

HALVES = {"tune", "gate", "holdout2"}
LANGS = {"en", "es"}
RATE = 16_000
# Chrome's WSOLA: the overlap-add window and the width of the search for the best match.
WINDOW = RATE * 20 // 1000
SEARCH = RATE * 30 // 1000
# (folder, speed, stretched back to the clip's length)
SPEEDS = [
    ("x1.25", 1.25, False),
    ("x1.5", 1.5, False),
    ("x1.75", 1.75, False),
    ("x2.0", 2.0, False),
    ("x2.0-back", 2.0, True),
]


def wsola(x: np.ndarray, speed: float) -> np.ndarray:
    """Time-scale `x` by `speed` (2.0 is twice as fast) and keep its pitch.

    Each output hop of half a window takes the input segment, within half the search width of
    where the speed puts it, that best continues the segment taken before (highest normalised
    correlation with what followed it), and overlap-adds it under a periodic Hann window (whose
    halves sum to one).
    """
    n, hop, radius = WINDOW, WINDOW // 2, SEARCH // 2
    window = 0.5 - 0.5 * np.cos(2 * np.pi * np.arange(n) / n)
    padded = np.concatenate([x, np.zeros(n + hop + 2 * radius, dtype=np.float64)])
    last = len(padded) - n
    frames = int(np.ceil(len(x) / speed / hop)) + 1
    out = np.zeros(frames * hop + n)
    taken = 0
    for k in range(frames):
        if k == 0:
            pos = 0
        else:
            nominal = int(round(k * hop * speed))
            lo, hi = max(0, nominal - radius), min(last, nominal + radius)
            target = padded[taken + hop : taken + hop + n]
            if hi <= lo:
                pos = min(max(nominal, 0), last)
            else:
                cands = np.lib.stride_tricks.sliding_window_view(padded[lo : hi + n], n)
                dots = cands @ target
                norms = np.sqrt(np.einsum("ij,ij->i", cands, cands)) + 1e-9
                pos = lo + int(np.argmax(dots / norms))
        out[k * hop : k * hop + n] += window * padded[pos : pos + n]
        taken = pos
    return out[: int(round(len(x) / speed))]


def read_clip(clip_id: str) -> np.ndarray:
    rate, data = wavfile.read(CLIPS / f"{clip_id}.wav")
    if rate != RATE:
        raise SystemExit(f"{clip_id}: {rate} Hz, expected {RATE}")
    if data.dtype == np.int16:
        return data.astype(np.float64) / 32768.0
    return data.astype(np.float64)


def write_clip(path: Path, x: np.ndarray) -> None:
    pcm = np.clip(np.round(x * 32767.0), -32768, 32767).astype(np.int16)
    wavfile.write(path, RATE, pcm)


def main() -> int:
    manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
    clips = [c for c in manifest["clips"] if c["half"] in HALVES and c["lang"] in LANGS]
    if not clips:
        print("no clips: check scripts/vocab_fixtures.json", file=sys.stderr)
        return 1
    for folder, _, _ in SPEEDS:
        (OUT / folder).mkdir(parents=True, exist_ok=True)
    seconds = 0.0
    for clip in clips:
        x = read_clip(clip["id"])
        seconds += len(x) / RATE
        for folder, speed, back in SPEEDS:
            y = wsola(x, speed)
            if back:
                y = wsola(y, 1.0 / speed)[: len(x)]
            write_clip(OUT / folder / f"{clip['id']}.wav", y)
    print(f"{len(clips)} clips, {seconds:.0f} s of speech, {len(SPEEDS)} speeds into {OUT}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
