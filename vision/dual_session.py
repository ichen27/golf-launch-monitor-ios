"""Blind field replay and separate scoring against a fresh virtual-range session."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import csv
import json
import math
from collections import Counter, defaultdict
from datetime import date
from pathlib import Path

import numpy as np

from vision.dual_data import FORMATS, METRICS
from vision.dual_model import load, sha
from vision.dual_study import dump, take

FIELDS = dict(
    zip(
        METRICS,
        (
            "ball_speed_mph",
            "launch_angle_deg",
            "launch_direction_deg",
            "club_speed_mph",
            "dynamic_loft_deg",
            "club_path_deg",
            "face_angle_deg",
            "attack_angle_deg",
            "impact_offset_mm",
            "impact_height_mm",
            "spin_rate_rpm",
            "spin_axis_deg",
            "carry_yd",
            "carry_side_yd",
        ),
        strict=True,
    )
)


def _unique(pairs):
    data = dict(pairs)
    if len(data) != len(pairs):
        raise ValueError("Duplicate JSON key")
    return data


def read(path):
    return json.loads(path.read_text(), object_pairs_hook=_unique)


def infer(root, ledger):
    plan = read(ledger)
    if not plan["session"] or not plan["attempts"]:
        raise ValueError("Specify the new session and every scheduled attempt")
    if type(plan.get("simultaneous", False)) is not bool:
        raise ValueError("Use a boolean to identify simultaneous recording")
    cutoff = date.fromisoformat(plan["lastDevelopmentDay"])
    # Fail on a corrupt model instead of quietly counting every clip as invalid.
    frozen = {}
    for mode in FORMATS:
        bundle = root / mode / "models"
        load(bundle, mode)
        frozen[mode] = sha(bundle / "frozen.json")
    rows = {}
    used = set()
    for item in plan["attempts"]:
        key, mode = item["id"], item["mode"]
        if (
            not isinstance(key, str)
            or not key.strip()
            or key in rows
            or mode not in FORMATS
        ):
            raise ValueError("Expected a unique attempt ID and a known station")
        row = dict(mode=mode, status="noClip")
        rows[key] = row
        if not item.get("folder"):
            continue
        folder = (ledger.parent / item["folder"]).resolve()
        if folder in used:
            raise ValueError("Each capture can be used only once")
        used.add(folder)
        if not (folder / "swing.mov").is_file():
            continue
        if item.get("impact") is None:
            row.update(status="noImpact")
            continue
        if not item.get("calibration"):
            row.update(status="invalid", reason="Missing calibration")
            continue
        try:
            result = take(
                root, folder, ledger.parent / item["calibration"], float(item["impact"])
            )
        except (ValueError, TypeError) as e:
            row.update(status="invalid", reason=str(e))
            continue
        if result["mode"] != mode:
            row.update(status="invalid", reason="Station mismatch")
            continue
        row.update(
            result, status="read" if result["prediction"] is not None else "abstained"
        )
    return dict(
        session=plan["session"],
        simultaneous=plan.get("simultaneous", False),
        lastDevelopmentDay=cutoff.isoformat(),
        frozen=frozen,
        attempts=rows,
    )


def references(export, session, cutoff):
    records = {}
    with export.open(encoding="utf-8-sig", newline="") as f:
        reader = csv.DictReader(f)
        required = {
            "session_id",
            "measurement_id",
            "activity",
            "activity_date_et",
            "reduced_accuracy",
            "player_dexterity",
            *FIELDS.values(),
        }
        if not required.issubset(reader.fieldnames or ()):
            raise ValueError("Incomplete primary TrackMan columns")
        for r in reader:
            if r["session_id"] != session or r["activity"] != "Virtual range":
                continue
            k = r["measurement_id"].strip()
            if not k or k in records:
                raise ValueError("Blank or repeated measurement ID")
            if date.fromisoformat(r["activity_date_et"]) <= cutoff:
                raise ValueError("Field session must follow all development dates")
            records[k] = None
            if (
                r["reduced_accuracy"] not in ("", "[]")
                or r["player_dexterity"] != "Right"
            ):
                continue
            values = {
                name: float(r[field]) for name, field in FIELDS.items() if r[field]
            }
            if not all(math.isfinite(v) for v in values.values()):
                raise ValueError("Non-finite TrackMan reference")
            records[k] = values
    if not records:
        raise ValueError("No matching virtual-range session")
    return records


def station(rows, links, records):
    statuses = Counter(row["status"] for row in rows.values())
    stats = defaultdict(list)
    coverage = Counter()
    eligible = passed = 0
    for key, row in rows.items():
        ref = records.get(links[key])
        if ref is None:
            continue
        coverage.update(ref.keys())
        launch = all(name in ref for name in METRICS[:3])
        eligible += int(launch)
        if row["status"] != "read":
            continue
        error = {}
        for name, value in ref.items():
            delta = row["prediction"][name] - value
            error[name] = abs((delta + 180) % 360 - 180 if name == "axis" else delta)
            stats[name].append(error[name])
        if (
            launch
            and error["speed"] <= 3
            and error["loft"] <= 1.5
            and error["direction"] <= 1.5
        ):
            passed += 1
        for name, guess in zip(
            ("carry", "offline"), row["calibratedLanding"], strict=True
        ):
            if name in ref:
                stats["calibrated_" + name].append(abs(guess - ref[name]))
    return dict(
        attempts=len(rows),
        statuses=dict(statuses),
        noReads=len(rows) - statuses["read"],
        unlinked=sum(links[k] is None for k in rows),
        flaggedOrUnsupported=sum(
            links[k] is not None and records[links[k]] is None for k in rows
        ),
        launchEligible=eligible,
        launchPassed=passed,
        referenceCounts=dict(coverage),
        errors={
            name: dict(n=len(e), mae=float(np.mean(e)), p90=float(np.percentile(e, 90)))
            for name, e in stats.items()
        },
    )


def score(predictions, links, export):
    rows = predictions["attempts"]
    if not rows or rows.keys() != links.keys():
        raise ValueError("Link every scheduled attempt, including no-reads")
    records = references(
        export,
        predictions["session"],
        date.fromisoformat(predictions["lastDevelopmentDay"]),
    )
    if {v for v in links.values() if v is not None} != records.keys():
        raise ValueError("Account for every virtual-range measurement in this session")
    if not {row["mode"] for row in rows.values()} <= set(FORMATS):
        raise ValueError("Unknown camera setup")
    if not predictions.get("simultaneous", False) and sum(
        v is not None for v in links.values()
    ) != len(records):
        raise ValueError(
            "Multiple attempts per measurement require simultaneous cameras"
        )
    stations = {}
    for mode in FORMATS:
        subset = {k: r for k, r in rows.items() if r["mode"] == mode}
        ids = [links[k] for k in subset if links[k] is not None]
        if len(ids) != len(set(ids)):
            raise ValueError("Repeated measurement within one station")
        stations[mode] = station(subset, links, records)
    return dict(
        session=predictions["session"],
        frozen=predictions["frozen"],
        measurements=len(records),
        stations=stations,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    subs = parser.add_subparsers(dest="command", required=True)
    run = subs.add_parser("infer")
    run.add_argument("models", type=Path)
    run.add_argument("ledger", type=Path)
    report = subs.add_parser("score")
    report.add_argument("predictions", type=Path)
    report.add_argument("links", type=Path)
    report.add_argument("export", type=Path)
    for command in (run, report):
        command.add_argument("output", type=Path)
    a = parser.parse_args()
    data = (
        infer(a.models, a.ledger)
        if a.command == "infer"
        else score(read(a.predictions), read(a.links), a.export)
    )
    dump(a.output, data)


if __name__ == "__main__":
    main()
