"""Audit private timing transfers onto the procedural golfer, locally."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import csv
from collections import Counter
from pathlib import Path

import numpy as np

from vision.engine_video import read_events
from vision.omni_library import hand_landmarks, write_table
from vision.omni_mocap import (
    load_track,
    match_timing,
    phase_clock,
    reference_arc,
    retarget,
)
from vision.omni_scenes import assignments, export_motion, prepare_scene


def compare(swing, rows):
    """Check all clocks on one sampled path. Keep refusals in the denominator."""
    source, _ = reference_arc(swing)
    # Dense path cache in original time. Sample the warped path back at 240 Hz
    # and re-detect every landmark instead of treating the fitted knots as truth.
    dense = np.linspace(-1.8, 0, 865)
    h = np.array([(j["grip"] - j["pelvis"])[2] for j, _ in map(swing.body, dense)])
    grid = np.linspace(-1, 0, 241)
    checks = []
    for row in rows:
        check = dict(shot=row["shot"], group_id=row["group_id"], status="review_only")
        checks.append(check)
        if row["usage"] != "development":
            continue
        target = np.array(
            [float(row[k]) for k in ("rise_half_s", "apex_s", "fall_half_s")]
        )
        try:
            clock = phase_clock(source[:2], target[:2])
        except ValueError:
            check.update(status="tempo_limit")
            continue
        sampled = np.interp([clock(t) for t in grid], dense, h)
        actual, _ = hand_landmarks(grid, sampled)
        check.update(status="matched")
        for label, a, b, ref in zip(
            ("rise", "apex", "fall"), source, actual, target, strict=True
        ):
            check[label + "_original_error_ms"] = round(float(1000 * (a - ref)), 3)
            check[label + "_matched_error_ms"] = round(float(1000 * (b - ref)), 3)
    return checks


def pilot(events, arc, manifest):
    row = assignments(events)[71]
    if row["split"] != "train" or row["club"] != "7i" or row["control"]:
        raise ValueError("Expected the development 7 iron")
    row["scene"].update(
        environment="simulator", ground="mat", ball="orange", lighting="warm-led"
    )
    event = next(e for e in events if e["id"] == row["event"])
    plan, _, base = prepare_scene(
        event,
        row,
        arc,
        8,
        fidelity=True,
        review=True,
        motion_profile="measured",
        fit_arms=True,
    )
    if not plan["interaction"]["training_ok"] or plan["lie"]["variant"] != "original":
        raise ValueError("Unexpected lie or impact")
    # Self-contained studio stage. Skip venue maps and proprietary character.
    plan.pop("venue")
    plan.pop("tailored")
    plan["smooth_grip"] = True
    return plan, retarget(base, load_track(manifest))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("events", "arc", "manifest", "library"):
        parser.add_argument(key, type=Path)
    parser.add_argument("--stage", action="append", default=[], metavar="SHOT")
    args = parser.parse_args()
    with (args.library / "swings.csv").open(newline="") as src:
        rows = list(csv.DictReader(src))
    plan, swing = pilot(read_events(args.events), args.arc, args.manifest)
    checks = compare(swing, rows)
    write_table(args.library / "timing.csv", checks)
    print(Counter(r["status"] for r in checks))
    for shot in args.stage:
        import re

        from vision.omni_grasp import prepare

        if not re.fullmatch(r"[A-Za-z0-9_-]+", shot):
            parser.error("Invalid take name")
        (row,) = [r for r in rows if r["shot"] == shot]
        driven = match_timing(swing, row)
        path = args.library / "stages"
        path.mkdir(exist_ok=True)
        if shot == args.stage[0]:
            prepare(path / "grasp.npz")
        export_motion(plan, driven, path / (shot + ".usdc"))


if __name__ == "__main__":
    main()
