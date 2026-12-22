"""Fit a bounded second pass to frozen native portrait estimates on synthetic bursts."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import struct
from pathlib import Path

import numpy as np
from sklearn.ensemble import HistGradientBoostingRegressor

from vision.dual_data import METRICS
from vision.dual_model import apply
from vision.portrait_boost import pack
from vision.portrait_export import _forest

# Units of the 12 native estimates. Limit extrapolation on atypical contacts.
LIMITS = np.array([12, 5, 3, 12, 7, 6, 5, 5, 8, 8, 1800, 15], dtype=float)
WIDTH = 128
MAGIC = b"DTPR0001"


def dataset(predictions, answers):
    features, labels, families, ids = [], [], set(), set()
    with predictions.open() as stream:
        for line in stream:
            row = json.loads(line)
            key = row["id"]
            if key in ids or Path(key).name != key:
                raise ValueError("Invalid or duplicate prediction")
            ids.add(key)
            ans = json.loads((answers / (key + ".json")).read_text())
            families.add(ans["family"])
            if ans["miss"] or row["values"] is None:
                continue
            if len(row["station"]) != WIDTH or row["values"] != row["station"][:12]:
                raise ValueError("Expected frozen base estimates and station features")
            features.append(row["station"])
            labels.append(ans["values"][:12])
    if ids != {f.stem for f in answers.glob("*.json")}:
        raise ValueError("Incomplete predictions")
    x, y = np.asarray(features), np.asarray(labels)
    if (
        len(x) < 20
        or y.shape != (len(x), 12)
        or not np.isfinite(x).all()
        or not np.isfinite(y).all()
    ):
        raise ValueError("Insufficient or invalid examples")
    return x, y, families


def residual(x, y):
    delta = y - x[:, :12]
    delta[:, 11] = (delta[:, 11] + 180) % 360 - 180
    return delta


def choose(errors, correction):
    """Shrink on development. Retain the baseline on a tie or negligible gain."""
    baseline = np.abs(errors)
    weight = 0.0
    best = baseline.mean()
    for w in (0.25, 0.5, 0.75, 1.0):
        new = np.abs(errors - w * correction)
        if new.mean() < best and np.percentile(new, 90) <= 1.03 * np.percentile(
            baseline, 90
        ):
            weight, best = w, new.mean()
    return weight if best < 0.99 * baseline.mean() else 0.0


def fit(train, dev, destination):
    from vision.scene_policy import deprecated

    deprecated("portrait_residual.fit")


def _fit_archived(train, dev, destination):
    x, y, families = train
    a, b, other = dev
    if families & other:
        raise ValueError("Development overlaps training")
    # The last 80 values describe the silhouette. Never condition a launch
    # correction on a club estimate, or a delivery correction on a rejected blob.
    x = x.copy()
    a = a.copy()
    for v in (x, a):
        v[v[:, 39] > 0, 48:] = 0
    study = {}
    target = residual(x, y)
    errors = residual(a, b)
    body = bytearray()
    for i, limit in enumerate(LIMITS):
        # Columns 12:25 come from the projection. Skip club metadata as well
        # as the delivery outputs when estimating ball launch.
        use = np.r_[12:25, 28:39, 40:48] if i < 3 else np.arange(WIDTH)
        reg = HistGradientBoostingRegressor(
            max_iter=80,
            max_depth=5,
            max_leaf_nodes=17,
            min_samples_leaf=20,
            learning_rate=0.075,
            l2_regularization=3,
            early_stopping=False,
            random_state=731 + i,
        )
        reg.fit(x[:, use].astype("f"), np.clip(target[:, i], -limit, limit))
        nodes, roots = pack([reg])
        branches = nodes[:, 0] >= 0
        nodes[branches, 0] = use[nodes[branches, 0].astype(int)]
        expected = reg.predict(a[:, use].astype("f"))
        raw = apply((nodes, roots), a)[:, 0]
        np.testing.assert_allclose(raw, expected, rtol=0, atol=1e-7)
        corr = np.clip(raw, -limit, limit)
        weight = choose(errors[:, i], corr)
        # Clamp in Swift after scaling the leaf values.
        nodes[:, 4] *= weight
        body.extend(_forest(nodes, roots, WIDTH, False))
        study[METRICS[i]] = dict(
            weight=weight,
            base=float(np.mean(abs(errors[:, i]))),
            updated=float(np.mean(abs(errors[:, i] - weight * corr))),
        )
    bounds = [study[k]["weight"] * v for k, v in zip(METRICS, LIMITS)]
    payload = struct.pack("<8s12d", MAGIC, *bounds) + body
    destination.mkdir(parents=True)
    (destination / "PortraitResidual.bin").write_bytes(payload)
    info = dict(
        training=len(x),
        development=len(a),
        validation=study,
        sha256=hashlib.sha256(payload).hexdigest(),
    )
    (destination / "fit.json").write_text(json.dumps(info, indent=2))
    return info


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("render", type=Path)
    parser.add_argument("train", type=Path)
    parser.add_argument("dev", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    print(
        json.dumps(
            fit(
                dataset(args.train, args.render / "train" / "answers"),
                dataset(args.dev, args.render / "dev" / "answers"),
                args.output,
            ),
            indent=2,
        )
    )
