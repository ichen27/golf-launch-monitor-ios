"""Offline cue from the moving head silhouette before and after impact.

The intercepts are image-plane residuals from an approximate swing arc. They
are not millimetres of strike location. A separate evaluator checks for any
predictive value beyond the club and launch readings.
"""

import argparse
import json
from pathlib import Path

import numpy as np

from vision.club_pose import fit
from vision.club_rotation import _arc, read_burst
from vision.contrast import BurstCamera
from vision.view_replay import rotation_setup


def lateral_mm(cue, azimuth):
    """Approximate lateral contact relative to an assumed centered head.

    A head displaced toward image right implies contact on its left. Ignore
    face yaw and perspective changes over the short extrapolation. Limit
    foreshortening to 2.5x. This is an offline estimate for right-hand setups.
    """
    if cue is None:
        return None
    width = np.cos(np.deg2rad(azimuth))
    if (
        len(cue) != 4
        or not np.isfinite(cue).all()
        or not np.isfinite(width)
        or width < 0.4
    ):
        return None
    return float(-(cue[0] + cue[2]) / (2 * width))


def camera_azimuth(config):
    x, y = config["ball"]
    ray = [(x - 479.5) / config["focal"], (269.5 - y) / config["focal"], 1.0]
    u = np.array(config["rotation"]) @ ray
    return float(np.degrees(np.arctan2(-u[1], u[0])))


def intercepts(observations):
    """Extrapolate two motion centroids to the inferred contact time."""
    if len(observations) < 4:
        return None
    times, x, y = np.asarray(observations).T
    out = []
    for side in (-1, 1):
        take = (side * times >= 0.002) & (side * times <= 0.0165)
        t = times[take] * 1000
        if len(t) < 2 or np.ptp(t) < 3 or np.min(abs(t)) > 8:
            return None
        design = np.column_stack([np.ones(len(t)), t])
        fit = np.linalg.lstsq(design, np.column_stack([x[take], y[take]]), rcond=None)[
            0
        ]
        out.extend(fit[0].tolist())
    return out


def motion(images, times, origin, config):
    """Use 1080p grayscale crops, seconds relative to inferred impact."""
    import cv2

    camera = BurstCamera(
        config["focal"],
        np.array(config["rotation"]),
        config["height_above_tee"],
        config["readout"],
    )
    ball = np.array(config["ball"])
    times = np.asarray(times)
    if (
        len(times) != len(images)
        or not np.isfinite(times).all()
        or np.any(np.diff(times) <= 0)
    ):
        raise ValueError("Expected a timestamp per ordered frame")
    if len(times) < 4:
        return None
    bg = np.median(images, axis=0).astype(np.uint8)
    centers, scales, clock = _arc(
        camera, ball, times, config["club_mph"], config.get("wood", False)
    )
    yy, xx = np.mgrid[-48:49, -48:49] * 2.0
    prior = np.exp(-0.5 * ((xx / 45) ** 2 + (yy / 32) ** 2))
    observations = []
    for image, xy, scale, t in zip(images, centers, scales, clock):
        if not 0.002 <= abs(t) <= 0.0165:
            continue
        # Pull a common 2 mm sampling grid around the predicted head.
        u = xy[0] + xx * scale / 1000
        v = xy[1] + yy * scale / 1000
        x, y = u - origin[0], v - origin[1]
        if (
            x.min() < 0
            or y.min() < 0
            or x.max() >= bg.shape[1] - 1
            or y.max() >= bg.shape[0] - 1
        ):
            continue

        def patch(frame):
            return cv2.remap(frame, x.astype("f4"), y.astype("f4"), cv2.INTER_LINEAR)

        diff = cv2.absdiff(patch(image), patch(bg)).astype(float)
        change = np.clip((diff - 12) / 40, 0, 1)
        # Suppress the stationary ball and the hole left by its departure.
        mask = np.hypot(u - 2 * ball[0] - 0.5, v - 2 * ball[1] - 0.5) > scale * 0.025
        weights = prior * change * mask
        total = weights.sum()
        if total >= 80:
            observations.append(
                [t, (weights * xx).sum() / total, (weights * yy).sum() / total]
            )
    return intercepts(observations)


def extract(movie, config):
    burst = read_burst(movie, config)
    if burst is None:
        return None
    _, _, images, times, origin = burst
    return motion(images, times, origin, config)


def synthetic(folder, row):
    """Run the silhouette and rigid-head fits on the same decoded pixels."""
    missing = dict(motion=None, pose_mm=None)
    if "launch" not in row:
        return missing
    setup = json.loads((folder / "setup.json").read_text())
    # Synthetic clips are constant-rate, unlike original phone footage.
    config = rotation_setup(setup, dict(row, times=np.arange(88) / 240))
    burst = read_burst(folder / "swing.mp4", config)
    if burst is None:
        return missing
    _, _, images, times, origin = burst
    cue = motion(images, times, origin, config)
    launch = [row["launch"][k] for k in ("mph", "elevation", "direction")]
    pose = fit(
        *burst,
        launch,
        config["club_mph"],
        config["wood"],
        difference=True,
        known_family=True,
    )
    return dict(
        motion=cue,
        pose_mm=None if pose is None else (pose.parameters[:2] * 1000).tolist(),
    )


if __name__ == "__main__":
    import cv2

    cv2.setNumThreads(1)
    p = argparse.ArgumentParser(description=__doc__)
    modes = p.add_subparsers(dest="mode", required=True)
    clip = modes.add_parser("phone")
    clip.add_argument("movie", type=Path)
    clip.add_argument("config", type=Path)
    batch = modes.add_parser("grid")
    batch.add_argument("clips", type=Path)
    batch.add_argument("predictions", type=Path)
    batch.add_argument("output", type=Path)
    args = p.parse_args()
    if args.mode == "phone":
        config = json.loads(args.config.read_text())
        cue = extract(args.movie, config)
        print(
            json.dumps(
                dict(motion=cue, lateral_mm=lateral_mm(cue, camera_azimuth(config))),
                allow_nan=False,
            )
        )
        raise SystemExit
    args.output.mkdir(parents=True, exist_ok=False)
    for f in sorted(args.predictions.glob("*.json")):
        cue = synthetic(args.clips / f.stem, json.loads(f.read_text()))
        (args.output / f.name).write_text(json.dumps(cue, allow_nan=False))
