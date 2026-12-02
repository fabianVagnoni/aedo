"""Generate speech fixtures for the STT benchmark and acoustic loopback tests.

Synthesizes dictation-style sentences with Kokoro (kokoro-onnx) and writes
16 kHz mono 16-bit PCM WAVs plus reference .txt files to
src-tauri/tests/fixtures/speech/. Run via scripts/make_fixtures.ps1, which sets
up the venv. Model files are downloaded to .bench/kokoro-models/ and checked
against pinned SHA-256 digests.
"""

import hashlib
import os
import sys
import urllib.request
import wave
from pathlib import Path

import numpy as np
from kokoro_onnx import Kokoro
from scipy.signal import resample_poly

ROOT = Path(__file__).resolve().parent.parent
MODEL_DIR = ROOT / ".bench" / "kokoro-models"
OUT_DIR = ROOT / "src-tauri" / "tests" / "fixtures" / "speech"

BASE_URL = "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/"
# SHA-256 digests recorded on first download of the v1.0 release assets.
MODELS = {
    "kokoro-v1.0.onnx": "7d5df8ecf7d4b1878015a32686053fd0eebe2bc377234608764cc0ef3636a6c5",
    "voices-v1.0.bin": "bca610b8308e8d99f32e6fe4197e7ec01679264efed0cac9140fe9c29f1fbf7d",
}

TARGET_RATE = 16000
LEAD_TAIL_S = 0.3
SENTENCE_GAP_S = 0.6

# name -> (voice, kokoro language, sentences). Sentences are synthesized
# separately and joined with a silent gap; the reference text is their join.
FIXTURES = {
    "en_short": (
        "af_heart",
        "en-us",
        ["Please send me the report by Friday afternoon."],
    ),
    "en_med": (
        "af_heart",
        "en-us",
        [
            "Hi Sarah, just a quick note to let you know that the team meeting "
            "has moved to Thursday morning in the main conference room."
        ],
    ),
    "en_long": (
        "af_heart",
        "en-us",
        [
            "Hi Daniel, thanks for sending over the draft of the proposal.",
            "I read through it last night and I think the structure works well.",
            "The budget section needs a little more detail about the licensing costs.",
            "Could you also add a short paragraph explaining the schedule for the first phase?",
            "Once that is done, send it to Maria for a final review before the end of the week, so we can send it to the client.",
        ],
    ),
    "es_short": (
        "ef_dora",
        "es",
        ["Por favor, envíame el informe antes del viernes."],
    ),
    "es_med": (
        "ef_dora",
        "es",
        [
            "Hola Carlos, te escribo para avisarte de que la reunión de mañana "
            "se ha movido a la sala grande del segundo piso, junto a la recepción del edificio."
        ],
    ),
}


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def ensure_models() -> None:
    MODEL_DIR.mkdir(parents=True, exist_ok=True)
    for name, expected in MODELS.items():
        path = MODEL_DIR / name
        if not path.exists() or sha256_of(path) != expected:
            print(f"downloading {name} ...", flush=True)
            part = path.with_name(name + ".part")
            urllib.request.urlretrieve(BASE_URL + name, part)
            actual = sha256_of(part)
            if actual != expected:
                part.unlink()
                sys.exit(
                    f"SHA-256 mismatch for {name}\n  expected {expected}\n  actual   {actual}\n"
                    "Refusing to use the download; investigate before trusting it."
                )
            os.replace(part, path)


def to_16k(samples: np.ndarray, rate: int) -> np.ndarray:
    gcd = np.gcd(rate, TARGET_RATE)
    return resample_poly(samples, TARGET_RATE // gcd, rate // gcd).astype(np.float32)


def silence(seconds: float) -> np.ndarray:
    return np.zeros(int(round(seconds * TARGET_RATE)), dtype=np.float32)


def write_wav(path: Path, samples: np.ndarray) -> None:
    pcm = (np.clip(samples, -1.0, 1.0) * 32767.0).astype("<i2")
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(TARGET_RATE)
        w.writeframes(pcm.tobytes())


def main() -> None:
    ensure_models()
    kokoro = Kokoro(str(MODEL_DIR / "kokoro-v1.0.onnx"), str(MODEL_DIR / "voices-v1.0.bin"))
    OUT_DIR.mkdir(parents=True, exist_ok=True)

    for name, (voice, lang, sentences) in FIXTURES.items():
        parts = [silence(LEAD_TAIL_S)]
        for i, sentence in enumerate(sentences):
            if i:
                parts.append(silence(SENTENCE_GAP_S))
            audio, rate = kokoro.create(sentence, voice=voice, speed=1.0, lang=lang)
            parts.append(to_16k(np.asarray(audio, dtype=np.float32), rate))
        parts.append(silence(LEAD_TAIL_S))
        samples = np.concatenate(parts)

        write_wav(OUT_DIR / f"{name}.wav", samples)
        (OUT_DIR / f"{name}.txt").write_text(" ".join(sentences) + "\n", encoding="utf-8", newline="\n")
        print(f"{name}: {len(samples) / TARGET_RATE:.2f} s ({voice})")


if __name__ == "__main__":
    main()
