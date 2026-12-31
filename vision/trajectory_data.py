"""Seed-disjoint data for dense, proposal-free ball localization."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from concurrent.futures import ProcessPoolExecutor
from functools import partial
from pathlib import Path

import cv2
import numpy as np

from vision.curriculum import VERSION, VIDEO, check_cache, require_count, verify_row
from vision.dataset import read
from vision.field_render import render_job

RANGES = {
    s: (VIDEO[s], n)
    for s, n in dict(crop=6240, training=2400, development=960, holdout=1000).items()
}


def paths(root, split):
    start, count = RANGES[split]
    require_count(count, images=True, misses=True)
    return [root / split / f"{seed}.npz" for seed in range(start, start + count)]


def training_examples(path):
    cv2.setNumThreads(1)
    frames, _, truth, s = read(path)
    verify_row(s, path.parent.name, int(path.stem))
    rng = np.random.default_rng(s["seed"])
    if s["seed"] != int(path.stem) or s.get("private_plate") or s["empirical"]:
        raise ValueError("Require the synthetic training source")
    h, w = frames[0].shape[:2]
    # Include the resting ball, the club at impact and late flight.
    full = w == 960
    rest = [i for i, row in enumerate(truth) if row[4] < 0 and row[3] > 0.65]
    moving = [i for i, row in enumerate(truth) if row[4] > 0 and row[3] > 0.55]
    rng.shuffle(rest)
    rng.shuffle(moving)
    indices = rest[:1] + moving[: (11 if full else 3)]
    data = []
    for j in indices + [int(rng.integers(len(frames)))]:
        u, v, d, f, _ = truth[j]
        if len(data) == len(indices):
            # A background patch, usually near the moving club.
            u0, v0 = truth[0, :2]
            cx, cy = (
                (u0, v0)
                if rng.random() < 0.65
                else (rng.uniform(0, w), rng.uniform(0, h))
            )
            jitter = 52
        else:
            cx, cy = u, v
            jitter = 15
        x = (
            int(
                np.clip(
                    round(cx / 2) - 20 + rng.integers(-jitter // 2, jitter // 2 + 1),
                    0,
                    w // 2 - 40,
                )
            )
            * 2
        )
        y = (
            int(
                np.clip(
                    round(cy / 2) - 20 + rng.integers(-jitter // 2, jitter // 2 + 1),
                    0,
                    h // 2 - 40,
                )
            )
            * 2
        )

        def crop(im):
            return cv2.resize(
                im[y : y + 80, x : x + 80], (40, 40), interpolation=cv2.INTER_AREA
            )

        pair = np.concatenate([crop(frames[j]), crop(frames[0])], axis=-1)
        data.append((pair, [u - x, v - y, d, f]))
    return data


def prepare(root, workers):
    cache = root / "patches"
    cache.mkdir(exist_ok=True)
    with ProcessPoolExecutor(workers) as pool:
        for split in ("crop", "training"):
            files = paths(root, split)
            for i in range(0, len(files), 240):
                batch = files[i : i + 240]
                out = cache / f"{batch[0].stem}.npz"
                if out.exists():
                    with np.load(out) as cache_data:
                        check_cache(cache_data)
                    continue
                samples = list(pool.map(training_examples, batch, chunksize=8))
                x, y = zip(*(p for group in samples for p in group))
                np.savez(
                    out,
                    curriculum=VERSION,
                    counts=list(map(len, samples)),
                    x=np.stack(x),
                    y=np.asarray(y, np.float32),
                    seeds=[int(p.stem) for p in batch],
                )
                print(split, i, len(x), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("split", choices=[*RANGES, "patches"])
    parser.add_argument(
        "--extended",
        action="store_true",
        help="Render up to 26 post-impact frames into a separate evaluation root",
    )
    parser.add_argument("--workers", type=int, default=4)
    args = parser.parse_args()
    if args.extended and args.split not in ("development", "holdout"):
        parser.error("Extended windows are for evaluation only")
    if args.split == "patches":
        prepare(args.root, args.workers)
    else:
        (args.root / args.split).mkdir(exist_ok=True, parents=True)
        if args.split in ("development", "holdout") and any(
            (args.root / args.split).glob("*.npz")
        ):
            parser.error(
                "Use an empty evaluation directory to avoid mixing window lengths"
            )
        jobs = [
            (p, int(p.stem), args.split != "crop", None)
            for p in paths(args.root, args.split)
        ]
        render = partial(render_job, post_frames=26 if args.extended else 14)
        with ProcessPoolExecutor(args.workers) as pool:
            for i, _ in enumerate(pool.map(render, jobs, chunksize=5)):
                if (i + 1) % 100 == 0:
                    print(args.split, i + 1, flush=True)
