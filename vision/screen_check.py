"""Deprecated archive. Check heading recovery from frame zero of calibrated synthetic bursts."""

import argparse
import json
from pathlib import Path

import numpy as np

from flight import RADIUS
from vision.benchmark_run import INDEX, inputs, locked
from vision.burst_calibration import align_screen
from vision.contrast import BurstCamera
from vision.scene import Camera
from vision.screen_edge import propose_screen


def neutral_camera(focal, up, height, readout, k1=0.0):
    """Point horizontally along the optical axis projected onto the ground."""
    up = np.asarray(up, float)
    if up.shape != (3,) or not np.isfinite(up).all() or np.linalg.norm(up[:2]) < 1e-6:
        raise ValueError("Need a gravity vector and a nonvertical optical axis")
    up = up / np.linalg.norm(up)
    side = np.cross(up, [0, 0, 1])
    side /= np.linalg.norm(side)
    rotation = np.stack([np.cross(side, up), side, up])
    return BurstCamera(focal, rotation, height, readout, k1)


def heading(frame, camera, center):
    try:
        edge = propose_screen(frame, center)
        return align_screen(camera, frame, *edge).rotation[0].tolist()
    except ValueError:
        return None


def geometry(cfg):
    return Camera(
        **{k: np.array(v) if k in ("eye", "aim") else v for k, v in cfg.items()}
    )


def predict(directory, lock):
    import cv2

    cv2.setNumThreads(1)
    predictions = {}
    for uid, setup, path in inputs(directory, lock):
        cam = geometry(setup["camera"])
        # Supply an approximate resting marker. It ignores tee height, and
        # replaces a human tap. No heading enters the search or edge fit.
        center = cam.project([0, 0, RADIUS])[:2]
        camera = neutral_camera(
            cam.focal, cam.matrix.T[2], cam.eye[2], cam.readout, cam.k1
        )
        with np.load(path, allow_pickle=False) as data:
            frame = cv2.imdecode(data["images"][: data["sizes"][0]], cv2.IMREAD_COLOR)
        if frame is None:
            raise ValueError("Unable to decode setup frame")
        predictions[uid] = heading(frame, camera, center)
    return predictions


def score(predictions, settings, labels):
    if predictions.keys() != settings.keys() or predictions.keys() != labels.keys():
        raise ValueError("Expected the complete panel")
    groups = {}
    for uid, vector in predictions.items():
        row = labels[uid]
        key = row["environment"] + "_" + row["group"]
        group = groups.setdefault(key, {"clips": 0, "errors": []})
        group["clips"] += 1
        if vector is None:
            continue
        vec = np.asarray(vector, dtype=float)
        if vec.shape != (3,) or not np.isclose(np.linalg.norm(vec), 1):
            raise ValueError("Invalid heading")
        cam = geometry(settings[uid]["camera"])
        forward, side, up = cam.matrix.T @ vec
        if abs(up) > 1e-5:
            raise ValueError("Heading is not level")
        group["errors"].append(abs(np.degrees(np.arctan2(side, forward))))
    for group in groups.values():
        e = np.array(group.pop("errors"))
        group.update(
            reads=len(e),
            within_1_5=int((e <= 1.5).sum()),
            mean_deg=float(e.mean()) if len(e) else None,
            max_deg=float(e.max()) if len(e) else None,
        )
    return groups


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("directory", type=Path)
    p.add_argument("split", choices=["dev", "test"])
    p.add_argument("predictions", type=Path)
    p.add_argument("--score", type=Path, metavar="ANSWERS")
    args = p.parse_args()
    lock = json.loads((INDEX / f"{args.split}-lock.json").read_text())
    if args.score is None:
        result = predict(args.directory, lock)
        with args.predictions.open("x") as f:
            json.dump(result, f, allow_nan=False)
    else:
        report = score(
            json.loads(args.predictions.read_text()),
            locked(args.directory / f"{args.split}-inputs.json", lock["inputs_sha256"]),
            locked(args.score, lock["answers_sha256"]),
        )
        print(json.dumps(report, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
