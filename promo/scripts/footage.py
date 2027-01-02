"""Turns the two raw screen recordings into the clips the films show.

  python scripts/footage.py whatsapp <raw.mp4> <work folder>
  python scripts/footage.py dictation <raw.mp4> <work folder>
  python scripts/footage.py voices <folder with read, closing and dub.wav>

The raw recordings show private chats: keep them, and the work folder, out of
the repository. Nothing private can slip through by being forgotten. The
WhatsApp clip starts from one painted-over picture of the chat, and only the
voice message, its menu and Aedo's card are copied into it from the recording.
"""

import subprocess
import sys
import wave
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

PROMO = Path(__file__).resolve().parent.parent
FFMPEG = str(PROMO / "node_modules/@remotion/compositor-win32-x64-msvc/ffmpeg.exe")
FPS = 30
# The films enlarge the clips, and a browser does it less sharply than this.
TWICE = 2


def run(*args):
    subprocess.run([FFMPEG, "-v", "error", "-y", *map(str, args)], check=True)


def read(raw, first, last, folder):
    """Frames `first` to `last` of the recording, counted from 1. It has no
    colour tag: read as the wrong standard, Aedo's terracotta comes out red."""
    folder.mkdir(parents=True, exist_ok=True)
    for old in folder.glob("*.png"):
        old.unlink()
    run("-i", raw, "-vf",
        f"trim=start_frame={first - 1}:end_frame={last},"
        "scale=in_color_matrix=bt709:in_range=tv:out_range=pc",
        "-fps_mode", "passthrough", "-pix_fmt", "rgb24", folder / "%04d.png")
    with ThreadPoolExecutor(8) as pool:
        frames = list(pool.map(lambda p: np.asarray(Image.open(p).convert("RGB")),
                               sorted(folder.glob("*.png"))))
    return {first + i: frame for i, frame in enumerate(frames)}


def write(frames, out, folder):
    folder.mkdir(parents=True, exist_ok=True)
    for old in folder.glob("*.png"):
        old.unlink()

    def save(job):
        i, frame = job
        im = Image.fromarray(frame)
        im.resize((im.width * TWICE, im.height * TWICE), Image.LANCZOS).save(
            folder / f"{i:04d}.png", compress_level=1)

    with ThreadPoolExecutor(8) as pool:
        list(pool.map(save, enumerate(frames)))
    run("-framerate", FPS, "-i", folder / "%04d.png", "-an",
        "-vf", "scale=out_color_matrix=bt709:out_range=tv", "-pix_fmt", "yuv420p",
        "-c:v", "libx264", "-preset", "medium", "-crf", 17, "-g", 30,
        "-color_primaries", "bt709", "-color_trc", "bt709",
        "-colorspace", "bt709", "-color_range", "tv",
        "-movflags", "+faststart", out)
    print(f"{out}: {len(frames)} frames, {Path(out).stat().st_size / 1e6:.1f} MB")


def painted(x0, y0, x1, y1, draw):
    """Where something goes, and a smooth mask, 0 to 1, of what `draw` draws
    there. Only that patch is ever touched: whole frames take minutes."""
    k = 4
    big = Image.new("L", ((x1 - x0) * k, (y1 - y0) * k), 0)
    draw(ImageDraw.Draw(big), lambda x, y, w, h: ((x - x0) * k, (y - y0) * k, (x + w - x0) * k - 1, (y + h - y0) * k - 1), k)
    small = big.resize((x1 - x0, y1 - y0), Image.LANCZOS)
    return (slice(y0, y1), slice(x0, x1)), np.asarray(small).astype(np.float32)[..., None] / 255


def box_mask(x0, y0, x1, y1, radius):
    return painted(x0, y0, x1, y1, lambda d, at, k: d.rounded_rectangle(
        at(x0, y0, x1 - x0, y1 - y0), radius * k, fill=255))


def disc_mask(x, y, r):
    return painted(x - r, y - r, x + r, y + r, lambda d, at, k: d.ellipse(
        at(x - r, y - r, 2 * r, 2 * r), fill=255))


def blend(im, over, patch, part=1.0):
    """Puts a colour, or the same place of another picture, into `im`."""
    where, mask = patch
    over = np.asarray(over, np.float32)
    if over.ndim == 3:
        over = over[where]
    under = im[where].astype(np.float32)
    im[where] = np.clip(under + (over - under) * mask * part + 0.5, 0, 255).astype(np.uint8)


# --- WhatsApp ---------------------------------------------------------------

# What the clip shows of the screen. The 40 px on its left are the page's own
# pattern mirrored, because the real ones belong to the list of chats.
LEFT, TOP, RIGHT, BOTTOM = 870, 58, 2558, 1348
MIRROR = 40
HEADER = 152
PAGE, BUBBLE, BAR = (23, 23, 23), (24, 82, 54), (42, 99, 71)
GREY, DARK = (62, 66, 68), (44, 48, 50)

