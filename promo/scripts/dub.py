"""Says the sentence of the real dictation in an AI voice, for film B.

  ..\\.bench\\venv\\Scripts\\python.exe -I -X utf8 scripts\\dub.py <folder with the Kokoro model> <out folder>

Writes dub.wav, for `footage.py voices`, and dub-16k.wav, for trying it in Aedo
itself (README.md). It is the engine Aedo reads aloud with, in another voice.
"""

import sys
import wave
from pathlib import Path

import numpy as np
from kokoro_onnx import Kokoro
from scipy.signal import resample_poly

VOICE = "am_michael"
# As slow as the person it stands for.
SPEED = 0.88
TEXT = (
    "We need to give Claude access to the microphone and audio hardware to the laptop, "
    "for it to be able to test the different features of the aedo software."
)
# The name as its owner says it. Left alone, it comes out as "ee-doh".
NAME = "ɑˈɛdoʊ"


def main(models, out):
    kokoro = Kokoro(str(models / "kokoro-v1.0.onnx"), str(models / "voices-v1.0.bin"))
    sounds = kokoro.tokenizer.phonemize(TEXT, "en-us").split(" ")
    # Before a vowel, "of the" comes as one word.
    i = sounds.index("ʌvðɪ")
    sounds[i:i + 2] = ["ʌv", "ðə", NAME]
    x, rate = kokoro.create(" ".join(sounds), voice=VOICE, speed=SPEED, is_phonemes=True)
    edge = np.zeros(4800)
    for name, samples, hz in (
        ("dub.wav", x, rate),
        ("dub-16k.wav", np.concatenate([edge, resample_poly(x, 16000, rate), edge]), 16000),
    ):
        with wave.open(str(out / name), "wb") as w:
            w.setnchannels(1), w.setsampwidth(2), w.setframerate(hz)
            w.writeframes((np.clip(samples, -1, 1) * 32767).astype("<i2").tobytes())
        print(f"{out / name}: {len(samples) / hz:.2f} s")


if __name__ == "__main__":
    main(Path(sys.argv[1]), Path(sys.argv[2]))
