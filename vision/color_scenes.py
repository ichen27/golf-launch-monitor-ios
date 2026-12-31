"""Balanced synthetic ball and lighting trials. No player footage or shot CSV."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from concurrent.futures import ProcessPoolExecutor
from dataclasses import asdict
from pathlib import Path

import cv2
import numpy as np

from flight import INITIAL
from vision.dataset import encode, random_shot
from vision.ios_practice import foam_delivery
from vision.placement import camera, render
from vision.scene import CLUBS, Renderer, Swing

COLORS = {
    "white": (1.0, 1.0, 0.975),
    "yellow": (1.0, 0.95, 0.075),
    "orange": (1.0, 0.48, 0.055),
    "pink": (1.0, 0.28, 0.59),
    "red": (0.97, 0.145, 0.13),
    "lime": (0.65, 1.0, 0.11),
}
LIGHT = {
    "day": (1.0, 1.0, 1.0),
    "warm": (1.06, 0.85, 0.65),
    "cool": (0.78, 0.94, 1.12),
    "dim": (0.65, 0.65, 0.65),
    "bright": (1.26, 1.26, 1.26),
    "shade": (1.0, 1.0, 1.0),
}
MATS = [(1.0, 1.0, 1.0), (1.54, 0.88, 0.68), (0.65, 0.67, 0.82), (1.65, 0.95, 1.65)]
REPEATS = {"train": 30, "test": 6, "foam": 3, "practice": 12, "confirm": 4}
_renderer = None


def situations(split):
    # Independent seeds for every clip. Balance backgrounds and practice swings
    # within each color/illuminant cell, never reuse a strike in another split.
    start = {
        "train": 3100000,
        "test": 3200000,
        "foam": 3300000,
        "practice": 3400000,
        "confirm": 3500000,
    }[split]
    for rep in range(REPEATS[split]):
        for ci, color in enumerate(COLORS):
            for li, light in enumerate(LIGHT):
                for inside in [False, True]:
                    j = ((rep * len(COLORS) + ci) * len(LIGHT) + li) * 2 + int(inside)
                    yield (
                        start + j,
                        color,
                        light,
                        inside,
                        split in ("test", "train") and (rep + ci + li) % 6 == 5,
                    )


def appearance(renderer, color, light, rng):
    rgb = np.clip(np.array(COLORS[color]) + rng.uniform(-0.055, 0.055, 3), 0.025, 1.0)
    gains = np.array(LIGHT[light]) * rng.uniform(0.91, 1.09)
    mat = int(rng.integers(len(MATS)))
    renderer.program["paint"].value = tuple(rgb)
    renderer.program["matGain"].value = MATS[mat]
    renderer.program["illuminant"].value = tuple(gains)
    renderer.program["shadeEdge"].value = (
        float(rng.uniform(0.06, 0.9)) if light == "shade" else 0.0
    )
    return mat


def trial(job):
    global _renderer
    folder, (seed, color, light, inside, miss) = job
    if _renderer is None:
        cv2.setNumThreads(1)
        _renderer = Renderer(detailed=True)
    rng = np.random.default_rng(seed)
    mat = appearance(_renderer, color, light, rng)
    foam = folder.name in ("foam", "practice", "confirm")
    marking = 5 if foam else 0
    if folder.name in ("practice", "confirm"):
        # Vary smooth and inked surfaces independently of the ball color.
        marking = 3 if rng.random() < 0.25 else 5
        if rng.random() < 0.22:
            _renderer.program["matGain"].value = (1.0, 1.0, 1.0)
            mat = 0
    if foam:
        swing = foam_delivery(seed)
        shot = None
    else:
        shot = random_shot(rng, int(rng.integers(3)))
        swing = Swing(shot, INITIAL, miss, detailed=True)
    cm = int(rng.integers(12, 106))
    angle = int(rng.integers(0, 66))
    cam = camera(cm, angle, rng)
    offset = rng.random()
    exposure = rng.uniform(0.00018, 0.00135 if inside or light == "dim" else 0.00085)
    start = -int(rng.integers(7, 10))
    frames, labels = render(
        _renderer,
        cam,
        swing,
        inside,
        seed,
        offset,
        exposure,
        start,
        marking=marking,
    )
    attrs = dict(
        seed=seed,
        color=color,
        light=light,
        mat=mat,
        inside=inside,
        miss=miss,
        club=CLUBS[swing.club],
        shot=shot.tolist() if shot is not None else None,
        foam=foam,
        marking=marking,
        cm=cm,
        angle=angle,
        camera={
            k: v.tolist() if isinstance(v, np.ndarray) else v
            for k, v in asdict(cam).items()
        },
        exposure=exposure,
        offset=offset,
        start=start,
        empirical=False,
        format="bgr",
    )
    encode(folder / f"{seed}.npz", frames, labels, attrs)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--workers", type=int, default=4)
    p.add_argument("--splits", nargs="+", choices=REPEATS, default=list(REPEATS))
    args = p.parse_args()
    with ProcessPoolExecutor(args.workers) as workers:
        for split in args.splits:
            folder = args.root / split
            folder.mkdir(exist_ok=True, parents=True)
            if any(folder.glob("*.npz")):
                p.error("Use a fresh dataset folder")
            jobs = [(folder, s) for s in situations(split)]
            for n, _ in enumerate(workers.map(trial, jobs), 1):
                if n == 1 or n % 50 == 0 or n == len(jobs):
                    print(split, n, len(jobs), flush=True)
