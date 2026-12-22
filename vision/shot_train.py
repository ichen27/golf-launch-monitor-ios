"""Fine-tune the color detector on the shot matrix. Never read test crops."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import cv2
import numpy as np

from vision.color_train import examples
from vision.curriculum import VIDEO, verify_row
from vision.dataset import read
from vision.shot_matrix import training_plan as plan


def extract(path):
    decoded = read(path)
    x, y = examples(path, decoded=decoded)
    # Include true flight patches even when the filter missed their centers.
    # Labels feed training only. At inference the mask must find its own regions.
    frames, _, truth, info = decoded
    if int(path.stem) >= VIDEO["shots-train"]:
        verify_row(info, "shots-train", int(path.stem))
    rng = np.random.default_rng(info["seed"] + 332)
    extras = []
    for i, (u, v, d, seen, t) in enumerate(truth):
        if t > 0 and seen >= 0.72 and 16 <= u < 944 and 16 <= v < 524:
            extras.append(i)
    if not extras and "curriculum" in info:
        extras = list(np.flatnonzero(truth[:, 3] >= 0.72))
        if not extras:
            raise ValueError(f"No visible training target for {path.name}")
    if not extras:
        return x, y
    crops = []
    labels = []
    for i in rng.choice(extras, min(3, len(extras)), replace=False):
        u, v, d = truth[i, :3]
        a, b = np.round([u, v]) + rng.integers(-2, 3, 2) - 0.5
        crops.append(cv2.getRectSubPix(frames[i], (32, 32), (a, b)))
        labels.append([1, (u - a) / 4, (v - b) / 4, (d - 11) / 6])
    return np.concatenate([x.reshape(-1, 32, 32, 3), np.array(crops)]), np.concatenate(
        [y.reshape(-1, 4), np.array(labels, dtype=np.float32)]
    )


def collect(root, cache, workers, stream=False):
    cache.mkdir(exist_ok=False, parents=True)
    seeds = [seed for seed, *_ in plan("train")]
    paths = [root / "train" / f"{seed}.npz" for seed in seeds]
    with ProcessPoolExecutor(workers) as pool:
        for i in range(0, len(paths), 128):
            block = paths[i : i + 128]
            if stream:
                deadline = time.monotonic() + 120
                while not all(p.exists() for p in block):
                    if time.monotonic() >= deadline:
                        raise TimeoutError("Rendering stalled")
                    time.sleep(1)
                time.sleep(0.5)
            pairs = list(pool.map(extract, block, chunksize=4))
            positives = [int(y[:, 0].sum()) if y.size else 0 for _, y in pairs]
            x, y = (
                np.concatenate(data) for data in zip(*(p for p in pairs if p[0].size))
            )
            np.savez(
                cache / f"{i:05d}.npz",
                x=x,
                y=y,
                positive=positives,
                seeds=seeds[i : i + len(block)],
            )
            print(i + len(block), len(paths), len(x), min(positives), flush=True)


def train(cache, prior, output, device, epochs):
    from vision.scene_policy import deprecated

    deprecated("shot_train.train")


def _train_archived(cache, prior, output, device, epochs):
    import torch

    from vision.detect import load, optimize

    if output.exists() or epochs < 1:
        raise ValueError("Use a fresh checkpoint path and at least one epoch")
    torch.manual_seed(191)
    net = load(prior).train()
    if not net.color:
        raise ValueError("Expected a color checkpoint")
    chunks = []
    seeds = []
    positives = []
    for p in sorted(cache.glob("*.npz")):
        with np.load(p, allow_pickle=False) as d:
            seeds.extend(d["seeds"].tolist())
            positives.extend(d["positive"].tolist())
            chunks.append((d["x"], d["y"]))
    if seeds != [seed for seed, *_ in plan("train")]:
        raise ValueError("Incomplete or mixed-split training cache")
    if any(
        seed >= VIDEO["shots-train"] and n <= 0
        for seed, n in zip(seeds, positives, strict=True)
    ):
        raise ValueError("Missing bag training positives")
    x, y = (torch.from_numpy(np.concatenate(data)) for data in zip(*chunks))
    del chunks
    print(
        len(seeds), "clips", sum(n > 0 for n in positives), "with positives", flush=True
    )
    optimize(net, x, y, epochs, device, lr=0.00035)
    torch.save({"proposals": "rgb-v1", "weights": net.cpu().state_dict()}, output)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("prior", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--device", default="cpu")
    p.add_argument("--epochs", type=int, default=7)
    p.add_argument("--workers", type=int, default=4)
    p.add_argument(
        "--stream", action="store_true", help="Start extraction during rendering"
    )
    p.add_argument(
        "--reuse", action="store_true", help="Use an existing complete crop cache"
    )
    args = p.parse_args()
    cache = args.root / "crops"
    if not args.reuse:
        collect(args.root, cache, args.workers, args.stream)
    train(cache, args.prior, args.output, args.device, args.epochs)
