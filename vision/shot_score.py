"""Audit pixel tracks and end-to-end launch fits without labels at inference."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from collections import defaultdict
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import cv2
import numpy as np
import torch

from vision.curriculum import VIDEO, verify_row
from vision.dataset import read
from vision.detect import detect, load
from vision.shot_matrix import training_plan as plan
from vision.track import associate, measure


def initialize(weights):
    global net
    torch.set_num_threads(1)
    cv2.setNumThreads(1)
    net = load(weights)


def score(path):
    frames, cam, truth, s = read(path)
    if VIDEO["shots-test"] <= int(path.stem) < VIDEO["shots-test"] + 100000:
        verify_row(s, "shots-test", int(path.stem))
    found = detect(net, frames)
    if s["foam"]:
        _, track = associate(cam, found, wide=True)
        estimate = None
    else:
        track, estimate = measure(cam, found, wide=True)
    # Scoring only. Count moving centers, including missed first detections.
    motion = {
        i: (x, y)
        for i, (x, y, _, v, t) in enumerate(truth)
        if t > 0
        and v >= 0.72
        and np.hypot(x - truth[0, 0], y - truth[0, 1]) >= 7
        and not s["miss"]
    }
    localized = sum(
        1
        for i, x, y, _ in track
        if i in motion and np.hypot(x - motion[i][0], y - motion[i][1]) <= 3
    )
    passed = False
    outside = False
    if not s["miss"]:
        speed, loft, az = s["shot"][:3]
        outside = not (15 <= speed <= 205 and 0.1 <= loft <= 60 and abs(az) < 30)
        if estimate is not None:
            passed = bool(
                np.all(
                    np.abs(np.subtract(estimate[:3], s["shot"][:3])) <= [3, 1.5, 1.5]
                )
            )
    return dict(
        seed=s["seed"],
        club=s["club"],
        kind=s["kind"],
        foam=s["foam"],
        miss=s["miss"],
        outside=outside,
        visible=len(motion),
        localized=localized,
        tracked=localized >= 5,
        linked=len(track) >= 5,
        read=estimate is not None,
        passed=passed,
    )


def summarize(rows):
    strikes = [r for r in rows if not r["miss"]]
    reg = [r for r in strikes if not r["foam"]]
    return dict(
        strikes=len(strikes),
        tracked=sum(r["tracked"] for r in strikes),
        visible_five=sum(r["visible"] >= 5 for r in strikes),
        regulation=len(reg),
        read=sum(r["read"] for r in reg),
        passed=sum(r["passed"] for r in reg),
        outside=sum(r["outside"] for r in reg),
        controls=len(rows) - len(strikes),
        false_links=sum(r["linked"] and r["miss"] for r in rows),
    )


def groups(rows, key):
    buckets = defaultdict(list)
    for row in rows:
        buckets[row[key]].append(row)
    return {name: summarize(items) for name, items in sorted(buckets.items())}


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("weights", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--workers", type=int, default=4)
    a = p.parse_args()
    paths = [a.folder / f"{seed}.npz" for seed, *_ in plan("test")]
    rows = []
    with ProcessPoolExecutor(
        a.workers, initializer=initialize, initargs=(a.weights,)
    ) as pool:
        for i, r in enumerate(pool.map(score, paths, chunksize=4), 1):
            if r["seed"] != int(paths[i - 1].stem):
                raise ValueError("Unexpected trial identity")
            rows.append(r)
            if i % 100 == 0:
                print(i, len(paths), flush=True)
    report = dict(
        total=summarize(rows),
        clubs=groups(rows, "club"),
        shots=groups(rows, "kind"),
        trials=rows,
    )
    print(report["total"])
    a.output.write_text(json.dumps(report, allow_nan=False) + "\n")
