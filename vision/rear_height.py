"""Repeat the original rear-camera benchmark at 10 cm with a frozen detector."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import cv2
import numpy as np

from vision.dataset import read, sequence
from vision.detect import detect, load
from vision.scene import Camera, Renderer, Swing
from vision.track import associate, corrected, measure


def compare(folder, weights, correction, benchmark):
    net = load(weights)
    with np.load(correction, allow_pickle=False) as data:
        adjust = dict(data)
    renderer = Renderer()
    results = []
    for i, ref in enumerate(json.loads(benchmark.read_text())["clips"]):
        _, cam, _, info = read(folder / ref["clip"])
        low = Camera(cam.eye.copy(), cam.aim, cam.focal)
        low.eye[2] = 0.10
        swing = Swing(info["shot"], info["params"], info["miss"])
        inside = info["inside"]
        seq, _ = sequence(
            renderer,
            low,
            swing,
            inside,
            info["seed"],
            info["offset"],
            info["start"],
            12 if inside else 20,
            info["exposure"],
        )
        pixels = [cv2.imdecode(img, cv2.IMREAD_COLOR) for img in seq]
        out = detect(net, pixels)
        track, base = measure(low, out)
        pred = corrected(track, base, adjust)
        errors = (
            None
            if pred is None or ref["miss"]
            else np.abs(np.subtract(pred, ref["actual"])).tolist()
        )
        results.append(
            dict(
                id=i,
                indoor=inside,
                club=info["club"],
                miss=ref["miss"],
                height=cam.eye[2],
                ref_error=ref["error"],
                ref_read=ref["estimate"] is not None,
                low_read=pred is not None,
                low_error=errors,
                rest=associate(low, out)[0] is not None,
                n=len(track),
            )
        )
    return results


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for field in ["folder", "weights", "correction", "benchmark", "output"]:
        p.add_argument(field, type=Path)
    a = p.parse_args()
    rows = compare(a.folder, a.weights, a.correction, a.benchmark)
    a.output.write_text(json.dumps(rows, allow_nan=False, separators=(",", ":")) + "\n")
