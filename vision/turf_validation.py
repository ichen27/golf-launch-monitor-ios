"""Score observed turf contacts separately from indoor monitor projections."""

import argparse
import csv
import hashlib
import json
import subprocess
from pathlib import Path

import numpy as np

from .course_contact import YARD, _arc_solver, _ground_step

RADIUS = 0.021335
SHA256 = {
    "A": "2bb13a0761f6d813b2d9e3f41e757f6c8ba3e6eafca979dbf53d246538a3dca2",
    "B": "e7b6c01b505888a94b856ef3627af80141a76e41cc415eb994fe7d55351008f7",
}
FIELDS = (
    "entry_ms",
    "start_mm",
    "width_mm",
    "length_mm",
    "depth_mm",
    "volume_cm3",
    "mass_g",
    "carry_m",
    "first_right_m",
    "out_forward_mps",
    "out_up_mps",
    "out_spin_rpm",
    "first_hop_m",
    "runout_m",
    "rest_right_m",
)
IDENTITY = ("event_id", "session_id")


def errors(predicted, measured):
    """Signed bias is prediction minus reference. Do not fill missing results."""
    delta = np.asarray(predicted, float) - np.asarray(measured, float)
    if not delta.size:
        return dict(n=0, mae=None, bias=None, median_abs=None, p90_abs=None)
    if not np.isfinite(delta).all():
        raise ValueError("Non-finite error")
    absolute = np.abs(delta)
    return dict(
        n=len(delta),
        mae=float(absolute.mean()),
        bias=float(delta.mean()),
        median_abs=float(np.median(absolute)),
        p90_abs=float(np.percentile(absolute, 90)),
    )


def bounce_metrics(pred, actual):
    """The observed and predicted spin axes use positive backspin throughout."""
    dv = pred[:, :2] - actual[:, :2]
    backward = pred[:, 0] < 0
    seen = actual[:, 0] < 0
    return dict(
        velocity_error_mps=float(np.linalg.norm(dv, axis=1).mean()),
        forward_mps=errors(pred[:, 0], actual[:, 0]),
        up_mps=errors(pred[:, 1], actual[:, 1]),
        backspin_rpm=errors(pred[:, 2], actual[:, 2]) if pred.shape[1] == 3 else None,
        backward_observed=int(seen.sum()),
        backward_correct=int((seen & backward).sum()),
        backward_false=int((~seen & backward).sum()),
    )


def evaluate_bounces(rows, solver):
    """Route only incoming measurements to the same rebound implementation as RTX."""
    if (
        rows.ndim != 2
        or rows.shape[1] != 6
        or len(rows) == 0
        or not np.isfinite(rows).all()
    ):
        raise ValueError("Expected six columns of finite inbound and outbound data")
    if (rows[:, 0] < 0).any() or (rows[:, 1] >= 0).any():
        raise ValueError("Expected forward, descending shots")
    actual = rows[:, 3:] * [RADIUS, RADIUS, 30 / np.pi]
    result = dict(n=len(rows))
    for surface in ("Fairway", "Green"):
        baseline = []
        current = []
        for u, z, spin in rows[:, :3]:
            u, z = u * RADIUS, z * RADIUS
            hop, surfaces = solver(
                np.array([u, 0, z]), np.array([0, -spin, 0]), surface
            )
            # Compare raw first bounces, before suppression of tiny hops. Mirror
            # the older src/physics.js formula for a signed inbound backspin.
            e, retention, _ = surfaces[surface]
            forward = min(
                u, retention * max(0.07 * u, u + 0.42 * z - 0.28 * spin * RADIUS)
            )
            baseline.append([forward, -e * z])
            current.append(
                [hop["velocity"][0], hop["velocity"][2], -hop["omega"][1] * 30 / np.pi]
            )
        result[surface] = dict(
            standard=bounce_metrics(np.array(baseline), actual),
            rebound=bounce_metrics(np.array(current), actual),
        )
    return result


