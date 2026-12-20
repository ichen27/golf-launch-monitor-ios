"""Pre-impact seven-iron edge motion in calibrated 240 Hz Trail crops.

Only a timing anchor, camera calibration and the original pixels enter the
measurement. A short, inclined circular arc supplies the missing depth.
"""

import numpy as np
from scipy.optimize import least_squares

from vision.club_pose import geometry
from vision.club_rotation import _arc, read_burst

# Parameters in mph, degrees, degrees, metres, degrees, mm and mm.
# A broad 80 mph initialization determines the search window, not the reading.
_SEED = np.array([80, 0, -3, 1.5, 57, 0, 0], dtype=float)
_SCALE = np.array([100, 4, 3, 0.20, 6, 10, 8])
_LIMITS = ([20, -20, -15, 0.8, 25, -60, -30], [130, 20, 15, 3, 89, 60, 35])


def _project(seconds, camera, center, parameters):
    """Project the moving iron lip, millimetre offsets relative to the ball."""
    speed, path, attack, radius, incline, lateral, vertical = parameters
    path, attack, incline = np.radians([path, attack, incline])
    tangent = np.array(
        [
            np.cos(path) * np.cos(attack),
            np.sin(path) * np.cos(attack),
            np.sin(attack),
        ]
    )
    normal = np.array([0, -np.cos(incline), np.sin(incline)])
    normal -= tangent * (tangent @ normal)
    normal /= np.linalg.norm(normal)
    angle = (seconds * speed * 0.44704 / radius)[:, None]
    offset = (
        radius * np.sin(angle) * tangent
        + radius * (1 - np.cos(angle)) * normal
        + [-0.036, lateral * 0.001, vertical * 0.001]
    )
    points = center + offset @ camera.rotation
    return points[:, :2] / np.maximum(points[:, 2:], 0.1) * [
        2 * camera.focal,
        -2 * camera.focal,
    ] + [959.5, 539.5]


def _lip(gray, background, origin, center, scale):
    """Locate the two moving highlights bordering the dark back cavity."""
    import cv2

    moving = (gray > 217) & (gray.astype("int16") > background + 20)
    _, _, stats, loc = cv2.connectedComponentsWithStats(moving.astype("uint8"))
    candidates = []
    for j, (_, _, w, h, area) in enumerate(stats[1:], 1):
        point = loc[j] + origin
        dx, dy = (point - center) / scale
        if abs(dx) > 0.17 or abs(dy) > 0.14 or w / h < 0.75:
            continue
        if w / scale <= 0.08 and h / scale <= 0.02 and area >= 10:
            candidates.append((point, area))
    best, chosen = 0, None
    for ix, (left, a) in enumerate(candidates):
        for right, b in candidates[ix:]:
            separation = np.linalg.norm(left - right) / scale
            if separation > 0.052 or abs(left[1] - right[1]) > 0.017 * scale:
                continue
            middle = (left + right) * 0.5
            offset = (middle - center) / (0.08 * scale)
            score = (a + b if separation else a) * np.exp(-0.5 * (offset @ offset))
            if separation >= 0.018:
                score *= 3
            if score > best:
                best, chosen = score, (*middle, separation)
    return chosen if best >= 15 else None


def fit_edges(camera, ball, observations):
    """Fit timestamp, x, y and highlight separation observations (s, px, px, m)."""
    points = np.asarray(observations, dtype=float)
    if not points.size:
        return dict(clubSpeed=None, frames=0, reason="missing edge")
    if points.ndim != 2 or points.shape[1] != 4 or not np.isfinite(points).all():
        raise ValueError("Expected finite edge observations")
    t = points[:, 0]
    if (np.diff(t) <= 0).any() or (t >= 0).any() or (points[:, 3] < 0).any():
        raise ValueError("Expected ordered pre-impact edges")
    paired = points[:, 3] > 0.015
    report = dict(
        clubSpeed=None,
        frames=len(t),
        paired=int(paired.sum()),
        span_ms=float(np.ptp(t) * 1000),
    )
    if len(t) < 4 or np.ptp(t) < 0.011 or t[-1] < -0.006 or paired.sum() < 2:
        return dict(report, reason="insufficient motion")
    center = geometry(camera, ball)
    width = np.where(paired, 4.0, 9.0)[:, None]

    def errors(p):
        return _project(t, camera, center, p) - points[:, 1:3]

    def residual(p):
        return np.r_[(errors(p) / width).ravel(), (p - _SEED) / _SCALE]

    fit = least_squares(residual, _SEED, loss="soft_l1", bounds=_LIMITS)
    err = np.linalg.norm(errors(fit.x), axis=1)
    # Local sensitivity to the assumed pixel and nuisance parameter scales.
    # This is not a calibrated confidence interval.
    sensitivity = np.sqrt(np.linalg.pinv(fit.jac.T @ fit.jac)[0, 0])
    report.update(
        rms_px=float(np.sqrt(np.mean(err**2))), sensitivity_mph=float(sensitivity)
    )
    if (
        not fit.success
        or fit.active_mask.any()
        or sensitivity > 9
        or report["rms_px"] > 12
        or err.max() > 25
    ):
        return dict(report, reason="unstable geometry")
    return dict(report, clubSpeed=float(fit.x[0]))


def measure(camera, ball, images, seconds, origin):
    """Track pre-impact edges using a whole-burst background. Input coordinates are full-HD native pixels."""
    if camera.k1 or camera.readout:
        raise ValueError("Requires undistorted, mid-scan timestamps")
    if len(images) != len(seconds) or images.ndim != 3 or images.dtype != np.uint8:
        raise ValueError("Expected a timed grayscale byte burst")
    seconds = np.asarray(seconds)
    if not np.isfinite(seconds).all() or np.any(np.diff(seconds) <= 0):
        raise ValueError("Non-monotonic camera timestamps")
    if len(images) < 5:
        return dict(clubSpeed=None, frames=0, reason="short burst")
    background = np.median(images, axis=0).astype(np.int16)
    xy, scales, times = _arc(camera, ball, seconds, _SEED[0], False)
    observations = []
    for frame, center, scale, t in zip(images, xy, scales, times, strict=True):
        # Five sensor periods. Outside this window the shaft frequently
        # masks the head or the head leaves the available crop.
        if not (-5 / 240 < t < -0.0004):
            continue
        point = _lip(frame, background, origin, center, scale)
        if point is not None:
            observations.append((t, *point))
    return fit_edges(camera, ball, observations)


def replay(movie, config):
    """Use a club_rotation-compatible timing and calibration dictionary."""
    burst = read_burst(movie, config)
    if burst is None:
        return dict(clubSpeed=None, frames=0, reason="missing burst")
    return measure(*burst)
