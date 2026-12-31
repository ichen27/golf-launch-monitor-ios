"""Deprecated archive. Score all attempts after pixel inference. Report uncertainty and abstentions."""

import argparse
import json
import math
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np

from vision.curriculum import verify_row
from vision.scene import Camera
from vision.trajectory_fit import fit, moving_points

LIMITS = (3, 1.5, 1.5)


def interval(k, n):
    if not n:
        return None
    p = k / n
    z = 1.959963984540054
    mid = (p + z * z / (2 * n)) / (1 + z * z / n)
    half = z * math.sqrt((p * (1 - p) + z * z / (4 * n)) / n) / (1 + z * z / n)
    return [max(0, mid - half), min(1, mid + half)]


def score(item):
    source, file, focal_scale, frame_limit = item
    with np.load(source, allow_pickle=False) as data:
        m = json.loads(str(data["info"]))
        count = len(data["sizes"])
    verify_row(m, source.parent.name, int(source.stem))
    det = json.loads(file.read_text())
    if (
        not source.stem == file.stem == str(m["seed"])
        or m["empirical"]
        or m.get("private_plate")
        or m["crop"] != [0, 0, 960, 540]
        or len(det) != count
    ):
        raise ValueError("Wrong evaluation input")
    cam = m["camera"]
    cam["focal"] *= focal_scale
    cam["eye"] = np.array(cam["eye"])
    cam["aim"] = np.array(cam["aim"])
    camera = Camera(**cam)
    origin, track = moving_points(camera, det[:frame_limit])
    # One fixed setup for every foam trial. Never supply the simulator's true mass.
    est = (
        fit(camera, origin, track, foam_grams=7.0 if m["foam"] else None)
        if track
        else None
    )
    kind = "control" if m["miss"] else "foam" if m["foam"] else "regulation"
    row = dict(
        seed=m["seed"],
        kind=kind,
        club=m["club"],
        venue=m["venue"],
        net=m["net"],
        ground=m["ground"],
        light=m["light"],
        color=m["color"],
        clutter=m["clutter"],
        tempo=m["tempo"],
        shot_type=m["kind"],
        frames=len(det[:frame_limit]),
        long=m["exposure"] > 0.00135,
        points=len(track),
    )
    row["estimate"] = est[:3] if est is not None else None
    if kind == "foam":
        row["mass_group"] = (
            "under_6g"
            if m["grams"] < 6
            else "6_to_under_8g"
            if m["grams"] < 8
            else "8g_and_up"
        )
    if kind != "control":
        row["reference"] = m["shot"][:3]
        row["error"] = (
            np.abs(np.subtract(est[:3], row["reference"])).tolist()
            if est is not None
            else None
        )
        row["passed"] = bool(
            est is not None and np.all(np.asarray(row["error"]) <= LIMITS)
        )
    return row


def group(rows):
    n = len(rows)
    k = sum(row["passed"] for row in rows)
    err = [row["error"] for row in rows if row["error"] is not None]
    return dict(
        strikes=n,
        passed=k,
        pass_rate=k / n if n else None,
        wilson95=interval(k, n),
        no_read=n - len(err),
        mae=np.mean(err, axis=0).tolist() if err else None,
        p90=np.percentile(err, 90, axis=0).tolist() if err else None,
    )


def summarize(rows):
    reg = [r for r in rows if r["kind"] == "regulation"]
    controls = [r for r in rows if r["kind"] == "control"]
    foam = [r for r in rows if r["kind"] == "foam"]
    stats = dict(
        all=group(reg),
        long=group([r for r in reg if r["long"]]),
        short=group([r for r in reg if not r["long"]]),
        controls=len(controls),
        false_launches=sum(r["estimate"] is not None for r in controls),
        foam=len(foam),
        foam_tracks=sum(r["points"] >= 4 for r in foam),
    )

    if rows and all("club" in r for r in rows):
        for kind in ("regulation", "foam"):
            subset = [r for r in rows if r["kind"] == kind]
            stats[kind + "_launch"] = dict(all=group(subset))
            fields = (
                "club",
                "shot_type",
                "venue",
                "net",
                "ground",
                "light",
                "color",
                "clutter",
                "tempo",
            )
            if kind == "foam":
                fields += ("mass_group",)
            for field in fields:
                stats[kind + "_launch"][field] = {
                    str(k): group([r for r in subset if r[field] == k])
                    for k in sorted({r[field] for r in subset})
                }
    return stats


if __name__ == "__main__":
    from vision.trajectory_data import paths

    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("split", choices=["development", "holdout"])
    p.add_argument("detections", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--workers", type=int, default=4)
    p.add_argument(
        "--focal-scale",
        type=float,
        default=1.0,
        help="Scale the assumed focal length to test calibration sensitivity",
    )
    p.add_argument("--frame-limit", type=int, choices=[21, 33], default=33)
    a = p.parse_args()
    if not 0.8 <= a.focal_scale <= 1.2:
        p.error("Use a focal multiplier between 0.8 and 1.2")
    jobs = [
        (f, a.detections / (f.stem + ".json"), a.focal_scale, a.frame_limit)
        for f in paths(a.root, a.split)
    ]
    with ProcessPoolExecutor(a.workers) as pool:
        rows = list(pool.map(score, jobs, chunksize=8))
    stats = summarize(rows)
    print(stats["all"], stats["foam_launch"]["all"])
    report = dict(
        split=a.split,
        synthetic=True,
        foam_setup_grams=7.0,
        focal_scale=a.focal_scale,
        frame_limit=a.frame_limit,
        limits=LIMITS,
        summary=stats,
        shots=rows,
    )
    a.output.write_text(json.dumps(report, allow_nan=False, indent=2) + "\n")
