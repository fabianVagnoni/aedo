"""Download a Tatoeba snapshot and sample the over-correction corpus (spec 7.3).

Fetches eng_sentences.tsv.bz2 and spa_sentences.tsv.bz2 from Tatoeba's fixed
export URLs once into .bench/vocab/tatoeba/ (kept if present), then samples
5,000 sentences per language, 3 to 30 words each, with seed 7, into
.bench/vocab/corpus_en.txt and corpus_es.txt (one sentence per line).

Tatoeba's exports change over time, so there is no pinned digest: the script
prints the SHA-256 of both archives, and docs/benchmarks/vocabulary.md records
them. Sentences are CC-BY 2.0 FR (https://tatoeba.org/en/downloads); nothing
here is committed. Runs at below-normal priority:
  .bench\\venv\\Scripts\\python.exe -I scripts\\get_overcorrection_corpus.py
"""

import bz2
import hashlib
import os
import random
import sys
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT_DIR = ROOT / ".bench" / "vocab"
ARCHIVE_DIR = OUT_DIR / "tatoeba"
BASE_URL = "https://downloads.tatoeba.org/exports/per_language/"
LANGS = {"en": "eng", "es": "spa"}
SAMPLE = 5000
MIN_WORDS, MAX_WORDS = 3, 30
SEED = 7


def below_normal_priority() -> None:
    if sys.platform == "win32":
        import ctypes

        BELOW_NORMAL_PRIORITY_CLASS = 0x4000
        kernel32 = ctypes.windll.kernel32
        kernel32.SetPriorityClass(kernel32.GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS)


def sha256_of(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def fetch(code: str) -> Path:
    name = f"{code}_sentences.tsv.bz2"
    path = ARCHIVE_DIR / name
    if not path.exists():
        print(f"downloading {name} ...", flush=True)
        part = path.with_name(name + ".part")
        urllib.request.urlretrieve(f"{BASE_URL}{code}/{name}", part)
        os.replace(part, path)
    return path


def sentences(archive: Path) -> list[str]:
    """Unique sentences of 3 to 30 words, in file order. Each line is `id<TAB>lang<TAB>text`."""
    seen = set()
    out = []
    with bz2.open(archive, "rt", encoding="utf-8") as f:
        for line in f:
            fields = line.rstrip("\n").split("\t")
            if len(fields) < 3:
                continue
            text = " ".join(fields[2].split())
            if MIN_WORDS <= len(text.split()) <= MAX_WORDS and text not in seen:
                seen.add(text)
                out.append(text)
    return out


def main() -> None:
    below_normal_priority()
    ARCHIVE_DIR.mkdir(parents=True, exist_ok=True)
    for lang, code in LANGS.items():
        archive = fetch(code)
        pool = sentences(archive)
        sample = random.Random(SEED).sample(pool, SAMPLE)
        out = OUT_DIR / f"corpus_{lang}.txt"
        out.write_text("\n".join(sample) + "\n", encoding="utf-8", newline="\n")
        print(f"{archive.name} sha256={sha256_of(archive)} pool={len(pool)} -> {out.name} ({SAMPLE})")


if __name__ == "__main__":
    main()
