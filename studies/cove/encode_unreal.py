"""Pair clean Unity WebGL captures with the corresponding Unreal Editor PNGs.

Run this script with three paths: Unity capture, Unreal capture and output.
Pass --finishes pointing to the extracted Cove folder (Ground.jpg and Sky.jpg).
Use --check 0 94 to preview two actual pairs before capturing the whole shot.
"""

import argparse
import json
import subprocess
import tempfile
from functools import lru_cache
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw
from publish_media import HEIGHT, INK, LIGHT, MINT, PAPER, STILLS, WARM, WIDTH, face
from Unity.cove_camera import CONTACT, COUNT, LAUNCH, REST
from Unity.cove_camera import STILLS as INSPECTIONS

from course import R, globe
from preview import Scene

FPS = 24
VIEW = (1280, 720)
MEDIA = Path(__file__).resolve().parent / "media"
font = lru_cache(maxsize=8)(face)


def track(unity, name, count):
    poses = json.loads((unity / name).read_text())
    if len(poses) != count or poses != json.loads((MEDIA / name).read_text()):
        raise ValueError(f"{name} does not match the published Cove camera track")
    return poses


def read_view(path, expected=None):
    with Image.open(path) as capture:
        width, height = capture.size
        if width * 9 != height * 16 or (expected and capture.size != expected):
            raise ValueError(f"Unexpected capture dimensions {capture.size} in {path}")
        if path.suffix == ".png" and capture.format != "PNG":
            raise ValueError(f"Expected an Unreal PNG at {path}")
        # Unreal render targets may have an unused, fully transparent alpha channel.
        rgb = capture.convert("RGB")
    if rgb.size != VIEW:
        rgb = rgb.resize(VIEW, Image.Resampling.LANCZOS)
    return rgb, (width, height)


def phase(n, yards):
    if n < LAUNCH:
        return "Driver    /    158 mph ball speed"
    stage = "Flight" if n < CONTACT else "Bounce and roll" if n < REST else "At rest"
    return f"{stage}    /    {yards:.1f} yd"


def compose(left, right, resolution, title, n, overlay):
    """Keep all labels outside each complete 16:9 image."""
    page = Image.new("RGB", (WIDTH, HEIGHT), INK)
    draw = ImageDraw.Draw(page)
    for x, picture, engine, device, size, accent in (
        (0, left, "Unity 6", "WebGL", VIEW, MINT),
        (1280, right, "Unreal Engine 5.9", "Mac Editor", resolution, WARM),
    ):
        page.paste(picture, (x, 72))
        draw.ellipse((x + 32, 30, x + 44, 42), fill=accent)
        draw.text((x + 60, 36), engine, font=font(33, True), anchor="lm", fill=PAPER)
        draw.text(
            (x + 1248, 36),
            f"{device}    /    {size[0]} × {size[1]}",
            font=font(25),
            anchor="rm",
            fill=LIGHT,
        )
    draw.text(
        (32, 820),
        "DIMPLE    /    CYPRESS COVE",
        font=font(21, True),
        fill=LIGHT,
        anchor="lm",
    )
    draw.text((1280, 820), title, font=font(25, True), fill=PAPER, anchor="mm")
    note = (
        "Shared ball and tracer"
        if overlay == "both"
        else "Unity ball and tracer overlay"
    )
    stamp = "Matched cameras" if n is None else f"{note}     /     {n / FPS:05.2f} s"
    draw.text((2528, 820), stamp, font=font(22), fill=LIGHT, anchor="rm")
    if n is not None:
        draw.rectangle(
            (0, HEIGHT - 5, round((WIDTH - 1) * (n + 1) / COUNT), HEIGHT - 1), fill=MINT
        )
    return page


