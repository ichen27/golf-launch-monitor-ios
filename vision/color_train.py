"""Fine-tune BallNet on synthetic color scenes, retaining legacy white examples."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import cv2
import numpy as np

from vision.color_candidates import candidates
from vision.dataset import read


def examples(path, *, decoded=None):
    cv2.setNumThreads(1)
    frames, _, truth, info = read(path) if decoded is None else decoded
    rng = np.random.default_rng(info["seed"])
    crops, targets = [], []
    for i in range(int(rng.integers(2)), len(frames), 2):
        frame = frames[i]
        x, y, d, visible, _ = truth[i]
        points = candidates(frame)
        rng.shuffle(points)
        negatives = 0
        for a, b in points:
            distance = np.hypot(x - a, y - b)
            if distance < 6 and visible > 0.72:
                for dx, dy in [(0, 0), rng.integers(-2, 3, 2)]:
                    center = (a + dx, b + dy)
                    crops.append(cv2.getRectSubPix(frame, (32, 32), center))
                    targets.append(
                        [1, (x - center[0]) / 4, (y - center[1]) / 4, (d - 11) / 6]
                    )
            elif distance > d / 2 + 5 and negatives < 3:
                crops.append(cv2.getRectSubPix(frame, (32, 32), (a, b)))
                targets.append([0, 0, 0, 0])
                negatives += 1
    return np.asarray(crops, dtype=np.uint8), np.asarray(targets, dtype=np.float32)


def prepare(folder, workers, practice=None):
    files = sorted(folder.glob("*.npz"))
    if practice:
        extra = sorted(practice.glob("*.npz"))
        if not extra or not files:
            raise ValueError("Both ball types are required")
        # Retain an even subset of the six colors during foam adaptation.
        files = files[::5] + extra
    if not files:
        raise ValueError("Empty training folder")
    rows = []
    with ProcessPoolExecutor(workers) as pool:
        for n, row in enumerate(pool.map(examples, files, chunksize=4), 1):
            if row[0].size:
                rows.append(row)
            if n % 200 == 0:
                print("Rendered clips sampled", n, flush=True)
    if not rows:
        raise ValueError("No candidate crops")
    return [np.concatenate(items) for items in zip(*rows)]


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument(
        "--coverage", type=Path, required=True, help="Full-frame field panel root"
    )
    p.add_argument("white", type=Path, help="Original placement training clips")
    p.add_argument("original", type=Path, help="Original placement checkpoint")
    p.add_argument("output", type=Path)
    p.add_argument(
        "--practice",
        type=Path,
        help="Add smooth and marked foam training clips for a second pass",
    )
    p.add_argument("--workers", type=int, default=4)
    p.add_argument("--epochs", type=int, default=14)
    p.add_argument("--device", default="cpu")
    args = p.parse_args()
    if args.output.exists() or args.epochs < 1:
        p.error("Use a new output path and a positive epoch count")
    import torch

    from vision.detect import load, optimize
    from vision.detect import prepare as white_examples

    cv2.setNumThreads(1)
    torch.manual_seed(19)
    net = load(args.original).train()
    if bool(args.practice) != net.color:
        p.error("Start from placement weights, then use --practice with color weights")
    x0, y0 = white_examples(args.white, args.coverage)
    print("Original crops", len(x0), flush=True)
    x, y = prepare(args.folder, args.workers, args.practice)
    print("New crops", len(x), "positive", int(y[:, 0].sum()), flush=True)
    optimize(
        net,
        torch.cat([x0, torch.from_numpy(x)]),
        torch.cat([y0, torch.from_numpy(y)]),
        args.epochs,
        args.device,
        lr=0.00065 if args.practice else 0.0012,
    )
    torch.save({"proposals": "rgb-v1", "weights": net.cpu().state_dict()}, args.output)
