"""Private MultiSenseGolf motion audit. No footage or motion enters the scene generator.

Use the front camera's approximate impact annotation as zero. Joint 12 is
treated as the head proxy in the 21-joint skeleton. The peak of the hand
midpoint does not establish either the club's transition or exact contact.
"""

import argparse
import csv
import json
from collections import Counter
from pathlib import Path

import numpy as np

STREAM = "pns-joint-root-relative-position/cm-values"


def measure(seconds, data, impact):
    """Screen one record and describe hip-relative movement in the preceding second."""
    t = np.asarray(seconds, dtype=float).reshape(-1) - float(impact)
    x = np.asarray(data, dtype=float)
    if x.shape != (len(t), 63):
        return {"rejected": "bad_shape"}
    if len(t) < 2 or not np.isfinite(t).all() or np.any(np.diff(t) < 0):
        return {"rejected": "bad_clock"}
    # No reliable order or interpolation anchor within a group of tied samples.
    ties = np.diff(t) == 0
    remove = np.r_[ties, False] | np.r_[False, ties]
    row = {"dropped_rows": int(remove.sum())}
    t = t[~remove]
    if len(t) < 2 or t[0] > -1 or t[-1] < 0:
        return dict(row, rejected="short_window")
    window = slice(t.searchsorted(-1, side="right") - 1, t.searchsorted(0) + 1)
    t = t[window]
    row["max_gap_ms"] = round(float(np.max(np.diff(t)) * 1000), 3)
    if np.diff(t).max() > 0.050001 or np.min(np.abs(t)) > 0.025001:
        return dict(row, rejected="clock_gap")

    # Work in centimetres, with Y vertical. Subtract the hip explicitly:
    # these files can contain nonzero hip positions despite the stream name.
    joints = x[~remove][window].reshape(-1, 21, 3)
    head, left, right = (joints[:, k] - joints[:, 0] for k in (12, 16, 20))
    hands = (left + right) / 2
    separation = np.linalg.norm(left - right, axis=1)
    # Broad diagnostic screens, not population limits or calibration targets.
    if (
        not np.isfinite(joints).all()
        or np.any((head[:, 1] < 15) | (head[:, 1] > 100))
        or np.max(np.linalg.norm(hands, axis=1)) > 150
        or np.max(separation) > 40
    ):
        return dict(row, rejected="implausible_pose")

    # Weight time uniformly despite bursty sampling. Never interpolate across
    # a missing window. Report peak time at the nearest observed sample.
    grid = np.linspace(-1, 0, 101)
    heights = np.interp(grid, t, hands[:, 1])
    horizontal = np.column_stack([np.interp(grid, t, head[:, k]) for k in (0, 2)])
    sway = np.linalg.norm(horizontal[:, None] - horizontal, axis=2).max()
    spacing = np.median(np.interp(grid, t, separation))
    if not 2 <= spacing <= 30 or np.ptp(heights) < 10:
        return dict(row, rejected="implausible_motion")
    within = (t >= -1) & (t <= 0)
    y = hands[within, 1]
    peak = int(np.argmax(y))
    if peak in (0, len(y) - 1):
        return dict(row, rejected="boundary_peak")
    return dict(
        row,
        metrics=dict(
            hand_peak_before_ms=round(float(-1000 * t[within][peak]), 1),
            hand_peak_above_hip_cm=round(float(y[peak]), 2),
            hand_vertical_range_cm=round(float(np.ptp(heights)), 2),
            head_horizontal_span_cm=round(float(sway), 2),
            median_hand_separation_cm=round(float(spacing), 2),
        ),
    )


def _record(root, row):
    import h5py

    if not row["imc_file"] or not row["front_impact_unix_s"]:
        return {"rejected": "missing_source"}
    try:
        path = (root / row["imc_file"]).resolve()
        if not path.is_relative_to(root):
            return {"rejected": "outside_dataset"}
        with h5py.File(path, "r") as file:
            stream = file[STREAM]
            return measure(
                stream["time_s"][:], stream["data"][:], row["front_impact_unix_s"]
            )
    except (KeyError, OSError, ValueError):
        return {"rejected": "unreadable_source"}


