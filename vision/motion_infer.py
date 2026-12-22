"""Measure a calibrated 1080p 240 fps JPEG burst without scoring keys."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import cv2
import numpy as np
import torch

from vision.clubnet import ClubNet
from vision.detect import detect, load
from vision.motion_data import camera
from vision.spinnet import SpinNet
from vision.track import associate, measure


def consensus(votes):
    candidates = np.asarray([v[:2] for v in votes if v[2] >= 0.7])
    if len(candidates) < 2:
        return None
    supports = np.all(abs(candidates[:, None] - candidates) <= [250, 6], axis=2)
    best = supports.sum(1).argmax()
    if supports[best].sum() <= len(candidates) / 2:
        return None
    median = np.median(candidates[supports[best]], 0)
    # Repeated markings can give a strong but contradictory second rotation.
    if any(v[2] >= 0.5 and np.any(abs(median - v[:2]) > [1000, 12]) for v in votes):
        return None
    return median.tolist()


def anchored(first, pooled):
    """Do not promote a reading based entirely on later, smaller images."""
    if (
        first is None
        or pooled is None
        or np.any(abs(np.array(first) - pooled) > [250, 6])
    ):
        return None
    return pooled


class Motion:
    def __init__(self, weights):
        torch.set_num_threads(2)
        cv2.setNumThreads(1)
        self.detector = load(weights / "ball.pt")
        self.club = ClubNet(weights / "club.pt")
        self.spin = SpinNet(weights / "spin.pt")

    def infer(self, folder):
        setup = json.loads((folder / "setup.json").read_text())
        if (
            not isinstance(setup, dict)
            or set(setup) != {"pose"}
            or not isinstance(setup["pose"], list)
            or len(setup["pose"]) != 3
            or not all(type(value) in (int, float) for value in setup["pose"])
            or not np.isfinite(setup["pose"]).all()
        ):
            raise ValueError("Expected one angle, height and horizontal distance")
        pose = setup["pose"]
        if not (0 <= pose[0] <= 65 and 0.2 <= pose[1] <= 1 and 1.7 <= pose[2] <= 3.3):
            raise ValueError("Outside camera training range")
        files = sorted(folder.glob("*.jpg"))
        if not 10 <= len(files) <= 40 or [f.stem for f in files] != [
            f"{k:02}" for k in range(len(files))
        ]:
            raise ValueError("Need consecutive frames from 00.jpg")
        native = []
        frames = []
        for path in files:
            img = cv2.imread(str(path))
            if img is None or img.shape != (1080, 1920, 3):
                raise ValueError("Need 1920 by 1080 frames")
            native.append(cv2.cvtColor(img, cv2.COLOR_BGR2GRAY))
            frames.append(
                cv2.cvtColor(
                    cv2.resize(img, (960, 540), interpolation=cv2.INTER_AREA),
                    cv2.COLOR_BGR2RGB,
                )
            )
        cam = camera(pose, 1, 240)
        detections = detect(self.detector, frames)
        rest, _ = associate(cam, detections, True)
        track, fit = measure(cam, detections, True)
        result = dict(launch=fit, club=None, spin=None, track=track)
        if fit is None:
            return result
        _, elevation, yaw, impact = fit
        # The detected launch gates timing only. No flight values enter ClubNet.
        last = int(np.floor(impact - 0.5))
        if 4 <= last < len(frames):
            corner = np.round(rest[:2] - [230, 94]).astype(int)
            x, y = corner
            if 0 <= x <= 640 and 0 <= y <= 380:
                gray = np.array(
                    [
                        cv2.cvtColor(f[y : y + 160, x : x + 320], cv2.COLOR_RGB2GRAY)
                        for f in frames[last - 4 : last + 1]
                    ]
                )
                est, points = self.club.predict(
                    gray, np.arange(5) / 240, rest[:2], corner, pose, 240
                )
                points = [
                    [i + last - 4, *(corner + xy).tolist()]
                    for i, xy in enumerate(points)
                    if xy is not None
                ]
                result.update(
                    club=est.tolist() if est is not None else None,
                    head=points,
                    last=last,
                )
        crops = []
        local = []
        times = []
        for i, u, v, d in track:
            if i - impact < 0.8:
                continue
            xy = np.array([u, v]) * 2 + 0.5
            x, y = np.round(xy - 55.5).astype(int)
            if not (0 <= x <= 1920 - 112 and 0 <= y <= 1080 - 112):
                continue
            crops.append(native[i][y : y + 112, x : x + 112])
            local.append([*xy, 2 * d, *(xy - [x, y])])
            times.append(i / 240)
        votes = []
        # Slide a seven-detection window. The windows are correlated.
        # Suppress single hits and competing spin clusters.
        for start in range(max(1, len(times) - 6)):
            sl = slice(start, start + 7)
            pred, score, _ = self.spin.predict(
                np.array(crops[sl]),
                np.array(times[sl]),
                np.array(local[sl]),
                np.array([yaw, elevation]),
                pose,
                240,
                2,
            )
            if start == 0:
                result["first"] = (
                    pred.tolist() if pred is not None and score >= 0.7 else None
                )
            if pred is not None:
                votes.append([*pred.tolist(), score])
        result["votes"] = votes
        result["pooled"] = consensus(votes)
        result["spin"] = anchored(result["first"], result["pooled"])
        return result


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("weights", type=Path)
    p.add_argument(
        "--batch", type=Path, help="Write results for all child burst folders"
    )
    a = p.parse_args()
    model = Motion(a.weights)
    if a.batch:
        predictions = {}
        for setup in sorted(a.folder.glob("*/setup.json")):
            predictions[setup.parent.name] = model.infer(setup.parent)
        if not predictions:
            raise ValueError("No bursts")
        a.batch.write_text(json.dumps(predictions, allow_nan=False) + "\n")
    else:
        print(json.dumps(model.infer(a.folder), allow_nan=False, indent=2))
