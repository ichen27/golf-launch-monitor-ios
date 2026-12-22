"""Evaluate the same held-out launches at each mount pose with one detector."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from collections import defaultdict
from concurrent.futures import ProcessPoolExecutor
from dataclasses import replace
from pathlib import Path

import cv2
import numpy as np
import torch

from vision.dataset import read
from vision.detect import detect, load
from vision.score import summarize
from vision.track import measure


def initialize(weights):
    global net
    cv2.setNumThreads(1)
    torch.set_num_threads(1)
    net = load(weights)


def predict(path):
    frames, cam, truth, info = read(path)
    candidates = detect(net, frames)
    track, estimate = measure(cam, candidates, wide=True)
    scaled = replace(cam, eye=cam.eye * 1.02, aim=cam.aim * 1.02)
    _, perturbed = measure(scaled, candidates, wide=True)
    # Only labels and scoring below this line.
    actual = info["shot"][:3] + [-info["start"] - info["offset"]]
    visible = {
        i: (x, y)
        for i, (x, y, d, v, t) in enumerate(truth)
        if v >= 0.72 and t > 0 and not info["miss"]
    }
    correct = sum(
        1
        for i, x, y, d in track
        if i in visible and np.linalg.norm(np.subtract([x, y], visible[i])) <= 3
    )
    return dict(
        clip=path.name,
        actual=actual,
        estimate=estimate,
        base=estimate,
        scaled=perturbed,
        error=None
        if estimate is None
        else np.abs(np.subtract(actual, estimate)).tolist(),
        visible=len(visible),
        correct=correct,
        tracks=track,
        **{k: info[k] for k in ("cm", "angle", "seed", "miss", "inside", "club")},
    )


def passed(row, key="estimate"):
    result = row[key]
    return (
        result is not None
        and not row["miss"]
        and bool(
            np.all(np.abs(np.subtract(row["actual"][:3], result[:3])) <= [3, 1.5, 1.5])
        )
    )


def aggregate(rows):
    groups = defaultdict(list)
    for r in rows:
        groups[r["cm"], r["angle"]].append(r)
    if not rows:
        raise ValueError("No clips")
    reference = sorted(
        (r["seed"], r["actual"], r["inside"], r["miss"])
        for r in rows
        if (r["cm"], r["angle"]) == min(groups)
    )
    if len(set(k[0] for k in reference)) != len(reference):
        raise ValueError("Duplicate swing")
    result = []
    for (cm, angle), group in sorted(groups.items()):
        if (
            sorted((r["seed"], r["actual"], r["inside"], r["miss"]) for r in group)
            != reference
        ):
            raise ValueError("Unmatched swings")
        entry = dict(cm=cm, angle=angle)
        for key, subset in (
            ("all", group),
            ("indoor", [r for r in group if r["inside"]]),
            ("outdoor", [r for r in group if not r["inside"]]),
        ):
            stats = summarize(subset)
            del stats["base_median_abs"]
            stats["scaled_pass"] = sum(passed(r, "scaled") for r in subset)
            entry[key] = stats
        result.append(entry)
    return result


def run(folder, weights, out, workers):
    paths = sorted(folder.glob("*.npz"))
    with ProcessPoolExecutor(
        workers, initializer=initialize, initargs=(weights,)
    ) as exe:
        rows = []
        for i, r in enumerate(exe.map(predict, paths, chunksize=4)):
            rows.append(r)
            if i % 100 == 0:
                print(i, len(paths), flush=True)
    stats = aggregate(rows)
    out.write_text(json.dumps(rows, allow_nan=False))
    out.with_suffix(".summary.json").write_text(
        json.dumps(stats, indent=2, allow_nan=False)
    )
    for item in sorted(stats, key=lambda r: -r["all"]["within_all"]):
        print(
            item["cm"],
            item["angle"],
            *[item[k]["within_all"] for k in ("all", "indoor", "outdoor")],
            item["all"]["read"],
            item["all"]["scaled_pass"],
        )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("weights", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--workers", type=int, default=5)
    a = p.parse_args()
    run(a.folder, a.weights, a.out, a.workers)
