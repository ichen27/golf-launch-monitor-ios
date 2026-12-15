"""Join saved replay rows to a single day of launch monitor measurements."""

import argparse
import csv
import json
from datetime import datetime
from pathlib import Path
from zoneinfo import ZoneInfo

import numpy as np


def read_csv(path):
    with path.open(encoding="utf-8-sig", newline="") as f:
        return list(csv.DictReader(f))


def assemble(camera, crosswalk, strokes, pose):
    matches = {
        int(r["trackman_no"]): int(r["dimple_no"])
        for r in crosswalk
        if r["match_status"] == "Matched"
    }
    ids = np.array([int(r["trackman_no"]) for r in camera])
    if (
        not len(ids)
        or len(set(ids)) != len(ids)
        or set(ids) != matches.keys()
        or any(int(r["dimple_no"]) != matches[i] for r, i in zip(camera, ids))
        or len(set(matches.values())) != len(ids)
    ):
        raise ValueError(
            "Expected all and only matched impacts, with unique recording IDs"
        )
    opportunities = [
        int(r["trackman_no"])
        for r in crosswalk
        if r["match_status"] in ("Matched", "Unmatched")
    ]
    ordered = sorted(strokes, key=lambda r: datetime.fromisoformat(r["time"]))
    if (
        len(set(opportunities)) != len(opportunities)
        or min(opportunities) < 1
        or max(opportunities) > len(ordered)
    ):
        raise ValueError("Invalid shot numbers")
    expected = {
        int(r["trackman_no"]): r["tm_measurement_id"]
        for r in crosswalk
        if r["match_status"] in ("Matched", "Unmatched")
    }
    if len(set(expected.values())) != len(expected) or any(
        not expected[i] or ordered[i - 1]["measurement"]["id"] != expected[i]
        for i in opportunities
    ):
        raise ValueError("Crosswalk measurement IDs do not match the session")
    days = {
        datetime.fromisoformat(ordered[i - 1]["time"])
        .astimezone(ZoneInfo("America/New_York"))
        .date()
        .isoformat()
        for i in opportunities
    }
    if len(days) != 1:
        raise ValueError("Expected exactly one local evaluation day")

    def table(prefix, columns):
        return np.array(
            [
                [float(r[prefix + "_" + field] or "nan") for field in columns.split()]
                for r in camera
            ]
        )

    launch = table("replay", "ball_mph elevation_deg direction_deg")
    replay = table("replay", "spin_rpm axis_deg")
    motion = table("replay", "club_mph attack_deg path_deg")
    # The archived order is checked against all three replay launch coordinates.
    if (
        not np.isfinite(launch).all()
        or pose["launch"].shape != launch.shape
        or not np.allclose(launch, pose["launch"], atol=1e-5, rtol=0)
        or len(np.unique(launch, axis=0)) != len(launch)
    ):
        raise ValueError("Pose and replay launch mismatch or ambiguous order")
    q = pose["difference"]
    phone = np.c_[
        launch, q[:, 5:8], q[:, 3], q[:, 2], pose["pose"][:, 0] * 1000, q[:, 1] * 1000
    ]
    fields = "ballSpeed launchAngle launchDirection clubSpeed attackAngle clubPath dynamicLoft faceAngle impactOffset impactHeight spinRate spinAxis carry carrySide".split()
    raw = np.array(
        [[ordered[i - 1]["measurement"][k] for k in fields] for i in ids], float
    )
    raw[:, [0, 3]] /= 0.44704
    raw[:, 8:10] *= 1000
    raw[:, 12:] /= 0.9144
    logged = table(
        "trackman",
        "ball_mph elevation_deg direction_deg spin_rpm axis_deg carry_yd carry_side_yd",
    )
    if not np.allclose(
        raw[:, [0, 1, 2, 10, 11, 12, 13]], logged, rtol=0, atol=1e-4, equal_nan=True
    ):
        raise ValueError("Reference order or units changed")
    return dict(
        day=days.pop(),
        attempts=len(opportunities),
        id=ids,
        phone=phone,
        reference=raw[:, :10],
        truth=raw[:, 10:12],
        landing=raw[:, 12:],
        replay=replay,
        motion=motion,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for k in ("camera", "crosswalk", "strokes", "pose", "output"):
        parser.add_argument(k, type=Path)
    args = parser.parse_args()
    with np.load(args.pose, allow_pickle=False) as pose:
        data = assemble(
            read_csv(args.camera),
            read_csv(args.crosswalk),
            json.loads(args.strokes.read_text())["strokes"],
            pose,
        )
    with args.output.open("xb") as f:
        np.savez(f, **data)


if __name__ == "__main__":
    main()