def launcher_check(solver):
    """Johnson driver setting on a level fairway, compared with the venue range."""
    speed, angle = 64 * 0.44704, np.radians(36)
    v = np.array([speed * np.cos(angle), 0.0, -speed * np.sin(angle)])
    w = np.array([0.0, -2250 * np.pi / 30, 0.0])
    g = 9.80665
    x = 0.0
    # Exact ballistic free hops on a plane, same 1 mm cutoff as course_contact.
    for _ in range(24):
        hop, surfaces = solver(v, w, "Fairway")
        v = np.array(hop["velocity"], dtype=float)
        w = np.array(hop["omega"], dtype=float)
        if v[2] ** 2 < 0.002 * g:
            break
        x += v[0] * 2 * v[2] / g
        v[2] *= -1
    else:
        raise ValueError("Too many hops")
    x += roll_distance(v, w, "Fairway", surfaces["Fairway"][2])
    return dict(
        incoming_mph=64,
        descending_deg=36,
        incoming_rpm=2250,
        simulated_yd=x / YARD,
        published_range_yd=[5, 30],
        interpretation="Johnson launcher setting, five venues. No paired per-shot outputs.",
    )


def roll_distance(v, w, surface, resistance):
    x = 0.0
    for _ in range(240 * 60):
        v, w, ds = _ground_step(
            v, w, np.array([0.0, 0.0, -9.80665]), RADIUS, surface, resistance, 1 / 240
        )
        x += ds[0]
        if not np.any(v):
            return x
    raise ValueError("No rolling stop")


def rolling_check(resistance):
    """Scale check for pure rolling on a level green. No impact or skid."""
    omega = 13.7 * 2 * np.pi
    v = np.array([RADIUS * omega, 0.0, 0.0])
    w = np.array([0.0, omega, 0.0])
    x = roll_distance(v, w, "Green", resistance)
    return dict(
        release_rps=13.7,
        initial_mps=omega * RADIUS,
        simulated_ft=x / (YARD / 3),
        published_green_speeds_ft=[11.25, 12.25],
        interpretation="Unpaired USGA Stimpmeter scale check. No aerial impact.",
    )


def outdoor(arc, folder):
    """Reproduce both publisher campaigns, without fitting to either."""
    results = {}
    with _arc_solver(arc) as solver:
        for name, checksum in SHA256.items():
            source = folder / f"data_campaign{name}.csv"
            if hashlib.sha256(source.read_bytes()).hexdigest() != checksum:
                raise ValueError(f"Expected the original Biber campaign {name} CSV")
            rows = np.loadtxt(source, delimiter=",")
            results[name] = evaluate_bounces(rows, solver)
        _, surfaces = solver(np.array([0.0, 0.0, -1.0]), np.zeros(3), "Green")
        results["roll"] = rolling_check(surfaces["Green"][2])
        results["launcher"] = launcher_check(solver)
    return results


# A values-only pipe keeps the indoor carry and total columns outside the solver.
MONITOR_SCRIPT = """
import { readFileSync } from 'node:fs'
const { simulate, initial, mph, yard, rad } = await import(process.argv[1])
const { groundShot } = await import(process.argv[2])
const rows = JSON.parse(readFileSync(0,'utf8'))
const projected = rows.map(([speed,loft,back,side]) => {
    const input={...initial,engine:'Dimple',speed:speed/mph,loft,direction:0,
        spin:Math.hypot(back,side),axis:Math.atan2(side,back)/rad,wind:0,surface:'Fairway'}
    const base=simulate(input,{density:1.184,windFactor:()=>1})
    const next=groundShot(input,base)
    return [base.carry*yard,base.total*yard,next.total*yard]
})
console.log(JSON.stringify(projected))
"""


def monitor(arc, manifest):
    with manifest.open(encoding="utf-8-sig") as f:
        reader = csv.DictReader(f)
        rows = list(reader)
    keys = (
        "ball_mps",
        "launch_deg",
        "backspin_rpm",
        "sidespin_rpm",
        "carry_m",
        "total_m",
    )
    required = ("shot", "golfer", "club", *keys)
    if not set(required).issubset(reader.fieldnames or ()) or any(
        None in row or any(row[k] is None for k in required) for row in rows
    ):
        raise ValueError("Incomplete monitor CSV")
    if (
        not rows
        or len({r["shot"].strip() for r in rows}) != len(rows)
        or not all(r["shot"].strip() and r["golfer"].strip() for r in rows)
    ):
        raise ValueError("Need unique nonempty monitor attempt IDs and golfer IDs")
    if any(r["club"] != "7-iron" for r in rows):
        raise ValueError("Expected a 7-iron monitor selection")
    usable = [r for r in rows if all(r[k].strip() for k in keys)]
    values = np.array([[float(r[k]) for k in keys] for r in usable])
    if not usable or not np.isfinite(values).all():
        raise ValueError("Expected complete finite monitor rows")
    paths = [
        (arc / k).resolve(strict=True).as_uri()
        for k in ("src/physics.js", "packages/physics/ground.js")
    ]
    pipe = subprocess.run(
        ["node", "--input-type=module", "-e", MONITOR_SCRIPT, *paths],
        input=json.dumps(values[:, :4].tolist(), allow_nan=False),
        capture_output=True,
        check=True,
        text=True,
        timeout=90,
    )
    predicted = np.array(json.loads(pipe.stdout), dtype=float)
    if predicted.shape != (len(values), 3) or not np.isfinite(predicted).all():
        raise ValueError("Invalid flight return")
    carry, old, current = predicted.T / YARD
    observed, total = values[:, 4:].T / YARD
    result = dict(
        attempts=len(rows),
        scored=len(usable),
        golfers=len({r["golfer"].strip() for r in usable}),
        carry_yd=errors(carry, observed),
        source="Indoor monitor estimates with supplied launch and spin. No observed outdoor landings.",
    )
    for name, end in [("standard", old), ("rebound", current)]:
        result[name] = dict(
            total_yd=errors(end, total), runout_yd=errors(end - carry, total - observed)
        )
    return result


