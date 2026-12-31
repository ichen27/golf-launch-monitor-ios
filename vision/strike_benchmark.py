"""Stream high front-side camera trials to the phone's Swift estimator.

Each split has its own seeds. This is a different placement experiment from
launch benchmark v1. The executable never receives the renderer or answers.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import os
import struct
import subprocess
from dataclasses import asdict
from pathlib import Path

import numpy as np

from flight import simulate
from vision.strike_scene import FPS, FRAMES, PANELS, make_shot, render

BASE = {
    "train": 30_100_000,
    "dev": 30_200_000,
    "test": 30_300_000,
    "confirm": 30_400_000,
    "approach": 30_500_000,
    "replication": 30_700_000,
}
LAUNCH = ["speed_mps", "elevation_deg", "azimuth_deg"]
METRICS = LAUNCH + [
    "club_mps",
    "path_deg",
    "face_deg",
    "lateral_mm",
    "spin_rpm",
    "axis_deg",
    "optical_rpm",
    "optical_axis",
    "carry_yd",
    "side_yd",
]
LIMITS = np.array([3 * 0.44704, 1.5, 1.5])


def predict(process, shot, tilt, shutter):
    fov, x, y, frames = render(shot, tilt, shutter)
    stream = process.stdin
    stream.write(struct.pack("<6d", FRAMES, FPS, fov, tilt, x, y))
    count = 0
    for image in frames:
        if image.shape != (540, 960) or image.dtype != np.uint8 or count >= FRAMES:
            raise ValueError("Unexpected luma buffer")
        stream.write(np.ascontiguousarray(image))
        count += 1
    if count != FRAMES:
        raise ValueError("Incomplete trial")
    stream.flush()
    raw = process.stdout.readline()
    if not raw:
        raise RuntimeError("No response from StrikeAudit")
    return json.loads(raw)


def run(args):
    import cv2

    cv2.setNumThreads(1)
    offset = getattr(args, "offset", 0)
    if offset < 0 or offset + args.core > 10000:
        raise ValueError("Trials must stay within the panel seed range")
    if not 1 <= args.core <= 9000 or not 45 <= args.tilt <= 75 or args.shutter <= 0:
        raise ValueError("Invalid size, tilt or exposure")
    env = os.environ.copy()
    env.pop("STRIKE_FIT", None)
    env["STRIKE_OPTICAL"] = "0" if getattr(args, "no_optical", False) else "1"
    env["STRIKE_EXPOSURE_SECONDS"] = str(1.0 / args.shutter)
    env.pop("STRIKE_NETWORK_DIR", None)
    if getattr(args, "networks", None):
        if args.split == "train" and not args.downstream:
            raise ValueError("Neural training inputs require --downstream")
        env["STRIKE_NETWORK_DIR"] = str(args.networks.resolve(strict=True))
    if args.fit:
        if args.split == "train" and not getattr(args, "downstream", False):
            raise ValueError("Training requires uncorrected detections")
        env["STRIKE_FIT"] = str(args.fit.resolve(strict=True))
    with (
        args.rows.open("x") as out,
        subprocess.Popen(
            [args.exe.resolve(strict=True)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            env=env,
        ) as process,
    ):
        try:
            for panel_id, panel in enumerate(PANELS):
                if args.split == "train" and panel != "core":
                    continue
                count = args.core if panel == "core" else max(1, args.core // 4)
                for i in range(count):
                    seed = BASE[args.split] + panel_id * 10_000 + offset + i
                    shot = make_shot(seed, panel)
                    pred = predict(process, shot, args.tilt, 1 / args.shutter)
                    row = dict(
                        split=args.split,
                        tilt=args.tilt,
                        shutter=args.shutter,
                        optical=env["STRIKE_OPTICAL"] == "1",
                        ref=asdict(shot),
                        pred=pred,
                    )
                    print(json.dumps(row, allow_nan=False), file=out, flush=True)
        finally:
            process.stdin.close()
    if process.returncode:
        raise RuntimeError("StrikeAudit failed")


def club_cues(row):
    # Same raw measurements as StrikeFit.refine, before launch scale correction.
    p = row["pred"]
    v, e, a = p["speed_mps"] / 50, p["elevation_deg"] / 25, p["azimuth_deg"] / 10
    s, path = p["club_mps"] / 40, p["path_deg"] / 10
    t, n = (58 - row["tilt"]) / 13, p["headCount"] - 4
    return [1, v, e, a, s, path, e * e, s * e, v * s, t, t * e, t * v, n, n * e, n * s]


def fit(rows):
    from vision.scene_policy import deprecated

    deprecated("strike_benchmark.fit")


def _fit_archived(rows):
    """Fit nested predictors. A missing club or edge never becomes a zero label."""
    if not rows or any(
        r["split"] != "train" or r["ref"]["panel"] != "core" for r in rows
    ):
        raise ValueError("Expected synthetic training strikes only")
    scale_rows = [r for r in rows if "scale" in r["pred"]]
    if len(scale_rows) < 60:
        raise ValueError("Insufficient scale samples")
    cues = np.array([r["pred"]["scale"] for r in scale_rows])
    delta = np.clip(
        [r["ref"]["speed_mps"] / r["pred"]["speed_mps"] - 1 for r in scale_rows],
        -0.06,
        0.06,
    )
    scale = np.linalg.solve(cues.T @ cues + 0.2 * np.eye(cues.shape[1]), cues.T @ delta)
    branches = []
    for count in [19, 17, 14, 9]:
        subset = [r for r in rows if len(r["pred"].get("features", [])) >= count]
        if len(subset) < max(60, 5 * count):
            continue
        x = np.array([r["pred"]["features"][:count] for r in subset])
        # Reproduce the bounded scale correction applied before spin inference.
        for features, r in zip(x, subset, strict=True):
            pred = r["pred"]
            if "scale" in pred and 13 <= pred["ballPx"] <= 23:
                correction = pred["scale"] @ scale
                if abs(correction) < 0.06:
                    for index in (1, 4, 8, 12, 16, 18):
                        if index < count:
                            features[index] *= 1 + correction
                    features[6] *= (1 + correction) ** 2
        y = np.array([[r["ref"]["spin_rpm"], r["ref"]["axis_deg"]] for r in subset])
        # Fixed-scale ridge, leave the intercept unpenalized.
        penalty = np.diag([0] + [0.2] * (count - 1))
        coef = np.linalg.solve(x.T @ x + penalty, x.T @ y)
        branches.append(
            dict(
                count=count, n=len(x), rpm=coef[:, 0].tolist(), axis=coef[:, 1].tolist()
            )
        )
    if not branches:
        raise ValueError("Insufficient training reads")
    club = {}
    for key in ("club_mps", "path_deg", "lateral_mm"):
        subset = [r for r in rows if "speed_mps" in r["pred"] and key in r["pred"]]
        if len(subset) < 100:
            continue
        x = np.array([club_cues(r) for r in subset])
        y = np.array([r["ref"][key] - r["pred"][key] for r in subset])
        club[key] = np.linalg.solve(
            x.T @ x + 0.5 * np.eye(x.shape[1]), x.T @ y
        ).tolist()
    return {
        "version": 1,
        "scaleWeights": scale.tolist(),
        "branches": branches,
        "clubWeights": club,
    }


def scores(rows):
    # Simulate a still-air regulation reference using the original launch only
    # after inference is complete. Foam and whiffs have no regulation carry.
    landing = []
    for r in rows:
        ref = r["ref"]
        if (
            ref["panel"] in ("core", "stress")
            and 0 < ref["speed_mps"] <= 230 * 0.44704
            and (
                0 < ref["elevation_deg"] < 90
                and abs(ref["azimuth_deg"]) < 90
                and 0 <= ref["spin_rpm"] <= 16000
                and abs(ref["axis_deg"]) <= 180
            )
        ):
            landing.append(ref)
    if landing:
        flights = simulate(
            [
                [
                    r["speed_mps"] / 0.44704,
                    r["elevation_deg"],
                    r["azimuth_deg"],
                    r["spin_rpm"],
                    r["axis_deg"],
                ]
                for r in landing
            ]
        )
        for ref, flight in zip(landing, flights, strict=True):
            ref["carry_yd"], ref["side_yd"] = flight[:2]
    result = {}
    for panel in PANELS:
        trials = [r for r in rows if r["ref"]["panel"] == panel]
        if not trials:
            continue
        reads = [r for r in trials if "speed_mps" in r["pred"]]
        ms = [r["pred"]["processing_ms"] for r in trials]
        item = {
            "attempts": len(trials),
            "events": sum("positions" in r["pred"] for r in trials),
            "reads": len(reads),
            "ms_p50_p95": np.percentile(ms, [50, 95]).round(2).tolist(),
        }
        result[panel] = item
        if panel == "whiff":
            item["false_launches"] = len(reads)
            continue
        item["passes"] = sum(
            int(
                all(
                    abs(r["pred"][k] - r["ref"][k]) <= limit
                    for k, limit in zip(LAUNCH, LIMITS, strict=True)
                )
            )
            for r in reads
        )
        item["wrong_side"] = sum(
            r["ref"]["azimuth_deg"] * r["pred"]["azimuth_deg"] < 0
            for r in reads
            if abs(r["ref"]["azimuth_deg"]) >= 1
        )
        item["marked"] = sum(r["ref"]["marked"] for r in trials)
        for k in METRICS:
            target = {"optical_rpm": "spin_rpm", "optical_axis": "axis_deg"}.get(k, k)
            valid = [r for r in trials if k in r["pred"] and target in r["ref"]]
            if not valid:
                continue
            err = np.array([r["pred"][k] - r["ref"][target] for r in valid])
            if target == "axis_deg":
                err = (err + 180) % 360 - 180
            item[k] = {
                "n": len(err),
                "mae": round(float(abs(err).mean()), 3),
                "p90": round(float(np.percentile(abs(err), 90)), 3),
            }
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="operation", required=True)
    trial = commands.add_parser("run")
    trial.add_argument("exe", type=Path)
    trial.add_argument("rows", type=Path)
    trial.add_argument("--split", choices=BASE, required=True)
    trial.add_argument("--offset", type=int, default=0)
    trial.add_argument("--core", type=int, default=120)
    trial.add_argument("--tilt", type=float, default=58)
    trial.add_argument("--shutter", type=float, default=6000)
    trial.add_argument("--fit", type=Path)
    trial.add_argument("--networks", type=Path)
    trial.add_argument(
        "--no-optical",
        action="store_true",
        help="Use calculated spin on every attempt, including marked balls",
    )
    trial.add_argument(
        "--downstream",
        action="store_true",
        help="Collect training inputs from a frozen upstream StrikeFit",
    )
    for op in ("fit", "score"):
        commands.add_parser(op).add_argument("files", nargs="+", type=Path)
    args = parser.parse_args()
    if args.operation == "run":
        run(args)
    else:
        rows = [
            json.loads(line) for f in args.files for line in f.read_text().splitlines()
        ]
        results = fit(rows) if args.operation == "fit" else scores(rows)
        print(json.dumps(results, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
