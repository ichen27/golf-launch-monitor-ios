"""Deprecated archive. Score complete matched panels. The native analyzer receives no answer files."""

import argparse
import json
from pathlib import Path

import numpy as np

from vision.contact_motion import lateral_mm
from vision.impact_views import VIEWS
from vision.rotation_replay import _adjust, _residual

REPEAT = ("range", "narrow", "shutter")


def collect(root, count=52, *, repeat=False):
    start = 52 if repeat else 0
    angles = REPEAT if repeat else tuple(VIEWS)
    indices = range(start, start + count)
    rows = []
    expected = {f"{i:04d}-{v}.json" for i in indices for v in angles}
    for sub in ("answers", "predictions", "features"):
        if {p.name for p in (root / sub).glob("*.json")} != expected:
            raise ValueError(f"Incomplete or extra views in {sub}")
    for i in indices:
        views = {}
        truth = None
        for v in angles:
            file = f"{i:04d}-{v}.json"
            answer, reading, features = [
                json.loads((root / sub / file).read_text())
                for sub in ("answers", "predictions", "features")
            ]
            exposure = answer["exposure"]
            if v == "shutter":
                if (answer["exposure"] > 0.001) == answer["dim"]:
                    raise ValueError("Expected the opposite exposure interval")
                answer["exposure"] = truth["exposure"]
            if answer != truth and truth is not None:
                raise ValueError("Cannot pair different swings")
            truth = answer
            if set(features) != {"motion", "pose_mm"}:
                raise ValueError("Expected only the two image features")
            views[v] = dict(reading, **features, exposure=exposure)
        rows.append(dict(truth=truth, views=views))
    return rows


def errors(t, r):
    launch = r.get("launch", {})
    club = r.get("club", {})
    spin = r.get("spin", {})
    values = [launch.get(k) for k in ("mph", "elevation", "direction")]
    values.extend(club.get(k) for k in ("speed", "path", "attack"))
    values.extend(r.get("orientation", [None, None]))
    values.extend([spin.get("rpm"), spin.get("axisDegrees")])
    target = [
        *t["shot"][:3],
        t["speed"],
        t["path"],
        t["attack"],
        t["loft"],
        t["face"] - t["path"],
        *t["shot"][3:],
    ]
    delta = np.asarray(values, dtype=float) - target
    delta[-1] = (delta[-1] + 180) % 360 - 180
    return abs(delta)


def mae(a):
    return [
        round(float(np.nanmean(v)), 3) if np.isfinite(v).any() else None for v in a.T
    ]


def panel(rows, view):
    readings = [r["views"][view] for r in rows]
    e = np.stack([errors(r["truth"], p) for r, p in zip(rows, readings)])
    ok = np.all(e[:, :3] <= [3, 1.5, 1.5], axis=1)
    club = np.isfinite(e[:, 3])
    return dict(
        strikes=len(e),
        lateral=lateral(rows, view),
        pose=pose(rows, view),
        launch=int(np.isfinite(e[:, 0]).sum()),
        pass_launch=int(ok.sum()),
        delivery=int(club.sum()),
        pass_with_delivery=int(sum(ok & club)),
        orientation=int(np.isfinite(e[:, 6]).sum()),
        rotation=sum("rotation" in p for p in readings),
        motion=sum(p["motion"] is not None for p in readings),
        spin=int(np.isfinite(e[:, 8]).sum()),
        optical=sum(p.get("spin", {}).get("source") == "optical" for p in readings),
        pass_spin=int(np.all(e[:, 8:] < [100, 1], axis=1).sum()),
        mae=mae(e),
    ), e


def lateral(rows, view):
    pred = np.array(
        [lateral_mm(r["views"][view]["motion"], VIEWS[view][1]) for r in rows], float
    )
    t = np.array([r["truth"]["side"] for r in rows])
    good = np.isfinite(pred)

    def labels(z):
        return np.where(z < -5, -1, np.where(z > 5, 1, 0))

    return dict(
        n=int(good.sum()),
        mae_mm=mae(np.c_[abs(pred - t)])[0],
        center_mae_same_mm=mae(abs(t[good, None]))[0],
        within_5mm=int(sum(abs(pred - t) <= 5)),
        correct_zone=int(sum(good & (labels(pred) == labels(t)))),
    )


def pose(rows, view):
    pred = np.array(
        [r["views"][view].get("pose_mm") or [None, None] for r in rows], float
    )
    t = np.array([[r["truth"]["side"], r["truth"]["height"]] for r in rows])
    good = np.isfinite(pred).all(1)
    delta = abs(pred[good] - t[good])
    return dict(
        n=int(good.sum()),
        mae_mm=mae(delta),
        center_mae_same_mm=mae(abs(t[good])),
        within_5mm_both=int(np.all(delta <= 5, axis=1).sum()),
        center_within_5mm_same=int(np.all(abs(t[good]) <= 5, axis=1).sum()),
    )


