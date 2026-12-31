"""Deprecated archive. Score pre-contact localization after native inference on held-out clips."""

import argparse
import csv
import json
from collections import defaultdict
from pathlib import Path

import numpy as np


def rows(path):
    out = {}
    with path.open() as src:
        for line in src:
            r = json.loads(line)
            if r["id"] in out:
                raise ValueError("Duplicate prediction")
            out[r["id"]] = r
    return out


def distances(trace, truth):
    if trace is None:
        return np.full(5, np.inf)
    points = np.array([[p["x"], p["y"]] for p in trace["points"]])
    if points.shape != (5, 2) or not np.isfinite(points).all():
        raise ValueError("Expected five finite positions")
    return np.linalg.norm(points - truth, axis=1)


def summarize(cases):
    """A good track needs all five centers within six working pixels."""
    if not cases:
        raise ValueError("No evaluation cases")
    out = dict(attempts=len(cases))
    cases = [(dict(r, combined=r["learned"] or r["legacy"]), t) for r, t in cases]
    both = []
    for method in ("legacy", "learned", "combined"):
        err = np.stack([distances(r[method], t) for r, t in cases])
        returned = np.array([r[method] is not None for r, _ in cases])
        finite = err[np.isfinite(err)]
        good = (err < 6).all(axis=1)
        out[method] = dict(
            reads=int(returned.sum()),
            good=int(good.sum()),
            within6=int((err < 6).sum()),
            total=int(err.size),
            mean=float(finite.mean()) if len(finite) else None,
            p95=float(np.percentile(finite, 95)) if len(finite) else None,
        )
        both.append((returned, good, err))
    common = both[0][0] & both[1][0]
    out["common"] = int(common.sum())
    out["commonErrors"] = [
        float(np.mean(e[common][np.isfinite(e[common])]))
        if np.isfinite(e[common]).any()
        else None
        for _, _, e in both
    ]
    out["gains"] = int((both[1][1] & ~both[0][1]).sum())
    out["losses"] = int((both[0][1] & ~both[1][1]).sum())
    return out


def synthetic(predictions, answers, fit):
    seen = set(json.loads(fit.read_text())["families"])
    groups = defaultdict(list)
    if set(predictions) != {p.stem for p in answers.glob("*.json")}:
        raise ValueError("Unmatched holdout predictions")
    for k, r in predictions.items():
        label = json.loads((answers / (k + ".json")).read_text())
        if label["family"] in seen:
            raise ValueError("Test family seen in training or development")
        centers = np.array(
            [p if p is not None else [np.nan, np.nan] for p in label["centers"]]
        )
        group = "whiff" if label["miss"] else label["view"]
        groups[group].append((r, centers))
    return {group: summarize(items) for group, items in groups.items()}


def camera_point(row):
    x, y = float(row["x"]), float(row["y"])
    if not (0 <= x < 464 and 0 <= y < 256):
        raise ValueError("Invalid annotation outside the camera crop")
    return [x, y]


def phone(predictions, labels, controls):
    if len(set(controls)) != len(controls):
        raise ValueError("Duplicate control")
    centers = defaultdict(dict)
    with labels.open() as f:
        for row in csv.DictReader(f):
            key, i = row["id"], int(row["k"])
            if i in centers[key] or row["extended_visible"] != "1":
                raise ValueError("Expected one visible label per observation")
            centers[key][i] = camera_point(row)
    if set(centers) & set(controls) or set(centers) | set(controls) != set(predictions):
        raise ValueError("Unmatched labels or controls")
    cases = []
    for key, points in centers.items():
        if set(points) != set(range(5)):
            raise ValueError("Incomplete visual labels")
        cases.append((predictions[key], np.array([points[i] for i in range(5)])))
    stats = summarize(cases)
    predictions = {
        k: dict(r, combined=r["learned"] or r["legacy"]) for k, r in predictions.items()
    }
    stats["controls"] = len(controls)
    for method in ("legacy", "learned", "combined"):
        stats[method]["controlTracks"] = sum(
            predictions[k][method] is not None for k in controls
        )
    return stats


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("predictions", type=Path)
    parser.add_argument("labels", type=Path)
    args = parser.add_mutually_exclusive_group(required=True)
    args.add_argument("--fit", type=Path)
    args.add_argument(
        "--controls", type=Path, help="Private text file, one control ID per line"
    )
    a = parser.parse_args()
    data = rows(a.predictions)
    result = (
        synthetic(data, a.labels, a.fit)
        if a.fit
        else phone(data, a.labels, a.controls.read_text().splitlines())
    )
    print(json.dumps(result, indent=2, allow_nan=False))
