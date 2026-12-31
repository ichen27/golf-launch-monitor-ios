"""Deprecated archive. Export the offline delivery model as an optional private Swift asset."""

import argparse
import csv
import json
from datetime import date
from pathlib import Path

import numpy as np

from evaluate import contact_history
from spin_study import FEATURES, LABELS
from vision.burst_spin import BurstSpin
from vision.delivery_calibration import plane, wrap


def export(history, before, exclude):
    # Match the original camera replay's six-input training cohort, including
    # course rows without a measurement kind. Only use primary column names.
    rows = []
    fields = FEATURES[:6] + LABELS
    with history.open(encoding="utf-8-sig", newline="") as f:
        for row in csv.DictReader(f):
            day = date.fromisoformat(row["activity_date_et"])
            if (
                day < before
                and day not in exclude
                and row["reduced_accuracy"] in ("", "[]")
                and row.get("measurement_kind", "") in ("", "Measurement")
                and all(row[k] for k in fields)
            ):
                rows.append([float(row[k]) for k in fields])
    # The later strike study requires complete primary contacts.
    days, contact, spin = contact_history(
        history, before.isoformat(), require_measurement=True
    )
    keep = ~np.isin(days, [day.isoformat() for day in exclude])
    if len(rows) < 8 or len(np.unique(days[keep])) < 2:
        raise ValueError("Need eight motion examples and two dates of primary contacts")
    residual = wrap(spin[:, 1] - plane(contact))
    keep &= np.isfinite(residual)
    toe = contact[keep, 8]
    if not np.any(toe):
        raise ValueError("Need a valid motion plane and off-center contacts")
    slope = float(toe @ residual[keep] / (toe @ toe + 1))
    x, y = np.split(np.array(rows), [6], axis=1)
    if np.any(x[:, 3] <= 0) or (y[:, 0] <= 0).any():
        raise ValueError("Expected positive club speeds and rates")
    # The launch-only fallback is deliberately excluded from this asset.
    model = BurstSpin().fit(x[:, :3], y, x, y).motion
    trees = []
    for estimator in model.estimators_:
        tree = estimator.tree_
        trees.append(
            [
                dict(
                    feature=int(tree.feature[i]),
                    threshold=float(tree.threshold[i]),
                    left=int(tree.children_left[i]),
                    right=int(tree.children_right[i]),
                    rpm=float(tree.value[i, 0, 0] * 100),
                )
                for i in range(tree.node_count)
            ]
        )
    return dict(version=1, degreesPerMM=slope, trees=trees)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("history", type=Path)
    parser.add_argument("before", type=date.fromisoformat)
    parser.add_argument("output", type=Path)
    parser.add_argument(
        "--exclude", type=date.fromisoformat, action="append", default=[]
    )
    args = parser.parse_args()
    payload = json.dumps(
        export(args.history, args.before, args.exclude),
        allow_nan=False,
        separators=(",", ":"),
    )
    with args.output.open("x") as output:
        args.output.chmod(0o600)
        output.write(payload + "\n")


if __name__ == "__main__":
    main()
