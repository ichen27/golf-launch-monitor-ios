"""Offline ridge correction for the Swift fit in forward/right/up metres per second.

Train on separate families. Keep the native fit status and points unchanged.
This estimates a launch vector only, including diagnostics for tentative fits.
"""

import numpy as np

VERSION = "flight-velocity-v2"
FEATURES = [
    "forward",
    "right",
    "up",
    "speed_squared_times_duration",
    "span_s",
    "inliers",
    "rms_px",
    "transverse_noise_mps",
    "forward_depth",
    "lateral_depth",
    "up_depth",
    "drag_forward_depth",
    "drag_lateral_depth",
    "drag_up_depth",
]


def _vector(value):
    v = np.asarray(value, dtype=float)
    if v.shape != (3,) or not np.isfinite(v).all():
        raise ValueError("Expected three finite velocity components")
    return v


def _features(sensor, output):
    if output["result"] == "noFit":
        return None
    if output["result"] not in ("resolved", "tentative"):
        raise ValueError("Unknown native fit state")
    velocity = _vector(output["velocity"])
    times = np.array([p[0] for p in output["points"]], dtype=float)
    n = len(times)
    depth, focal, rms = sensor["rest"][2], sensor["focal"], output["rms"]
    if (
        n < 4
        or output["count"] != n
        or not np.all(np.diff(times) > 0)
        or not (depth > 0 and focal > 0 and rms >= 0)
    ):
        raise ValueError("Invalid native track")
    span = times[-1] - times[0]
    duration = times[-1] - output["impact"]
    # Proxies for drag over the observed window and transverse sensitivity
    # to a pixel error. Neither quantity is a launch label.
    drag = (velocity @ velocity) * duration
    noise = max(0.65, rms) * depth / (focal * span * np.sqrt(n))
    # The short fit is least constrained along the line of sight.
    # Project a speed-dependent term onto that ray in the target frame.
    up, forward = _vector(sensor["up"]), _vector(sensor["forward"])
    ray = _vector(sensor["rest"])
    ray = np.array([forward, np.cross(up, forward), up]) @ (ray / np.linalg.norm(ray))
    features = np.array([*velocity, drag, span, n, rms, noise, *ray, *(drag * ray)])
    if duration <= 0 or not np.isfinite(features).all():
        raise ValueError("Invalid velocity features")
    return features


def _bounded(delta, velocity):
    # Limit leverage of outlying training targets and extrapolated corrections.
    limit = min(1.25, 0.05 * np.linalg.norm(velocity))
    return delta * min(1.0, limit / max(np.linalg.norm(delta), 1e-12))


def fit(rows):
    """Fit (Swift input, Swift output, reference velocity) training rows."""
    x, y = [], []
    for sensor, output, reference in rows:
        features = _features(sensor, output)
        if features is None:
            continue
        x.append(features)
        y.append(_bounded(_vector(reference) - features[:3], features[:3]))
    if len(x) < 20:
        raise ValueError("Need at least 20 native training fits")
    center = np.mean(x, axis=0)
    scale = np.std(x, axis=0)
    scale[scale < 1e-8] = 1
    design = (np.asarray(x) - center) / scale
    bias = np.mean(y, axis=0)
    alpha = 0.1 * len(x)
    weights = np.linalg.solve(
        design.T @ design + alpha * np.eye(len(FEATURES)),
        design.T @ (np.asarray(y) - bias),
    )
    return dict(
        version=VERSION,
        features=FEATURES.copy(),
        fits=len(x),
        alpha=alpha,
        center=center.tolist(),
        scale=scale.tolist(),
        bias=bias.tolist(),
        weights=weights.tolist(),
    )


def predict(model, swift_input_dict, swift_output_dict):
    """Return a bounded diagnostic velocity or None. Never upgrade a fit."""
    x = _features(swift_input_dict, swift_output_dict)
    if x is None:
        return None
    if model["version"] != VERSION or model["features"] != FEATURES:
        raise ValueError("Incompatible velocity model")
    center, scale, weights = (
        np.asarray(model[k], dtype=float) for k in ("center", "scale", "weights")
    )
    if (
        center.shape != x.shape
        or scale.shape != x.shape
        or weights.shape != (len(x), 3)
        or not np.all(scale > 0)
        or not np.isfinite(scale).all()
    ):
        raise ValueError("Invalid velocity model")
    delta = ((x - center) / scale) @ weights + _vector(model["bias"])
    return x[:3] + _bounded(_vector(delta), x[:3])
