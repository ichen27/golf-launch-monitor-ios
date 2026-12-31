"""Compare simulated hand-drawn dot layouts on matched, held-out spin bursts."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import cv2
import numpy as np
import torch

from flight import RADIUS
from vision.impact import Delivery
from vision.motion_data import spin_burst
from vision.scene import Renderer
from vision.spinnet import SpinNet

POSE = (45, 0.9, 2.5)
CONDITIONS = [(0, 0, 0), (34, 6, 9), (24, 6, 9), (12, 6, 9), (34, 4, 5), (34, 1, 2)]


def caps(count, low, high, seed):
    """Return surface directions and cosine thresholds for spherical caps."""
    rng = np.random.default_rng(seed)
    index = np.arange(count)
    z = 1 - 2 * (index + 0.5) / count
    r = np.sqrt(1 - z * z)
    phi = 2.39996323 * index
    xyz = np.column_stack((r * np.cos(phi), r * np.sin(phi), z))
    xyz += rng.normal(0, 0.11, xyz.shape)
    xyz /= np.linalg.norm(xyz, axis=1, keepdims=True)
    diameter = rng.uniform(low, high, count)
    data = np.zeros((34, 4), dtype="f4")
    data[:count, :3] = xyz
    data[:count, 3] = np.sqrt(1 - (diameter / (2000 * RADIUS)) ** 2)
    return data


def study(weights):
    cv2.setNumThreads(1)
    torch.set_num_threads(1)
    model = SpinNet(weights)
    renderer = Renderer(112, 112, True)
    report = {}
    for count, low, high in CONDITIONS:
        key = f"{count} dots {low}-{high} mm" if count else "printed reference"
        rows = []
        for i in range(120):
            seed = 1230100 + i
            if count:
                renderer.program["markerCount"].value = count
                # Six layouts per environment, each tested on ten deliveries.
                renderer.program["markerCaps"].write(
                    caps(count, low, high, 7800 + i % 12).tobytes()
                )
            sample = spin_burst(
                renderer,
                Delivery(seed),
                seed,
                POSE,
                240,
                bool(i % 2),
                0.0002,
                np.random.default_rng(seed + 1),
                2,
                4 if count else 3,
            )
            goal = sample.pop("goal")
            pred, score, _ = model.predict(**sample, pose=POSE, rate=240, scale=2)
            rows.append(
                None if score < 0.7 or pred is None else abs(pred - goal).tolist()
            )
        errors = [row for row in rows if row is not None]
        report[key] = dict(
            attempts=len(rows),
            reads=len(errors),
            passed=sum(r <= 300 and a <= 5 for r, a in errors),
            errors_rpm_deg=rows,
        )
        print(key, len(errors), report[key]["passed"], flush=True)
    return report


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("weights", type=Path)
    p.add_argument("output", type=Path)
    args = p.parse_args()
    args.output.write_text(
        json.dumps(study(args.weights), indent=2, allow_nan=False) + "\n"
    )
