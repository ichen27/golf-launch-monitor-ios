"""Summarize historical model tests and score fallback on synthetic strikes."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import numpy as np

from evaluate import estimate_spin, read_records


def fallback(train, labels, predictions):
    """Reconstruct the exploratory fallback before the app added range gates."""
    if not labels or labels.keys() != predictions.keys():
        raise ValueError("Expected one prediction per attempt")
    stats = {}
    groups = {"optical": [], "estimated": []}
    idle = false = missed = 0
    for name, goal in labels.items():
        pred = predictions[name]
        if goal["idle"]:
            idle += 1
            false += int(pred["launch"] is not None or pred["spin"] is not None)
        elif pred["launch"] is None:
            missed += 1
        else:
            source = "optical" if pred["spin"] is not None else "estimated"
            groups[source].append(
                (
                    goal["spin"],
                    pred["spin"] if source == "optical" else pred["launch"][:3],
                )
            )
    for name, rows in groups.items():
        stats[name] = {"reads": len(rows)}
        if rows:
            goals, x = map(np.array, zip(*rows))
            if name == "estimated":
                x = estimate_spin(train, x)[:, 3:]
            diff = abs(goals - x)
            ok = diff <= [300, 5]
            stats[name].update(
                mae_rpm_deg=diff.mean(axis=0).round(2).tolist(),
                within_rate=int(ok[:, 0].sum()),
                within_axis=int(ok[:, 1].sum()),
                within_both=int(ok.all(axis=1).sum()),
            )
    return dict(
        strikes=len(labels) - idle,
        no_launch=missed,
        controls=idle,
        false_triggers=false,
        **stats,
    )


def load(file):
    return json.loads(file.read_text())


def write(file, data):
    file.write_text(json.dumps(data, indent=2, allow_nan=False) + "\n")


def export(root, records, out):
    out.mkdir(parents=True, exist_ok=True)
    model = load(root / "model.json")
    _, train, _ = read_records(records)
    if len(train) != model["shots"]:
        raise ValueError("Model and records have different sample counts")
    write(
        out / "flight.json",
        dict(
            shots=model["shots"],
            date_groups=len(model["folds"]),
            pooled=model["pooled"],
        ),
    )
    camera = {}
    for label, path in [("base", "base/camera.json"), ("wide", "wide/camera.json")]:
        data = load(root / path)
        camera[label] = {
            k: data[k] for k in ["unique_launches", "scenarios", "common_tracks"]
        }
    write(out / "camera.json", camera)
    write(
        out / "fallback.json",
        fallback(
            train,
            load(root / "motion/stress/labels.json"),
            load(root / "motion/stress.json"),
        ),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("records", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    export(args.root, args.records, args.out)
