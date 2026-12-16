"""Render independently seeded 3D strikes across upright camera placements."""

import argparse
import json
import subprocess
from pathlib import Path

import numpy as np

from vision.dual_data import SHAPE, render_window
from vision.scene import Renderer

SOURCE = Path(__file__).resolve().parents[1]


def pose(cam, default_tee, seed):
    """Aim near the ball, varying lateral position on either side of the line."""
    rng = np.random.default_rng(seed)
    back = rng.uniform(1.5, 3.5)
    across = rng.uniform(-1, 1)
    height = rng.uniform(0.50, 1.30)
    if rng.random() < 0.35:
        back, height = rng.uniform(2.2, 2.8), rng.uniform(0.8, 1.0)
        across = rng.uniform(-0.56, 0.30)
    theta = np.arctan2(-across, back)
    yaw = np.clip(theta + np.deg2rad(rng.uniform(-13, 13)), *np.deg2rad([-35, 35]))
    pitch = max(0, np.arctan2(height, back) - np.deg2rad(rng.uniform(4, 20)))
    cam.eye[:] = [-back, across, height]
    cam.aim = cam.eye + [np.cos(yaw), np.sin(yaw), -np.tan(pitch)]
    tee = default_tee
    if rng.random() < (0.75 if default_tee else 0.15):
        tee = int(rng.integers(0, 61 if default_tee else 16)) / 1000
    return cam, tee


def render(folder, split, count):
    import cv2

    if split not in ("train", "dev", "test") or not 1 <= count <= 10000:
        raise ValueError("Invalid partition")
    here = folder / split
    data, truth = here / "inputs", here / "answers"
    data.mkdir(parents=True)
    truth.mkdir()
    cv2.setNumThreads(1)
    code = """import {stationEvent} from './course/engine/spin-pilot.js';
    for(let i=0;i<Number(process.argv[2]);i++) {
      console.log(JSON.stringify(stationEvent(process.argv[1],i)));
    }"""
    renderer = Renderer(SHAPE[1], SHAPE[0], True)
    try:
        with subprocess.Popen(
            ["node", "--input-type=module", "-e", code, split, str(count)],
            cwd=SOURCE,
            stdout=subprocess.PIPE,
        ) as process:
            n = 0
            for line in process.stdout:
                event = json.loads(line)
                seed = int(event["family"][:12], 16)
                for miss in [False, True] if n % 10 == 0 else [False]:
                    key, meta, jpg, answer = render_window(
                        renderer,
                        event,
                        "portrait",
                        miss,
                        station=lambda c, t: pose(c, t, seed),
                    )
                    (data / (key + ".jpg")).write_bytes(jpg.tobytes())
                    (data / (key + ".json")).write_text(
                        json.dumps(meta, allow_nan=False)
                    )
                    (truth / (key + ".json")).write_text(
                        json.dumps(answer, allow_nan=False)
                    )
                n += 1
                if n % 100 == 0:
                    print(split, n, flush=True)
            if process.wait() or n != count:
                raise ValueError("Incomplete engine stream")
    finally:
        renderer.ctx.release()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("split", choices=["train", "dev", "test"])
    parser.add_argument("count", type=int)
    a = parser.parse_args()
    render(a.folder, a.split, a.count)
