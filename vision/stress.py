"""Sensitivity checks on the same RGB clips, independent of the shortlist."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from concurrent.futures import ProcessPoolExecutor
from dataclasses import replace
from pathlib import Path

import cv2
import torch

from vision.compare import passed
from vision.dataset import read
from vision.detect import detect, load
from vision.track import measure


def initialize(weights):
    global net
    cv2.setNumThreads(1)
    torch.set_num_threads(1)
    net = load(weights)


def evaluate(path):
    frames, cam, _, info = read(path)
    detections = detect(net, frames)
    dark = detect(net, [cv2.convertScaleAbs(f, alpha=0.80) for f in frames])
    tests = {
        "reference": (cam, detections),
        "minus_2_percent": (
            replace(cam, eye=cam.eye * 0.98, aim=cam.aim * 0.98),
            detections,
        ),
        "no_row_correction": (replace(cam, readout=0.0), detections),
        "dimmer_rgb": (cam, dark),
    }
    result = {k: measure(c, d, wide=True)[1] for k, (c, d) in tests.items()}
    result.update(
        {k: info[k] for k in ("cm", "angle", "miss")}, actual=info["shot"][:3]
    )
    return result


def run(folder, weights, output):
    with ProcessPoolExecutor(5, initializer=initialize, initargs=(weights,)) as exe:
        rows = list(exe.map(evaluate, sorted(folder.glob("*.npz")), chunksize=4))
    if not rows:
        raise ValueError("No clips")
    out = []
    for h, a in sorted(set((r["cm"], r["angle"]) for r in rows)):
        group = [r for r in rows if (r["cm"], r["angle"]) == (h, a)]
        summary = dict(cm=h, angle=a, hits=sum(not r["miss"] for r in group))
        for key in ("reference", "minus_2_percent", "no_row_correction", "dimmer_rgb"):
            summary[key] = sum(passed(r, key) for r in group)
        out.append(summary)
        print(summary, flush=True)
    output.write_text(json.dumps(out, indent=2))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("weights", type=Path)
    p.add_argument("out", type=Path)
    a = p.parse_args()
    run(a.folder, a.weights, a.out)