def shutter_control(rows):
    """Compare each scene to itself, with no change in brightness or grain."""
    short, long = np.array(
        [
            [
                "club" in p
                for p in sorted(
                    (r["views"]["range"], r["views"]["shutter"]),
                    key=lambda v: v["exposure"],
                )
            ]
            for r in rows
        ]
    ).T
    return dict(
        short=int(short.sum()),
        long=int(long.sum()),
        only_short=int(sum(short & ~long)),
        only_long=int(sum(long & ~short)),
    )


def contact(rows, view):
    # Per-view, per-club fits. Never train on another angle of a held strike.
    b = []
    y = []
    x = []
    clubs = []
    for row in rows:
        t = row["truth"]
        r = row["views"][view]
        spin = r.get("spin", {})
        b.append([0, 0, spin.get("rpm"), spin.get("axisDegrees")])
        y.append([t["side"], t["height"], *t["shot"][3:]])
        x.append(r["motion"] or [None] * 4)
        clubs.append(t["club"])
    b, y, x = [np.array(v, dtype=float) for v in (b, y, x)]
    parts = []
    for club in sorted(set(clubs)):
        ids = np.flatnonzero(np.array(clubs) == club)
        for held in np.array_split(ids, 4):
            parts.append((np.setdiff1d(ids, held), held))
    fit, used = _adjust(b, y, x, parts)
    base = abs(_residual(y, b))
    revised = abs(_residual(y, fit))
    return dict(
        adjusted=used.sum(0).tolist(),
        baseline=mae(base),
        motion=mae(revised),
        within_5mm_both=[
            int(np.all(e[:, :2] <= 5, axis=1).sum()) for e in (base, revised)
        ],
    )


def joint(err):
    return (err[:, :3] <= [3, 1.5, 1.5]).all(1) & np.isfinite(err[:, 3])


def score(rows, *, repeat=False):
    start = 52 if repeat else 0
    angles = REPEAT if repeat else tuple(VIEWS)
    if (
        len(rows) != 52
        or [r["truth"]["seed"] for r in rows]
        != list(range(14261000 + start, 14261052 + start))
        or any(set(r["views"]) != set(angles) for r in rows)
    ):
        raise ValueError("Need all 52 distinct swings at every view")
    for row in rows:
        for name, reading in row["views"].items():
            if (reading["exposure"] > 0.001) != (
                row["truth"]["dim"] != (name == "shutter")
            ):
                raise ValueError("Mismatched shutter control")
    strikes = [r for r in rows if not r["truth"]["miss"]]
    whiffs = [r for r in rows if r["truth"]["miss"]]
    groups = {
        "all": strikes,
        "driver": [r for r in strikes if r["truth"]["club"] == "Driver"],
        "iron": [r for r in strikes if r["truth"]["club"] == "7i"],
        "bright": [r for r in strikes if not r["truth"]["dim"]],
        "dim": [r for r in strikes if r["truth"]["dim"]],
    }
    summary = {}
    for group, subset in groups.items():
        values = {v: panel(subset, v) for v in angles}
        base = values["range"][1]
        for report, e in values.values():
            shared = np.isfinite(base) & np.isfinite(e)

            report["gained_joint"] = int(sum(joint(e) & ~joint(base)))
            report["lost_joint"] = int(sum(~joint(e) & joint(base)))
            report["matched_vs_range"] = dict(
                n=shared.sum(0).tolist(),
                range_mae=mae(np.where(shared, base, np.nan)),
                view_mae=mae(np.where(shared, e, np.nan)),
            )
        summary[group] = {k: v[0] for k, v in values.items()}
    return dict(
        views={k: list(VIEWS[k]) for k in angles},
        mae_columns=[
            "ball_mph",
            "elevation",
            "direction",
            "club_mph",
            "path",
            "attack",
            "dynamic_loft",
            "face_to_path",
            "rpm",
            "axis",
        ],
        panels=summary,
        club_by_exposure={g: shutter_control(rs) for g, rs in groups.items()},
        whiffs=len(whiffs),
        false_launch={
            v: sum("launch" in r["views"][v] for r in whiffs) for v in angles
        },
        correction_columns=["lateral_mm", "vertical_mm", "rpm", "axis"],
        correction={v: contact(strikes, v) for v in angles},
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "source", type=Path, help="Full study folder or saved synthetic rows JSON"
    )
    parser.add_argument("--save-rows", type=Path)
    parser.add_argument(
        "--repeat",
        action="store_true",
        help="Score the fresh three-condition comparison",
    )
    args = parser.parse_args()
    rows = (
        collect(args.source, repeat=args.repeat)
        if args.source.is_dir()
        else json.loads(args.source.read_text())
    )
    if args.save_rows:
        args.save_rows.write_text(
            json.dumps(rows, allow_nan=False, sort_keys=True, indent=2) + "\n"
        )
    print(json.dumps(score(rows, repeat=args.repeat), allow_nan=False, indent=2))
