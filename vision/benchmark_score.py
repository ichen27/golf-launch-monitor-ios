"""Deprecated archive. Aggregate launch-v1 predictions. The scorer alone needs the answer key."""

import argparse
import json
import math
from pathlib import Path

import numpy as np

from vision.benchmark_run import INDEX, locked
from vision.trajectory_score import interval

LIMITS = (3, 1.5, 1.5)
GROUPS = ("core", "stress", "foam", "control")


def unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("Duplicate JSON key")
    return result


def validate(report, answers, manifest_hash):
    if report.get("inputs_sha256") != manifest_hash:
        raise ValueError("Prediction manifest does not match this split")
    pred = report.get("predictions")
    if not isinstance(pred, dict) or pred.keys() != answers.keys():
        raise ValueError("Return every ID exactly once, using null for a no-read")
    for estimate in pred.values():
        if estimate is not None and (
            not isinstance(estimate, list)
            or len(estimate) != 3
            or not all(type(x) in (int, float) and math.isfinite(x) for x in estimate)
        ):
            raise ValueError("Expected [mph, elevation, direction] or null")
    return pred


def passed(row, estimate):
    if row["group"] == "control":
        return estimate is None
    return estimate is not None and all(
        abs(a - b) <= limit
        for a, b, limit in zip(row["reference"], estimate, LIMITS, strict=True)
    )


def summary(rows, pred):
    n = len(rows)
    k = sum(passed(row, pred[uid]) for uid, row in rows.items())
    if next(iter(rows.values()))["group"] == "control":
        return dict(
            whiffs=n,
            false_launches=n - k,
            false_rate=(n - k) / n,
            wilson95=interval(n - k, n),
        )
    err = [
        np.abs(np.subtract(pred[uid], row["reference"]))
        for uid, row in rows.items()
        if pred[uid] is not None
    ]
    return dict(
        attempts=n,
        passed=k,
        rate=k / n,
        wilson95=interval(k, n),
        no_reads=n - len(err),
        inaccurate_reads=len(err) - k,
        mae=np.mean(err, axis=0).tolist() if err else None,
        p90=np.percentile(err, 90, axis=0).tolist() if err else None,
        worst=np.max(err, axis=0).tolist() if err else None,
    )


def compare(rows, pred, base):
    # Paired draws within the pre-assigned shot and environment cells.
    cells = {}
    for uid, row in rows.items():
        delta = int(passed(row, pred[uid])) - int(passed(row, base[uid]))
        cells.setdefault((row["environment"], row["stratum"]), []).append(delta)
    rng = np.random.default_rng(2741)
    draws = np.zeros(10000)
    wins = losses = 0
    for cell in sorted(cells):
        values = cells[cell]
        wins += values.count(1)
        losses += values.count(-1)
        counts = np.bincount(np.array(values) + 1, minlength=3)
        samples = rng.multinomial(len(values), counts / len(values), len(draws))
        draws += samples[:, 2] - samples[:, 0]
    return dict(
        gains=wins,
        losses=losses,
        delta=(wins - losses) / len(rows),
        paired95=np.percentile(draws / len(rows), [2.5, 97.5]).tolist(),
    )


def slices(r):
    yield "environment", r["environment"]
    yield "stratum", r["stratum"]
    yield "exposure", "long" if r["exposure_ms"] > 1.35 else "short"
    yield "color", r["color"]
    yield "lighting", r["light"]
    yield "view", "0-15" if r["angle"] <= 15 else "16-45" if r["angle"] <= 45 else "46+"
    if r["group"] == "foam":
        yield "grams", str(r["grams"])
    if r["reference"] is not None:
        speed = r["reference"][0]
        yield (
            "speed",
            (
                "under15",
                "15-30",
                "30-60",
                "60-100",
                "100-130",
                "130-150",
                "150-205",
                "205+",
            )[
                int(
                    np.searchsorted(
                        [15, 30, 60, 100, 130, 150, 205], speed, side="right"
                    )
                )
            ],
        )


def score(answers, pred, base=None):
    result = {}
    for group in GROUPS:
        rows = {uid: r for uid, r in answers.items() if r["group"] == group}
        item = summary(rows, pred)
        if base is not None:
            item["paired_success"] = compare(rows, pred, base)
        breakdown = {}
        for uid, r in rows.items():
            for category, name in slices(r):
                breakdown.setdefault(category, {}).setdefault(name, {})[uid] = r
        item["slices"] = {
            key: {label: summary(part, pred) for label, part in parts.items()}
            for key, parts in breakdown.items()
        }
        result[group] = item
    return result


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("split", choices=["dev", "test"])
    p.add_argument("answers", type=Path)
    p.add_argument("predictions", type=Path)
    p.add_argument("--baseline", type=Path)
    args = p.parse_args()
    lock = json.loads((INDEX / f"{args.split}-lock.json").read_text())
    answers = locked(args.answers, lock["answers_sha256"])

    def read(path):
        return validate(
            json.loads(path.read_text(), object_pairs_hook=unique),
            answers,
            lock["inputs_sha256"],
        )

    result = score(
        answers, read(args.predictions), read(args.baseline) if args.baseline else None
    )
    print(
        json.dumps(
            dict(split=args.split, inputs_sha256=lock["inputs_sha256"], scores=result),
            indent=2,
            allow_nan=False,
        )
    )
