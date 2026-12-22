"""Stream training crops and compare candidate weights on separate full frames."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import cv2
import numpy as np

from vision.color_candidates import candidates
from vision.curriculum import (
    MIN_VIDEO,
    VERSION,
    check_cache,
    require_count,
    verify_clip,
    verify_row,
)
from vision.dataset import read
from vision.field_render import BASE, profile


def patches(path):
    cv2.setNumThreads(1)
    frames, _, truth, s = read(path)
    seed = s["seed"]
    verify_row(s, "field-train", int(path.stem))
    if not BASE["train"] <= seed < BASE["train"] + 100000 or path.stem != str(seed):
        raise ValueError("Unexpected training seed")
    rng = np.random.default_rng(seed + 2)
    # One flight patch where available. Include streaks that miss the proposal mask.
    valid = [
        i
        for i, (u, v, d, f, t) in enumerate(truth)
        if f > 0.7 and t > 0 and 19 <= u < 205 and 19 <= v < 125
    ]
    rows = []
    if not valid:
        valid = [
            i
            for i, (u, v, d, f, t) in enumerate(truth)
            if f > 0.7 and 19 <= u < 205 and 19 <= v < 125
        ]
    if not valid:
        raise ValueError(f"No visible training target for {path.name}")
    i = rng.choice(valid)
    x, y, d = truth[i, :3]
    center = np.floor([x, y]) + rng.integers(-2, 3, 2) + 0.5
    rows.append(
        (
            cv2.getRectSubPix(frames[i], (32, 32), tuple(center)),
            [1, (x - center[0]) / 4, (y - center[1]) / 4, (d - 11) / 6],
        )
    )
    for i in rng.permutation(len(frames))[:4]:
        x, y, d = truth[i, :3]
        # Avoid labeling the ends of long streaks as background.
        pts = [
            (a, b) for a, b in candidates(frames[i]) if np.hypot(x - a, y - b) > d + 36
        ]
        if pts:
            rows.append(
                (
                    cv2.getRectSubPix(frames[i], (32, 32), pts[rng.integers(len(pts))]),
                    [0, 0, 0, 0],
                )
            )
            break
    return rows


def collect(root, count, workers):
    require_count(count, images=True, misses=True)
    dest = root / "crops"
    dest.mkdir(exist_ok=True)
    with ProcessPoolExecutor(workers) as pool:
        for start in range(0, count, 500):
            seeds = range(
                BASE["train"] + start, BASE["train"] + min(start + 500, count)
            )
            cache = dest / f"{start}.npz"
            if cache.exists():
                with np.load(cache) as d:
                    check_cache(d)
                    if not np.array_equal(d["seeds"], list(seeds)):
                        raise ValueError("Inconsistent cache")
                continue
            files = [root / "train" / f"{i}.npz" for i in seeds]
            deadline = time.monotonic() + 180
            while not all(f.exists() for f in files):
                if time.monotonic() > deadline:
                    raise TimeoutError("Incomplete batch, resume after rendering")
                time.sleep(2)
            rows = list(pool.map(patches, files, chunksize=10))
            x, y = zip(*(r for pair in rows for r in pair))
            tmp = cache.with_suffix(".tmp.npz")
            np.savez(
                tmp,
                curriculum=VERSION,
                x=np.array(x),
                y=np.array(y, np.float32),
                seeds=list(seeds),
                counts=list(map(len, rows)),
            )
            tmp.replace(cache)
            if start % 5000 == 0:
                print(start, len(x), flush=True)


def train(root, count, prior, target, device):
    from vision.scene_policy import deprecated

    deprecated("field_train.train")


def _train_archived(root, count, prior, target, device):
    import torch

    from vision.detect import load, optimize

    require_count(count, images=True, misses=True)
    if target.exists():
        raise FileExistsError(target)
    chunks = []
    seeds = []
    for start in range(0, count, 500):
        with np.load(root / "crops" / f"{start}.npz") as d:
            check_cache(d)
            chunks.append((d["x"], d["y"]))
            seeds.extend(d["seeds"])
    if seeds != list(range(BASE["train"], BASE["train"] + count)):
        raise ValueError("Incomplete training cache")
    x, y = [torch.from_numpy(np.concatenate(parts)) for parts in zip(*chunks)]
    del chunks
    torch.manual_seed(236)
    net = load(prior).train()
    optimize(net, x, y, 3, device, lr=0.00024)
    torch.save(dict(proposals="rgb-v1", weights=net.cpu().state_dict()), target)


def evaluate(root, weights, count, workers):
    from vision.shot_score import initialize, score, summarize

    require_count(count, images=True, misses=True)
    files = [root / "test" / f"{BASE['test'] + i}.npz" for i in range(count)]
    for file in files:
        verify_clip(file, "field-test", full=True)
    with ProcessPoolExecutor(
        workers, initializer=initialize, initargs=(weights,)
    ) as pool:
        rows = list(pool.map(score, files, chunksize=6))
    for i, row in enumerate(rows):
        if row["seed"] != i + BASE["test"]:
            raise ValueError("Unexpected evaluation seed")
    return {
        "all": summarize(rows),
        **{
            key: summarize(
                [r for r in rows if (profile(r["seed"])[1] > 0.00135) == long]
            )
            for key, long in [("long", True), ("short", False)]
        },
    }


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("prior", type=Path)
    p.add_argument("report", type=Path)
    p.add_argument("--count", type=int, default=100000)
    p.add_argument("--test", type=int, default=MIN_VIDEO)
    p.add_argument("--workers", type=int, default=3)
    p.add_argument("--device", default="cpu")
    a = p.parse_args()
    if not 1 <= a.count <= 100000 or not 1 <= a.test <= 100000:
        p.error("Check split sizes")
    require_count(a.test, images=True, misses=True)
    target = a.root / f"field-{a.count}.pt"
    collect(a.root, a.count, a.workers)
    train(a.root, a.count, a.prior, target, a.device)
    report = dict(
        training_clips=a.count,
        synthetic=True,
        exposure_cut_ms=1.35,
        baseline=evaluate(a.root, a.prior, a.test, a.workers),
        candidate=evaluate(a.root, target, a.test, a.workers),
    )
    a.report.write_text(json.dumps(report, indent=2) + "\n")
