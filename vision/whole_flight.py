"""Offline chronological transfer check for the shared still-air flight engine."""

import argparse
import csv
import json
import math
import subprocess
from collections import Counter
from dataclasses import dataclass
from datetime import date, datetime
from pathlib import Path
from zoneinfo import ZoneInfo

import numpy as np

from evaluate import INPUTS

ROOT = Path(__file__).resolve().parents[1]
FIELDS = (*INPUTS, "carry_yd", "carry_side_yd")
ENGINE = """
import {readFileSync} from "node:fs";
import {flight} from "./course/engine/flight.js";
import {fit} from "./course/engine/calibrate.js";
const {rows, settings, train} = JSON.parse(readFileSync(0,"utf8"));
const launch = ([speed,loft,direction,spin,axis]) => ({speed,loft,direction,spin,axis});
if (train) {
  const examples=rows.map(r=>({launch:launch(r),forward:Math.sqrt(r[5]**2-r[6]**2),right:r[6]}));
  console.log(JSON.stringify(fit(examples).settings));
} else {
  const result=rows.map(r=>{
    if (!r) return null;
    try {
      const {carry,offline}=flight(launch(r),settings);
      return [carry,offline];
    } catch (error) {
      if (!(error instanceof RangeError)) throw error;
      return null;
    }
  });
  console.log(JSON.stringify(result));
}
"""


def engine(**payload):
    proc = subprocess.run(
        ["node", "--input-type=module", "-e", ENGINE],
        cwd=ROOT,
        text=True,
        input=json.dumps(payload, allow_nan=False),
        capture_output=True,
        check=True,
    )
    return json.loads(proc.stdout)


def predict(rows, settings=None):
    """N x 5 [mph, up°, right°, rpm, axis°] to [carry yd, side yd]."""
    data = np.asarray(rows, dtype=float)
    if data.ndim != 2 or data.shape[1] != 5:
        raise ValueError("Expected an N by 5 launch matrix")
    if settings is None:
        settings = {}
    if (
        not isinstance(settings, dict)
        or not set(settings) <= {"drag", "lift"}
        or not all(
            isinstance(v, (int, float)) and 75 <= v <= 125 for v in settings.values()
        )
    ):
        raise ValueError("Expected drag and lift percentages between 75 and 125")
    tuples = [r.tolist() if np.isfinite(r).all() else None for r in data]
    result = engine(rows=tuples, settings=settings)
    return np.array(
        [p if p is not None else [np.nan, np.nan] for p in result], float
    ).reshape(len(data), 2)


@dataclass(frozen=True)
class Attempt:
    day: date
    session: str
    measurement: str
    approved: bool
    values: tuple


def number(v):
    try:
        return float(v)
    except (TypeError, ValueError):
        return math.nan


def read_history(path):
    attempts = []
    with path.open(encoding="utf-8-sig", newline="") as f:
        reader = csv.DictReader(f)
        fields = {
            "activity_date_et",
            "activity",
            "session_id",
            "measurement_id",
            "player_dexterity",
            "reduced_accuracy",
            *FIELDS,
        }
        if not fields.issubset(reader.fieldnames or ()):
            raise ValueError("Missing primary measurement or session columns")
        for row in reader:
            if row["activity"] == "Virtual range":
                attempts.append(
                    Attempt(
                        date.fromisoformat(row["activity_date_et"]),
                        row["session_id"].strip(),
                        row["measurement_id"].strip(),
                        row["player_dexterity"] == "Right"
                        and row["reduced_accuracy"] in ("", "[]"),
                        tuple(number(row[k]) for k in FIELDS),
                    )
                )
    return attempts


def read_later(path):
    obj = json.loads(path.read_text())
    if obj["kind"] != "VIRTUAL_RANGE" or not obj["strokes"]:
        raise ValueError("Expected a later virtual range session")
    rows = []
    for shot in obj["strokes"]:
        stamp = datetime.fromisoformat(shot["time"])
        if stamp.tzinfo is None:
            raise ValueError("Expected timezone-aware shot times")
        day = stamp.astimezone(ZoneInfo("America/New_York")).date()
        m = shot["measurement"]
        values = [
            number(m.get(k))
            for k in (
                "ballSpeed",
                "launchAngle",
                "launchDirection",
                "spinRate",
                "spinAxis",
                "carry",
                "carrySide",
            )
        ]
        values[0] /= 0.44704
        values[5] /= 0.9144
        values[6] /= 0.9144
        rows.append(
            Attempt(
                day,
                obj["sessionId"],
                m["id"],
                m["playerDexterity"] == "Right" and m["reducedAccuracy"] in (None, []),
                tuple(values),
            )
        )
    return rows


