"""Compare two swing_orbit motion exports to one normalized swing_source take.

python -m vision.swing_fidelity verified.npz old.csv new.csv fidelity.json
"""

import argparse
import csv
import json
from pathlib import Path

import numpy as np

from vision.swing_axis import FPS, bend, turn
from vision.video_swing_rig import _NAMES


def body_metrics(xyz):
    """Use the same projected angles as the viewer, computed from positions."""
    if xyz.shape != (len(xyz), len(_NAMES), 3) or not np.isfinite(xyz).all():
        raise ValueError("Expected finite 21-joint poses in metres")

    def yaw(i, j):
        span = xyz[:, i] - xyz[:, j]
        if np.any(np.hypot(span[:, 0], span[:, 2]) < 1e-7):
            raise ValueError("Undefined horizontal turn")
        angle = turn(span)
        return angle - angle[0]

    shoulders = xyz[:, [6, 10]]
    elbows = xyz[:, [7, 11]]
    wrists = xyz[:, [8, 12]]
    upper, lower = elbows - shoulders, wrists - elbows
    lead, trail = (bend(upper[:, i], lower[:, i]) for i in (0, 1))
    # Normalize each track once. A bent elbow shortens the reach but not the arm.
    arm = (np.linalg.norm(upper, axis=2) + np.linalg.norm(lower, axis=2)).mean()
    spine = shoulders.mean(1) - xyz[:, 0]
    if np.any(np.hypot(spine[:, 2], spine[:, 1]) < 1e-7):
        raise ValueError("Undefined spine lean")
    return {
        "pelvis_deg": yaw(13, 17),
        "shoulders_deg": yaw(6, 10),
        "spine_deg": np.degrees(np.arctan2(spine[:, 2], spine[:, 1])),
        "lead_deg": lead,
        "trail_deg": trail,
        "wrist_arm_lengths": (wrists - shoulders).mean(1) / arm,
    }


def speeds(points, clock, hit):
    """Model-only speeds via centered differences at all interior keys."""
    if not np.isfinite(points).all():
        raise ValueError("Nonfinite motion")
    velocity = (points[2:] - points[:-2]) * (FPS / 2)
    speed = np.linalg.norm(velocity, axis=1)
    peak = int(speed.argmax())
    return {
        "peak_mps": float(speed[peak]),
        "peak_ms_from_p7": float(clock[peak + 1] * 1000),
        "p7_mps": float(speed[hit - 1]),
    }


def load_export(path, clock, hit):
    with path.open(newline="", encoding="utf-8") as f:
        rows = list(csv.DictReader(f))
    if len(rows) != len(clock) or any(
        int(row["key"]) != i for i, row in enumerate(rows)
    ):
        raise ValueError("Expected one ordered export row per source key")
    times = np.array([float(row["relative_s"]) for row in rows])
    # Browser export rounds seconds to seven places.
    if not np.allclose(times, clock, atol=5.1e-8, rtol=0):
        raise ValueError("Export clock does not match the normalized take")
    for label, index in (("P1", 0), ("P7", hit), ("P10", len(clock) - 1)):
        if [i for i, row in enumerate(rows) if row["position"] == label] != [index]:
            raise ValueError(f"Expected {label} at key {index}")
    columns = [f"{name}_{axis}_m" for name in _NAMES for axis in "xyz"]
    xyz = np.array([[float(row[k]) for k in columns] for row in rows])
    body = xyz.reshape(len(rows), len(_NAMES), 3)
    head = np.array([[float(row[f"Clubhead_{a}_m"]) for a in "xyz"] for row in rows])
    return body_metrics(body), {
        "left_wrist": speeds(body[:, 8], clock, hit),
        "right_wrist": speeds(body[:, 12], clock, hit),
        "clubhead": speeds(head, clock, hit),
    }


def compare(source, previous, revised):
    with np.load(source, allow_pickle=False) as data:
        clock, xyz = data["t"], data["xyz"]
    if clock.ndim != 1 or len(clock) < 3 or len(clock) != len(xyz):
        raise ValueError("Incomplete source clock or poses")
    hit = int(np.argmin(abs(clock)))
    if hit in (0, len(clock) - 1) or not np.allclose(
        clock, (np.arange(len(clock)) - hit) / FPS, atol=1e-8, rtol=0
    ):
        raise ValueError("Expected normalized 240 Hz clock with interior strike key")
    reference = body_metrics(xyz)
    tracks, kinematics = {}, {}
    for name, path in (("previous", previous), ("revised", revised)):
        tracks[name], kinematics[name] = load_export(path, clock, hit)
    spans = {
        "all": slice(None),
        "through_p7": slice(hit + 1),
        "after_p7": slice(hit + 1, None),
        "p7": slice(hit, hit + 1),
        "p10": slice(-1, None),
    }
    segments = {part: {"keys": len(clock[span])} for part, span in spans.items()}
    for name, track in tracks.items():
        errors = {}
        for metric, src in reference.items():
            delta = track[metric] - src
            errors[metric] = (
                np.linalg.norm(delta, axis=1) if delta.ndim == 2 else abs(delta)
            )
        for part, span in spans.items():
            segments[part][name] = {
                metric: float(err[span].mean()) for metric, err in errors.items()
            }
    return {
        "fps": FPS,
        "impact_key": hit,
        "basis": "In-sample fit to the filtered inertial body track at matching timestamps. No independent club or finger observations. P7 is the modeled strike.",
        "metrics": "Mean absolute angle errors in degrees. Unwrapped turns relative to each track's P1. Wrist error is mean 3D distance between wrist midpoints relative to shoulder midpoints, normalized by each track's mean two-link arm length.",
        "segments": segments,
        "modeled_speeds_centered": kinematics,
        "poses": {
            label: {
                name: {k: v[key].tolist() for k, v in track.items()}
                for name, track in {"source": reference, **tracks}.items()
            }
            for label, key in [("p7", hit), ("p10", -1)]
        },
    }


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for field in ["source", "previous", "revised", "output"]:
        p.add_argument(field, type=Path)
    args = p.parse_args()
    result = compare(args.source, args.previous, args.revised)
    with args.output.open("x", encoding="utf-8") as out:
        out.write(json.dumps(result, indent=2, allow_nan=False) + "\n")
