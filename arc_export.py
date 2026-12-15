"""Export private Dimple replays and a separate coverage ledger for Arc Lab."""

import argparse
import csv
import json
import math
import os
import re
import subprocess
from pathlib import Path

import numpy as np

from flight import launch

ROOT = Path(__file__).resolve().parent
YARD = 0.9144
CLUB = re.compile(r"driver|[1-9][- ](?:iron|wood|hybrid)|[PGSL]W(?: \d{2}°)?", re.I)


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def destination(path):
    # A private output must never replace a recording or an earlier report.
    path = path.resolve()
    if path.is_relative_to(ROOT) and not path.is_relative_to(ROOT / "private"):
        raise ValueError("Use private/ or an output outside the checkout")
    if path.exists():
        raise FileExistsError(path)
    if not path.parent.is_dir():
        raise FileNotFoundError(path.parent)
    return path


def write_private(path, data):
    path = destination(path)
    body = json.dumps(data, allow_nan=False, separators=(",", ":"), ensure_ascii=False)
    with open(
        path, "x", encoding="utf8", opener=lambda p, f: os.open(p, f, 0o600)
    ) as f:
        f.write(body)


def render(**payload):
    proc = subprocess.run(
        ["node", ROOT / "course/arc_export.js"],
        input=json.dumps(payload, allow_nan=False),
        text=True,
        stdout=subprocess.PIPE,
        check=True,
    )
    return json.loads(proc.stdout)


def roster(path, first, last):
    """Keep exactly one entry per reference attempt, including unmatched ones."""
    rows = {}
    with path.open(encoding="utf-8-sig", newline="") as f:
        for r in csv.DictReader(f):
            if not r["trackman_no"]:  # Dimple-only clips are not reference attempts.
                continue
            number = int(r["trackman_no"])
            if first <= number <= last:
                if number in rows or r["match_status"] not in ("Matched", "Unmatched"):
                    raise ValueError("Duplicate or out-of-session attempt")
                rows[number] = r
    if first < 1 or last < first or len(rows) != last - first + 1:
        raise ValueError("Incomplete reference attempt window")
    ids = [r["tm_measurement_id"] for r in rows.values()]
    if not all(ids) or len(set(ids)) != len(rows):
        raise ValueError("Missing or duplicate measurement ID")
    attempts = []
    for n, r in sorted(rows.items()):
        matched = r["match_status"] == "Matched"
        if matched != bool(r["dimple_no"]):
            raise ValueError("Inconsistent pairing")
        result = r["dimple_result"]
        if matched and result not in {"Estimate", "Check speed", "No read"}:
            raise ValueError("Unknown capture result")
        attempts.append(
            dict(
                attempt=n,
                replay=int(r["dimple_no"]) if matched else None,
                original=result if matched else "Unmatched",
                launch_read=matched and bool(r["dimple_ball_mph"]),
                spin_read=matched and bool(r["dimple_spin_rpm"]),
            )
        )
    return attempts, rows


def pairs(args, attempts, rows):
    # The binary replay has no IDs. Require independent agreement with both
    # blocks in the archived comparison before assigning its rows to clips.
    raw = [s["measurement"] for s in read(args.trackman)["strokes"]]
    lookup = {s["id"]: s for s in raw}
    if len(lookup) != len(raw) or any(
        r["tm_measurement_id"] not in lookup for r in rows.values()
    ):
        raise ValueError("Missing or duplicate source measurement")
    matched = sorted(
        (a["replay"], a["attempt"]) for a in attempts if a["replay"] is not None
    )
    n = len(matched)
    if not n or len({i for i, _ in matched}) != n or matched[0][0] < 1:
        raise ValueError("Expected unique positive replay numbers")
    truth = []
    for _, number in matched:
        m = lookup[rows[number]["tm_measurement_id"]]
        truth.append(
            [
                m["ballSpeed"] / 0.44704,
                m["launchAngle"],
                m["launchDirection"],
                m["spinRate"],
                m["spinAxis"],
                m["carry"] / YARD,
                m["carrySide"] / YARD,
            ]
        )
    truth = np.asarray(truth, dtype=float)
    x = np.load(args.replay, allow_pickle=False)[:, :5]
    launch(x)
    launch(truth[:, :5])
    if (
        not np.isfinite(truth).all()
        or np.any(truth[:, 5] > 2000)
        or np.any(truth[:, 5] < np.abs(truth[:, 6]))
    ):
        raise ValueError("Invalid reference landing")
    with np.load(args.archive, allow_pickle=False) as data:
        if not (
            len(x) == n
            and np.array_equal(data["x"][-2 * n :], np.vstack([truth[:, :5], x]))
            and np.array_equal(data["y"][-2 * n :, :2], np.tile(truth[:, 5:], (2, 1)))
        ):
            raise ValueError(
                "Replay or reference rows disagree with the frozen comparison"
            )
    records = []
    for (clip, number), shot, target in zip(matched, x, truth, strict=True):
        club = rows[number]["club"].strip()
        if not CLUB.fullmatch(club):
            club = "Shot"
        spin, axis, carry, offline = target[3:]
        records.append(
            dict(
                name=f"{club} · #{clip}",
                launch=shot.tolist(),
                reference=dict(
                    speed=target[0],
                    loft=target[1],
                    direction=target[2],
                    spin=spin,
                    axis=axis,
                    carry=carry,
                    offline=offline,
                ),
            )
        )
    return render(aero=read(args.profile), pairs=records)


