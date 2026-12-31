"""Render a side view and replay actual CNN detections from a set of benchmark clips."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import subprocess
from functools import lru_cache
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont

from vision.dataset import read
from vision.detect import detect, load
from vision.scene import FPS, Camera, Renderer, Swing
from vision.track import corrected, measure

BG = "#0b191e"
PANEL = "#142930"
MINT = "#73f1c2"
MUTED = "#a4bbc2"
GOLD = "#ffcb75"
WHITE = "#f4f7f6"


@lru_cache(None)
def font(size, bold):
    for file in [
        "/System/Library/Fonts/Supplemental/Arial" + (" Bold" if bold else "") + ".ttf",
        "DejaVuSans" + ("-Bold" if bold else "") + ".ttf",
    ]:
        try:
            return ImageFont.truetype(file, size)
        except OSError:
            pass
    return ImageFont.load_default(size)


def replay(folder, net, adjust, filename, indices):
    render = Renderer(512, 288)
    command = [
        "ffmpeg",
        "-v",
        "error",
        "-n",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-s",
        "1600x960",
        "-r",
        "30",
        "-i",
        "-",
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "17",
        "-pix_fmt",
        "yuv420p",
        "-movflags",
        "+faststart",
        str(filename),
    ]
    proc = subprocess.Popen(command, stdin=subprocess.PIPE)
    for idx in indices:
        frames, cam, _, info = read(folder / f"{idx:04d}.npz")
        candidates = detect(net, frames)
        track, base = measure(cam, candidates)
        estimate = corrected(track, base, adjust)
        swing = Swing(info["shot"], info["params"], info["miss"])
        side = Camera(
            np.array([0.045, 0.74, 0.195]), np.array([0.015, 0, 0.062]), 475.0, 512, 288
        )
        environment = "Indoor net" if info["inside"] else "Outdoor range"
        title = f"{environment}   /   {info['club']}"
        hit = -info["start"] - info["offset"]
        # Slow down around impact. The CNN feed remains discrete at 240 Hz.
        clock = np.r_[
            np.arange(0, hit - 2, 0.26),
            np.arange(hit - 2, hit, 0.067),
            np.repeat(hit, 13),
            np.arange(hit + 0.07, hit + 2, 0.07),
            np.arange(hit + 2, len(frames) - 1, 0.28),
            len(frames) - 1,
        ]
        for tick, index in enumerate(clock):
            i = int(round(index))
            t = (index - hit) / FPS
            canvas = Image.new("RGB", (1600, 960), BG)
            pen = ImageDraw.Draw(canvas)

            def text(x, y, value, size=20, color=WHITE, bold=False):
                pen.text((x, y), value, font=font(size, bold), fill=color, anchor="lt")

            text(46, 33, "SwingScope", 37, WHITE, True)
            text(291, 45, "3D CAMERA STUDY", 18, MINT, True)
            text(1039, 39, title, 27, WHITE, True)
            text(1424, 45, f"CLIP  {idx:04d}", 17, MUTED, True)
            pen.line((46, 94, 1554, 94), fill="#335058", width=2)
            text(46, 119, "Rear camera", 24, WHITE, True)
            text(
                230, 124, "240 fps    /    Model input with tracking overlay", 18, MUTED
            )
            text(847, 124, f"Frame  {i + 1:02d}  of  {len(frames)}", 18, MUTED)
            text(1042, 119, "Impact view", 24, WHITE, True)
            text(1237, 124, "Reference only", 18, MUTED)
            rgb = Image.fromarray(frames[i])
            canvas.paste(rgb, (46, 161))
            sub = [p for p in track if p[0] <= i]
            point = None
            if sub:
                uv = [(46 + p[1], 161 + p[2]) for p in sub]
                if len(uv) > 1:
                    pen.line(uv, fill="#113232", width=5)
                    pen.line(uv, fill=MINT, width=3)
                for x, y in uv:
                    pen.ellipse((x - 3, y - 3, x + 3, y + 3), fill=MINT)
                if sub[-1][0] == i:
                    point = sub[-1][1:]
            elif candidates[i]:
                # Display the highest scoring resting candidate near the calibrated tee.
                for obj in candidates[i]:
                    if (
                        np.linalg.norm(
                            np.array(obj[:2]) - cam.project([0, 0, 0.035])[:2]
                        )
                        < 26
                    ):
                        point = obj[:3]
                        break
            if point is not None:
                u, v, d = point
                x, y = 46 + u, 161 + v
                pen.ellipse(
                    (x - 17, y - 17, x + 17, y + 17), outline="#0b2727", width=5
                )
                pen.ellipse((x - 16, y - 16, x + 16, y + 16), outline=MINT, width=3)
            view, _ = render.frame(
                side, swing, t, info["inside"], info["seed"], 0.00008, 3
            )
            canvas.paste(Image.fromarray(view), (1042, 161))
            pen.rounded_rectangle((1056, 173, 1220, 208), radius=8, fill=BG)
            text(1066, 181, f"{t * 1000:+06.2f} ms", 18, WHITE, True)
            pen.rounded_rectangle((1042, 470, 1554, 701), radius=12, fill=PANEL)
            xy = (
                point
                if point is not None
                else sub[-1][1:]
                if sub
                else cam.project([0.0, 0.0, 0.035])
            )
            u, v = map(round, xy[:2])
            crop = rgb.crop((u - 29, v - 29, u + 29, v + 29)).resize(
                (196, 196), Image.Resampling.BILINEAR
            )
            canvas.paste(crop, (1060, 488))
            text(1281, 500, "BALL CROP", 16, MUTED, True)
            text(
                1281,
                539,
                "Detected" if point is not None else "No detection",
                25,
                MINT if point is not None else GOLD,
                True,
            )
            text(
                1281,
                592,
                f"{point[2]:.1f} px diameter"
                if point is not None
                else "No size estimate",
                19,
            )
            text(1281, 636, f"{len(sub)} flight detections", 18, MUTED)
            pen.rectangle((46, 719, 1554, 724), fill="#2e444b")
            pen.rectangle(
                (46, 719, 46 + 1508 * index / (len(frames) - 1), 724), fill=MINT
            )
            final = tick == len(clock) - 1
            status = (
                "Reading complete"
                if estimate is not None
                else ("Practice swing" if info["miss"] else "No reading")
            )
            text(
                46,
                760,
                status if final else ("Tracking flight" if sub else "Watching the tee"),
                28,
                MINT if estimate is not None or not final else GOLD,
                True,
            )
            text(46, 813, "Simulation truth", 21, MUTED)
            text(46, 856, "Model estimate", 21, MINT)
            for k, (name, suffix) in enumerate(
                [("Ball speed", " mph"), ("Launch angle", "°"), ("Direction", "°")]
            ):
                x = 518 + k * 350
                text(x, 762, name, 21, WHITE, True)
                text(
                    x,
                    811,
                    "—" if info["miss"] else f"{info['shot'][k]:.2f}{suffix}",
                    24,
                    MUTED,
                )
                text(
                    x,
                    851,
                    f"{estimate[k]:.2f}{suffix}" if final and estimate else "—",
                    30,
                    MINT,
                    True,
                )
            text(
                46,
                919,
                "Synthetic frames only. The model uses the rear view and camera calibration. The side view is for inspection.",
                17,
                MUTED,
            )
            if final and idx == indices[0]:
                canvas.save(filename.with_suffix(".png"))
            proc.stdin.write(canvas.tobytes())
        for _ in range(46):
            proc.stdin.write(canvas.tobytes())
    proc.stdin.close()
    if proc.wait() != 0:
        raise RuntimeError("Video encoding failed")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("weights", type=Path)
    p.add_argument("adjust", type=Path)
    p.add_argument("movie", type=Path)
    p.add_argument("clips", type=int, nargs="+")
    a = p.parse_args()
    replay(
        a.folder,
        load(a.weights),
        dict(np.load(a.adjust, allow_pickle=False)),
        a.movie,
        a.clips,
    )
