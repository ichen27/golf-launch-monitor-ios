"""Optional speed-only sensitivity check for off-station portrait regulation tracks."""

import numpy as np
from scipy.optimize import least_squares

from flight import RADIUS, launch


def apply(raw, meta):
    """Compare identical center-only fits with and without detector support weights."""
    station = raw.get("station")
    values = raw.get("values")
    path = raw.get("track") or []
    # Legacy native Behind exports flagged the launch fallback only in zone mode.
    if station is not None:
        if len(station) != 128 or station[38] != 1:
            return raw
    elif raw.get("centersOnly", raw.get("inferred")) is not True:
        return raw
    if (
        meta.get("mode") != "portrait"
        or meta.get("foam") is not None
        or meta.get("k1", 0) != 0
        or any(
            meta.get(k) is None
            for k in ("matrix", "eye", "offset", "focal", "scan", "tee")
        )
        or not values
        or len(values) != 12
        or not 4 <= len(path) <= 11
    ):
        return raw

    track = np.asarray(path, dtype=float)
    matrix = np.asarray(meta["matrix"], dtype=float)
    eye = np.asarray(meta["eye"], dtype=float)
    offset = np.asarray(meta["offset"], dtype=float)
    focal, tee, scan = meta["focal"], meta["tee"], meta["scan"]
    if (
        track.shape != (len(path), 5)
        or not np.isfinite(track).all()
        or matrix.shape != (3, 3)
        or not np.allclose(matrix.T @ matrix, np.eye(3), atol=1e-5)
        or eye.shape != (3,)
        or not np.isfinite(eye).all()
        or offset.shape != (2,)
        or not ((offset >= 0) & (offset <= [76, 768])).all()
        or not 655 <= focal <= 700
        or not 0 <= scan <= 0.01
        or not 0 <= tee <= 0.102
    ):
        return raw
    yaw = np.arctan2(matrix[2, 1], matrix[2, 0])
    across = eye[1] * np.cos(yaw) - eye[0] * np.sin(yaw)
    if abs(across + 0.48) <= 0.08:
        return raw

    frame, x, y, diameter, confidence = track.T
    if (
        not 5 <= frame[0] < frame[-1] <= 15
        or np.any(np.diff(frame) < 1)
        or np.any(frame % 1)
        or np.any((x < 0) | (x >= 464) | (y < 0) | (y >= 192))
        or np.any(diameter <= 0)
        or np.any((confidence <= 0) | (confidence > 1))
    ):
        return raw
    uv = (track[:, 1:3] + offset - [269.5, 479.5]) * [1, -1]
    ticks = frame - uv[:, 0] * scan * 240 / 540
    start = matrix @ ([0, 0, RADIUS + tee] - eye)
    if start[2] < 0.25 or np.any(np.diff(ticks) <= 0):
        return raw
    try:
        velocity, _, _ = launch([*values[:3], 0, 0])
    except ValueError:
        return raw
    initial = [*velocity[:, 0], 6]
    lower, upper = [0.01, -40, -9, 4.4], [110, 40, 70, 7.6]
    if np.any(np.less(initial, lower)) or np.any(np.greater(initial, upper)):
        return raw

    # Match PortraitSolver's short-window drag, gravity and lateral prior.
    # Diameter enters only the crop-edge test, never the depth residual.
    def residual(p, weight):
        dt = (ticks[:, None] - p[3]) / 240
        accel = [0, 0, -9.80665] - 0.006 * np.linalg.norm(p[:3]) * p[:3]
        point = start + (dt * (p[:3] + 0.5 * dt * accel)) @ matrix.T
        error = focal * point[:, :2] / point[:, 2:] - uv
        return np.r_[(error * weight).ravel(), 0.045 * p[1]]

    def speed(weight):
        fit = least_squares(
            residual,
            initial,
            args=(weight,),
            loss="soft_l1",
            f_scale=0.65,
            bounds=(lower, upper),
            max_nfev=36,
        )
        if not fit.success or fit.x[3] >= ticks[0] or np.any(fit.active_mask):
            return None
        return float(np.linalg.norm(fit.x[:3]) / 0.44704)

    edge = np.minimum(y, 191 - y)
    support = confidence * np.clip(0.5 + edge / diameter, 0, 1)
    plain, weighted = speed(1.0), speed(support[:, None] ** 2)
    if plain is None or weighted is None or abs(weighted - plain) > 10:
        return raw
    # Keep any native calibration offset. Neither fit supplies new angles.
    corrected = values[0] + (weighted - plain)
    if not 0 < corrected <= 230:
        return raw
    return dict(raw, values=[corrected, *values[1:]])
