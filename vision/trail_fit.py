"""Regularized club-specific estimates for the fixed Horizontal Close setup.

Only the training partition fits coefficients. Independent development clips
decide whether an additional motion signal improves a particular reading.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import numpy as np

OUTPUTS = ("speed", "path", "face", "side", "height", "loft", "rpm", "axis")
# First three values are the calibrated launch in m/s and degrees. The sensor
# and two silhouette fits follow. Cross terms and pre/post differences finish the vector.
LAUNCH = (0, 1, 2, 28, 29, 30)
RECENTER = (0, 1, 2, 8, 9, 10, 11, 12, 13, 18, 19, 20, 21, 22, 23, 28, 29, 30)
SHAPE = tuple(range(34))


def check(rows, split):
    seen = set()
    for row in rows:
        ref = row["ref"]
        if ref["split"] != split or ref["seed"] in seen:
            raise ValueError("Duplicate synthetic delivery or mixed partitions")
        seen.add(ref["seed"])
    if not rows:
        raise ValueError("Empty partition")
    return seen


def inputs(raw):
    x = np.asarray(raw, dtype=float)
    if len(x) not in (3, 28) or not np.isfinite(x).all():
        raise ValueError("Expected a launch or a two-sided motion record")
    v, e, a = x[:3]
    if v <= 0:
        raise ValueError("Expected a positive launch speed")
    # Compare speed loss, lateral shift and edge rotation across contact.
    z = np.r_[x, np.zeros(28 - len(x))]
    return np.r_[
        z, v * e, e * a, v * a, (z[9] - z[19]) / v, z[20] - z[10], z[24] - z[14]
    ]


def paired(rows, club, motion):
    x, y = [], []
    for row in rows:
        r, p = row["ref"], row["pred"]
        if (
            r["club"] != club
            or r["miss"]
            or "launch" not in p
            or (motion and "trail" not in p)
        ):
            continue
        x.append(inputs(p["trail"] if motion else p["launch"]))
        y.append([r[k] for k in OUTPUTS[:6]] + r["shot"][3:])
    if len(y) < 8:
        raise ValueError(f"Insufficient {club} data")
    return np.array(x), np.array(y)


def fit(x, y, columns, penalty, vector=False):
    # Fit signed spin components per m/s so small backspin at large axis
    # tilt need not be represented by a line through a nonlinear angle.
    if vector:
        mag = y[:, 6] / x[:, 0]
        angle = np.deg2rad(y[:, 7])
        y = np.c_[y[:, :6], mag * np.cos(angle), mag * np.sin(angle)]
    x = x[:, columns]
    center = np.median(x, axis=0)
    scale = np.maximum(1e-6, np.subtract(*np.percentile(x, [75, 25], axis=0)))
    u = np.clip((x - center) / scale, -2.5, 2.5)
    design = u - u.mean(0)
    w = np.linalg.solve(
        design.T @ design + np.eye(len(columns)) * penalty, design.T @ (y - y.mean(0))
    )
    return dict(
        columns=columns,
        vector=vector,
        center=center.tolist(),
        scale=scale.tolist(),
        weights=w.T.tolist(),
        bias=(y.mean(0) - u.mean(0) @ w).tolist(),
    )


def predict(model, x):
    u = (x[..., model["columns"]] - model["center"]) / model["scale"]
    y = np.clip(u, -2.5, 2.5) @ np.asarray(model["weights"]).T + model["bias"]
    if model.get("vector"):
        back, side = y[..., 6].copy(), y[..., 7].copy()
        y[..., 6] = x[..., 0] * np.hypot(back, side)
        y[..., 7] = np.rad2deg(np.arctan2(side, back))
    return y


def family(train, dev, club):
    xa, ya = paired(train, club, False)
    x, y = paired(train, club, True)
    u, v = paired(dev, club, True)
    if len(x) < 40 or len(u) < 15:
        raise ValueError("Insufficient matched swings")

    # A separately fitted launch-only benchmark. Do not give it reference
    # delivery, true club speed, or a synthetic impact time at inference.
    # Allow the control the same spin targets and regularization search.
    def choices(features, labels, groups):
        return [
            fit(features, labels, cols, p, vector)
            for cols in groups
            for p in (0.1, 1.0, 8.0, 32.0)
            for vector in (False, True)
        ]

    def loss(model):
        errors = np.abs(predict(model, u) - v)
        errors[:, 7] = np.abs((errors[:, 7] + 180) % 360 - 180)
        return errors.mean(0)

    scale = np.maximum(np.std(v, axis=0), 1e-6)
    base = min(choices(xa, ya, [LAUNCH]), key=lambda m: np.mean(loss(m) / scale))
    baseline = loss(base)
    baseline[3:5] = np.minimum(baseline[3:5], np.abs(v[:, 3:5]).mean(0))
    candidates = choices(x, y, [RECENTER, SHAPE])
    # Choose one fit for all outputs. Charge each fit the same number of
    # observations and normalize errors to the corresponding control.
    losses = np.array([loss(m) for m in candidates])
    best = int(np.argmin(np.mean(losses / np.maximum(baseline, 1e-6), 1)))
    # Do not report location inferred solely from launch or club averages.
    use = losses[best] < 0.95 * baseline
    print(
        club,
        len(x),
        len(u),
        "control",
        baseline.round(2),
        "motion",
        losses[best].round(2),
        "use",
        use,
    )
    ratios = [
        r["ref"]["shot"][0] * 0.44704 / r["pred"]["launch"][0]
        for r in train
        if r["ref"]["club"] == club and not r["ref"]["miss"] and "launch" in r["pred"]
    ]
    scale = float(np.clip(np.median(ratios), 0.94, 1.06))
    return dict(
        simple=base, motion=candidates[best], use=use.tolist(), speedScale=scale
    )


def train_model(train, dev):
    from vision.scene_policy import deprecated

    deprecated("trail_fit.train_model")


def _train_model_archived(train, dev):
    if check(train, "train") & check(dev, "dev"):
        raise ValueError("Shared seeds between training and validation")
    return dict(
        version=2, driver=family(train, dev, "Driver"), iron=family(train, dev, "7i")
    )


def load(path):
    with path.open() as f:
        return [json.loads(line) for line in f]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("train", type=Path)
    parser.add_argument("dev", type=Path)
    parser.add_argument("export", type=Path)
    args = parser.parse_args()
    model = train_model(load(args.train), load(args.dev))
    with args.export.open("x") as f:
        json.dump(model, f, allow_nan=False)


if __name__ == "__main__":
    main()