def _distribution(records):
    kept = [r["metrics"] for r in records if "metrics" in r]
    return dict(
        attempts=len(records),
        accepted=len(kept),
        declined=Counter(r["rejected"] for r in records if "rejected" in r),
        p10_p50_p90={
            key: np.percentile([m[key] for m in kept], [10, 50, 90]).round(2).tolist()
            for key in (kept[0] if kept else {})
        },
    )


def _measure_rig(swing):
    # Reuse the reference definitions. Modelled anatomy and nominal impact
    # are only proxies for the inertial landmarks and camera annotation.
    times = np.linspace(-1, 0, 241)
    data = np.zeros((len(times), 21, 3))
    for i, t in enumerate(times):
        joints, _ = swing.body(t)
        for k, part in (
            (0, "pelvis"),
            (12, "head"),
            (16, "leftWrist"),
            (20, "rightWrist"),
        ):
            # Z-up metres to Y-up centimetres. Horizontal span is unsigned.
            data[i, k] = 100 * np.asarray(joints[part])[[0, 2, 1]]
    return measure(times, data.reshape(len(times), 63), 0)


def training_iron(events, arc, *, original=False):
    """Summarize training 7-iron strikes once each. No captures or model fitting."""
    from vision.engine_video import read_events
    from vision.omni_scenes import assignments, setup

    roster = read_events(events)
    shots = {e["id"]: e for e in roster}
    records = []
    for row in assignments(roster):
        if row["split"] == "train" and row["club"] == "7i" and not row["control"]:
            swing, _ = setup(shots[row["event"]], row, arc)
            if original:
                swing.delay = swing.drop = 0.0
            records.append(_measure_rig(swing))
    report = _distribution(records)
    report["scope"] = (
        "Unpaired synthetic 7-iron training strikes, sampled at 240 Hz. Model wrist and "
        "head locations approximate the reference landmarks. Simulated contact and "
        "annotated impact have different timing uncertainty. Descriptive only."
    )
    return report


def audit(manifest):
    """Return an aggregate report and separate local per-shot diagnostics."""
    records = {}
    golfers = set()
    with manifest.open(encoding="utf-8-sig", newline="") as csv_file:
        for row in csv.DictReader(csv_file):
            shot = row["shot"]
            if not shot or shot in records or not row["golfer"]:
                raise ValueError("Expected unique shot IDs and golfer groups")
            result = _record(manifest.resolve().parent, row)
            records[shot] = result
            if "metrics" in result:
                golfers.add(row["golfer"])
    drops = [r.get("dropped_rows", 0) for r in records.values()]
    summary = _distribution(records.values())
    summary.update(
        accepted_groups=len(golfers),
        records_with_ties=sum(n > 0 for n in drops),
        samples_dropped_for_ties=sum(drops),
    )
    return summary, records


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("output", type=Path, help="New private directory outside Git")
    parser.add_argument("--events", type=Path, help="Optional omni_events.mjs roster")
    parser.add_argument(
        "--arc", type=Path, help="Arc Lab checkout for the rig comparison"
    )
    args = parser.parse_args()
    if bool(args.events) != bool(args.arc):
        parser.error("Pass both --events and --arc for the synthetic comparison")
    summary, details = audit(args.manifest)
    if args.events:
        summary["original_training_iron"] = training_iron(
            args.events, args.arc, original=True
        )
        summary["training_iron"] = training_iron(args.events, args.arc)
    args.output.mkdir(parents=True, mode=0o700, exist_ok=False)
    for name, report in (("summary", summary), ("by-shot", details)):
        (args.output / f"{name}.json").write_text(
            json.dumps(report, indent=2, allow_nan=False) + "\n", encoding="utf-8"
        )
    print(json.dumps(summary, allow_nan=False))


if __name__ == "__main__":
    main()
