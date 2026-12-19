"""Offline perspective refit for fixed 240 fps Behind regulation tracks."""

import numpy as np
from scipy.optimize import least_squares

from flight import INITIAL, RADIUS, acceleration, launch


def apply(raw, meta):
    """Refine launch only, keeping native timing, detections and other outputs for audit."""
    values = raw.get("values")
    station = raw.get("station")
    track = raw.get("track") or []
    # Off-station native analysis deliberately avoids size-based depth.
    if (
        not values
        or len(values) != 12
        or not station
        or len(station) != 128
        or station[38] != 0
        or station[39] != 0
        or not 4 <= len(track) <= 11
        or meta.get("mode") != "portrait"
        or meta.get("foam") is not None
        or meta.get("k1", 0) != 0
    ):
        return raw
    samples = np.asarray(track, dtype=float)
    matrix = np.asarray(meta["matrix"], dtype=float)
    eye = np.asarray(meta["eye"], dtype=float)
    offset = np.asarray(meta["offset"], dtype=float)
    focal, scan, tee = meta["focal"], meta["scan"], station[36] / 1000
    if (
        samples.shape != (len(track), 5)
        or not np.isfinite(samples).all()
        or matrix.shape != (3, 3)
        or not np.allclose(matrix.T @ matrix, np.eye(3), atol=1e-5)
        or eye.shape != (3,)
        or not np.isfinite(eye).all()
        or offset.shape != (2,)
        or not ((offset >= 0) & (offset <= [76, 768])).all()
        or not 655 <= focal <= 700
        or not 0 <= scan <= 0.01
        or not 0 <= tee <= 0.102
        or not 4.4 <= station[15] <= 7.6
    ):
        return raw

    frame, x, y, diameter, confidence = samples.T
    if (
        not 5 <= frame[0] < frame[-1] <= 15
        or np.any(np.diff(frame) < 1)
        or np.any(frame % 1)
        or np.any((x < 0) | (x >= 464) | (y < 0) | (y >= 192))
        or np.any(diameter <= 0)
        or np.any((confidence <= 0) | (confidence > 1))
    ):
        return raw
    origin = matrix @ ([0, 0, RADIUS + tee] - eye)
    if origin[2] < 0.25:
        return raw
    uv = (samples[:, 1:3] + offset - [269.5, 479.5]) * [1, -1]
    # The 540 x 960 upright image scans from right to left.
    ticks = frame - 240 * scan * uv[:, 0] / 540
    if np.any(np.diff(ticks) <= 0):
        return raw

    # Native estimates supply a starting velocity and an approximate lift force.
    # Freeze the initial acceleration over this short, sub-50 ms window.
    try:
        velocity, axis, surface = launch([*values[:3], *values[10:12]])
    except ValueError:
        return raw
    accel = acceleration(velocity, 0, axis, surface, INITIAL)[:, 0]
    # Taper partly cropped detections without throwing out the entire frame.
    edge = np.minimum.reduce((x, 463 - x, y, 191 - y))
    support = confidence * np.clip(0.5 + edge / diameter, 0, 1)
    weight = support[:, None] ** 2

    def residual(p):
        dt = (ticks[:, None] - p[3]) / 240
        view = origin + (dt * (p[:3] + 0.5 * dt * accel)) @ matrix.T
        projected = focal * view[:, :2] / view[:, 2:]
        size = 2 * RADIUS * focal / view[:, 2]
        return np.column_stack((projected - uv, size - diameter))

    result = least_squares(
        lambda p: (weight * residual(p)).ravel(),
        [*velocity[:, 0], station[15]],
        loss="soft_l1",
        f_scale=0.15,
        max_nfev=36,
    )
    vx, vy, vz, phase = result.x
    speed = float(np.linalg.norm(result.x[:3]) / 0.44704)
    elevation = float(np.degrees(np.arctan2(vz, np.hypot(vx, vy))))
    direction = float(np.degrees(np.arctan2(vy, vx)))
    revised = [speed, elevation, direction]
    if (
        not result.success
        or not 4.4 < phase < 7.6
        or phase >= ticks[0]
        or not 0 < speed <= 230
        or not 0 < elevation < 90
        or not abs(direction) < 45
        or np.mean(np.abs(residual(result.x))) > 0.65
        or np.any(np.abs(np.subtract(revised, values[:3])) > [10, 3, 2])
    ):
        return raw
    return dict(raw, values=[*revised, *values[3:]])
