"""Generate the custom-vocabulary evaluation clips (spec 7.1).

Reads scripts/vocab_fixtures.json and synthesizes each clip with Kokoro
(kokoro-onnx) into .bench/vocab/clips/<id>.wav, 16 kHz mono 16-bit PCM. It
writes nothing else: the manifest is the reference. A clip's `say` field, when
present, is what Kokoro reads instead of `text` (identifiers and model names
read the way people say them, "Qwen three" for Qwen3); the reference stays
`text`. Existing clips are kept unless --force is given.

Runs at below-normal priority so it does not compete with the desktop:
  .bench\\venv\\Scripts\\python.exe -I scripts\\make_vocab_fixtures.py [--force]
Model files come from make_fixtures.py (downloaded and SHA-256 checked there).
"""

import json
import sys
from pathlib import Path

import numpy as np
from kokoro_onnx import Kokoro

sys.path.insert(0, str(Path(__file__).resolve().parent))
from make_fixtures import (  # noqa: E402
    LEAD_TAIL_S,
    MODEL_DIR,
    ROOT,
    TARGET_RATE,
    ensure_models,
    silence,
    to_16k,
    write_wav,
)

MANIFEST = ROOT / "scripts" / "vocab_fixtures.json"
OUT_DIR = ROOT / ".bench" / "vocab" / "clips"


def below_normal_priority() -> None:
    if sys.platform == "win32":
        import ctypes

        BELOW_NORMAL_PRIORITY_CLASS = 0x4000
        kernel32 = ctypes.windll.kernel32
        kernel32.SetPriorityClass(kernel32.GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS)


def main() -> None:
    below_normal_priority()
    force = "--force" in sys.argv[1:]
    manifest = json.loads(MANIFEST.read_text(encoding="utf-8"))
    ensure_models()
    kokoro = Kokoro(str(MODEL_DIR / "kokoro-v1.0.onnx"), str(MODEL_DIR / "voices-v1.0.bin"))
    OUT_DIR.mkdir(parents=True, exist_ok=True)

    made = 0
    for clip in manifest["clips"]:
        path = OUT_DIR / f"{clip['id']}.wav"
        if path.exists() and not force:
            continue
        spoken = clip.get("say", clip["text"])
        audio, rate = kokoro.create(spoken, voice=clip["voice"], speed=1.0, lang=clip["kokoro_lang"])
        samples = np.concatenate(
            [
                silence(LEAD_TAIL_S),
                to_16k(np.asarray(audio, dtype=np.float32), rate),
                silence(LEAD_TAIL_S),
            ]
        )
        write_wav(path, samples)
        made += 1
        print(f"{clip['id']}: {len(samples) / TARGET_RATE:.2f} s ({clip['voice']})", flush=True)
    print(f"{made} clips written, {len(manifest['clips']) - made} kept")


if __name__ == "__main__":
    main()
