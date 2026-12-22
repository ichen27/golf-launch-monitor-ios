"""Deprecated archive. Score a frozen portrait station correction on paired synthetic impact windows.

Use --prediction for native JSONL, --answers for the matching answer directory,
--flight for the app's Flight.json and --output for a new report. Repeat
--exclude-answers for each training and development answer directory. A missing
reading fails the launch test. Errors use returned readings. The paired 95%
interval describes variation across simulated strike families, without training
or camera uncertainty. Whiffs are counted separately.
"""

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np

import flight as physics
from vision.dual_data import METRICS
from vision.dual_study import errors, passes
from vision.portrait_residual import WIDTH


def coefficients(path):
    """Match PortraitAnalysis.flightCoefficients and its percentage bounds."""
    profile = json.loads(path.read_text())
    if not isinstance(profile, dict) or not all(
        type(profile.get(k)) in (int, float) and 75 <= profile[k] <= 125
        for k in ("drag", "lift")
    ):
        raise ValueError("Expected drag and lift percentages from 75 to 125")
    params = physics.INITIAL.copy()
    params[:3] *= profile["drag"] / 100
    params[3] *= profile["lift"] / 100
    return params


def vector(row, n):
    if (
        not isinstance(row, list)
        or len(row) != n
        or any(type(x) not in (int, float) for x in row)
    ):
        raise ValueError(f"Expected {n} numeric fields")
    values = np.asarray(row, dtype=float)
    if not np.isfinite(values).all():
        raise ValueError("Nonfinite measurement")
    return values


def references(folder, excluded):
    truth = {}
    families = set()
    for path in sorted(folder.glob("*.json")):
        item = json.loads(path.read_text())
        if not isinstance(item, dict):
            raise ValueError("Malformed answer")
        family, miss = item.get("family"), item.get("miss")
        if not isinstance(family, str) or not family or type(miss) is not bool:
            raise ValueError("Invalid event family or whiff flag")
        if family in excluded or (family, miss) in families:
            raise ValueError("Repeated or overlapping event family")
        families.add((family, miss))
        if miss:
            if item.get("values") is not None:
                raise ValueError("Whiff cannot have a reference launch")
            truth[path.stem] = None
        else:
            row = vector(item.get("values"), len(METRICS))
            if row[12] < abs(row[13]):
                raise ValueError("Reference side exceeds carry")
            truth[path.stem] = row
    if not any(row is not None for row in truth.values()):
        raise ValueError("Expected at least one reference strike")
    excluded.update(family for family, _ in families)
    return truth


def paired_rows(path, truth):
    rows = {}
    with path.open() as stream:
        for line in stream:
            row = json.loads(line)
            key = row.get("id") if isinstance(row, dict) else None
            if not isinstance(key, str) or key not in truth or key in rows:
                raise ValueError("Unknown or duplicate prediction")
            if "station" not in row or "values" not in row:
                raise ValueError("Both station and values must be present")
            if row["station"] is None and row["values"] is None:
                rows[key] = None
            else:
                baseline = vector(row["station"], WIDTH)[:12]
                current = vector(row["values"], 12)
                rows[key] = (baseline, current)
    if rows.keys() != truth.keys():
        raise ValueError("Include every strike, no-read and whiff")
    return rows


def panel(truth, rows, index, params):
    strikes = [key for key in truth if truth[key] is not None]
    valid = [key for key in strikes if rows[key] is not None]
    false = [key for key in truth if truth[key] is None and rows[key] is not None]
    if false:
        # A whiff output still has to be a well-formed launch.
        physics.launch(np.stack([rows[k][index] for k in false])[:, [0, 1, 2, 10, 11]])
    passed = set()
    mae = {}
    if valid:
        ref = np.stack([truth[k] for k in valid])
        values = np.stack([rows[k][index] for k in valid])
        landing = physics.simulate(
            values[:, [0, 1, 2, 10, 11]], params, include_forward=True
        )
        delta = errors(np.column_stack((values, landing[:, :2])), ref)
        passed = {key for key, ok in zip(valid, passes(delta), strict=True) if ok}
        mae = dict(zip(METRICS, delta.mean(axis=0).tolist(), strict=True))
        # The engine stores radial carry and signed side, on forward shots.
        forward = np.sqrt(np.maximum(0, ref[:, 12] ** 2 - ref[:, 13] ** 2))
        miss = np.hypot(landing[:, 5] - forward, landing[:, 1] - ref[:, 13])
        mae["landingYards"] = float(miss.mean())
    return dict(
        attempts=len(strikes),
        reads=len(valid),
        noReads=len(strikes) - len(valid),
        passed=len(passed),
        passRate=len(passed) / len(strikes),
        whiffs=len(truth) - len(strikes),
        falseLaunches=len(false),
        mae=mae,
    ), passed


def paired_interval(gains, losses, n):
    # Resampling the paired differences (+1, -1, 0) is multinomial sampling.
    counts = np.array([gains, losses, n - gains - losses])
    samples = np.random.default_rng(193).multinomial(n, counts / n, size=10000)
    return np.percentile((samples[:, 0] - samples[:, 1]) / n, [2.5, 97.5]).tolist()


def score(prediction, answers, flight, exclude_answers=()):
    params = coefficients(flight)
    excluded = set()
    for directory in exclude_answers:
        references(directory, excluded)
    truth = references(answers, excluded)
    rows = paired_rows(prediction, truth)
    baseline, old = panel(truth, rows, 0, params)
    current, new = panel(truth, rows, 1, params)
    n = baseline["attempts"]
    gains, losses = len(new - old), len(old - new)
    return dict(
        baseline=baseline,
        current=current,
        gains=gains,
        losses=losses,
        passRateDifference=(gains - losses) / n,
        paired95=paired_interval(gains, losses, n),
        flightSHA256=hashlib.sha256(flight.read_bytes()).hexdigest(),
        predictionSHA256=hashlib.sha256(prediction.read_bytes()).hexdigest(),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("prediction", "answers", "flight", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--exclude-answers", type=Path, action="append", default=[])
    args = parser.parse_args()
    result = score(args.prediction, args.answers, args.flight, args.exclude_answers)
    text = json.dumps(result, indent=2, allow_nan=False)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("x") as f:
        print(text, file=f)
    print(text)
