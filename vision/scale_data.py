"""Frozen BallNet candidates and five-frame crops for the scaling study."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import cv2
import numpy as np
import torch

from vision.curriculum import VERSION, verify_row
from vision.dataset import read
from vision.detect import detect, load, patch
from vision.field_render import BASE

DETECTOR_SHA256 = "a78921cdc6b1117add05167b349249f4c475750e91a0bbe441bb29a2647efcef"

SPLITS = {
    "train": ("train", 0, 12064),
    "dev": ("train", 12064, 13920),
    "regression": ("test", 0, 928),
    "fresh": ("test", 928, 1856),
}


def init(weights):
    global detector
    cv2.setNumThreads(1)
    torch.set_num_threads(1)
    detector = load(weights)
    if not detector.color:
        raise ValueError("Use the published RGB shot detector")


def window(frames, index, center):
    # Keep the same spatial location across time. Edge frames are repeated.
    return np.stack(
        [
            patch(frames[min(max(i, 0), len(frames) - 1)], center)
            for i in range(index - 2, index + 3)
        ]
    )


def extract(job):
    path, training = job
    frames, _, truth, info = read(path)
    seed = int(path.stem)
    verify_row(info, "field-" + path.parent.name, seed)
    if info["seed"] != seed or info["empirical"] or info.get("private_plate"):
        raise ValueError("Unexpected source clip")
    found = detect(detector, frames)
    rows = [(i, *item) for i, frame in enumerate(found) for item in frame]
    if training:
        # Supervise only matched, visible balls. Never invent a proposal.
        rest, flying = [], []
        for i, x, y, d, prob in rows:
            u, v, size, visible, t = truth[i]
            if visible >= 0.72 and np.hypot(u - x, v - y) <= 4 and abs(size - d) <= 6:
                (flying if t > 0 and not info["miss"] else rest).append(
                    (i, x, y, d, prob, u - x, v - y, size - d)
                )
        rng = np.random.default_rng(seed)
        rng.shuffle(rest)
        rng.shuffle(flying)
        rows = rest[:1] + flying[:4]
    images = [window(frames, int(r[0]), r[1:3]) for r in rows]
    if training:
        return images, rows, None
    # Reference launch stays in a separate manifest, consumed by scoring only.
    if info["crop"] != [0, 0, 960, 540]:
        raise ValueError("Expected full-frame evaluation")
    meta = {k: info[k] for k in ("seed", "camera", "exposure", "shot", "miss", "foam")}
    meta.update(frames=len(frames), count=len(rows))
    return images, rows, meta


def prepare(root, weights, out, split, workers):
    if hashlib.sha256(weights.read_bytes()).hexdigest() != DETECTOR_SHA256:
        raise ValueError("Expected BallNet shots.pt from the v0.1.0 release")
    source, start, stop = SPLITS[split]
    training = source == "train"
    folder = out / split
    folder.mkdir(parents=True, exist_ok=True)
    begin = time.monotonic()
    block = 200 if training else 40
    with ProcessPoolExecutor(workers, initializer=init, initargs=(weights,)) as pool:
        for first in range(start, stop, block):
            path = folder / f"{first:05d}.npz"
            if path.exists():
                continue
            seeds = np.arange(first, min(stop, first + block)) + BASE[source]
            jobs = [(root / source / f"{seed}.npz", training) for seed in seeds]
            batch = list(pool.map(extract, jobs, chunksize=5))
            x = np.stack([im for images, _, _ in batch for im in images])
            rows = np.array(
                [r for _, items, _ in batch for r in items], dtype=np.float64
            )
            counts = np.array([len(items) for _, items, _ in batch])
            meta = json.dumps([m for _, _, m in batch] if not training else [])
            tmp = path.with_suffix(".tmp.npz")
            np.savez(
                tmp,
                curriculum=VERSION,
                x=x,
                rows=rows,
                counts=counts,
                seeds=seeds,
                meta=meta,
            )
            tmp.replace(path)
            print(split, first, len(x), round(time.monotonic() - begin, 1), flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("weights", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("splits", nargs="+", choices=SPLITS)
    p.add_argument("--workers", type=int, default=4)
    args = p.parse_args()
    for name in args.splits:
        prepare(args.root, args.weights, args.out, name, args.workers)
