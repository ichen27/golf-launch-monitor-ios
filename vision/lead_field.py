"""Replay a frozen temporal detector on real Lead video, score separately.

This is a Main-lens transfer diagnostic, with existing event markers and
mat/drop camera calibration shared by both detectors. It cannot certify live
trigger recall, calibration, or Ultra Wide performance.
"""

import argparse
import csv
import hashlib
import json
from collections import Counter
from pathlib import Path

import numpy as np

from vision import model_source
from vision.flight_field import METRICS, TIMEBASE, paired, roster, window
from vision.flight_study import digest, geometry
from vision.lead_club import speed_mph, summarize
from vision.lead_temporal_score import play_status
from vision.native_detector import bridge


def observe_lead(observe, frames, times, mount, rest, readout):
    """Match the live target-left reflection, including both returned tracks."""
    x, _, z = mount["rest"]
    dx, _, dz = mount["forward"]
    if z + 0.1 * dz <= 0.001 or dx * z >= dz * x:
        return observe(frames, times, rest, readout)
    mirrored = [959 - rest[0], *rest[1:]]
    tracks = observe(frames[:, :, ::-1], times, mirrored, readout)
    return [
        [[t, 959 - u, v, d, score] for t, u, v, d, score in track] for track in tracks
    ]


def predict(events, baseline, movies, binary, weights, solver, output, readout_ms=0):
    if not 0 <= readout_ms <= 1000 / 240:
        raise ValueError("Expected a within-frame readout")
    model_source.verify_model(weights, model_source.LEAD)
    panel = roster(events)
    prior = json.loads(baseline.read_bytes())
    selected = {r["id"]: (r, fit) for r, fit in prior if r["view"] == "lead"}
    if len(selected) != len([1 for r, _ in prior if r["view"] == "lead"]):
        raise ValueError("Ambiguous Lead geometry")
    rows, requests, pending = [], [], []
    with bridge(binary, weights) as observe:
        for entry in panel:
            if entry["view"] != "lead":
                continue
            r, fit = selected.pop(entry["id"])
            if any(r[key] != value for key, value in entry.items()):
                raise ValueError("Replay uses a different field panel")
            movie = movies / entry["file"]
            if digest(movie.with_name("capture.json")) != r["setup_sha256"]:
                raise ValueError("Camera setup changed")
            frames, pts = window(movie, r["marker"], np.array(r["pts"]), before=12)
            if (
                hashlib.sha256(np.ascontiguousarray(frames[10:])).hexdigest()
                != r["luma_sha256"]
            ):
                raise ValueError("Source frames changed")
            item = dict(
                id=r["id"], original=fit, club=[], temporal={"result": "clockGap"}
            )
            rows.append(item)
            if np.any(np.abs(np.diff(pts) - TIMEBASE / 240) > TIMEBASE / 480):
                continue
            mount = {
                k: r["input"][k]
                for k in ("id", "height", "forward", "up", "focal", "rest")
            }
            f = mount["focal"]
            x, y, z = mount["rest"]
            rest = [479.5 + f * x / z, 269.5 - f * y / z, 0.04267 * f / z]
            if not np.allclose(
                rest[:2],
                r["prior"][0][:2] if r["prior"] else [entry["x"], entry["y"]],
                atol=0.01,
            ):
                raise ValueError("Rest coordinate mismatch")
            # Zero matches the archived detector. Three is the live timing sensitivity check.
            ball, club = observe_lead(
                observe, frames, pts / TIMEBASE, mount, rest, readout_ms / 1000
            )
            item.update(club=club, ball=ball, setup=mount)
            pending.append(item)
            requests.append(dict(mount, observations=ball, diagnostics=True))
    if selected or not rows:
        raise ValueError("Incomplete Lead panel")
    for item, answer in zip(pending, geometry(solver, requests), strict=True):
        item["temporal"] = answer
        item["estimated_club_mph"] = (
            speed_mph(item["club"], item["setup"], answer["impact"])
            if play_status(answer) == "resolved"
            else None
        )
    archive = dict(
        readout_ms=readout_ms,
        panel=panel,
        rows=rows,
        weights=digest(weights),
        detector=digest(binary),
        solver=digest(solver),
        baseline=digest(baseline),
    )
    with output.open("x") as stream:
        json.dump(archive, stream, allow_nan=False)


def metrics(rows, ref, name):
    errors, misses = [], Counter()
    for row in rows:
        trial = row[name]
        status = play_status(trial)
        if status != "resolved":
            misses[trial.get("issue") or status] += 1
            continue
        diff = (
            np.array([trial[k] for k in ("mph", "elevation", "direction")])
            - ref[row["id"]]
        )
        if not np.isfinite(diff).all():
            raise ValueError("Nonfinite measurement")
        diff[2] = (diff[2] + 180) % 360 - 180
        errors.append(np.abs(diff))
    return dict(
        attempts=len(rows),
        reads=len(errors),
        misses=misses,
        within_all=sum(bool(np.all(e <= [3, 1.5, 1.5])) for e in errors),
        mae_mph_launch_direction=np.mean(errors, axis=0).round(3).tolist()
        if errors
        else None,
    )


def score(predictions, csv_file):
    archive = json.loads(predictions.read_bytes())
    with csv_file.open(encoding="utf-8-sig", newline="") as stream:
        matches = list(csv.DictReader(stream))
        ref = {
            event["id"]: np.array([float(match[k]) for k in METRICS])
            for event, match in paired(archive["panel"], matches)
            if event["view"] == "lead"
        }
    rows = archive["rows"]
    if len(rows) != len(ref) or set(ref) != {r["id"] for r in rows}:
        raise ValueError("Missing or duplicate Lead prediction")
    methods = ("original", "temporal")
    shared = [r for r in rows if all(play_status(r[k]) == "resolved" for k in methods)]
    fast = [r for r in rows if ref[r["id"]][0] >= 75]
    results = {
        subset: {k: metrics(group, ref, k) for k in methods}
        for subset, group in (
            ("all", rows),
            ("both_read", shared),
            ("at_least_75_mph", fast),
        )
    }
    return dict(
        results,
        readout_ms=archive.get("readout_ms", 0),
        experimental_club_speed=summarize(
            [
                (
                    r.get("estimated_club_mph")
                    if play_status(r["temporal"]) == "resolved"
                    else None,
                    float(value)
                    if (value := matches[r["id"] - 1].get("tm_club_mph"))
                    else None,
                )
                for r in rows
            ]
        ),
        weights=archive["weights"],
        predictions=digest(predictions),
        attempts_with_three_club_points=sum(len(r["club"]) >= 3 for r in rows),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="mode", required=True)
    run = sub.add_parser("predict")
    for name in (
        "events",
        "baseline",
        "movies",
        "binary",
        "weights",
        "solver",
        "output",
    ):
        run.add_argument(name, type=Path)
    run.add_argument("--readout-ms", type=float, default=0)
    test = sub.add_parser("score")
    test.add_argument("predictions", type=Path)
    test.add_argument("csv_file", type=Path)
    args = vars(parser.parse_args())
    if args.pop("mode") == "predict":
        predict(**args)
    else:
        print(json.dumps(score(**args), indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
