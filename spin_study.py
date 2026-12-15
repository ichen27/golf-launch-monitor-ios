"""Compare spin estimates from primary launch and club data on a later date."""

import argparse
import csv
import json
from datetime import date
from pathlib import Path

import numpy as np
from sklearn.ensemble import ExtraTreesRegressor
from sklearn.linear_model import Ridge
from sklearn.pipeline import make_pipeline
from sklearn.preprocessing import StandardScaler

FEATURES = (
    "ball_speed_mph",
    "launch_angle_deg",
    "launch_direction_deg",
    "club_speed_mph",
    "attack_angle_deg",
    "club_path_deg",
    "dynamic_loft_deg",
    "face_to_path_deg",
)
LABELS = ("spin_rate_rpm", "spin_axis_deg")


def records(path, held_out, exclude):
    """Use the same complete, unflagged records for every model."""
    parts = {"train": [], "test": []}
    seen = set()
    counts = dict.fromkeys(parts, 0)
    with path.open(encoding="utf-8-sig", newline="") as src:
        reader = csv.DictReader(src)
        fields = (
            FEATURES
            + LABELS
            + ("activity_date_et", "shot_key", "activity", "reduced_accuracy")
        )
        missing = set(fields) - set(reader.fieldnames or [])
        if missing:
            raise ValueError(f"Missing fields: {sorted(missing)}")
        for row in reader:
            if row["activity"] != "Virtual range":
                continue
            day = date.fromisoformat(row["activity_date_et"])
            if day > held_out or day in exclude:
                continue
            key = row["shot_key"]
            if not key or key in seen:
                raise ValueError("Duplicate or missing shot key")
            seen.add(key)
            part = "test" if day == held_out else "train"
            counts[part] += 1
            if row["reduced_accuracy"] not in ("", "[]") or not all(
                row[k] for k in FEATURES + LABELS
            ):
                continue
            values = [float(row[k]) for k in FEATURES + LABELS]
            if (
                not np.isfinite(values).all()
                or min(values[0], values[3], values[-2]) <= 0
            ):
                raise ValueError("Invalid speed, spin or non-finite measurement")
            parts[part].append(values)
    if not all(parts.values()):
        raise ValueError("Need complete shots before and on the held-out date")
    return counts, np.asarray(parts["train"]), np.asarray(parts["test"])


def inputs(x):
    """Add velocity components for oblique contact, without measured spin loft or axis."""
    speed, attack, path, loft, face_to_path = x[:, 3:].T
    vertical = np.radians(loft - attack)
    horizontal = np.radians(face_to_path)
    return {
        "launch": x[:, :3],
        "launch + motion": np.column_stack((x[:, :6], x[:, 2] - path)),
        "launch + motion + face": np.column_stack(
            (x, speed * np.sin(vertical), speed * np.sin(horizontal))
        ),
    }


def errors(predicted, reference):
    back, side = predicted.T
    rpm = np.hypot(back, side)
    axis = np.degrees(np.arctan2(side, back))
    diff = np.abs(
        np.column_stack(
            (rpm - reference[:, 0], (axis - reference[:, 1] + 180) % 360 - 180)
        )
    )
    return dict(
        mean_absolute=diff.mean(axis=0).tolist(),
        median_absolute=np.median(diff, axis=0).tolist(),
    )


def compare(train, test):
    rpm, axis = train[:, -2:].T
    tilt = np.radians(axis)
    targets = rpm[:, None] * np.column_stack((np.cos(tilt), np.sin(tilt)))
    held = inputs(test[:, :-2])
    report = {}
    for name, features in inputs(train[:, :-2]).items():
        for kind, model in (
            (
                "trees",
                ExtraTreesRegressor(
                    n_estimators=120, min_samples_leaf=5, random_state=42
                ),
            ),
            ("ridge", make_pipeline(StandardScaler(), Ridge(alpha=1.0))),
        ):
            prediction = model.fit(features, targets).predict(held[name])
            report[f"{kind}: {name}"] = errors(prediction, test[:, -2:])
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("csv", type=Path)
    parser.add_argument("held_out", type=date.fromisoformat)
    parser.add_argument(
        "--exclude", type=date.fromisoformat, action="append", default=[]
    )
    args = parser.parse_args()
    counts, train, test = records(args.csv, args.held_out, args.exclude)
    print(
        json.dumps(
            dict(
                available=counts,
                train=len(train),
                test=len(test),
                units=["rpm", "deg"],
                results=compare(train, test),
            ),
            indent=2,
        )
    )
