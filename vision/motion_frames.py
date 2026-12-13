"""Independent full-frame audit bursts with separate scoring keys."""

import argparse
import json
from pathlib import Path

import cv2
import numpy as np

from vision.impact import Delivery
from vision.motion_data import camera
from vision.scene import Renderer


def render(root, count, dev=False, confirm=False, stress=False):
    if not 1 <= count <= 1000:
        raise ValueError("Invalid count")
    root.mkdir(parents=True, exist_ok=False)
    renderer = Renderer(1920, 1080, True)
    cv2.setNumThreads(2)
    labels = {}
    for i in range(count):
        seed = (
            970000 if stress else 860000 if confirm else 640000 if dev else 750000
        ) + i
        swing = Delivery(seed)
        idle = i % 20 in (9, 18)
        settings = np.random.default_rng(seed + 20000 if stress else seed)
        phase = settings.uniform(0, 1)
        if stress:
            poses = [
                (
                    settings.uniform(35, 55),
                    settings.uniform(0.70, 1.0),
                    settings.uniform(2.15, 2.85),
                )
            ]
        else:
            poses = [(30, 0.3, 2.5), (45, 0.3, 2.5)]
            if confirm:
                poses.append((45, 0.9, 2.5))
        for angle, height, distance in poses:
            view = (
                "varied" if stress else str(angle) + ("-high" if height > 0.3 else "")
            )
            name = f"{i:03}-{view}"
            folder = root / name
            folder.mkdir()
            pose = [angle, height, distance]
            cam = camera(pose, 2, 240)
            (folder / "setup.json").write_text(json.dumps(dict(pose=pose)))
            rng = np.random.default_rng(seed)
            for k in range(20):
                t = (k - 8 - phase) / 240
                if idle:
                    t = -0.04
                if i % 2 and swing.pose(t + 0.0012)[0][0] > 2.47:
                    break
                frame, _ = renderer.frame(
                    cam, swing, t, bool(i % 2), seed, 0.0002, 5, marking=3
                )
                frame = cv2.GaussianBlur(frame, (5, 5), 0.78)
                noise = np.empty(frame.shape[:2], np.uint8)
                cv2.setRNGSeed(int(rng.integers(1, 2**30)))
                cv2.randn(noise, 128, 4 if i % 2 else 2)
                bgr = cv2.addWeighted(
                    cv2.cvtColor(frame, cv2.COLOR_RGB2BGR),
                    1,
                    cv2.cvtColor(noise, cv2.COLOR_GRAY2BGR),
                    1,
                    -128,
                )
                if not cv2.imwrite(
                    str(folder / f"{k:02}.jpg"), bgr, [cv2.IMWRITE_JPEG_QUALITY, 91]
                ):
                    raise IOError("Frame write failed")
            labels[name] = dict(
                indoor=bool(i % 2),
                idle=idle,
                club=swing.metrics,
                spin=swing.spin,
                impact=8 + phase,
            )
        print(i + 1, flush=True)
    (root / "labels.json").write_text(json.dumps(labels, allow_nan=False))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("count", type=int)
    g = p.add_mutually_exclusive_group()
    g.add_argument("--dev", action="store_true")
    g.add_argument("--confirm", action="store_true")
    g.add_argument("--stress", action="store_true")
    args = p.parse_args()
    render(args.folder, args.count, args.dev, args.confirm, args.stress)