class Replay:
    def __init__(self, unity, unreal, finishes, overlay):
        self.unity = unity
        self.unreal = unreal
        self.overlay = overlay
        self.frames = track(unity, "frames.json", COUNT)
        views = track(unity, "stills.json", len(INSPECTIONS))
        self.views = dict(zip(INSPECTIONS, views, strict=True))
        self.samples = np.array([p["ball"] for p in self.frames])
        self.resolution = None
        # Reuse only the ball and tracer from the original comparison pass.
        # No course geometry is staged. Both scenery layers must come from disk.
        self.scene = Scene(finishes, {"ball": globe(R, "fbfaf6", 144, dimple=True)})
        self.scene.stage([])

    def pair(self, stem, caption=None):
        n = int(stem) if stem.isdigit() else None
        if n is None:
            source, pose, trail = stem, self.views[stem], None
            caption = caption or stem.capitalize()
        else:
            source, pose = f"frame{n:04d}", self.frames[n]
            trail = self.samples[LAUNCH : min(REST + 1, n + 1)]
            caption = caption or phase(n, pose["ball"][2])
        left, _ = read_view(self.unity / f"{stem}.jpg", VIEW)
        right, resolution = read_view(self.unreal / f"{source}.png", self.resolution)
        if n is not None:
            self.resolution = resolution
        seconds = (n or 0) / FPS
        left = self.scene.render(pose, trail, seconds, left)
        if self.overlay == "both":
            right = self.scene.render(pose, trail, seconds, right)
        return compose(
            left,
            right,
            resolution,
            caption,
            n,
            self.overlay,
        )


def movie(replay, path):
    # Explicit RGB -> Rec.709 conversion avoids the default SD matrix on HD video.
    command = [
        "ffmpeg",
        "-v",
        "error",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-s",
        f"{WIDTH}x{HEIGHT}",
        "-r",
        str(FPS),
        "-i",
        "-",
        "-an",
        "-vf",
        "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p",
        "-colorspace",
        "bt709",
        "-color_primaries",
        "bt709",
        "-color_trc",
        "bt709",
        "-color_range",
        "tv",
        "-c:v",
        "libx264",
        "-threads",
        "2",
        "-crf",
        "15",
        "-preset",
        "veryfast",
        "-g",
        str(FPS),
        "-movflags",
        "+faststart",
        str(path),
    ]
    with subprocess.Popen(command, stdin=subprocess.PIPE) as encoder:
        with encoder.stdin:
            for n in range(COUNT):
                encoder.stdin.write(replay.pair(f"{n:04d}").tobytes())
        if encoder.wait():
            raise RuntimeError("FFmpeg failed to encode the drive")
    probe = subprocess.check_output(
        [
            "ffprobe",
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,nb_frames,avg_frame_rate",
            "-of",
            "json",
            str(path),
        ]
    )
    info = json.loads(probe)["streams"][0]
    if (
        info["width"],
        info["height"],
        int(info["nb_frames"]),
        info["avg_frame_rate"],
    ) != (WIDTH, HEIGHT, COUNT, f"{FPS}/1"):
        raise RuntimeError(f"Unexpected encoded track: {info}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("unity", type=Path)
    parser.add_argument("unreal", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--finishes", type=Path, required=True)
    parser.add_argument(
        "--overlay",
        choices=("both", "unity"),
        default="both",
        help="Use unity only when the Unreal footage already contains the ball and tracer.",
    )
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", type=int, nargs="+", metavar="FRAME")
    mode.add_argument("--stills-only", action="store_true")
    args = parser.parse_args()
    if args.check and any(n not in range(COUNT) for n in args.check):
        parser.error(f"Preview frames must be in the range 0–{COUNT - 1}")
    if args.output.resolve() in (args.unity.resolve(), args.unreal.resolve()):
        parser.error("Choose a separate output directory to preserve the captures")
    replay = Replay(args.unity, args.unreal, args.finishes, args.overlay)
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as scratch:
        pending = Path(scratch)
        if args.check:
            for n in args.check:
                replay.pair(f"{n:04d}").save(pending / f"preview-{n:04d}.png")
        else:
            for slug, stem in STILLS.items():
                replay.pair(stem, slug.capitalize()).save(
                    pending / f"{slug}.jpg", quality=96, subsampling=0
                )
            if not args.stills_only:
                movie(replay, pending / "Drive.mp4")
        for item in sorted(pending.iterdir()):
            print(item.replace(args.output / item.name))


if __name__ == "__main__":
    main()
