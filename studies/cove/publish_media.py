"""Label and encode the comparison. Inputs are fixed-clock 1280 x 720 pairs."""

import argparse
import json
import shutil
import subprocess
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

PAPER = "#f4f5ee"
INK = "#102423"
LIGHT = "#b6c8c2"
MINT = "#9cdeb3"
WARM = "#ffbf83"
WIDTH = 2560
HEIGHT = 852
STILLS = {
    "address": "0000",
    "climb": "0050",
    "flight": "0094",
    "landing": "0180",
    "finish": "0240",
    "tee": "tee",
    "green": "green",
    "bunker": "bunker",
    "pond": "water",
}


def face(size, bold=False):
    for name in (
        ("Arial Bold.ttf", "DejaVuSans-Bold.ttf")
        if bold
        else ("Arial.ttf", "DejaVuSans.ttf")
    ):
        try:
            return ImageFont.truetype(name, size)
        except OSError:
            pass
    return ImageFont.load_default(size)


def pair(root, stem, title, n=None):
    frame = Image.new("RGB", (WIDTH, HEIGHT), INK)
    draw = ImageDraw.Draw(frame)
    for col, (key, label, description, accent) in enumerate(
        [
            ("reference", "Unity 6", "Dimple  /  WebGL", MINT),
            (
                "study",
                "Course study",
                "OpenGL preview  /  Unreal capture pending",
                WARM,
            ),
        ]
    ):
        x = col * 1280
        with Image.open(root / key / (stem + ".jpg")) as im:
            if im.size != (1280, 720):
                raise ValueError("Mismatched dimensions")
            frame.paste(im, (x, 72))
        draw.ellipse((x + 32, 30, x + 44, 42), fill=accent)
        draw.text((x + 60, 36), label, font=face(33, True), anchor="lm", fill=PAPER)
        draw.text((x + 1246, 36), description, font=face(26), anchor="rm", fill=LIGHT)
    draw.line((1279, 0, 1279, 792), fill=INK, width=2)
    draw.text(
        (30, 820),
        "CYPRESS COVE     /     DIMPLE",
        font=face(21, True),
        fill=LIGHT,
        anchor="lm",
    )
    draw.text((1280, 820), title, font=face(25, True), fill=PAPER, anchor="mm")
    end = "Matched cameras" if n is None else f"{n / 24:05.2f} s     /     11.00 s"
    draw.text((2530, 820), end, font=face(22), fill=LIGHT, anchor="rm")
    if n is not None:
        draw.rectangle(
            (0, HEIGHT - 5, round((WIDTH - 1) * (n + 1) / 264), HEIGHT - 1), fill=MINT
        )
    return frame


def deliver(root, out, tracks):
    out.mkdir(exist_ok=True, parents=True)
    for slug, stem in STILLS.items():
        pair(root, stem, slug.capitalize()).save(
            out / (slug + ".jpg"), quality=94, subsampling=0
        )
    for key in ("surfaces", "specimens", "bunkers"):
        shutil.copyfile(root / (key + ".jpg"), out / (key + ".jpg"))
    for key in ("frames.json", "stills.json"):
        shutil.copyfile(tracks / key, out / key)
    shutil.copyfile(root / "review.json", out / "review.json")
    frames = json.loads((out / "frames.json").read_text())
    if len(frames) != 264:
        raise ValueError("Expected eleven seconds at 24 fps")
    command = [
        "ffmpeg",
        "-v",
        "error",
        "-y",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-s",
        f"{WIDTH}x{HEIGHT}",
        "-r",
        "24",
        "-i",
        "-",
        "-an",
        "-c:v",
        "libx264",
        "-threads",
        "2",
        "-crf",
        "16",
        "-preset",
        "veryfast",
        "-pix_fmt",
        "yuv420p",
        "-movflags",
        "+faststart",
        str(out / "Drive.mp4"),
    ]
    with subprocess.Popen(command, stdin=subprocess.PIPE) as enc:
        try:
            for n, pose in enumerate(frames):
                label = (
                    "Driver   /   158 mph ball speed"
                    if n < 36
                    else "Flight"
                    if n < 180
                    else "Bounce and roll"
                    if n < 240
                    else "At rest"
                )
                if n >= 36:
                    label += f"    /    {pose['ball'][2]:.1f} yd"
                enc.stdin.write(pair(root, f"{n:04d}", label, n).tobytes())
        finally:
            enc.stdin.close()
        if enc.wait():
            raise RuntimeError("Encoding failed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("source", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("tracks", type=Path)
    args = parser.parse_args()
    deliver(args.source, args.destination, args.tracks)
