"""Blind native replay and projected edge tracking. Only read the clips directory."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import subprocess
from pathlib import Path

import numpy as np

from vision.club_rotation import replay
from vision.scene import unit


def rotation_setup(setup, row):
    c = setup["calibration"]
    launch = row["launch"]
    up = np.asarray(c["up"])

    def floor_ray(point, height):
        ray = np.array([point["x"] - 479.5, 269.5 - point["y"], c["focal"]])
        return -height * ray / (ray @ up)

    ball_height = c["tee"] + 0.021335
    center = floor_ray(c["ball"], c["height"] - ball_height)
    forward = unit(floor_ray(c["target"], c["height"]) - center + ball_height * up)
    wood = setup["club"] == "Driver"
    return dict(
        ball=[c["ball"]["x"], c["ball"]["y"]],
        focal=c["focal"],
        rotation=np.stack([forward, np.cross(up, forward), up]),
        readout=c["readout"],
        height_above_tee=c["height"] - c["tee"],
        impact_seconds=launch["impactSeconds"],
        times=row["times"],
        wood=wood,
        club_mph=row.get("club", {}).get(
            "speed", np.clip(launch["mph"] / (1.43 if wood else 1.30), 25, 120)
        ),
    )


def predict(proc, folder):
    proc.stdin.write(str(folder.resolve()) + "\n")
    proc.stdin.flush()
    line = proc.stdout.readline()
    if not line:
        raise RuntimeError(f"Native replay failed for {folder}")
    row = json.loads(line)
    if "launch" in row:
        setup = json.loads((folder / "setup.json").read_text())
        config = rotation_setup(setup, row)
        edges, fit = replay(folder / "swing.mp4", config)
        row["edgeCount"] = len(edges)
        if fit:
            row["rotation"] = [
                fit.before_deg,
                fit.before_deg_ms,
                fit.change,
                fit.excess,
            ]
    del row["times"]
    return row


def main():
    import cv2

    cv2.setNumThreads(1)
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("clips", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--binary", type=Path, default=Path("private/native/replay"))
    args = p.parse_args()
    args.output.mkdir(parents=True, exist_ok=False)
    with subprocess.Popen(
        [args.binary.resolve()],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
    ) as proc:
        for folder in sorted(args.clips.iterdir()):
            if folder.is_dir():
                row = predict(proc, folder)
                (args.output / (folder.name + ".json")).write_text(
                    json.dumps(row, allow_nan=False)
                )
                print(folder.name, flush=True)
        proc.stdin.close()
        if proc.wait():
            raise RuntimeError("Native analysis failed")


if __name__ == "__main__":
    main()
