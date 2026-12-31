"""Learn a regularized correction on pixel-derived launch tracks."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from pathlib import Path

import numpy as np
from sklearn.linear_model import Ridge

from vision.curriculum import with_panel
from vision.dataset import read
from vision.detect import detect, load
from vision.track import descriptors, measure


def calibrate(folder, weights, output, *, coverage):
    net = load(weights)
    features = []
    errors = []
    for path in with_panel(folder, coverage, "train"):
        frames, cam, _, info = read(path)
        if info["miss"]:
            continue
        track, estimate = measure(cam, detect(net, frames))
        if estimate is None:
            continue
        features.append(descriptors(track, estimate))
        errors.append(np.subtract(info["shot"][:3], estimate[:3]))
    if len(features) < 12:
        raise ValueError("Too few measured shots to calibrate")
    center = np.mean(features, axis=0)
    scale = np.std(features, axis=0).clip(min=1e-6)
    fit = Ridge(alpha=8.0).fit((features - center) / scale, errors)
    np.savez(
        output, center=center, scale=scale, weights=fit.coef_, intercept=fit.intercept_
    )
    print(len(features), "training tracks")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("train", type=Path)
    p.add_argument(
        "--coverage", type=Path, required=True, help="Full-frame field panel root"
    )
    p.add_argument("weights", type=Path)
    p.add_argument("output", type=Path)
    a = p.parse_args()
    calibrate(a.train, a.weights, a.output, coverage=a.coverage)
