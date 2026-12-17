"""Replay public synthetic horizontal delivery inputs through the app's Swift fit.

Run from the repository root. Only archived estimates or collision inputs
enter the Swift process. All reference spin labels stay in this scorer.
"""

import argparse
import csv
import json
import subprocess
import tempfile
from pathlib import Path

import numpy as np

BUILD = """
flags=(-O)
if [[ $(uname -s) == Linux ]]; then source iOS/Tools/portable/strike-flags.sh; fi
swiftc "${flags[@]}" iOS/Core/{Ball,Calibration,Launch,Spin,HorizontalDelivery,FoamFlight,StudySpin}.swift \
  iOS/Tools/HorizontalReplay.swift -o "$1"
"""


def replay(binary, inputs):
    lines = "".join(json.dumps(row, allow_nan=False) + "\n" for row in inputs)
    result = subprocess.run(
        [binary], input=lines, capture_output=True, text=True, check=True
    )
    return [json.loads(line) for line in result.stdout.splitlines()]


def spin(row):
    if row and "rpm" in row and "axisDegrees" in row:
        return row["rpm"], row["axisDegrees"]
    return np.nan, np.nan


def summary(rows, key):
    # Each row holds a reference (absent for a whiff), a baseline and
    # candidate outputs. Count no-reads and calculate MAE on common returns.
    hits = [row for row in rows if row[0] is not None]
    false = sum(key in r for t, _, r in rows if t is None)
    truth, baseline, result = zip(*hits)
    old = np.asarray(baseline)
    new = np.array([spin(r.get(key)) for r in result])
    valid = np.isfinite(new).all(1)
    common = valid & np.isfinite(old).all(1)

    def score(prediction, mask):
        if not mask.any():
            return "-"
        error = (prediction - truth)[mask]
        error[:, 1] = (error[:, 1] + 180) % 360 - 180
        x = np.abs(error)
        rpm, axis = x.mean(0)
        joint = (x <= [300, 5]).all(1).sum()
        return f"{rpm:.2f}/{axis:.2f}/{joint}"

    whiffs = len(rows) - len(hits)
    detail = f", {false}/{whiffs} whiff returns" if whiffs else ""
    print(
        f"{key}: {valid.sum()}/{len(hits)} reads{detail}, MAE/hits {score(new, valid)}"
    )
    original = np.isfinite(old).all(1)
    if original.any():
        print(f"  prior: {original.sum()} reads, MAE/hits {score(old, original)}")
        print(f"  matched {common.sum()}: {score(old, common)} -> {score(new, common)}")
    if key == "adjusted":
        merged = np.where(valid[:, None], new, old)
        print(f"  retaining the prior elsewhere: {score(merged, original)}")


def trail(binary):
    for name in ["rows", "repeat-rows"]:
        rows = json.loads(Path(f"examples/impact-views/{name}.json").read_text())
        for use_pose in [False, True]:
            cases, labels, prior, indices = [], [], [], []
            for index, row in enumerate(rows):
                ref = row["truth"]
                # Each capture block starts on an even trial. Never use truth for setup.
                club = "Driver" if index % 2 == 0 else "7 iron"
                for view in row["views"].values():
                    labels.append(None if ref["miss"] else ref["shot"][-2:])
                    prior.append(spin(view.get("spin")))
                    pose = view.get("pose_mm")
                    if (
                        "club" not in view
                        or "launch" not in view
                        or (use_pose and not pose)
                    ):
                        continue
                    side, high = pose if use_pose else (None, None)
                    cases.append(
                        dict(
                            launch=view["launch"],
                            club=club,
                            **view["club"],
                            lateralMM=side,
                            heightMM=high,
                            baseline=view.get("spin"),
                        )
                    )
                    indices.append(len(labels) - 1)
            outputs = dict(zip(indices, replay(binary, cases), strict=True))
            scored = [
                (t, b, outputs.get(i, {}))
                for i, (t, b) in enumerate(zip(labels, prior))
            ]
            print("Trail", name, "pose" if use_pose else "without contact")
            summary(scored, "raw")
            if use_pose:
                summary(scored, "adjusted")


def launch(mph, elevation, direction):
    return dict(
        mph=mph,
        elevation=elevation,
        direction=direction,
        impactSeconds=1,
        medianPixelError=0,
    )


def close(binary):
    cases, labels, prior, indices = [], [], [], []
    with Path("examples/trail-impact/trials.csv").open() as file:
        for i, row in enumerate(csv.DictReader(file)):

            def read(key):
                return float(row["read_" + key] or "nan")

            labels.append(
                None
                if int(row["whiff"])
                else [float(row["truth_spin_rpm"]), float(row["truth_axis_deg"])]
            )
            prior.append([read("spin_rpm"), read("axis_deg")])
            if not row["read_club_mph"] or not int(row["launch_read"]):
                continue
            indices.append(i)
            cases.append(
                dict(
                    launch=launch(
                        read("ball_mph"), read("elevation_deg"), read("azimuth_deg")
                    ),
                    club={"Driver": "Driver", "7i": "7 iron"}[row["club"]],
                    speed=read("club_mph"),
                    path=read("path_deg"),
                    face=read("face_deg"),
                    loft=read("loft_deg"),
                    lateralMM=read("lateral_mm"),
                    heightMM=read("height_mm"),
                )
            )
    outputs = dict(zip(indices, replay(binary, cases), strict=True))
    print("Close Trail")
    summary(
        [(t, b, outputs.get(i, {})) for i, (t, b) in enumerate(zip(labels, prior))],
        "raw",
    )


def paired(binary):
    # Regenerate only the paired-contact-v2 test schedule in memory.
    js = """import {event} from './course/contact_data.js';
    for (let i=122000000;i<122010000;i++) console.log(event(i).join(','));"""
    data = subprocess.check_output(["node", "--input-type=module", "-e", js], text=True)
    table = np.loadtxt(data.splitlines(), delimiter=",")
    # Same feature order, perturbations and seed as vision/contact_transfer.py.
    noise = np.random.default_rng(7297).normal(size=(len(table), 8))
    noise *= [1.6, 0.9, 0.6, 5, 1.6, 2.1, 5, 7]
    for name, j in [("free head", 9), ("range", 14)]:
        labels = table[:, j + 3 : j + 5]
        for noisy in [False, True]:
            x = np.c_[table[:, j : j + 3], table[:, [2, 4, 6, 7, 8]]]
            if noisy:
                x += noise
                x[:, [0, 3]] = np.maximum(x[:, [0, 3]], 1)
            for contact in [False, True]:
                cases = [
                    dict(
                        launch=launch(*v[:3]),
                        club="Driver" if driver else "7 iron",
                        speed=v[3],
                        attack=v[4],
                        path=v[5],
                        lateralMM=v[6] if contact else None,
                        heightMM=v[7] if contact else None,
                    )
                    for v, driver in zip(x, table[:, 1])
                ]
                result = replay(binary, cases)
                print(
                    name,
                    "noisy" if noisy else "exact",
                    "with offsets" if contact else "without offsets",
                )
                summary(
                    [(t, spin(None), r) for t, r in zip(labels, result, strict=True)],
                    "raw",
                )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--paired",
        action="store_true",
        help="Include 10,000 numeric deliveries under two impact laws.",
    )
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as folder:
        binary = Path(folder) / "replay"
        subprocess.run(["bash", "-euc", BUILD, "replay", binary], check=True)
        print(
            "Returned and matched columns are RPM MAE / axis MAE in degrees / joint hits within 300 rpm and 5°."
        )
        trail(binary)
        close(binary)
        if args.paired:
            paired(binary)
