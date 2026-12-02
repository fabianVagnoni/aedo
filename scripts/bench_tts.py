"""Kokoro latency pre-measurement with Python onnxruntime (CPU and DirectML).

Measures, per configuration and per voice (af_heart EN, ef_dora ES):
  * cold model load (InferenceSession creation, and the whole Kokoro setup), first inference,
    first (cold) phonemization per language,
  * time-to-first-audio (TTFA) for a 12-word chunk = phonemization (espeak) +
    synthesis, warm, median of N runs; the synthesis part is split out,
  * the same for 10 different 12-word sentences, each seen for the first time
    after warm-up (shows the cost of changing input shapes, which matters on DirectML),
  * TTFA for a 5-word chunk (a shorter first chunk),
  * real-time factor (synthesis time / audio duration) for a 40-word chunk, median of N.

Setup (Windows, CPython 3.13):
  powershell -ExecutionPolicy Bypass -File scripts/make_fixtures.ps1   # .bench/venv + pinned fp32 model
  py -3 -m venv .bench/venv-dml
  .bench/venv-dml/Scripts/python.exe -m pip install --no-deps --require-hashes -r scripts/requirements-bench-tts-dml.txt
  The int8 / fp16 models (and the fp32 model and voices) are downloaded on demand into .bench/kokoro-models/
  and verified against the SHA-256 and size pinned in PINNED below; a mismatch aborts.

Usage:
  .bench/venv/Scripts/python.exe -I scripts/bench_tts.py --all
  .bench/venv/Scripts/python.exe -I scripts/bench_tts.py --config cpu-default [--model int8]
  .bench/venv-dml/Scripts/python.exe -I scripts/bench_tts.py --config dml --device-id 1 [--model fp16]
  --loop-seconds N keeps synthesizing after the measurements (for sampling GPU counters).

--all spawns one process per configuration (so every cold load is a fresh process), CPU configs in
.bench/venv (onnxruntime) and DirectML configs in .bench/venv-dml (onnxruntime-directml), then prints
a markdown table. Models come from .bench/kokoro-models/ (see make_fixtures.py for the pinned hashes).
Results, the table and WAVs go to .bench/tts-out/ (git-ignored). A DirectML configuration that cannot
run the graph is reported as FAILED with the ORT error instead of silently falling back to CPU.
"""

import argparse
import hashlib
import json
import os
import statistics
import subprocess
import sys
import time
import urllib.request
import wave
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MODEL_DIR = ROOT / ".bench" / "kokoro-models"
# Files of the kokoro-onnx release model-files-v1.0 (fixed URLs). Every file is verified against the pinned
# SHA-256 and size below before use; a download goes to a .part file and replaces the target only after the
# check passes. The fp32 model and voices digests are the ones in make_fixtures.py; the int8 and fp16 digests
# were recorded on first download (trust on first use, same as the fp32 files) on 2026-12-02.
BASE_URL = "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/"
PINNED = {
    "kokoro-v1.0.onnx": ("7d5df8ecf7d4b1878015a32686053fd0eebe2bc377234608764cc0ef3636a6c5", 325532387),
    "kokoro-v1.0.fp16.onnx": ("c1610a859f3bdea01107e73e50100685af38fff88f5cd8e5c56df109ec880204", 177464787),
    "kokoro-v1.0.int8.onnx": ("6e742170d309016e5891a994e1ce1559c702a2ccd0075e67ef7157974f6406cb", 92361271),
    "voices-v1.0.bin": ("bca610b8308e8d99f32e6fe4197e7ec01679264efed0cac9140fe9c29f1fbf7d", 28214398),
}
MODEL_FILES = {
    "fp32": "kokoro-v1.0.onnx",
    "fp16": "kokoro-v1.0.fp16.onnx",
    "int8": "kokoro-v1.0.int8.onnx",
}
VOICES = MODEL_DIR / "voices-v1.0.bin"
OUT = ROOT / ".bench" / "tts-out"
VENV_CPU = ROOT / ".bench" / "venv" / "Scripts" / "python.exe"
VENV_DML = ROOT / ".bench" / "venv-dml" / "Scripts" / "python.exe"

