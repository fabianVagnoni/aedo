"""Generate the two tiny video fixtures of voice_notes::frames' device tests.

Both are 160x120, 25 fps, H.264 Baseline in MP4, made with the ffmpeg.exe bundled in the
imageio-ffmpeg wheel (pinned, with hashes, in requirements-video-fixtures.txt):

- src-tauri/tests/fixtures/video_3s_h264_aac.mp4: 3 s of ffmpeg's `smptebars` test pattern with
  a 440 Hz tone as AAC. The pattern differs from top to bottom (the red bar is the sixth of seven
  in the top two thirds, and the strip at the bottom has no red), so the orientation test can tell
  a frame that came out upside down.
- src-tauri/tests/fixtures/video_2s_no_audio.mp4: the same pattern for 2 s, without a sound track.

Each file stays far below 100 KB. Metadata is stripped (no encoder tag, no creation time), so the
output does not depend on the day it was made.

Run (in a venv made from requirements-video-fixtures.txt; it takes a second):
  .bench\\venv-audio\\Scripts\\python.exe -I scripts\\make_video_fixtures.py
"""

import subprocess
import sys
from pathlib import Path

import imageio_ffmpeg

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "src-tauri" / "tests" / "fixtures"
MAX_BYTES = 100 * 1024

SIZE = "160x120"
RATE = 25


def encode(name: str, seconds: int, with_audio: bool) -> Path:
    path = OUT / name
    cmd = [
        imageio_ffmpeg.get_ffmpeg_exe(),
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        f"smptebars=size={SIZE}:rate={RATE}:duration={seconds}",
    ]
    if with_audio:
        cmd += ["-f", "lavfi", "-i", f"sine=frequency=440:sample_rate=44100:duration={seconds}"]
    cmd += [
        "-c:v",
        "libx264",
        "-profile:v",
        "baseline",
        "-pix_fmt",
        "yuv420p",
        "-crf",
        "28",
    ]
    cmd += ["-c:a", "aac", "-b:a", "32k", "-ac", "1"] if with_audio else ["-an"]
    cmd += ["-map_metadata", "-1", "-fflags", "+bitexact", "-flags:v", "+bitexact"]
    cmd += ["-movflags", "+faststart", str(path)]
    subprocess.run(cmd, check=True)
    size = path.stat().st_size
    if size > MAX_BYTES:
        sys.exit(f"{name} is {size} bytes, over {MAX_BYTES}")
    print(f"{name}: {size} bytes")
    return path


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    encode("video_3s_h264_aac.mp4", 3, True)
    encode("video_2s_no_audio.mp4", 2, False)


if __name__ == "__main__":
    main()
