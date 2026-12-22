"""Encode twelve native RTX movies and three synchronized comparison views."""

import argparse
import hashlib
import json
import re
import subprocess
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

import numpy as np

from .omni_pair import BG, FG, MINT, SUB, text
from .omni_swing_capture import VIEWS, ticks

LABELS = {
    "Fairway": "Fairway",
    "Range": "Driving range",
    "Home": "Practice room",
    "Bay": "Simulator bay",
}


def check(capture, rig_id):
    """Reject partial, mixed or differently timed captures before encoding."""
    if (
        capture.get("rig_id") != rig_id
        or capture.get("renderer") != "PathTracing"
        or capture.get("fps") != 30
        or capture.get("probe") is not False
    ):
        raise ValueError("Expected a full RTX capture of this rig")
    scenes = capture["scenes"]
    if sorted(row["venue"] for row in scenes) != sorted(LABELS):
        raise ValueError("Expected one pass per venue")
    for row in scenes:
        if row["ticks"] != ticks() or sorted(row["views"]) != sorted(VIEWS):
            raise ValueError("Mismatched views or frame times")


def _video(path, size, frames):
    w, h = size
    cmd = [
        "ffmpeg",
        "-v",
        "error",
        "-nostdin",
        "-y",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-s",
        f"{w}x{h}",
        "-r",
        "30",
        "-i",
        "-",
        "-an",
        "-c:v",
        "libx264",
        "-threads",
        "2",
        "-crf",
        "15",
        "-pix_fmt",
        "yuv420p",
        "-movflags",
        "+faststart",
        str(path),
    ]
    with subprocess.Popen(cmd, stdin=subprocess.PIPE) as proc:
        for i, image in enumerate(frames):
            if image.size != size:
                raise ValueError("Unexpected frame size")
            if not i:
                image.save(path.with_suffix(".jpg"), quality=95, subsampling=0)
            proc.stdin.write(image.tobytes())
        proc.stdin.close()
        if proc.wait():
            raise RuntimeError(f"Error encoding {path.name}")


def _frame(source, stem, t):
    from PIL import Image

    with Image.open(source / stem / f"{t:03d}.png") as im:
        return im.convert("RGB")


def _layout(view):
    if view == "Behind":
        return (1808, 848), (432, 768), 4
    return (1648, 1036), (800, 450), 2


def _comparison(source, view, *, split_passes=False, panels=None, count=74):
    from PIL import Image, ImageDraw

    size, (w, h), cols = _layout(view)
    background = Image.new("RGB", size, BG)
    draw = ImageDraw.Draw(background)
    tiles = []
    for i, (name, title) in enumerate(LABELS.items()):
        x = 16 + i % cols * (w + 16)
        y = 54 + i // cols * (h + 54)
        text(draw, (x, y - 26), title, 24, FG, "demi")
        tiles.append((name + "-" + view, x, y))
    for index in range(count):
        t = 4 + 8 * index
        image = background.copy()
        for stem, x, y in tiles:
            folder = source
            if split_passes:
                folder = source / ("divot" if stem.startswith("Fairway-") else "mats")
            panel = panels(stem, index) if panels else _frame(folder, stem, t)
            image.paste(panel.resize((w, h), Image.Resampling.LANCZOS), (x, y))
        draw = ImageDraw.Draw(image)
        y = size[1] - 13
        draw.rectangle((16, y - 2, size[0] - 16, y + 2), SUB)
        right = 16 + round((size[0] - 32) * index / (count - 1))
        draw.rectangle((16, y - 2, right, y + 2), MINT)
        strike = 16 + round((size[0] - 32) * 40 / (count - 1))
        draw.rectangle((strike - 2, y - 6, strike + 2, y + 6), FG)
        yield image


def _individual(source, stem):
    movement = []
    previous = None
    for t in ticks():
        frame = _frame(source, stem, t)
        sample = np.asarray(frame)[::4, ::4, :].astype(np.int16)
        if previous is not None:
            movement.append(np.abs(sample - previous).mean())
        previous = sample
        yield frame
    if not movement or max(movement) < 0.25:
        raise ValueError(f"Check for a frozen camera in {stem}")


def encode(source, out, rig_id):
    check(json.loads((source / "complete.json").read_text()), rig_id)
    out.mkdir(parents=True, exist_ok=True)
    for view in VIEWS:
        size = (540, 960) if view == "Behind" else (960, 540)
        for name in LABELS:
            stem = name + "-" + view
            _video(out / (stem + ".mp4"), size, _individual(source, stem))
        _video(
            out / ("All-" + view + ".mp4"), _layout(view)[0], _comparison(source, view)
        )
        print("Encoded", view, flush=True)


def package(source, scenes, out):
    """Write offline review and portable stage archives without camera recordings."""
    report = json.loads((source / "complete.json").read_text())
    manifest = json.loads((scenes / "venues.json").read_text())
    check(report, manifest["rig_id"])
    files = {Path(f) for items in manifest["assets"].values() for f in items}
    files.update(
        map(
            Path,
            [
                "Rig/manifest.json",
                "Rig/shot.json",
                "venues.json",
                "Range/venue/SOURCES.md",
                "Fairway/SOURCES.md",
            ],
        )
    )
    hashes = {}
    with ZipFile(
        out / "Scenes.zip", "w", compression=ZIP_DEFLATED, compresslevel=3
    ) as z:
        for rel in sorted(files):
            path = (scenes / rel).resolve()
            if rel.is_absolute() or path.relative_to(scenes.resolve()) != rel:
                raise ValueError("Unexpected asset path")
            hashes[str(rel)] = hashlib.sha256(path.read_bytes()).hexdigest()
            z.write(path, str(rel))
        z.writestr("SHA256.json", json.dumps(hashes, indent=2))
        z.writestr(
            "README.txt",
            "Extract the entire folder. Open Views.usda inside Fairway, Range, Home or Bay. "
            "Use Behind at 540 x 960 or Trail and Lead at 960 x 540. Impact is tick 324 at 240 Hz. "
            "The corresponding movies sample ticks 4 through 588 every 8 ticks. "
            "Keep the rig and all assets private. See Fairway/SOURCES.md and Range/venue/SOURCES.md for credits.",
        )
    html = Path(__file__).with_name("omni_swing_gallery.html").read_text()
    offline = re.sub(r'<nav class="archives".*?</nav>', "", html, flags=re.S)
    with ZipFile(out / "All-videos.zip", "w") as z:
        z.writestr("index.html", offline)
        z.write(source / "complete.json", "capture.json")
        z.writestr("Scene-hashes.json", json.dumps(hashes, indent=2))
        for name in [*LABELS, "All"]:
            for view in VIEWS:
                for ext in ("mp4", "jpg"):
                    filename = f"{name}-{view}.{ext}"
                    z.write(out / filename, filename)
    (out / "index.html").write_text(html)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("scenes", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    encode(
        args.source,
        args.output,
        json.loads((args.scenes / "venues.json").read_text())["rig_id"],
    )
    package(args.source, args.scenes, args.output)