# voice -> (kokoro lang, first chunk of 12 words, 10 more 12-word sentences, 40-word chunk, 5-word chunk)
EN_SHORT = "Here is the first sentence."
ES_SHORT = "Esta es la primera frase."
EN_FIRST = "Here is the first sentence of the article you selected, read aloud."
ES_FIRST = "Esta es la primera frase del texto elegido, leída en voz alta."
EN_VARIED = [
    "The committee published its annual report on renewable energy last Tuesday morning.",
    "Please remember to close the window before you leave the office tonight.",
    "Scientists discovered a new species of frog living high in the mountains.",
    "Our flight to Madrid was delayed almost three hours because of fog.",
    "He opened the old wooden box and found a handwritten letter inside.",
    "The recipe calls for two cups of flour, one egg, and milk.",
    "Local officials announced that the bridge will reopen to traffic next month.",
    "She practiced the piano every evening until the whole piece felt effortless.",
    "A small bakery on the corner sells the best bread in town.",
    "The new software update fixes several bugs and improves overall battery life.",
]
ES_VARIED = [
    "El comité publicó su informe anual sobre energías renovables el martes pasado.",
    "Por favor, recuerda cerrar la ventana antes de salir de la oficina.",
    "Unos científicos descubrieron una nueva especie de rana en la alta montaña.",
    "Nuestro vuelo a Madrid se retrasó casi tres horas por la niebla.",
    "Abrió la vieja caja de madera y encontró dentro una carta manuscrita.",
    "La receta lleva dos tazas de harina, un huevo y mucha leche.",
    "Las autoridades anunciaron que el puente reabrirá al tráfico el mes próximo.",
    "Ella practicaba el piano cada tarde hasta que la pieza sonara bien.",
    "Una pequeña panadería de la esquina vende el mejor pan del barrio.",
    "La nueva actualización corrige varios errores y mejora la autonomía del portátil.",
]
EN_LONG = (
    "Kokoro is a small speech model that runs entirely on this computer. When you select a paragraph and press "
    "the hotkey, the app reads it aloud without sending anything to the internet, so your reading stays fully "
    "private and offline."
)
ES_LONG = (
    "Kokoro es un modelo de voz pequeño que funciona en este ordenador. Cuando seleccionas un párrafo "
    "y pulsas el atajo, la aplicación lo lee en voz alta sin enviar nada a internet, de modo que tu lectura sigue "
    "siendo privada."
)
VOICES_UNDER_TEST = {
    "af_heart": ("en-us", EN_FIRST, EN_VARIED, EN_LONG, EN_SHORT),
    "ef_dora": ("es", ES_FIRST, ES_VARIED, ES_LONG, ES_SHORT),
}


def words(text: str) -> int:
    return len(text.split())


def ms(seconds: float) -> float:
    return round(seconds * 1000.0, 1)


def median(values: list[float]) -> float:
    return statistics.median(values)


def build_session(model: Path, kind: str, threads: int | None, device_id: int | None):
    import onnxruntime as ort

    so = ort.SessionOptions()
    if threads is not None:
        so.intra_op_num_threads = threads
    if kind == "dml":
        # Recommended by ORT docs for the DirectML EP.
        so.enable_mem_pattern = False
        so.execution_mode = ort.ExecutionMode.ORT_SEQUENTIAL
        providers = [("DmlExecutionProvider", {"device_id": device_id}), "CPUExecutionProvider"]
    else:
        providers = ["CPUExecutionProvider"]
    t0 = time.perf_counter()
    sess = ort.InferenceSession(str(model), sess_options=so, providers=providers)
    return sess, time.perf_counter() - t0


def wav_stats(path: Path) -> tuple[float, float]:
    import numpy as np

    with wave.open(str(path), "rb") as w:
        rate = w.getframerate()
        data = np.frombuffer(w.readframes(w.getnframes()), dtype="<i2").astype("float64") / 32768.0
    return len(data) / rate, float((data**2).mean() ** 0.5)


def write_wav(path: Path, samples, rate: int) -> None:
    import numpy as np

    pcm = (np.clip(samples, -1.0, 1.0) * 32767.0).astype("<i2")
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(pcm.tobytes())


