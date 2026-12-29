"""Join each raw attempt to its own optional, strictly separate simulator targets."""

import csv
import json
import math
from collections import Counter
from hashlib import file_digest, sha256
from pathlib import Path

import numpy as np

from evaluate import INPUTS
from flight import OUTPUTS, valid_launch
from vision.impact_dataset import inventory
from vision.impact_sources import LAUNCH_FIELDS

_NATIVE = (
    ("ballSpeed", 0.44704),
    ("launchAngle", 1),
    ("launchDirection", 1),
    ("spinRate", 1),
    ("spinAxis", 1),
    ("carry", 0.9144),
    ("carrySide", 0.9144),
    ("maxHeight", 0.3048),
    ("hangTime", 1),
    ("landingAngle", 1),
    ("total", 0.9144),
)
_COLUMNS = INPUTS + OUTPUTS + ("total_yd",)


def digest(file):
    with Path(file).open("rb") as f:
        return file_digest(f, "sha256").hexdigest()


def _normalized(record, native):
    """Units match flight. No fallback to Actual, raw or scorecard outcomes."""
    if native:
        ref = record.get("normalizedMeasurement")
        if not ref:
            return None, "absent"
        if ref.get("kind") != "Normalized":
            return None, "unknown_kind"
        if "reducedAccuracy" not in ref or ref["reducedAccuracy"] not in (None, []):
            return None, "quality"
        values = [ref.get(k) for k, _ in _NATIVE]
        if any(v is not None and type(v) not in (int, float) for v in values):
            raise ValueError("Nonnumeric normalized field")
    else:
        if record.get("normalized_measurement_kind") != "Normalized":
            return None, "absent"
        if record.get("normalized_reduced_accuracy") not in ("", "[]"):
            return None, "quality"
        values = [record.get("normalized_" + k) or None for k in _COLUMNS]
    a = [
        None if x is None else float(x) / (scale if native else 1)
        for x, (_, scale) in zip(values, _NATIVE, strict=True)
    ]
    if any(x is not None and not math.isfinite(x) for x in a):
        raise ValueError("Nonfinite normalized field")
    if None in a[:10]:
        return None, "incomplete"
    return a, "complete" if a[-1] is not None else "missing_total"


def _references(paths):
    for n, path in enumerate(paths, 1):
        native = path.suffix.lower() == ".json"
        with path.open(encoding="utf-8-sig", newline="") as f:
            records = json.load(f)["strokes"] if native else csv.DictReader(f)
            for i, rec in enumerate(records, 1):
                yield n, i, *_normalized(rec, native)


def load(paths):
    paths = list(map(Path, paths))
    sources = [digest(p) for p in paths]
    rows = list(inventory(paths))
    if not rows:
        raise ValueError("No attempts")
    h = sha256()
    for row, (source, i, ref, status) in zip(rows, _references(paths), strict=True):
        if (row["source"], row["row"]) != (source, i):
            raise ValueError("Mismatched source alignment")
        h.update((json.dumps(row, sort_keys=True, allow_nan=False) + "\n").encode())
        if row["flags"] != []:
            ref, status = None, "raw_quality"
        row.update(normalized=ref, reference_status=status)
    if sources != [digest(p) for p in paths]:
        raise ValueError("Source changed during import")
    return rows, {"sources_sha256": sources, "shots_sha256": h.hexdigest()}


def folds(rows, holdout, max_folds=24):
    """Hold out entire dates together across all components. Cap repeated fits."""
    days = sorted({r["date"] for r in rows})
    dev = [d for d in days if d < holdout]
    if len(dev) < 3 or len(dev) == len(days) or max_folds < 2:
        raise ValueError("Need at least three development dates and one later date")
    # A deterministic round robin preserves whole dates as the archive grows.
    return {day: i % max_folds if day < holdout else -1 for i, day in enumerate(days)}


def eligible(row, stage, *, partial=False):
    if stage == "impact":
        return row["impact_velocity_candidate" if partial else "impact_full_candidate"]
    if stage not in ("air", "ground"):
        raise ValueError(stage)
    a = row["normalized"]
    return a is not None and (stage == "air" or a[-1] is not None)


def inputs(rows, stage):
    if stage == "impact":
        return [{k: r[k] for k in ("club", "hand", "delivery")} for r in rows]
    values = np.asarray(
        [r["normalized"][: 5 if stage == "air" else 10] for r in rows], float
    )
    if stage == "ground":
        return np.column_stack([values, [r["landing_speed_mps"] for r in rows]])
    return values


def targets(rows, stage):
    if stage == "impact":
        return np.asarray(
            [
                [
                    r["launch"][k] if i < 3 or r["impact_full_candidate"] else np.nan
                    for i, k in enumerate(LAUNCH_FIELDS)
                ]
                for r in rows
            ],
            float,
        )
    refs = np.asarray([r["normalized"] for r in rows], float)
    if stage == "air":
        return refs[:, 5:10]
    return refs[:, 10:11] - refs[:, 5:6]


def supported(rows, stage):
    if stage == "impact":
        return np.array([r["hand"] == "Right" for r in rows], bool)
    valid = valid_launch(inputs(rows, "air"))
    if stage == "ground":
        x = inputs(rows, stage)
        valid &= (
            (x[:, 8] > 0)
            & (x[:, 8] <= 20)
            & (x[:, 9] >= 0)
            & (x[:, 9] <= 90)
            & np.isfinite(x[:, 10])
        )
    return valid


def coverage(rows):
    return {
        "attempts": len(rows),
        "velocity": sum(r["velocity_candidate"] for r in rows),
        "impact_velocity": sum(r["impact_velocity_candidate"] for r in rows),
        "impact_hands": Counter(str(r["hand"]) for r in rows if eligible(r, "impact")),
        "normalized": Counter(r["reference_status"] for r in rows),
        **{
            stage: sum(eligible(r, stage) for r in rows)
            for stage in ("impact", "air", "ground")
        },
    }
