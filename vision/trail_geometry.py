"""Offline, fixed-track aerodynamic refit for calibrated regulation Trail returns."""

import numpy as np
from scipy.optimize import least_squares

from flight import RADIUS, acceleration, launch
from vision.engine_video import Sensor


def _coefficients(speed, _spin_ratio):
    # Match Estimator.fitCenters' unmarked-ball prior in iOS/Core/Launch.swift.
    return 0.23 + 0.12 / (1 + (speed / 32) ** 6), 0.25 / (1 + (speed / 65) ** 3)


def apply(raw, meta):
    """Replace only an accepted launch. A missing or rejected fit keeps the input."""
    native = raw.get("launch")
    track = raw.get("track") or []
    if (
        not native
        or len(track) < 5
        or meta.get("foam") is not None
        or meta.get("matStart")
        or meta.get("screenEdge")
        or meta.get("k1") != 0
    ):
        return raw

    # The detector already applied the row-readout correction to each timestamp.
    obs = np.array([[p["pixel"]["x"], p["pixel"]["y"], p["diameter"]] for p in track])
    times = np.array([p["time"] for p in track])
    if (
        not np.isfinite(obs).all()
        or np.any(obs[:, 2] <= 0)
        or not np.isfinite(times).all()
        or not 0.015 <= np.ptp(times) <= 0.09
        or not ((np.diff(times) > 0) & (np.diff(times) < 0.03)).all()
    ):
        return raw

    # Sensor solves the two-marker pose and normally projects to 1920 x 1080.
    # Native analysis uses the original half-resolution calibration coordinates.
    camera = Sensor(meta)
    camera.width, camera.height, camera.focal = 960, 540, meta["focal"]
    shot = [native[k] for k in ("mph", "elevation", "direction")]
    velocity, axis, surface = launch([*shot, 0, 0])
    # Freeze short-window acceleration at the native velocity. Spin is unknown.
    accel = acceleration(velocity, 0, axis, surface, _coefficients)[:, 0]
    origin = np.array([0, 0, meta["tee"] + RADIUS])
    lag = (times[0] - native["impactSeconds"]) * 240

    def errors(x):
        dt = (times - times[0] + x[3] / 240)[:, None]
        points = origin + dt * (x[:3] + 0.5 * dt * accel)
        d = camera.project(points) - obs
        d[:, 2] *= 0.55  # Preserve the native projected diameter constraint.
        return d.ravel()

    result = least_squares(
        errors, [*velocity[:, 0], lag], loss="soft_l1", f_scale=0.65, max_nfev=14
    )
    v = result.x[:3]
    mph = float(np.linalg.norm(v) / 0.44704)
    elevation = float(np.degrees(np.arctan2(v[2], np.hypot(*v[:2]))))
    direction = float(np.degrees(np.arctan2(v[1], v[0])))
    impact = float(times[0] - result.x[3] / 240)
    median = float(np.median(np.linalg.norm(result.fun.reshape(-1, 3)[:, :2], axis=1)))
    if (
        not result.success
        or median > 1.5
        or not 0 < result.x[3] < 10
        or impact < 0
        or not 3 <= mph <= 205
        or not 0.1 <= elevation <= 60
        or abs(direction) >= 30
        or abs(mph - shot[0]) > 6
        or abs(elevation - shot[1]) > 3
        or abs(direction - shot[2]) > 3
    ):
        return raw
    updated = dict(
        native,
        mph=mph,
        elevation=elevation,
        direction=direction,
        impactSeconds=impact,
        medianPixelError=median,
    )
    return dict(raw, launch=updated)
