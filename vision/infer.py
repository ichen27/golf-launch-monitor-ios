"""Measure an unlabeled 240 fps RGB burst and a camera calibration file."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import cv2
import numpy as np

from vision.detect import detect, load
from vision.launch_model import adjust, features
from vision.scene import Camera
from vision.track import corrected, measure


def read_burst(folder):
    camera = json.loads((folder / "camera.json").read_text())
    keys = {"eye", "aim", "width", "height", "focal"}
    if not keys <= set(camera) <= keys | {"readout", "k1"}:
        raise ValueError("Provide camera geometry and optional readout and k1")
    cam = Camera(
        **{
            k: np.asarray(v, float) if k in ("eye", "aim") else v
            for k, v in camera.items()
        }
    )
    if (
        (cam.width, cam.height) != (960, 540)
        or cam.eye.shape != (3,)
        or cam.aim.shape != (3,)
        or not np.isfinite([cam.focal, cam.k1, cam.readout]).all()
        or abs(cam.readout) > 1 / 240
        or cam.focal <= 0
        or not np.isfinite(cam.matrix).all()
    ):
        raise ValueError("Expected a calibrated 960 by 540 camera")
    files = sorted(folder.glob("*.png"))
    if not 10 <= len(files) <= 240:
        raise ValueError("Provide a 10 to 240 frame burst")
    frames = []
    for path in files:
        image = cv2.imread(str(path))
        if image is None or image.shape != (540, 960, 3):
            raise ValueError(f"Cannot read 960 by 540 RGB frame {path.name}")
        frames.append(cv2.cvtColor(image, cv2.COLOR_BGR2RGB))
    return cam, frames


def infer(folder, weights, calibration=None, *, launch_model=None):
    if calibration is not None and launch_model is not None:
        raise ValueError("Cannot combine rear-only and multi-view corrections")
    cam, frames = read_burst(folder)
    track, est = measure(cam, detect(load(weights), frames), wide=calibration is None)
    if calibration is not None:
        with np.load(calibration, allow_pickle=False) as model:
            est = corrected(track, est, model)
    if launch_model is not None and est is not None:
        with np.load(launch_model, allow_pickle=False) as model:
            est = adjust(model, features(cam, track, est), est)
    names = ("speed_mph", "elevation_deg", "direction_deg", "impact_frame")
    return {
        "launch": dict(zip(names, est)) if est else None,
        "track_frame_x_y_diameter": track,
    }


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("burst", type=Path)
    p.add_argument("weights", type=Path)
    p.add_argument("correction", type=Path, nargs="?")
    p.add_argument(
        "--launch-model", type=Path, help="Experimental multi-view correction"
    )
    a = p.parse_args()
    print(
        json.dumps(
            infer(a.burst, a.weights, a.correction, launch_model=a.launch_model),
            allow_nan=False,
            indent=2,
        )
    )
