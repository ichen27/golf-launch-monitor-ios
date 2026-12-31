"""Offline club delivery from five pre-impact centers and calibrated pose only.

On macOS with Xcode and the vision environment (including OpenCV), render
train, dev and test with vision.portrait_stations into a private folder. Run
`python -m vision.club_approach private/stations` from the repository root.
This builds the iOS tracker in a temporary folder. It trains a fixed forest on
qualified training strikes and prints coverage and errors on the other splits.

Every burst already has a nominal impact index and a setup mark. This evaluates
the approach conditioned on that information. A whiff can have a valid club
trace. Neither a trace nor this research prediction can launch or score a shot.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import struct
import subprocess
import tempfile
from pathlib import Path

import numpy as np
from sklearn.ensemble import ExtraTreesRegressor

from vision.dual_features import read_window

ROOT = Path(__file__).resolve().parents[1]
METRICS = ("speed_mph", "path_deg", "attack_deg")


def diameter(meta):
    distance = np.linalg.norm(meta["eye"])
    if not np.isfinite(distance) or distance <= 0 or not 0 < meta["focal"] < 1e5:
        raise ValueError("Invalid camera")
    return 0.04267 * meta["focal"] / distance


def features(meta, trace):
    """Use camera pose and scale, normalized image position and curvature."""
    d = diameter(meta)
    points = np.array([[p["x"], p["y"]] for p in trace["points"]])
    if points.shape != (5, 2) or np.shape(meta["matrix"]) != (3, 3):
        raise ValueError("Five crop centers and a 3D pose are required")
    offsets = (points - meta["address"]) / d
    fit = np.polyfit(np.arange(-6, -1), offsets, 2)
    v = np.r_[
        d,
        meta["eye"],
        np.ravel(meta["matrix"])[[0, 3, 6, 7, 8]],
        offsets.ravel(),
        fit.ravel(),
        np.linalg.norm(fit[0]),
        np.linalg.norm(fit[1]),
        trace["rmsPixels"],
    ]
    if v.shape != (28,) or not np.isfinite(v).all():
        raise ValueError("Invalid approach features")
    return v


def extract(inputs, binary):
    """Feed only the setup coordinates, scale and first five frames to Swift."""
    records = {}
    with subprocess.Popen(
        [binary], stdin=subprocess.PIPE, stdout=subprocess.PIPE
    ) as proc:
        for path in sorted(inputs.glob("*.json")):
            m, frames = read_window(path)
            if m["mode"] != "portrait" or m["station"] != "trailArm":
                raise ValueError("Expected upright camera bursts")
            proc.stdin.write(struct.pack("<ddd", *m["address"], diameter(m)))
            proc.stdin.write(frames[:5].tobytes())
            proc.stdin.flush()
            trace = json.loads(proc.stdout.readline())
            records[path.stem] = None if trace is None else features(m, trace)
        proc.stdin.write(bytes(24))
        proc.stdin.close()
        if proc.wait():
            raise RuntimeError("Club tracker failed")
    return records


def join(records, answers, seen):
    keys = {p.stem for p in answers.glob("*.json")}
    if not keys or keys != records.keys():
        raise ValueError("Unmatched approach windows and reference files")
    x, y, families = [], [], set()
    strikes = whiffs = traces = 0
    for key, row in records.items():
        a = json.loads((answers / (key + ".json")).read_text())
        if a["family"] in seen:
            raise ValueError("Overlapping event families across splits")
        families.add(a["family"])
        if a["miss"]:
            whiffs += 1
            traces += int(row is not None)
            continue
        strikes += 1
        if row is not None:
            x.append(row)
            y.append([a["values"][k] for k in (3, 5, 7)])
    seen.update(families)
    stats = dict(strikes=strikes, qualified=len(x), whiffs=whiffs, whiff_traces=traces)
    if not np.isfinite(y).all():
        raise ValueError("Invalid club reference")
    return np.asarray(x), np.asarray(y), stats


def fit(x, y):
    from vision.scene_policy import deprecated

    deprecated("club_approach.fit")


def _fit_archived(x, y):
    return ExtraTreesRegressor(
        n_estimators=125, min_samples_leaf=4, n_jobs=2, random_state=22
    ).fit(x, y)


def evaluate(folder, binary):
    seen = set()
    report = {}
    for split in ("train", "dev", "test"):
        root = folder / split
        records = extract(root / "inputs", binary)
        x, y, counts = join(records, root / "answers", seen)
        report[split] = counts
        if split == "train":
            if len(x) < 20:
                raise ValueError("Too few usable training records")
            model = fit(x, y)
        elif len(x):
            errors = abs(model.predict(x) - y)
            counts["mae"] = dict(
                zip(METRICS, errors.mean(axis=0).tolist(), strict=True)
            )
    return report


def build(binary):
    subprocess.run(
        [
            "xcrun",
            "swiftc",
            "-O",
            "-DCLUB_APPROACH_REPLAY",
            "iOS/Core/Calibration.swift",
            "iOS/Core/Ball.swift",
            "iOS/App/PortraitClubTrace.swift",
            "vision/club_approach.swift",
            "-o",
            binary,
        ],
        cwd=ROOT,
        check=True,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        runner = Path(tmp) / "approach"
        build(runner)
        print(json.dumps(evaluate(args.folder, runner), indent=2, allow_nan=False))
