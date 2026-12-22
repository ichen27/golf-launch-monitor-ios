"""Deprecated archive. Compare frozen portrait replay estimates on the same TrackMan attempts.

Each native JSONL row has an id, optional base and optional prediction. Motion
falls back to base. The range alternative falls back to motion. The optional
flight comparison reruns the still-air solver, ignoring stored trajectories.
Only aggregate counts and absolute errors leave this evaluator.
"""

import argparse
import json
from pathlib import Path
from tempfile import NamedTemporaryFile

import numpy as np

from flight_calibration import cartesian
from vision.portrait_attribution import landings, pairs
from vision.portrait_benchmark import vector
from vision.portrait_history import COLUMNS, FIELDS, UNITS


def estimates(row):
    base, change = row.get("base"), row.get("prediction")
    if base is None:
        if change is not None:
            raise ValueError("Prediction without a camera reading")
        return None
    base = vector(base, 12)
    motion = alternate = base
    if change is not None:
        if not isinstance(change, dict):
            raise ValueError("Invalid motion prediction")
        support = change.get("support")
        if type(support) is not int or not 2 <= support <= 5:
            raise ValueError("Expected two to five supporting frames")
        motion = vector(change.get("values"), 12)
        if not set(np.flatnonzero(motion != base)) <= {7, 8}:
            raise ValueError("Motion changed a field other than attack or offset")
        alternate = motion
        if change.get("rangeEstimate") is not None:
            alternate = vector(change["rangeEstimate"], 12)
            if not set(np.flatnonzero(alternate != motion)) <= {3, 4, 10}:
                raise ValueError("Range changed a field other than speed, loft or rate")
    return np.stack([base, motion, alternate])


def checked_rows(answers, prediction):
    # Reuse the archive validator, including local date, unique source IDs,
    # one window per clip and explicit rows for every camera no-read.
    with NamedTemporaryFile("w") as stream:
        rows = [json.loads(line) for line in prediction.read_text().splitlines()]
        for row in rows:
            print(
                json.dumps(dict(id=row.get("id"), values=row.get("base"))), file=stream
            )
        stream.flush()
        _, counts, _ = pairs(answers, Path(stream.name))
    replay = {int(row["id"][:-2]): row for row in rows}
    return counts, replay


def errors(readings, references, flight):
    diff = readings - references[:, None, :12]
    diff[:, :, 11] = (diff[:, :, 11] + 180) % 360 - 180
    if flight is None or not len(readings):
        return np.abs(diff)
    # Reference carry is radial, not the forward coordinate.
    points = landings(readings[:, :, [0, 1, 2, 10, 11]], flight)
    target = references[:, 12:]
    side = points[:, :, 2] - target[:, None, 1]
    forward = points[:, :, 1] - cartesian(target)[:, None, 0]
    miss = np.stack(
        [points[:, :, 0] - target[:, None, 0], side, np.hypot(forward, side)], axis=2
    )
    return np.abs(np.concatenate([diff, miss], axis=2))


def summary(delta, available):
    metrics = {}
    names = COLUMNS + ("carry_yd", "lateral_yd", "landing_miss_yd")
    for key, column in zip(names, delta.transpose(2, 0, 1)):
        # Missing labels are masked per metric, never per model.
        sample = column[np.isfinite(column[:, 0])]
        stats = {"n": len(sample)}
        if len(sample):
            stats["baseline"] = float(sample[:, 0].mean())
            for i, name in enumerate(("motion", "range"), start=1):
                change = sample[:, i] - sample[:, 0]
                stats[name] = float(sample[:, i].mean())
                stats[name + "Wins"] = int((change < -1e-9).sum())
                stats[name + "Losses"] = int((change > 1e-9).sum())
        metrics[key] = stats
    return dict(
        n=len(delta),
        motionAvailable=int(available[:, 0].sum()),
        rangeAvailable=int(available[:, 1].sum()),
        mae=metrics,
    )


def score(answers, prediction, flight=None):
    counts, replay = checked_rows(answers, prediction)
    reads, targets, clean, available = [], [], [], []
    for shot in json.loads(answers.read_text())["shots"]:
        if shot["status"] in ("After session", "No clip"):
            continue
        row = replay[shot["dimple"]["clip"]]
        values = estimates(row)
        if values is None:
            continue
        m = shot["trackman"]["measurement"]
        raw = [m.get(k) for k in (*FIELDS, "carryActual", "carrySideActual")]
        reference = vector([0 if x is None else x for x in raw], 14)
        reference[[x is None for x in raw]] = np.nan
        targets.append(reference / np.r_[UNITS, 0.9144, 0.9144])
        reads.append(values)
        clean.append(shot["status"] == "Paired" and not m.get("reducedAccuracy"))
        change = row.get("prediction")
        available.append(
            (change is not None, (change or {}).get("rangeEstimate") is not None)
        )

    coverage = dict(
        attempts=counts["attempts"],
        noClip=counts["noClip"],
        noRead=len(replay) - len(reads),
        readings=len(reads),
        flaggedReadings=len(reads) - sum(clean),
    )
    if not reads:
        return {"coverage": coverage}
    delta = errors(np.stack(reads), np.stack(targets), flight)
    flags = np.array(available)
    return dict(
        coverage=coverage,
        all=summary(delta, flags),
        unflagged=summary(delta[clean], flags[clean]),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("answers", "prediction", "output"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--flight", type=Path, help="Optional portrait Flight.json")
    args = parser.parse_args()
    report = score(args.answers, args.prediction, args.flight)
    with args.output.open("x") as stream:
        json.dump(report, stream, allow_nan=False, indent=2)
        stream.write("\n")


if __name__ == "__main__":
    main()
