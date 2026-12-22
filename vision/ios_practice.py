"""Create optical and foam replays with camera inputs only in the app bundle."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import subprocess
from pathlib import Path

import cv2
import numpy as np

from flight import RADIUS
from vision.impact import Delivery, unit
from vision.motion_data import camera
from vision.scene import Renderer


def foam_delivery(seed):
    s = Delivery(seed)
    s.radius = 0.0213
    s.origin[2] = s.radius + 0.002
    center_offset = s.basis @ s.local_center
    s.contact = s.origin - s.radius * s.basis[:, 0]
    s.center = s.contact + center_offset
    # Illustrative soft impact. This restitution is a scenario, not a calibration.
    n = s.basis[:, 0]
    mass = 0.009
    normal = s.velocity @ n
    inv = 1 / mass + 1 / s.mass
    impulse = n * 1.42 * normal / inv + (s.velocity - n * normal) / (inv + 2.5 / mass)
    v = impulse / mass
    spin = np.cross(-n, v) * 2.5 / s.radius
    s.after = s.velocity - impulse / s.mass
    s.axis = unit(spin)
    s.omega = np.linalg.norm(spin)
    s.samples = [s.origin]
    drag = 0.5 * 1.184 * np.pi * s.radius**2 * 0.35 / mass
    dt = 1 / 960
    for _ in range(56):
        a = -drag * np.linalg.norm(v) * v - [0, 0, 9.80665]
        s.samples.append(s.samples[-1] + v * dt + 0.5 * a * dt * dt)
        v += a * dt
    s.samples = np.array(s.samples)
    return s


def make(root, foam, marked, seed, *, example=None):
    folder = root / ("Marked" if not foam else "FoamDots" if marked else "Foam")
    if example:
        folder = root / example[0]
    folder.mkdir(parents=True, exist_ok=True)
    swing = foam_delivery(seed) if foam else Delivery(seed)
    cam = camera((45, 0.90, 2.5), 2, 240)
    scaled = camera((45, 0.90, 2.5), 1, 240)
    renderer = Renderer(1920, 1080, True)
    if example:
        _, paint, illuminant = example
        renderer.program["paint"].value = paint
        renderer.program["illuminant"].value = illuminant
    phase = np.random.default_rng(seed).uniform()
    frames = []
    for i in range(21):
        t = (i - 8 - phase) / 240
        if swing.pose(t + 0.0012)[0][0] > 2.47:
            break
        frame, _ = renderer.frame(
            cam,
            swing,
            t,
            True,
            seed,
            0.0002,
            5,
            marking=5 if example else 3 if marked else 1,
        )
        frame = cv2.GaussianBlur(frame, (5, 5), 0.78)
        cv2.setRNGSeed(seed + i)
        noise = np.empty(frame.shape[:2], np.uint8)
        cv2.randn(noise, 128, 4)
        frames.append(
            cv2.addWeighted(frame, 1, cv2.cvtColor(noise, cv2.COLOR_GRAY2RGB), 1, -128)
        )
    subprocess.run(
        [
            "ffmpeg",
            "-v",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            "1920x1080",
            "-r",
            "240",
            "-i",
            "-",
            "-c:v",
            "libx264",
            "-crf",
            "12",
            "-pix_fmt",
            "yuv420p",
            "-video_track_timescale",
            "60000",
            str(folder / "Replay.mov"),
        ],
        input=b"".join(f.tobytes() for f in frames),
        check=True,
    )
    cv2.imwrite(
        str(folder / "Preview.jpg"), cv2.resize(frames[0][:, :, ::-1], (960, 540))
    )

    def point(p):
        x, y, _ = scaled.project(p)
        return dict(x=x, y=y)

    data = dict(
        up=scaled.matrix[:, 2].tolist(),
        focal=scaled.focal,
        height=0.9,
        tee=swing.origin[2] - getattr(swing, "radius", RADIUS),
        k1=scaled.k1,
        readout=scaled.readout,
        ball=point(swing.origin),
        target=point([1.55, 0, 0]),
    )
    if foam:
        data["foam"] = dict(material="EVA", grams=9, diameterMM=42.6)
    (folder / "Replay.json").write_text(json.dumps(data, indent=2) + "\n")
    v = (swing.samples[1] - swing.origin) * 960
    right = unit(np.cross([0, 0, 1], v))
    print(
        folder.name,
        "speed",
        np.linalg.norm(v) / 0.44704,
        "spin",
        swing.omega * 30 / np.pi,
        "axis",
        np.degrees(
            np.arctan2(swing.axis @ np.cross(unit(v), right), -swing.axis @ right)
        ),
    )


def color_replays(root):
    # Hold the club delivery fixed for a direct comparison with the white replay.
    for example in [
        ("OrangeFoam", (1.0, 0.46, 0.04), (1.06, 0.85, 0.65)),
        ("YellowFoam", (0.99, 0.94, 0.08), (0.72, 0.81, 0.95)),
    ]:
        make(root, True, False, 860003, example=example)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    a = p.parse_args()
    make(a.root, False, True, 860001)
    make(a.root, True, False, 860003)
    make(a.root, True, True, 860003)
    color_replays(a.root)
