"""Matched trials around the ball. Distances in meters, angles in degrees."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import itertools
from concurrent.futures import ProcessPoolExecutor
from dataclasses import asdict
from pathlib import Path

import cv2
import numpy as np

from vision.dataset import encode, pool, random_shot
from vision.scene import CLUBS, FPS, RADIUS, Camera, Renderer, Swing

HEIGHTS = (5, 10, 20, 30, 50, 90)
ANGLES = (0, 15, 30, 45, 60, 90)
GRID = list(itertools.product(HEIGHTS, ANGLES))
SEEDS = {
    "train": 801000,
    "grid": 902000,
    "confirm": 953000,
    "residual": 1100000,
    "audit": 1200000,
}
AUDIT = [(10, 0), (90, 0), (30, 45), (90, 60), (65, 37)]


def camera(cm, angle, rng):
    theta = np.deg2rad(angle)
    radius = rng.uniform(2.35, 2.65)
    # Follow the expected initial flight to keep side views in frame.
    eye = np.array([-radius * np.cos(theta), radius * np.sin(theta), cm / 100])
    aim = np.array(
        [0.72 * np.sin(theta), rng.uniform(-0.055, 0.055), rng.uniform(0.32, 0.42)]
    )
    return Camera(
        eye,
        aim,
        rng.uniform(805, 925),
        k1=rng.uniform(-0.075, 0.015),
        readout=rng.uniform(0.001, 0.0036),
    )


def observation(cam, swing, t):
    # Solve for the instant when the ball center's sensor row is exposed.
    now = t
    for _ in range(5):
        x, y, d = cam.project(swing.pose(now)[0])
        now = t + cam.readout * ((y + 0.5) / cam.height - 0.5)
    return x, y, d, now


def render(
    renderer,
    cam,
    swing,
    inside,
    seed,
    offset,
    exposure,
    start=-7,
    stop=13,
    *,
    marking=0,
):
    rng = np.random.default_rng(seed)
    softness = rng.uniform(0.41, 0.83)
    quality = int(rng.integers(77, 97))
    cv2.setRNGSeed(seed)
    frames = []
    labels = []
    for k in range(start, stop):
        t = (k + offset) / FPS
        if (
            inside
            and swing.pose(t + (cam.readout + exposure) / 2)[0][0] + RADIUS >= 2.5
        ):
            break
        rgb, mask = renderer.frame(
            cam, swing, t, inside, seed, exposure, 5, marking=marking
        )
        x, y, d, now = observation(cam, swing, t)
        visibility = min(1.0, cv2.sumElems(mask)[0] / (255 * np.pi * (d / 2) ** 2))
        bgr = cv2.cvtColor(cv2.GaussianBlur(rgb, (5, 5), softness), cv2.COLOR_RGB2BGR)
        grain = np.empty(bgr.shape[:2], np.uint8)
        cv2.randn(grain, 128, 3.6 if inside else 2.2)
        cv2.addWeighted(
            bgr, 1, cv2.cvtColor(grain, cv2.COLOR_GRAY2BGR), 1, -128, dst=bgr
        )
        jpg = cv2.imencode(".jpg", bgr, [cv2.IMWRITE_JPEG_QUALITY, quality])[1]
        frames.append(jpg)
        labels.append((x, y, d, visibility, now))
    return frames, np.array(labels)


def trial(folder, split, i, grid, params, launches):
    global renderer
    if split in ("residual", "audit"):
        from vision.field_render import render_job

        for h, a in grid:
            render_job(
                (folder / f"{i:04d}-{h:02d}-{a:02d}.npz", SEEDS[split] + i, True, None),
                pose=(h, a),
            )
        return len(grid)
    if renderer is None:
        cv2.setNumThreads(1)
        renderer = Renderer(detailed=True)
    seed = SEEDS[split] + i
    rng = np.random.default_rng(seed)
    inside = i % 2 == 0
    training = split == "train"
    miss = (i // 2) % 10 == 9
    kind = (i // 2) % 10 % 3
    empirical = bool(training and launches is not None and i % 4 in (0, 3))
    if empirical:
        shot = launches[rng.integers(len(launches))] + rng.normal(size=5) * [
            2,
            0.5,
            0.5,
            100,
            1,
        ]
        shot[3] = max(0, shot[3])
    else:
        shot = random_shot(rng, kind)
    swing = Swing(shot, params, miss, detailed=True)
    offset = rng.random()
    start = -int(rng.integers(7, 10))
    exposure = rng.uniform(0.00035, 0.00135) if inside else rng.uniform(0.00018, 0.0008)
    for h, a in grid:
        cam = camera(h, a, np.random.default_rng(seed + 100000))
        frames, labels = render(
            renderer, cam, swing, inside, seed, offset, exposure, start
        )
        attrs = dict(
            seed=seed,
            inside=inside,
            club=CLUBS[swing.club],
            shot=shot.tolist(),
            miss=miss,
            camera={
                k: v.tolist() if isinstance(v, np.ndarray) else v
                for k, v in asdict(cam).items()
            },
            offset=offset,
            start=start,
            exposure=exposure,
            params=params.tolist(),
            empirical=empirical,
            cm=h,
            angle=a,
            format="bgr",
        )
        encode(folder / f"{i:04d}-{h:02d}-{a:02d}.npz", frames, labels, attrs)
    return len(grid)


renderer = None


def generate(folder, split, n, workers, source, grid):
    if split in ("residual", "audit"):
        from vision.curriculum import require_count

        require_count(n, images=True, misses=True)
    allowed = AUDIT if split == "audit" else GRID
    if not grid or len(set(grid)) != len(grid) or any(p not in allowed for p in grid):
        raise ValueError("Specify distinct poses from the selected split")

    folder.mkdir(parents=True, exist_ok=True)
    if any(folder.glob("*.npz")) or not 0 < n <= 10000:
        raise ValueError("Use an empty output and 1 to 10000 swings")
    launches, _, params = pool(source)
    rng = np.random.default_rng(123)
    assignments = []
    while len(assignments) < n:
        assignments.extend(rng.permutation(len(grid)))
    with ProcessPoolExecutor(workers) as exe:
        jobs = [
            exe.submit(
                trial,
                folder,
                split,
                i,
                [grid[assignments[i]]] if split in ("train", "residual") else grid,
                params,
                launches if split == "train" else None,
            )
            for i in range(n)
        ]
        total = 0
        for i, job in enumerate(jobs):
            total += job.result()
            if i % 10 == 0 or i == n - 1:
                print(split, total, flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("split", choices=SEEDS)
    p.add_argument("n", type=int)
    p.add_argument("--workers", type=int, default=4)
    p.add_argument("--source", type=Path)
    p.add_argument("--poses", nargs="+", help="Space separated cm,angle pairs")
    args = p.parse_args()
    grid = (
        [tuple(map(int, item.split(","))) for item in args.poses]
        if args.poses
        else (AUDIT if args.split == "audit" else GRID)
    )
    generate(args.folder, args.split, args.n, args.workers, args.source, grid)