def partition(history, dev_from, test_from, later=()):
    if dev_from >= test_from or not history:
        raise ValueError("Need ordered date boundaries and earlier sessions")
    if later and min(a.day for a in later) <= max(a.day for a in history):
        raise ValueError("Follow-up session must postdate the CSV")
    groups = {"train": [], "dev": [], "test": []}
    for a in history:
        groups[
            "train" if a.day < dev_from else "dev" if a.day < test_from else "test"
        ].append(a)
    if later:
        groups["later"] = later
    known = {}
    seen = set()
    for split, rows in groups.items():
        if not rows:
            raise ValueError("Empty split")
        for a in rows:
            if not a.session or known.setdefault(a.session, split) != split:
                raise ValueError("Missing or overlapping session ID")
            if not a.measurement or a.measurement in seen:
                raise ValueError("Missing or duplicate measurement ID")
            seen.add(a.measurement)
    return groups


def reason(a):
    if not a.approved:
        return "quality_or_handedness"
    speed, loft, yaw, spin, axis, carry, side = a.values
    if (
        not all(math.isfinite(x) for x in (carry, side))
        or carry <= 0
        or abs(side) > carry
    ):
        return "missing_or_invalid_target"
    if not (
        0 < speed <= 300
        and 0 < loft < 90
        and abs(yaw) < 90
        and 0 <= spin <= 30000
        and abs(axis) <= 180
    ):
        return "no_usable_launch"
    return "usable"


def fit(rows):
    training = [a for a in rows if reason(a) == "usable"]
    if len(training) < 20 or len({a.day for a in training}) < 3:
        raise ValueError("Need at least 20 usable shots across three training dates")
    return engine(train=True, rows=[a.values for a in training])


def metrics(predicted, reference):
    def xy(y):
        carry, right = y.T
        return np.c_[np.sqrt(np.maximum(0, carry**2 - right**2)), right]

    misses = np.linalg.norm(xy(predicted) - xy(reference), axis=1)
    delta = predicted - reference
    carry, side = np.abs(delta).mean(0)
    return dict(
        carry_mae_yd=float(carry),
        side_mae_yd=float(side),
        mean_miss_yd=float(misses.mean()),
        p90_miss_yd=float(np.percentile(misses, 90)),
        carry_bias_yd=float(delta[:, 0].mean()),
        side_bias_yd=float(delta[:, 1].mean()),
    )


def compare(rows, settings):
    counts = Counter(reason(a) for a in rows)
    x = np.array([a.values for a in rows if reason(a) == "usable"], float).reshape(
        -1, 7
    )
    baseline = predict(x[:, :5])
    candidate = predict(x[:, :5], settings)
    control = np.isfinite(baseline).all(1)
    proposed = np.isfinite(candidate).all(1)
    common = control & proposed
    report = dict(
        attempts=len(rows),
        sessions=len({a.session for a in rows}),
        dates=sorted({a.day.isoformat() for a in rows}),
        screening=dict(counts),
        baseline_reads=int(control.sum()),
        candidate_reads=int(proposed.sum()),
        paired=int(common.sum()),
        baseline=None,
        candidate=None,
    )
    if common.any():
        target = x[common, 5:]
        report.update(
            baseline=metrics(baseline[common], target),
            candidate=metrics(candidate[common], target),
        )
    return report


def improves(report):
    a, b = report["baseline"], report["candidate"]
    return bool(
        report["paired"]
        and report["paired"] == report["baseline_reads"]
        and b["mean_miss_yd"] < a["mean_miss_yd"]
        and b["carry_mae_yd"] <= a["carry_mae_yd"]
        and b["side_mae_yd"] <= a["side_mae_yd"]
    )


def run(history, dev_from, test_from, later=()):
    groups = partition(history, dev_from, test_from, later)
    params = fit(groups["train"])
    report = dict(candidate_settings=params)
    for split in ("train", "dev"):
        report[split] = compare(groups[split], params)
    report["passes_dev"] = improves(report["dev"])
    for split in ("test", "later"):
        if split in groups:
            report[split] = compare(groups[split], params)
            report["passes_" + split] = improves(report[split])
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("history", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--dev-from", type=date.fromisoformat, required=True)
    parser.add_argument("--test-from", type=date.fromisoformat, required=True)
    parser.add_argument("--later", type=Path)
    args = parser.parse_args()
    history = read_history(args.history)
    report = run(
        history,
        args.dev_from,
        args.test_from,
        read_later(args.later) if args.later else (),
    )
    args.output.mkdir(mode=0o700)
    for name, body in (
        ("candidate", report["candidate_settings"]),
        ("summary", report),
    ):
        with (args.output / (name + ".json")).open("x") as f:
            json.dump(body, f, allow_nan=False, indent=2)
            f.write("\n")
    print(json.dumps(report, allow_nan=False, indent=2))


if __name__ == "__main__":
    main()
