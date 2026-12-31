"""Estimate launch on a calibrated, unlabeled regulation-ball burst."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import torch

from vision.infer import read_burst
from vision.trajectory_detect import detect, downsample
from vision.trajectory_fit import measure
from vision.trajectory_net import DenseBall
from vision.trajectory_precision import PrecisionNet, refine


def load_model(model, path, device):
    model.load_state_dict(torch.load(path, map_location="cpu", weights_only=True))
    return model.to(device).eval()


def infer(folder, dense, precision=None, device="cpu"):
    cam, frames = read_burst(folder)
    if len(frames) > 48:
        raise ValueError("Trim the impact burst to at most 48 frames")
    detector = load_model(DenseBall(), dense, device)
    detections = detect(detector, downsample(frames), device)
    if precision:
        localizer = load_model(PrecisionNet(), precision, device)
        detections = refine(localizer, frames, detections, device)
    track, est = measure(cam, detections)
    return dict(
        launch=dict(
            zip(
                (
                    "speed_mph",
                    "elevation_deg",
                    "direction_deg",
                    "impact_frame",
                    "median_residual",
                ),
                est,
            )
        )
        if est
        else None,
        track_frame_x_y_diameter=[point[:4] for point in track],
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("burst", type=Path)
    p.add_argument("dense", type=Path)
    p.add_argument("--precision", type=Path)
    p.add_argument("--device", default="cpu")
    a = p.parse_args()
    print(
        json.dumps(
            infer(a.burst, a.dense, a.precision, a.device), allow_nan=False, indent=2
        )
    )
