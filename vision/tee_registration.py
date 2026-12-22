"""Offline paired strike registration experiment on 192 px RGB sensor zones.

Only the images enter the feature extractor. Firmly separate the model fit
from camera generation, split assignment, club names and answer keys.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
from pathlib import Path

import numpy as np


def _box(integral, x, y, r):
    return (
        integral[y + r + 1, x + r + 1]
        - integral[y - r, x + r + 1]
        - integral[y + r + 1, x - r]
        + integral[y - r, x - r]
    ) / ((2 * r + 1) ** 2)


def locate(image):
    """Find compact light, orange or yellow objects in a fixed address zone."""
    rgb = image.astype("f") / 255
    red, green, blue = rgb.transpose(2, 0, 1)
    value = 0.78 * red + 0.22 * blue - 0.48 * np.maximum(0, green - red)
    integ = np.pad(value.cumsum(0).cumsum(1), ((1, 0), (1, 0)))
    ys, xs = np.ogrid[43:150, 43:150]
    best = None
    for radius in (4, 6, 8):
        mean = _box(integ, xs, ys, radius)
        outer = _box(integ, xs, ys, radius + 5)
        contrast = (mean - outer) / (1 - ((2 * radius + 1) / (2 * radius + 11)) ** 2)
        score = contrast + 0.12 * mean
        y, x = np.unravel_index(score.argmax(), score.shape)
        entry = (float(score[y, x]), int(x) + 43, int(y) + 43, radius)
        if best is None or entry[0] > best[0]:
            best = entry
    return best


def extract(pixels):
    if pixels.shape != (7, 192, 192, 3) or pixels.dtype != np.uint8:
        raise ValueError("Expected seven 192 x 192 RGB frames")
    score, x, y, r = locate(pixels[0])
    roi = pixels[:, y - 15 : y + 16, x - 15 : x + 16].astype("f") / 255
    grid = np.arange(-15, 16)
    d = grid[:, None] ** 2 + grid[None, :] ** 2
    inside = d <= (0.87 * r) ** 2
    outside = (d > (r + 3) ** 2) & (d <= (r + 7) ** 2)
    # Local color change, persistence of the original object, and contrast
    # relative to surrounding turf. Preserve their order across the burst.
    center = roi[:, inside, :].mean(1)
    ring = roi[:, outside, :].mean(1)
    delta = np.abs(roi[1:] - roi[0]).mean(-1)
    dif = delta[:, inside].mean(1)
    env = delta[:, outside].mean(1)
    color = np.linalg.norm(center - ring, axis=1)
    relative = color[1:] / (color[0] + 0.05)
    changed = (delta[:, inside] > 0.10).mean(1)
    persistence = np.abs(center - center[0]).max(-1)
    values = np.r_[
        dif,
        env,
        dif - env,
        relative,
        changed,
        persistence[1:],
        dif[-3:].min(),
        dif[-3:].mean(),
        changed[-3:].min(),
        persistence[-3:].min(),
        relative[-3:].max(),
    ]
    return values, np.array([x, y, r, score])


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def features(source, destination):
    """Compute fixed pixel measurements, without receiving a trained model."""
    with np.load(source, allow_pickle=False) as data:
        pixels = data["pixels"]
        ids = data["ids"]
    if pixels.shape != (22, 2, 7, 3, 192, 192, 3) or len(set(ids)) != 22:
        raise ValueError("Incomplete capture")
    xs, loc, hashes = [], [], []
    for pair in pixels:
        for sequence in pair:
            for view in sequence.transpose(1, 0, 2, 3, 4):
                vector, point = extract(view)
                xs.append(vector)
                loc.append(point)
                hashes.append(hashlib.sha256(view.tobytes()).hexdigest())
    tmp = destination.with_suffix(".pending")
    with tmp.open("xb") as f:
        np.savez(
            f,
            ids=ids,
            values=np.array(xs).reshape(22, 2, 3, -1),
            candidates=np.array(loc).reshape(22, 2, 3, 4),
            asset_hashes=np.array(hashes).reshape(22, 2, 3),
            source=digest(source),
        )
    tmp.rename(destination)


def fit(pairs):
    """Regularized logistic fit. The two training variants are strike and miss."""
    if pairs.ndim != 4 or pairs.shape[1:3] != (2, 3) or not np.isfinite(pairs).all():
        raise ValueError("Expected paired training shots covering three views")
    x = pairs.reshape(-1, pairs.shape[-1])
    y = np.tile([1.0, 1.0, 1.0, 0.0, 0.0, 0.0], len(pairs))
    mean = x.mean(0)
    scale = np.maximum(x.std(0), 0.02)
    z = np.column_stack((np.ones(len(x)), (x - mean) / scale))
    w = np.zeros(z.shape[1])
    reg = np.eye(len(w)) * 4
    reg[0, 0] = 0
    for _ in range(35):
        p = 1 / (1 + np.exp(-np.clip(z @ w, -30, 30)))
        residual = z.T @ (p - y) + reg @ w
        h = (z.T * (p * (1 - p))) @ z + reg
        step = np.linalg.solve(h, residual)
        w -= step
        if np.linalg.norm(step) < 1e-7:
            break
    return dict(mean=mean, scale=scale, weights=w)


def predict(model, values):
    """Independent rows. No access to trial order, club, tee or companion."""
    z = (values - model["mean"]) / model["scale"]
    if not np.isfinite(z).all():
        raise ValueError("Invalid input measurement")
    return z @ model["weights"][1:] + model["weights"][0] >= 0


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    features(args.input, args.output)
