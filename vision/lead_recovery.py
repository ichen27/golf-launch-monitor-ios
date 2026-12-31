"""Recover absent Lead launches from motion streaks in a calibrated, fixed burst."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import math
from pathlib import Path

import numpy as np
from scipy.optimize import least_squares

FPS = 240
WIDTH, HEIGHT = 960, 540
PRINCIPAL = np.array([(WIDTH - 1) / 2, (HEIGHT - 1) / 2])
TILT = math.radians(58)  # Same square Lead jig as paired_native.lead.
RADIUS = 0.021335


def _streaks(frames, first, rest):
    """A fast ball can be several diameters long during one shutter interval."""
    import cv2

    x0, y0, diameter = rest
    left = int(x0 + diameter * 0.5)
    bg = frames[0, :, left:]
    kernel = np.ones((5, 5), np.uint8)
    for j in range(first, min(first + 18, len(frames))):
        after = frames[j, :, left:]
        diff = cv2.subtract(after, bg)
        mask = cv2.threshold(diff, 22, 255, cv2.THRESH_BINARY)[1]
        mask = cv2.morphologyEx(mask, cv2.MORPH_CLOSE, kernel)
        for contour in cv2.findContours(
            mask, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_SIMPLE
        )[0]:
            x, y, w, h = cv2.boundingRect(contour)
            if (
                x == 0
                or x + w >= bg.shape[1]
                or y == 0
                or y + h >= HEIGHT
                or not 13 <= w <= 150
                or not 12 <= h <= 100
                or cv2.contourArea(contour) <= 118
            ):
                continue
            # Use the silhouette midpoint. A luminance centroid follows highlights.
            cx, cy = x + left + (w - 1) / 2, y + (h - 1) / 2
            dx, dy = cx - x0, cy - y0
            if not -1.6 < dy / dx < 0.75:
                continue
            normal = np.array([-dy, dx]) / math.hypot(dx, dy)
            thickness = np.ptp(contour[:, 0, :] @ normal) + 1
            if not 0.76 * diameter < thickness < 1.68 * diameter:
                continue
            region = np.s_[y : y + h, x : x + w]
            before2 = bg[region].astype(float) ** 2
            gain = (after[region].astype(float) ** 2 - before2) / (255**2 - before2 + 1)
            if gain[diff[region] > 18].sum() >= 60:
                yield j, cx, cy


def _track(rest, candidates):
    """Choose a ray through the resting ball with support from multiple frames."""
    points = np.asarray(candidates, float)
    # Avoid a quadratic search on a frame full of clutter or camera motion.
    if not 4 <= len(points) <= 256:
        return None
    delta = points[:, 1:] - rest[:2]
    angles = np.arctan2(delta[:, 1], delta[:, 0])
    distances = np.abs(np.sin(angles[:, None] - angles)) * np.linalg.norm(delta, axis=1)
    errors = distances[(distances < 4).sum(axis=1).argmax()]
    chosen = {}
    for point, error in zip(points, errors, strict=True):
        frame = point[0]
        if error < 4 and (frame not in chosen or chosen[frame][0] > error):
            chosen[frame] = error, point
    if len(chosen) < 4:
        return None
    track = np.stack([entry[1] for entry in chosen.values()])
    if np.any(np.diff(track[:, 1]) <= 0) or track[-1, 1] - track[0, 1] < 160:
        return None
    return track


def solve(first, rest, calibration, track):
    """Fit the initial velocity and impact time to row-timed foreground centers."""
    s, c = math.sin(TILT), math.cos(TILT)
    f = calibration["focal"]
    start = np.array(rest[:2]) - PRINCIPAL
    z0 = (calibration["height"] - calibration["tee"] - RADIUS) / (s + c * start[1] / f)
    if not 0.7 <= z0 <= 4:
        raise ValueError("invalid Lead placement")
    frame, x, y = track.T
    delta = np.column_stack([x, y]) - rest[:2]
    t = (frame - first) / FPS + calibration["readout"] * delta[:, 1] / HEIGHT

    # The constant-velocity pinhole projection is rational in time. Cross
    # multiplication gives a linear initialization even for an unknown impact.
    a, b, k = np.linalg.lstsq(
        np.column_stack([t, np.ones_like(t), t * delta[:, 0]]), delta[:, 0], rcond=None
    )[0]
    if a <= 0.01:
        return None
    impact = -b / a
    if abs(impact) > 0.03 or abs(1 - k * impact) < 1e-4:
        return None
    step = t - impact
    rate = -k / (1 - k * impact)
    slope = step @ (delta * (1 + rate * step[:, None])) / (step @ step)
    velocity = (slope + start * rate) * z0 / f

    def residual(p):
        tau = t - p[0]
        # Short-time quadratic drag and gravity approximation in camera space.
        move = tau * (1 - 0.5 * 0.0045 * np.linalg.norm(p[1:]) * tau)
        drop = 4.903325 * tau**2
        depth = z0 + p[3] * move + s * drop
        coords = move[:, None] * p[1:3] + drop[:, None] * [0, c]
        return (
            (start * z0 + f * coords) / np.maximum(depth[:, None], 0.1) - start - delta
        ).ravel()

    fit = least_squares(
        residual,
        [impact, *velocity, rate * z0],
        loss="soft_l1",
        f_scale=0.5,
        x_scale="jac",
        max_nfev=24,
    )
    dt, vx, vy, vz = fit.x
    right, up = s * vy - c * vz, -c * vy - s * vz
    speed = math.hypot(vx, right, up)
    direction = math.degrees(math.atan2(right, vx))
    elevation = math.degrees(math.atan2(up, math.hypot(vx, right)))
    error = np.linalg.norm(fit.fun.reshape(-1, 2), axis=1)
    if not (
        fit.success
        and -0.75 <= dt * FPS <= 2.5
        and dt < t[0]
        and np.median(error) < 1
        and error.max() < 2.5
        and 5 < speed < 92
        and 0.5 < elevation < 60
        and abs(direction) < 30
    ):
        return None
    return dict(
        speed_mps=speed,
        elevation_deg=elevation,
        azimuth_deg=direction,
        lead_recovery=dict(
            centers=track.tolist(),
            median_px=float(np.median(error)),
            impact_seconds=first / FPS
            + dt
            + start[1] * calibration["readout"] / HEIGHT,
        ),
    )


def recover(folder, raw):
    """Add only a complete missing launch. Preserve all original native fields."""
    result = dict(raw)
    fields = ("speed_mps", "elevation_deg", "azimuth_deg")
    if any(raw.get(k) is not None for k in fields) or not raw.get("rest"):
        return result

    from vision.paired_native import load

    rest = raw["rest"]
    native = raw.get("raw_detections")
    if not native or len(native[0]) != 4 or native[0][:3] != rest or len(rest) != 3:
        raise ValueError("missing native resting observation")
    first = round(native[0][3] * FPS)
    m, frames = load(folder, "Lead")
    if (
        frames.shape[1:] != (HEIGHT, WIDTH)
        or not 1 <= first < len(frames)
        or m["k1"] != 0
        or not 0 <= m["readout"] <= 1 / FPS
        or not 0 < m["exposure"] <= 1 / FPS
        or not 250 <= m["focal"] <= 2000
        or not 0 <= rest[0] < WIDTH - rest[2]
        or not 0 <= rest[1] < HEIGHT
        or not 10 <= rest[2] <= 90
    ):
        raise ValueError("expected the level 240 fps Lead replay jig")
    track = _track(rest, list(_streaks(frames, first, rest)))
    if track is not None:
        result.update(solve(first, rest, m, track) or {})
    return result


def main():
    import cv2

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("data", type=Path)
    parser.add_argument("results", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--count", type=int, default=550)
    args = parser.parse_args()
    if args.count < 1:
        parser.error("expected a positive burst count")
    cv2.setNumThreads(1)
    args.output.mkdir(parents=True, exist_ok=False)
    for i in range(args.count):
        name = f"{i:03d}-Lead.json"
        raw = json.loads((args.results / name).read_bytes())
        row = recover(args.data / f"{i:03d}", raw)
        (args.output / name).write_text(json.dumps(row, allow_nan=False) + "\n")


if __name__ == "__main__":
    main()
