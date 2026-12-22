"""Paired comparison using the native proposal rules and the Python tracker."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from concurrent.futures import ProcessPoolExecutor
from functools import partial
from pathlib import Path

import cv2
import numpy as np
import torch

from vision.color_candidates import candidates
from vision.curriculum import full_panel
from vision.dataset import read
from vision.detect import detect, load
from vision.track import associate, measure


def initialize(weights, color):
    global net, propose
    torch.set_num_threads(1)
    cv2.setNumThreads(1)
    net = load(weights)
    propose = partial(candidates, color=color)


def predict(path):
    frames, cam, truth, info = read(path)
    detections = detect(net, frames, propose=propose)
    foam = info.get("foam", path.parent.name == "foam")
    if foam:
        # Do not fit a regulation drag model to a foam shot.
        _, track = associate(cam, detections, wide=True)
        estimate = None
    else:
        track, estimate = measure(cam, detections, wide=True)
    # Only the scoring step sees ground truth.
    hit = not info["miss"]
    visible = {
        i: (x, y)
        for i, (x, y, _, v, t) in enumerate(truth)
        if hit and t > 0 and v >= 0.72
    }
    centers = [
        np.hypot(x - visible[i][0], y - visible[i][1])
        for i, x, y, _ in track
        if i in visible
    ]
    correct = sum(float(e) <= 3 for e in centers)
    passed = bool(
        hit
        and estimate is not None
        and np.all(np.abs(np.subtract(estimate[:3], info["shot"][:3])) <= [3, 1.5, 1.5])
    )
    return dict(
        seed=info["seed"],
        group=("bag-foam" if foam else "bag-regulation")
        if "curriculum" in info
        else path.parent.name
        if "color" in info
        else "original",
        color=info.get("color", "white"),
        light=info.get("light", "original"),
        indoor=info["inside"],
        strike=hit,
        visible=len(visible),
        localized=correct,
        tracked=correct >= 5,
        read=estimate is not None,
        passed=passed,
    )


def summarize(rows):
    counts = {
        k: sum(r[k] for r in rows if r["strike"])
        for k in ["tracked", "visible", "localized", "read", "passed"]
    }
    return dict(
        strikes=sum(r["strike"] for r in rows),
        controls=sum(not r["strike"] for r in rows),
        false_reads=sum(not r["strike"] and r["read"] for r in rows),
        **counts,
    )


def report(rows):
    result = {}
    for group in sorted({r["group"] for r in rows}):
        selection = [r for r in rows if r["group"] == group]
        result[group] = {"all": summarize(selection)}
        for field in ["color", "light", "indoor"]:
            result[group][field] = {
                str(key): summarize([r for r in selection if r[field] == key])
                for key in sorted({r[field] for r in selection})
            }
    return result


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("weights", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--coverage", type=Path, required=True)
    p.add_argument("--legacy-mask", action="store_true")
    p.add_argument(
        "--original", type=Path, help="Original placement confirmation folder"
    )
    p.add_argument(
        "--splits",
        nargs="+",
        choices=["test", "foam", "confirm"],
        default=["test", "foam", "confirm"],
    )
    p.add_argument("--workers", type=int, default=4)
    args = p.parse_args()
    files = full_panel(args.coverage, "test")
    for split in args.splits:
        paths = sorted((args.root / split).glob("*.npz"))
        if not paths:
            p.error(f"Missing evaluation split {split}")
        files.extend(paths)
    if args.original:
        original = sorted(args.original.glob("*-90-45.npz"))
        if not original:
            p.error("Missing white-ball reference clips")
        files.extend(original)
    if not files:
        p.error("No evaluation clips")
    rows = []
    with ProcessPoolExecutor(
        args.workers,
        initializer=initialize,
        initargs=(args.weights, not args.legacy_mask),
    ) as pool:
        for n, row in enumerate(pool.map(predict, files, chunksize=4), 1):
            rows.append(row)
            if n % 100 == 0:
                print(n, len(files), flush=True)
    if len({r["seed"] for r in rows}) != len(rows):
        p.error("Repeated swing in evaluation")
    summary = report(rows)
    for key, value in summary.items():
        print(key, value["all"])
    args.output.write_text(
        json.dumps(dict(summary=summary, clips=rows), allow_nan=False) + "\n"
    )
