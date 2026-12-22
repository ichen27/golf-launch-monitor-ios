"""Native-resolution measurement at a proposed center, with learned uncertainty."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import cv2
import numpy as np

from vision.curriculum import VERSION, check_cache, verify_row
from vision.dataset import read
from vision.trajectory_data import paths


def crop(frame, reference, point):
    u, v = point
    center = (float(np.floor(u) + 0.5), float(np.floor(v) + 0.5))
    rgb = cv2.getRectSubPix(frame, (32, 32), center)
    ref = cv2.getRectSubPix(reference, (32, 32), center)
    return np.concatenate([rgb, ref], axis=-1), center


def examples(path):
    cv2.setNumThreads(1)
    frames, _, truth, info = read(path)
    verify_row(info, path.parent.name, int(path.stem))
    if info["seed"] != int(path.stem) or info.get("private_plate") or info["empirical"]:
        raise ValueError("Source mismatch")
    rng = np.random.default_rng(info["seed"] + 70)
    samples = []
    for i, (u, v, d, f, t) in enumerate(truth):
        if f < 0.75 or (t < 0 and i > 1):
            continue
        point = np.array([u, v]) + rng.normal(size=2) * rng.choice(
            [0.25, 0.5, 1.0, 1.5]
        )
        x, (a, b) = crop(frames[i], frames[0], point)
        samples.append((x, [u - a, v - b, d - 12]))
    return samples


def prepare(root, workers):
    cache = root / "detail"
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
                samples = list(pool.map(examples, batch, chunksize=6))
                x, y = zip(*(row for rows in samples for row in rows))
                np.savez(
                    out,
                    curriculum=VERSION,
                    counts=list(map(len, samples)),
                    x=np.stack(x),
                    y=np.array(y, np.float32),
                    seeds=[int(f.stem) for f in batch],
                )
                print(out.name, len(x), flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--workers", type=int, default=3)
    a = p.parse_args()
    prepare(a.root, a.workers)