def read_sheet(path, columns):
    with path.open(encoding="utf-8-sig", newline="") as f:
        reader = csv.DictReader(f)
        if reader.fieldnames != list(columns):
            raise ValueError(f"Unexpected columns in {path}")
        rows = {}
        for row in reader:
            if None in row or None in row.values():
                raise ValueError("Malformed row")
            event = row["event_id"].strip()
            if not event or event in rows or not row["session_id"].strip():
                raise ValueError("Require session and globally unique event IDs")
            for k in columns[2:]:
                value = row[k].strip()
                row[k] = float(value) if value else None
                if row[k] is not None and not np.isfinite(row[k]):
                    raise ValueError("Use an empty field for missing data")
            if columns != IDENTITY:
                for k in (
                    "width_mm",
                    "length_mm",
                    "depth_mm",
                    "volume_cm3",
                    "mass_g",
                    "carry_m",
                ):
                    if row[k] is not None and row[k] < 0:
                        raise ValueError(f"Negative {k}")
            rows[event] = row
    return rows


def score(folder):
    roster = read_sheet(folder / "roster.csv", IDENTITY)
    if not roster:
        raise ValueError("No roster")
    measured, predicted = [
        read_sheet(folder / name, IDENTITY + FIELDS)
        for name in ("measured.csv", "predicted.csv")
    ]
    for table in [measured, predicted]:
        for event, row in table.items():
            if event not in roster or row["session_id"] != roster[event]["session_id"]:
                raise ValueError("Attempt not in this session's roster")
    result = dict(
        attempts=len(roster),
        sessions=len({r["session_id"] for r in roster.values()}),
        fields={},
    )
    for field in FIELDS:
        labels = {e: r[field] for e, r in measured.items() if r[field] is not None}
        returns = {e: r[field] for e, r in predicted.items() if r[field] is not None}
        both = sorted(labels.keys() & returns.keys())
        result["fields"][field] = dict(
            measured=len(labels),
            returned=len(returns),
            missing_predictions=len(labels) - len(both),
            **errors([returns[i] for i in both], [labels[i] for i in both]),
        )
    return result


def templates(folder):
    folder.mkdir(parents=True, exist_ok=False)
    for name in ("roster", "measured", "predicted"):
        with (folder / f"{name}.csv").open("x", newline="") as f:
            csv.writer(f).writerow(IDENTITY if name == "roster" else IDENTITY + FIELDS)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    cmd = p.add_subparsers(dest="action", required=True)
    bench = cmd.add_parser("benchmark")
    bench.add_argument("arc", type=Path)
    bench.add_argument("folder", type=Path)
    bench.add_argument("--monitor", type=Path)
    for action in ("templates", "score"):
        cmd.add_parser(action).add_argument("folder", type=Path)
    args = p.parse_args()
    if args.action == "templates":
        templates(args.folder)
        return
    if args.action == "score":
        report = score(args.folder)
    else:
        report = dict(
            bounce=outdoor(args.arc, args.folder),
            sha256={
                str(name): hashlib.sha256((args.arc / name).read_bytes()).hexdigest()
                for name in ("src/physics.js", "packages/physics/ground.js")
            },
        )
        if args.monitor:
            report["monitor"] = monitor(args.arc, args.monitor)
            report["sha256"]["manifest"] = hashlib.sha256(
                args.monitor.read_bytes()
            ).hexdigest()
    print(json.dumps(report, allow_nan=False, indent=2))


if __name__ == "__main__":
    main()
