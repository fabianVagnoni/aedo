"""Generate the three tiny video fixtures of voice_notes::frames' device tests.

All are H.264 Baseline in MP4 at 25 fps, made with the ffmpeg.exe bundled in the imageio-ffmpeg
wheel (pinned, with hashes, in requirements-video-fixtures.txt). The picture is ffmpeg's
`smptebars` test pattern: the red bar is the sixth of seven in the top two thirds and the strip
at the bottom has no red, so the orientation test can tell a frame that came out upside down.

- src-tauri/tests/fixtures/video_3s_h264_aac.mp4: 160x120, 3 s, with a 440 Hz tone as AAC. A
  white box moves right across the middle (x = 40 px per second), and the whole file is one
  group of pictures (a key frame only at the start), so a frame taken at 5 %, 50 % or 95 % shows
  the box at its own place only if the reader decoded forward from the seek's key frame to the
  wanted time.
- src-tauri/tests/fixtures/video_2s_no_audio.mp4: 160x120, 2 s, still, without a sound track.
- src-tauri/tests/fixtures/video_854x480_h264.mp4: 854x480, 1 s, still, without a sound track.
  854 is not a multiple of 16, so a decoder pads its frames (864 wide) and announces the real
  size through a display aperture: the case the layout of a frame must follow.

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

RATE = 25
# A white box 20 px square, across the middle of a 160x120 frame at 40 px per second.
MOVING_BOX = "color=c=white:s=20x20:r=25[box];[0:v][box]overlay=x=t*40:y=50:shortest=1[v]"


def encode(
    name: str, size: str, seconds: int, with_audio: bool, video_filter: str | None = None
) -> Path:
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
        f"smptebars=size={size}:rate={RATE}:duration={seconds}",
    ]
    if with_audio:
        cmd += ["-f", "lavfi", "-i", f"sine=frequency=440:sample_rate=44100:duration={seconds}"]
    if video_filter:
        cmd += ["-filter_complex", video_filter, "-map", "[v]"]
        if with_audio:
            cmd += ["-map", "1:a"]
    cmd += [
        "-c:v",
        "libx264",
        "-profile:v",
        "baseline",
        "-pix_fmt",
        "yuv420p",
        "-crf",
        "28",
        # One group of pictures: a key frame at the start and none after it.
        "-g",
        "250",
        "-sc_threshold",
        "0",
    ]
    cmd += ["-c:a", "aac", "-b:a", "32k", "-ac", "1"] if with_audio else ["-an"]
    cmd += ["-map_metadata", "-1", "-fflags", "+bitexact", "-flags:v", "+bitexact"]
    cmd += ["-movflags", "+faststart", str(path)]
    subprocess.run(cmd, check=True)
    size_bytes = path.stat().st_size
    if size_bytes > MAX_BYTES:
        sys.exit(f"{name} is {size_bytes} bytes, over {MAX_BYTES}")
    print(f"{name}: {size_bytes} bytes")
    return path


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    encode("video_3s_h264_aac.mp4", "160x120", 3, True, MOVING_BOX)
    encode("video_2s_no_audio.mp4", "160x120", 2, False)
    encode("video_854x480_h264.mp4", "854x480", 1, False)


if __name__ == "__main__":
    main()
