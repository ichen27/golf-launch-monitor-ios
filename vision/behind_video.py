"""Fit one Behind video head from a preflighted, training-only JSONL file.

Check the source inventories together with vision.measurement_splits first.
Only dated camera sessions are accepted. Unverified rendered rows are deprecated.
"""

import argparse
import json
import math
from datetime import date
from pathlib import Path

import numpy as np

WIDTH = 8
MIN_SCALE = 0.05
L2 = 3.0


def _vector(values):
    if (
        not isinstance(values, (list, tuple, np.ndarray))
        or len(values) != WIDTH
        or any(
            isinstance(v, bool)
            or not isinstance(v, (int, float, np.integer, np.floating))
            or not math.isfinite(v)
            for v in values
        )
    ):
        raise ValueError("Expected eight finite numbers")
    return np.asarray(values, dtype=float)


def _unique_object(pairs):
    obj = dict(pairs)
    if len(pairs) != len(obj):
        raise ValueError("Duplicate JSON field")
    return obj


def _training_rows(source):
    features, labels, seen = [], [], set()
    day = None
    for line_number, line in enumerate(source, 1):
        try:
            row = json.loads(line, object_pairs_hook=_unique_object)
            if not isinstance(row, dict) or row.keys() != {
                "id",
                "day",
                "features",
                "strike",
            }:
                raise ValueError("Expected id, day, features and strike")
            key = row["id"]
            if not isinstance(key, str) or not key.strip() or key in seen:
                raise ValueError("Expected a unique nonempty string id")
            seen.add(key)
            stamp = row["day"]
            if stamp == "rendered":
                from vision.scene_policy import deprecated

                deprecated("unverified Behind renders")
            if (
                not isinstance(stamp, str)
                or date.fromisoformat(stamp).isoformat() != stamp
            ):
                raise ValueError("Expected a YYYY-MM-DD day")
            if day is not None and day != stamp:
                raise ValueError("Mixed training days")
            day = stamp
            if not isinstance(row["strike"], bool):
                raise ValueError("Expected a boolean strike label")
            if row["features"] is not None:
                features.append(_vector(row["features"]))
                labels.append(row["strike"])
        except (ValueError, OverflowError) as exc:
            raise ValueError(f"Invalid training row {line_number}: {exc}") from exc
    if len(set(labels)) != 2:
        raise ValueError("Both strike and non-strike examples need usable features")
    return (
        np.asarray(features),
        np.asarray(labels, dtype=float),
        len(seen) - len(labels),
    )


def _sigmoid(logit):
    return np.exp(-np.logaddexp(0.0, -logit))


def _normalize(x, mean, scale):
    return np.clip((x - mean) / scale, -3.0, 3.0)


def fit(source):
    """Minimize summed log loss plus L2/2 times squared weights, excluding bias."""
    x, y, unavailable = _training_rows(source)
    mean = x.mean(axis=0)
    scale = np.maximum(x.std(axis=0), MIN_SCALE)
    design = np.column_stack((_normalize(x, mean, scale), np.ones(len(y))))
    penalty = np.diag([L2] * WIDTH + [0.0])
    params = np.zeros(WIDTH + 1)
    # Newton steps on nine coefficients. Clipped features and the fixed ridge
    # keep this system well-conditioned even for repeated or constant inputs.
    for _ in range(100):
        probability = _sigmoid(design @ params)
        gradient = design.T @ (probability - y) + penalty @ params
        variance = probability * (1.0 - probability)
        hessian = (design.T * variance) @ design + penalty
        step = np.linalg.solve(hessian, gradient)
        params -= step
        if np.max(np.abs(step)) < 1e-10:
            break
    else:
        raise ValueError("Behind video fit did not converge")
    model = {
        "version": 1,
        "mean": mean.tolist(),
        "scale": scale.tolist(),
        "weights": params[:-1].tolist(),
        "bias": float(params[-1]),
    }
    return model, {
        "fitted": len(y),
        "unavailable": unavailable,
        "total": len(y) + unavailable,
    }


def predict(model, features):
    """Return the raw sigmoid score, without any acceptance threshold."""
    mean = _vector(model["mean"])
    scale = _vector(model["scale"])
    weights = _vector(model["weights"])
    bias = model["bias"]
    if model["version"] != 1 or np.any(scale < MIN_SCALE) or not math.isfinite(bias):
        raise ValueError("Invalid Behind video model")
    z = _normalize(_vector(features), mean, scale)
    return float(_sigmoid(z @ weights + bias))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("training", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        with args.training.open(encoding="utf-8") as source:
            model, counts = fit(source)
        payload = json.dumps(model, allow_nan=False) + "\n"
        with args.output.open("x", encoding="utf-8") as stream:
            stream.write(payload)
    except (OSError, ValueError, np.linalg.LinAlgError) as exc:
        parser.error(str(exc))
    print(json.dumps(counts))


if __name__ == "__main__":
    main()