# In px of the whole screen from here on.
MESSAGE = (1957, 1168, 2475, 1334)
PHOTO = (2013, 1279, 42)
MIC = (2038, 1307, 12)
MENU = (2186, 762, 2444, 1162)
MENU_FROM = 38  # The frame that shows it whole.
CARD_LEFT = (1518, 1154, 2058, 1306)
CARD_X = (2002, 2541)
CARD_BOTTOM = 1286
CREAM = (249, 244, 241)


def plate(frame):
    """The chat with everything private painted over."""
    im = Image.fromarray(frame)
    d = ImageDraw.Draw(im)
    # Who the chat is with.
    d.rectangle((870, 60, 1400, 148), fill=PAGE)
    # Three messages: a picture with a line, a long list, two lines.
    d.rectangle((2094, 153, 2458, 292), fill=BUBBLE)
    d.rectangle((1834, 310, 2458, 1049), fill=BUBBLE)
    d.rectangle((1487, 1078, 2458, 1152), fill=BUBBLE)
    im = np.array(im)

    def bars(draw, at, k):
        def bar(x, y, w, h=15):
            draw.rounded_rectangle(at(x, y, w, h), h * k // 2, fill=255)
        bar(2112, 206, 262), bar(2112, 236, 196)
        for y, w, x in [
            (322, 150, 1848), (358, 300, 1848), (394, 390, 1848),
            (442, 470, 1874), (474, 330, 1874), (506, 420, 1874),
            (554, 260, 1848), (602, 500, 1874), (634, 360, 1874), (666, 440, 1874),
            (714, 340, 1848), (750, 410, 1848), (786, 280, 1848),
            (846, 120, 1848), (882, 240, 1874), (914, 310, 1874),
            (966, 170, 1848), (1002, 290, 1874),
        ]:
            bar(x, y, w)
        bar(1501, 1092, 800), bar(1501, 1122, 430)

    def header(draw, at, k):
        draw.ellipse(at(888, 75, 60, 60), fill=255)
        draw.rounded_rectangle(at(971, 84, 219, 18), 9 * k, fill=255)
        draw.rounded_rectangle(at(971, 113, 89, 12), 6 * k, fill=255)
    blend(im, BAR, painted(1480, 190, 2480, 1160, bars))
    blend(im, GREY, painted(880, 66, 1200, 140, header))
    return im


def menu_of(frame):
    """WhatsApp's own menu, without the message that shows through it."""
    x0, y0, x1, y1 = MENU
    menu = frame[y0:y1, x0:x1].astype(float).copy()
    for a, b in ((1028, 1056), (1084, 1117), (1128, 1152)):
        rows = menu[a - y0:b - y0]
        # Its own words are on the left of the time, and bright.
        from_x = 0 if a == 1084 else 150
        rows[:, from_x:] = np.percentile(rows[:, from_x:], 15, axis=1, keepdims=True)
    return menu


def card_top(frame):
    """The upper edge of Aedo's card, or None when it isn't there."""
    column = np.abs(frame[700:CARD_BOTTOM - 40, 2300].astype(int) - CREAM).max(axis=1) < 6
    return 700 + int(np.argmax(column)) if column.any() else None


def whatsapp(raw, work):
    src = read(raw, 13, 193, work / "raw")  # After 193 the pointer comes back.
    clean = plate(src[34])
    x0, y0, x1, y1 = MENU
    menu = np.zeros_like(clean)
    menu[y0:y1, x0:x1] = menu_of(src[MENU_FROM])
    menu_mask = box_mask(x0 + 2, y0 + 2, x1 - 2, y1 - 2, 22)
    # How far the menu has faded in: how bright one of its words is.
    word = (slice(786, 804), slice(2250, 2420))
    dim, lit = (int(src[f][word].max()) for f in (34, MENU_FROM))
    face, mic = disc_mask(*PHOTO), disc_mask(*MIC)
    px, py, r = PHOTO

    def person(draw, at, k):
        draw.ellipse(at(px - 13, py - 24, 26, 26), fill=255)
        draw.ellipse(at(px - 26, py + 8, 52, 60), fill=255)
    nobody = painted(px - r, py - r, px + r, py + r, person)
    nobody = (nobody[0], nobody[1] * face[1])
    x0, y0, x1, y1 = MESSAGE
    message = (slice(y0, y1), slice(x0, x1))
    left_card = box_mask(*CARD_LEFT, 16)
    masks = {}
    out = []
    for f, frame in src.items():
        im = clean.copy()
        im[message] = frame[message]
        blend(im, DARK, face)
        blend(im, GREY, nobody)
        blend(im, frame, mic)
        if 35 <= f <= 43:
            blend(im, menu, menu_mask, np.clip((int(frame[word].max()) - dim) / (lit - dim), 0, 1))
        if 37 <= f <= 49:
            blend(im, frame, left_card)
        elif f >= 50:
            top = card_top(frame)
            if top not in masks:
                masks[top] = box_mask(CARD_X[0], top, CARD_X[1], CARD_BOTTOM, 16)
            blend(im, frame, masks[top])
        im = im[TOP:BOTTOM, LEFT:RIGHT]
        side = im[:, MIRROR:0:-1].copy()
        side[:HEADER - TOP] = PAGE
        out.append(np.concatenate([side, im], axis=1))
    print("card tops:", sorted(masks))
    write(out, PROMO / "public/takes/whatsapp.mp4", work / "out")


# --- Dictation --------------------------------------------------------------

BOX = (330, 672, 1728, 1072)
# Where the browser underlines the first line, and the last frame before.
MARKS = (366, 796, 1676, 804)
UNMARKED = 561
# The page's own heading, before it was scrolled away.
HEADING = (0, 62, 440, 150)
HEADING_FRAME = 5


def dictation(raw, work):
    """GitHub's comment box, and the heading of its page. The browser was
    checking English words in Spanish: its red marks, which come 4 frames after
    the text, give way to the same rows of the last frame without them."""
    src = read(raw, 415, 627, work / "raw")  # In 628 the box loses its focus.
    x0, y0, x1, y1 = BOX
    mx0, my0, mx1, my1 = MARKS
    unmarked = src[UNMARKED][my0:my1, mx0:mx1]
    out = []
    for f, frame in src.items():
        im = frame.copy()
        if f > UNMARKED:
            im[my0:my1, mx0:mx1] = unmarked
        out.append(im[y0:y1, x0:x1])
    write(out, PROMO / "public/takes/dictation.mp4", work / "out")
    page = read(raw, HEADING_FRAME, HEADING_FRAME, work / "page")[HEADING_FRAME]
    x0, y0, x1, y1 = HEADING
    im = Image.fromarray(page[y0:y1, x0:x1])
    im.resize((im.width * TWICE, im.height * TWICE), Image.LANCZOS).save(
        PROMO / "public/takes/page.png", optimize=True)


# --- Voices -----------------------------------------------------------------

RATE = 48000
# Aedo reading, from the speakers, and the AI voice that dubs the dictation
# (dub.py). In seconds: where each starts and ends, and how long it takes to
# come in and go out.
VOICES = {
    "read": ("read.wav", 2.632, 7.95, 0.004, 0.1),
    "closing": ("closing.wav", 2.552, 6.45, 0.004, 0.1),
    "dub": ("dub.wav", 7.34, 10.0, 0.01, 0.06),
}
# How loud the speech itself is, as RMS: nobody should reach for the volume.
SPEECH = 0.105
CEILING = 0.89


def voices(folder):
    for name, (file, start, end, fade_in, fade_out) in VOICES.items():
        with wave.open(str(folder / file)) as w:
            rate = w.getframerate()
            x = np.frombuffer(w.readframes(w.getnframes()), "<i2").reshape(-1, w.getnchannels())
        x = x.mean(axis=1)[int(start * rate):int(end * rate)] / 32768
        if rate != RATE:
            count = round(len(x) * RATE / rate)
            x = np.fft.irfft(np.fft.rfft(x), count) * count / len(x)
        for length, edge in ((fade_in, x), (fade_out, x[::-1])):
            n = int(length * RATE)
            edge[:n] *= np.sin(np.linspace(0, np.pi / 2, n)) ** 2
        loud = np.sqrt(np.convolve(x ** 2, np.ones(2400) / 2400, "same"))
        x *= SPEECH / np.sqrt((x[loud > loud.max() / 8] ** 2).mean())
        over = np.abs(x) > CEILING * 0.8
        # The few peaks above that are rounded, not cut.
        x[over] = np.sign(x[over]) * CEILING * (0.8 + 0.2 * np.tanh((np.abs(x[over]) / CEILING - 0.8) / 0.2))
        out = PROMO / f"public/takes/{name}.wav"
        with wave.open(str(out), "wb") as w:
            w.setnchannels(1), w.setsampwidth(2), w.setframerate(RATE)
            w.writeframes((x * 32767).round().astype("<i2").tobytes())
        print(f"{out}: {len(x) / RATE:.2f} s, peak {np.abs(x).max():.2f}, {over.mean():.2%} rounded")


if __name__ == "__main__":
    what = sys.argv[1]
    if what == "voices":
        voices(Path(sys.argv[2]))
    else:
        {"whatsapp": whatsapp, "dictation": dictation}[what](sys.argv[2], Path(sys.argv[3]))
