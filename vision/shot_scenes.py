"""Render disjoint swing libraries, keeping labels separate from the JPEG input."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from concurrent.futures import ProcessPoolExecutor
from dataclasses import asdict
from pathlib import Path

import cv2
import numpy as np

from vision.color_scenes import COLORS, LIGHT, appearance
from vision.dataset import encode
from vision.placement import camera, render
from vision.scene import Renderer
from vision.shot_matrix import CLUBS, START, MatrixSwing, sample
from vision.shot_matrix import training_plan as plan

_renderer = None


def trial(args, *, demo=False):
    global _renderer
    folder, (seed, club, kind, foam) = args
    from vision.curriculum import VIDEO

    if not demo and seed >= VIDEO["shots-train"]:
        from vision.field_render import render_job

        return render_job((folder / f"{seed}.npz", seed, True, None))
    if _renderer is None:
        cv2.setNumThreads(1)
        _renderer = Renderer(detailed=True)
    s = sample(club, kind, seed, foam)
    swing = MatrixSwing(s)
    rng = np.random.default_rng(seed + 71000)
    inside = bool(seed % 2)
    color = str(rng.choice(list(COLORS)))
    light = str(rng.choice(list(LIGHT)))
    mat = appearance(_renderer, color, light, rng)
    family = CLUBS[club].family
    _renderer.program["shaftLength"].value = s["length"]
    _renderer.program["woodScale"].value = {"wood": 0.79, "hybrid": 0.67}.get(
        family, 1.0
    )
    _renderer.program["putter"].value = family == "putter"
    cm = int(rng.integers(16, 106))
    angle = int(rng.integers(0, 65))
    if demo:
        cm, angle = 90, 45
    cam = camera(cm, angle, rng)
    offset = rng.random()
    exposure = rng.uniform(0.00016, 0.00118 if inside or light == "dim" else 0.00075)
    if demo:
        exposure = 0.0003
    start = -7
    # More post-impact frames for the shortest shots and slower ball speeds.
    stop = 24 if s["shot"][0] < 30 else 13
    marking = 3 if rng.random() < 0.18 else 5 if s["foam"] else 0
    frames, labels = render(
        _renderer,
        cam,
        swing,
        inside,
        seed,
        offset,
        exposure,
        start,
        stop,
        marking=marking,
    )
    attrs = dict(
        **s,
        inside=inside,
        color=color,
        light=light,
        mat=mat,
        marking=marking,
        cm=cm,
        angle=angle,
        offset=offset,
        start=start,
        exposure=exposure,
        empirical=False,
        format="bgr",
        camera={
            k: v.tolist() if isinstance(v, np.ndarray) else v
            for k, v in asdict(cam).items()
        },
    )
    if s["miss"]:
        attrs["shot"] = None
    encode(folder / f"{seed}.npz", frames, labels, attrs)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--workers", type=int, default=4)
    parser.add_argument("--splits", nargs="+", choices=START, default=list(START))
    a = parser.parse_args()
    with ProcessPoolExecutor(a.workers) as pool:
        for split in a.splits:
            folder = a.root / split
            folder.mkdir(parents=True, exist_ok=True)
            if any(folder.glob("*.npz")):
                parser.error("Start in an empty split directory")
            jobs = [(folder, row) for row in plan(split)]
            for n, _ in enumerate(pool.map(trial, jobs), 1):
                if n == 1 or n % 50 == 0 or n == len(jobs):
                    print(split, n, len(jobs), flush=True)