def sha256_of(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def ensure_asset(name: str) -> Path:
    """Return the verified path of a pinned model file, downloading it first if missing or wrong."""
    expected, size = PINNED[name]
    path = MODEL_DIR / name
    if path.exists() and path.stat().st_size == size and sha256_of(path) == expected:
        return path
    MODEL_DIR.mkdir(parents=True, exist_ok=True)
    print(f"downloading {name} ...", flush=True)
    part = path.with_name(name + ".part")
    urllib.request.urlretrieve(BASE_URL + name, part)
    actual = sha256_of(part)
    if part.stat().st_size != size or actual != expected:
        part.unlink()
        sys.exit(
            f"SHA-256/size mismatch for {name}\n  expected {expected} ({size} bytes)\n  actual   {actual}\n"
            "Refusing to use the download; investigate before trusting it."
        )
    os.replace(part, path)
    return path


def decode_ort_error(e: Exception) -> str:
    # ORT can raise UnicodeDecodeError when a localized Windows message is not UTF-8; recover the text.
    if isinstance(e, UnicodeDecodeError):
        return e.object.decode("cp1252", "replace")
    return str(e)


def run_config(name: str, variant: str, kind: str, threads: int | None, device_id: int | None, runs: int,
               loop_seconds: float, write_wavs: bool, gap_s: float = 0.0) -> dict:
    import numpy as np
    import onnxruntime as ort
    from kokoro_onnx import Kokoro

    t_setup = time.perf_counter()
    model = ensure_asset(MODEL_FILES[variant])
    ensure_asset("voices-v1.0.bin")
    sess, load_s = build_session(model, kind, threads, device_id)
    if kind == "dml" and sess.get_providers()[0] != "DmlExecutionProvider":
        # ORT silently falls back to CPU if the DirectML EP cannot be created; do not report CPU numbers as DML.
        return {"config": name, "error": f"DmlExecutionProvider not active, got {sess.get_providers()}"}
    kokoro = Kokoro.from_session(sess, str(VOICES))
    setup_s = time.perf_counter() - t_setup

    result: dict = {
        "config": name,
        "model": {"file": model.name, "bytes": model.stat().st_size, "sha256": sha256_of(model)},
        "providers_active": sess.get_providers(),
        "onnxruntime": ort.__version__,
        "threads": threads,
        "device_id": device_id,
        "session_load_ms": ms(load_s),
        "kokoro_setup_total_ms": ms(setup_s),
        "voices": {},
    }

    def synth_phonemes(ph: str, voice: str, lang: str):
        t = time.perf_counter()
        audio, rate = kokoro.create(ph, voice=voice, speed=1.0, lang=lang, is_phonemes=True)
        return audio, rate, time.perf_counter() - t

    def phonemize(text: str, lang: str):
        t = time.perf_counter()
        ph = kokoro.tokenizer.phonemize(text, lang)
        return ph, time.perf_counter() - t

    first_inference_ms = None
    for voice, (lang, first, varied, long_text, short) in VOICES_UNDER_TEST.items():
        assert words(first) == 12, (voice, words(first))
        assert all(words(s) == 12 for s in varied), [words(s) for s in varied]
        assert words(long_text) == 40, (voice, words(long_text))

        # Very first inference of the process (includes provider-side graph compilation on DML).
        ph, cold_ph_s = phonemize(first, lang)  # first espeak call for this language: voice/data load
        try:
            _, _, first_s = synth_phonemes(ph, voice, lang)
        except Exception as e:  # DirectML cannot run this graph; keep the message for the report
            result["error"] = f"{type(e).__name__}: {decode_ort_error(e)}"
            return result
        if first_inference_ms is None:
            first_inference_ms = ms(first_s)
            result["first_inference_ms"] = first_inference_ms
        # One more warm-up run, as specified.
        synth_phonemes(ph, voice, lang)

        tot, phs, syns, dur = [], [], [], 0.0
        for _ in range(runs):
            if gap_s:
                time.sleep(gap_s)  # idle gap: models a hotkey press after the machine was idle
            t0 = time.perf_counter()
            ph, ph_s = phonemize(first, lang)
            audio, rate, syn_s = synth_phonemes(ph, voice, lang)
            tot.append(time.perf_counter() - t0)
            phs.append(ph_s)
            syns.append(syn_s)
            dur = len(audio) / rate

        # 5-word chunk (a shorter first chunk): warm, median of runs.
        ph_short, _ = phonemize(short, lang)
        synth_phonemes(ph_short, voice, lang)
        short_tot = []
        for _ in range(runs):
            t0 = time.perf_counter()
            ph_short, _ = phonemize(short, lang)
            audio, rate, _ = synth_phonemes(ph_short, voice, lang)
            short_tot.append(time.perf_counter() - t0)
        short_dur = len(audio) / rate

        # Up to 10 different 12-word sentences (all of them if --runs > 10), each new shape seen once after warm-up.
        varied_tot = []
        for s in varied[: min(runs, len(varied))]:
            t0 = time.perf_counter()
            ph, _ = phonemize(s, lang)
            synth_phonemes(ph, voice, lang)
            varied_tot.append(time.perf_counter() - t0)

        # 40-word chunk: warm-up then RTF.
        ph_long, _ = phonemize(long_text, lang)
        synth_phonemes(ph_long, voice, lang)
        rtfs, long_syn, long_dur = [], [], 0.0
        for _ in range(runs):
            audio, rate, syn_s = synth_phonemes(ph_long, voice, lang)
            long_dur = len(audio) / rate
            rtfs.append(syn_s / long_dur)
            long_syn.append(syn_s)

        entry = {
            "ttfa_ms_median": ms(median(tot)),
            "ttfa_ms_min": ms(min(tot)),
            "ttfa_ms_max": ms(max(tot)),
            "phonemize_cold_ms": ms(cold_ph_s),
            "phonemize_ms_median": ms(median(phs)),
            "synth_ms_median": ms(median(syns)),
            "chunk12_audio_s": round(dur, 2),
            "ttfa5_ms_median": ms(median(short_tot)),
            "chunk5_audio_s": round(short_dur, 2),
            "ttfa_varied_ms_median": ms(median(varied_tot)),
            "ttfa_varied_ms_max": ms(max(varied_tot)),
            "chunk40_synth_ms_median": ms(median(long_syn)),
            "chunk40_audio_s": round(long_dur, 2),
            "rtf40_median": round(median(rtfs), 3),
        }
        result["voices"][voice] = entry

        if write_wavs:
            OUT.mkdir(parents=True, exist_ok=True)
            audio, rate, _ = synth_phonemes(ph_long, voice, lang)
            path = OUT / f"{voice}-{name}.wav"
            write_wav(path, np.asarray(audio, dtype=np.float32), rate)
            seconds, rms = wav_stats(path)
            entry["wav"] = {"path": str(path.relative_to(ROOT)), "seconds": round(seconds, 2), "rms": round(rms, 4)}

    if loop_seconds > 0:
        # Keep the adapter busy so GPU performance counters can identify it.
        lang, _, _, long_text, _ = VOICES_UNDER_TEST["af_heart"]
        ph, _ = phonemize(long_text, lang)
        print(f"LOOP_START pid={os.getpid()}", flush=True)
        end = time.perf_counter() + loop_seconds
        n = 0
        while time.perf_counter() < end:
            synth_phonemes(ph, "af_heart", lang)
            n += 1
        print(f"LOOP_END iterations={n}", flush=True)

    return result


def cores_physical() -> int:
    try:
        out = subprocess.run(
            ["powershell", "-NoProfile", "-Command",
             "(Get-CimInstance Win32_Processor | Measure-Object NumberOfCores -Sum).Sum"],
            capture_output=True, text=True, timeout=60, check=True,
        ).stdout.strip()
        return int(out)
    except Exception:
        return (os.cpu_count() or 2) // 2


def table(results: list[dict]) -> str:
    lines = [
        "| config | model | providers | session load ms | first inference ms | voice | phonemize ms | synth ms | "
        "TTFA 12w p50 ms (min-max) | TTFA 12w varied p50 (max) ms | TTFA 5w p50 ms | RTF 40w p50 |",
        "|---|---|---|---|---|---|---|---|---|---|---|---|",
    ]
    for r in results:
        if not r.get("voices"):
            msg = r.get("error", "no result").replace("|", "/").replace("\n", " ")
            lines.append(f"| {r['config']} | {r.get('model', {}).get('file', '')} | FAILED | | | | | | {msg[:160]} | | | |")
            continue
        for voice, v in r["voices"].items():
            lines.append(
                f"| {r['config']} | {r['model']['file']} | "
                f"{'+'.join(p.replace('ExecutionProvider', '') for p in r['providers_active'])} | "
                f"{r['session_load_ms']} | {r['first_inference_ms']} | {voice} | {v['phonemize_ms_median']} | "
                f"{v['synth_ms_median']} | {v['ttfa_ms_median']} ({v['ttfa_ms_min']}-{v['ttfa_ms_max']}) | "
                f"{v['ttfa_varied_ms_median']} ({v['ttfa_varied_ms_max']}) | {v['ttfa5_ms_median']} | {v['rtf40_median']} |"
            )
    return "\n".join(lines)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--config", help="cpu-default | cpu-4t | cpu-<N>t (with --threads N) | dml")
    ap.add_argument("--model", default="fp32", choices=sorted(MODEL_FILES), help="Kokoro v1.0 variant")
    ap.add_argument("--threads", type=int, default=None, help="intra_op threads (cpu configs)")
    ap.add_argument("--device-id", type=int, default=None, help="DirectML adapter index")
    ap.add_argument("--runs", type=int, default=10)
    ap.add_argument("--gap-seconds", type=float, default=0.0,
                    help="sleep this long before each timed 12-word run (idle-gap TTFA instead of back-to-back)")
    ap.add_argument("--loop-seconds", type=float, default=0.0)
    ap.add_argument("--all", action="store_true", help="run every configuration in its own process")
    ap.add_argument("--dml-ids", default="0,1", help="DirectML device ids to include in --all (2 is the software adapter and cannot be created)")
    ap.add_argument("--no-wav", action="store_true")
    ap.add_argument("--json-out", help="write this run's JSON here")
    args = ap.parse_args()

    OUT.mkdir(parents=True, exist_ok=True)

    if args.all:
        phys = cores_physical()
        plan: list[tuple[Path, list[str], str]] = []
        script = str(Path(__file__).resolve())
        for name in ("cpu-default", "cpu-4t"):
            plan.append((VENV_CPU, ["--config", name], name))
        plan.append((VENV_CPU, ["--config", f"cpu-{phys}t", "--threads", str(phys)], f"cpu-{phys}t"))
        for name in ("cpu-default", f"cpu-{phys}t"):
            extra = ["--config", name] + (["--threads", str(phys)] if name != "cpu-default" else [])
            plan.append((VENV_CPU, [*extra, "--model", "int8"], f"{name}-int8"))
        for d in args.dml_ids.split(","):
            plan.append((VENV_DML, ["--config", "dml", "--device-id", d], f"dml{d}"))
            plan.append((VENV_DML, ["--config", "dml", "--device-id", d, "--model", "fp16"], f"dml{d}-fp16"))
        results = []
        for py, extra, label in plan:
            jp = OUT / f"result-{label}.json"
            jp.unlink(missing_ok=True)
            cmd = [str(py), "-I", script, *extra, "--runs", str(args.runs), "--json-out", str(jp)]
            if label not in ("cpu-default", "cpu-default-int8"):
                cmd.append("--no-wav")
            print(f"== {label}", flush=True)
            proc = subprocess.run(cmd, cwd=ROOT)
            if proc.returncode != 0 or not jp.exists():
                print(f"{label}: FAILED (exit {proc.returncode})")
                results.append({"config": label, "error": f"process exit {proc.returncode}"})
                continue
            results.append(json.loads(jp.read_text(encoding="utf-8")))
        print(table(results))
        (OUT / "table.md").write_text(table(results) + "\n", encoding="utf-8")
        return

    if not args.config:
        ap.error("give --config or --all")
    if args.config.startswith("cpu"):
        kind = "cpu"
        threads = args.threads
        if args.config == "cpu-4t" and threads is None:
            threads = 4
        label = args.config
    elif args.config == "dml":
        kind, threads = "dml", args.threads
        if args.device_id is None:
            ap.error("--device-id required for dml")
        label = f"dml{args.device_id}"
    else:
        ap.error("unknown config")
    if args.model != "fp32":
        label += f"-{args.model}"
    result = run_config(label, args.model, kind, threads, args.device_id, args.runs, args.loop_seconds, not args.no_wav, args.gap_seconds)
    text = json.dumps(result, indent=2)
    print(text)
    if args.json_out:
        Path(args.json_out).write_text(text, encoding="utf-8")


if __name__ == "__main__":
    main()
