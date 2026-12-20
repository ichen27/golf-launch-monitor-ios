"""Compose private, upright phone/render comparisons and a contact sheet."""

import argparse
import json
import subprocess
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

from .matched_measure import decode
from .matched_review import WIDTHS
from .omni_pair import BG, FG, MINT, SKY, SUB, text

TITLES = {
    "daylight": "Daylight",
    "overcast": "Overcast",
    "olive": "Olive mat",
    "dusk": "Dusk",
}
SIDES = [("phone", "iPhone", MINT), ("render", "Omniverse", SKY)]


def detail(frame, x, y, width, height):
    """Keep a fixed region for both cameras, padded by shifting at the edge."""
    w, h = width // 3, height // 3
    u = np.clip(round(x) - w // 2, 0, frame.width - w)
    v = np.clip(round(y) - h // 2, 0, frame.height - h)
    return frame.crop((u, v, u + w, v + h)).resize(
        (width, height), Image.Resampling.BICUBIC
    )


def plate(frames, i, style, point):
    w = WIDTHS[style]
    canvas = Image.new("RGB", (2 * w + 56, 1344), BG)
    d = ImageDraw.Draw(canvas)
    text(d, (22, 34), TITLES[style] + "   /   30 fps", 30, FG, "demi")
    timing = f"{(i - 40) * 1000 / 30:+.0f} ms" if i != 40 else "STRIKE MARKER"
    text(d, (canvas.width - 22, 34), timing, 24, FG, "mono", "rm")
    for col, (_, label, color) in enumerate(SIDES):
        x = 20 + col * (w + 16)
        text(d, (x, 86), label, 25, color, "demi")
        text(
            d,
            (x + w, 86),
            "Recording" if not col else "Neutral 7-iron",
            20,
            SUB,
            "normal",
            "rm",
        )
        canvas.paste(frames[col], (x, 116))
        canvas.paste(detail(frames[col], *point, w, 195), (x, 1088))
    text(
        d,
        (20, 1314),
        "3× ball detail    /    Separate swings aligned at the estimated strike",
        21,
        SUB,
        "demi",
    )
    return canvas


def contact(images, style, point):
    canvas = Image.new("RGB", (1384, 662), BG)
    d = ImageDraw.Draw(canvas)
    text(d, (22, 36), TITLES[style] + "   /   Ball detail", 30, FG, "demi")
    for j, caption in enumerate(["−33 ms", "Strike marker", "+33 ms"]):
        x = 20 + 452 * j
        text(d, (x + 220, 97), caption, 23, SUB, "demi", "mm")
        for k, (_, label, color) in enumerate(SIDES):
            y = 124 + k * 257
            if not j:
                text(d, (x, y - 25), label, 21, color, "demi")
            canvas.paste(
                detail(Image.fromarray(images[k][39 + j]), *point, 441, 207), (x, y)
            )
    text(
        d,
        (20, 626),
        "iPhone above, Omniverse below. The phone marker is an estimate within a 30 fps recording.",
        22,
        SUB,
    )
    return canvas


def compare(folder, style, sheet, pos):
    w = WIDTHS[style]
    report = json.loads((folder / "metrics.json").read_text())
    point = [report["phone"][k] for k in ("u", "v")]
    images = [
        decode(folder / f"{k.title()}.mp4", dict(width=w, height=960), 30)
        for k, _, _ in SIDES
    ]
    contact(images, style, point).save(folder / "Impact.jpg", quality=95, subsampling=0)
    x = 24 + (pos % 2) * 882
    y = 110 + pos // 2 * 667
    d = ImageDraw.Draw(sheet)
    text(d, (x, y), TITLES[style], 32, FG, "demi")
    for col, (_, label, color) in enumerate(SIDES):
        a = x + col * 436
        text(d, (a + 416, y), label, 24, color, "demi", "rm")
        original = Image.fromarray(images[col][40])
        original.thumbnail((416, 576), Image.Resampling.LANCZOS)
        sheet.paste(original, (a + (416 - original.width) // 2, y + 34))
    cmd = [
        "ffmpeg",
        "-v",
        "error",
        "-nostdin",
        "-n",
        "-filter_threads",
        "1",
        "-f",
        "rawvideo",
        "-pixel_format",
        "rgb24",
        "-video_size",
        f"{2 * w + 56}x1344",
        "-framerate",
        "30",
        "-i",
        "pipe:0",
        "-an",
        "-c:v",
        "libx264",
        "-threads",
        "2",
        "-pix_fmt",
        "yuv420p",
        "-crf",
        "16",
        "-movflags",
        "+faststart",
        str(folder / "Pair.mp4"),
    ]
    with subprocess.Popen(cmd, stdin=subprocess.PIPE) as p:
        with p.stdin:
            for i in range(61):
                frames = [Image.fromarray(arr[i]) for arr in images]
                rgb = plate(frames, i, style, point).tobytes()
                copies = 18 if i == 40 else 9 if abs(i - 40) <= 2 else 4
                for _ in range(copies):
                    p.stdin.write(rgb)
        if p.wait():
            raise RuntimeError("Comparison encoding failed")


def build(root):
    sheet = Image.new("RGB", (1788, 1432), BG)
    d = ImageDraw.Draw(sheet)
    text(d, (24, 42), "Range study   /   Strike markers", 39, FG, "demi")
    text(
        d,
        (1762, 42),
        "Four recordings     •     One synthetic swing",
        26,
        SUB,
        "normal",
        "rm",
    )
    for i, style in enumerate(TITLES):
        compare(root / style, style, sheet, i)
        print("Composed", style, flush=True)
    sheet.save(root / "Matched.jpg", quality=93, subsampling=0)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    build(parser.parse_args().root)