def errors(shot, target):
    _, x, y, _, _ = shot["path"][shot["first"]]
    carry, right = target["carry"], target["offline"]
    forward = math.sqrt(carry**2 - right**2)
    return dict(
        landing_miss_yd=math.hypot(x / YARD - forward, y / YARD - right),
        carry_error_yd=math.hypot(x, y) / YARD - carry,
        offline_error_yd=y / YARD - right,
    )


def diagnose(attempts, tests):
    matched = sorted(
        (a for a in attempts if a["replay"] is not None), key=lambda a: a["replay"]
    )
    summary = dict(
        attempts=len(attempts),
        matched=len(matched),
        unmatched=len(attempts) - len(matched),
        original_launch=sum(a["launch_read"] for a in attempts),
        original_spin=sum(a["spin_read"] for a in attempts),
        original_no_read=sum(a["original"] == "No read" for a in attempts),
    )
    for arm in ("pinned", "current", "trackman"):
        for row, test in zip(matched, tests, strict=True):
            row[arm] = errors(test[arm], test["reference"])
        miss = [r[arm]["landing_miss_yd"] for r in matched]
        summary[arm] = dict(
            mean_miss_yd=float(np.mean(miss)),
            within_5yd=sum(m <= 5 for m in miss),
            carry_mae_yd=float(
                np.mean([abs(r[arm]["carry_error_yd"]) for r in matched])
            ),
            offline_mae_yd=float(
                np.mean([abs(r[arm]["offline_error_yd"]) for r in matched])
            ),
        )
    summary["improved"] = sum(
        a["current"]["landing_miss_yd"] < a["pinned"]["landing_miss_yd"]
        for a in matched
    )
    return dict(summary=summary, attempts=attempts)


def saved_game(path):
    shot = read(path)
    game = shot.get("game")
    if (
        shot.get("mapID") not in {"range", "cove-pins", "closest-to-pin"}
        or not game
        or game["source"] not in {"preset", "capture", "csv", "manual"}
        or game["land"] not in {"fairway", "green"}
        or game["wind"] != 0
        or not 2 <= len(game["trace"]) <= 3000
    ):
        raise ValueError("Expected a saved still-air range or pin game")
    fields = ("speed", "loft", "direction", "spin", "axis")
    conditions = {k: game["launch"][k] for k in fields}
    if not all(type(v) in (float, int) for v in conditions.values()):
        raise ValueError("Expected numerical saved launch values")
    launch(list(conditions.values()))
    keys = ("source", "land", "trace", "hang", "aim")
    return dict(launch=conditions, **{key: game[key] for key in keys})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="mode", required=True)
    compare = modes.add_parser(
        "paired", help="compare frozen replay with reference spin"
    )
    for item in ("crosswalk", "trackman", "archive", "replay", "profile", "ledger"):
        compare.add_argument("--" + item, type=Path, required=True)
    compare.add_argument(
        "--window", nargs=2, type=int, required=True, metavar=("FIRST", "LAST")
    )
    saved = modes.add_parser(
        "saved", help="read level range or pin game traces from shot.json"
    )
    saved.add_argument("shots", nargs="+", type=Path)
    for mode in (compare, saved):
        mode.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.mode == "paired":
        if destination(args.ledger) == destination(args.out):
            parser.error("Use separate paths for the attempt ledger and tests")
        attempts, rows = roster(args.crosswalk, *args.window)
        tests = pairs(args, attempts, rows)
        report = diagnose(attempts, tests)
        write_private(args.ledger, report)
        print(json.dumps(report["summary"], indent=2))
    else:
        tests = render(saved=[saved_game(p) for p in args.shots])
    write_private(args.out, tests)


if __name__ == "__main__":
    main()
