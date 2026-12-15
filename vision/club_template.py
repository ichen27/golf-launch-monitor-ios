"""Offline 2D template control for clubhead appearance around impact.

Each frame is sampled on a moving plane facing the target. The template
position and tilt on that plane are features, not a measured 3D impact pose.
"""

from functools import lru_cache

import numpy as np

from flight import RADIUS
from vision.contrast import BurstCamera

FEATURES = (
    "toe_offset_mm",
    "height_mm",
    "tilt_deg",
    "dx",
    "dy",
    "dtilt",
    "prex",
    "prey",
    "pretilt",
    "postx",
    "posty",
    "posttilt",
    "shiftx",
    "shifty",
    "shifttilt",
)


@lru_cache(maxsize=2)
def _templates(wood):
    """Idealized signed grayscale contrast, including a short shaft segment."""
    import cv2

    y, x = np.mgrid[-70:71, -90:91]
    kernels = []
    for angle in range(-49, 30, 4):
        co, si = np.cos(np.radians(angle)), np.sin(np.radians(angle))
        u, v = x * co + y * si, y * co - x * si
        if wood:
            raw = np.where((u / 51) ** 2 + (v / 33) ** 2 < 1, -0.76, 0)
            raw += 1.42 * np.exp(-0.5 * (((u - 15) / 17) ** 2 + ((v + 3) / 18) ** 2))
            raw -= 0.35 * ((abs(u + 0.63 * v + 43) < 6) & (v < -6) & (v > -45))
        else:
            top = (np.abs(u) < np.where(u < 0, 34, 39)) & (v >= -17) & (v < -9)
            dark = (u / 38.0) ** 4 + ((v - 2) / 13) ** 4 < 1
            raw = -0.65 * dark + 1.2 * top
            raw += 0.33 * top * (abs(u) > 20)
            raw -= 0.4 * ((abs(x + 0.50 * y + 39) < 5) & (y < -22) & (y > -65))
            raw += 0.13 * ((abs(u) < 36) & (v < -18) & (v > -24))
        kernel = cv2.GaussianBlur(raw.astype("float32"), (15, 15), 3.2)
        kernel = cv2.resize(
            kernel / np.linalg.norm(kernel), (90, 70), interpolation=cv2.INTER_AREA
        )
        kernels.append((angle, kernel))
    return kernels


def _match(frame, background, wood):
    import cv2

    diff = frame.astype("float32") - background
    if wood:
        contrast = np.clip(diff / 75, -1.15, 1.25)
    else:
        contrast = np.clip((diff - 5) / 38, -1.15, 1.25)
        # Mask bright compact ball-like blobs before looking for the iron lip.
        mask = (frame >= 225) & (diff > 20)
        _, labels, stats, _ = cv2.connectedComponentsWithStats(mask.astype("uint8"))
        for idx, (_, _, w, h, area) in enumerate(stats[1:], 1):
            if 24 <= w <= 62 and h >= 28 and area > 500:
                contrast[labels == idx] = 0
    # Search every 2 mm with a weak preference for the nominal arc.
    padded = cv2.copyMakeBorder(contrast, 40, 40, 29, 29, cv2.BORDER_CONSTANT)
    reduced = cv2.resize(padded, (150, 116), interpolation=cv2.INTER_AREA)
    y, x = np.mgrid[-23:24, -30:31] * 2
    prior = np.exp(-0.5 * ((x / 85) ** 2 + (y / 55) ** 2))
    peaks = []
    for angle, kernel in _templates(wood):
        scores = cv2.matchTemplate(reduced, kernel, cv2.TM_CCORR_NORMED)
        _, score, _, (cx, cy) = cv2.minMaxLoc(scores * prior)
        peaks.append((score, x[cy, cx], y[cy, cx], angle))
    k = max(range(len(peaks)), key=lambda j: peaks[j][0])
    score, cx, cy, angle = peaks[k]
    if 0 < k < len(peaks) - 1:
        left, right = peaks[k - 1][0], peaks[k + 1][0]
        angle += 2 * (right - left) / max(1e-6, 2 * score - left - right)
    return cx, cy, angle, score


def _line(t, p, w):
    design = np.column_stack([np.ones(len(t)), t])
    base = w * np.exp(-0.5 * (t / 7.0) ** 2)
    weight = base
    for _ in range(5):
        scale = np.sqrt(weight[:, None])
        beta = np.linalg.lstsq(design * scale, p * scale, rcond=None)[0]
        error = (design @ beta - p) / [7, 5, 7]
        weight = base / np.sqrt(1 + (error**2).sum(1))
    return beta


def _features(rows):
    missing = np.full(len(FEATURES), np.nan)
    if len(rows) < 3:
        return missing
    rows = np.asarray(rows)
    t, p, s = rows[:, 0], rows[:, 1:4], rows[:, 4]
    ok = (s > 0.28) & (abs(t) < 12.5)
    if (
        ok.sum() < 3
        or not (ok & (t < 0)).any()
        or not (ok & (t > 0)).any()
        or abs(t[ok]).min() > 4.5
    ):
        return missing
    w = s**2
    center, slope = _line(t[ok], p[ok], w[ok])
    sides = []
    for sign in (-1, 1):
        keep = (sign * t > 1.4) & ok
        if keep.sum() < 2:
            sides.append(np.full(3, np.nan))
        else:
            fit = _line(t[keep], p[keep], w[keep])
            sides.append(fit.T @ [1, sign * 6])
    pre, post = sides
    # The ball's offset on the face has the opposite sign to the head's
    # lateral shift. Here the toe is on the right, and image y grows down.
    return np.r_[center * [-1, 1, 1], slope, pre, post, post - pre]


def estimate(images, seconds, config, origin=(0, 0)):
    """Return FEATURES, using NaN for missing tracks or unsupported sides.

    Supply grayscale uint8 frames and seconds relative to impact at mid-scan.
    Use club_rotation's calibration, ball, club_mph and optional wood fields.
    For crops, origin is the top-left corner in original 1920 × 1080 pixels.
    """
    import cv2

    camera = BurstCamera(
        config["focal"],
        np.array(config["rotation"]),
        config["height_above_tee"],
        config["readout"],
        config.get("k1", 0),
    )
    times = np.asarray(seconds, dtype=float)
    frames = np.asarray(images)
    ball = np.asarray(config["ball"], dtype=float)
    origin = np.asarray(origin, dtype=float)
    wood = config.get("wood", False)
    speed = config["club_mph"]
    if (
        frames.ndim != 3
        or frames.dtype != np.uint8
        or min(frames.shape[1:]) == 0
        or times.shape != (len(frames),)
        or not np.isfinite(times).all()
        or np.any(np.diff(times) <= 0)
        or camera.k1 != 0
        or not 0 < speed <= 160
        or ball.shape != (2,)
        or origin.shape != (2,)
        or not np.isfinite([ball, origin]).all()
        or not isinstance(wood, (bool, np.bool_))
    ):
        raise ValueError(
            "Expected ordered grayscale frames and an undistorted calibration"
        )
    xy = 2 * ball + 0.5
    if (
        np.any(origin < 0)
        or np.any(origin + frames.shape[:0:-1] > [1920, 1080])
        or np.any(xy - origin < 0)
        or np.any(xy - origin >= frames.shape[:0:-1])
    ):
        raise ValueError("Expected a crop containing the resting ball")
    ray = camera.ray(ball)
    if ray @ camera.rotation[2] >= -0.005:
        raise ValueError("Ball must be below the horizon")
    center = ray * (-(camera.height_above_tee - RADIUS) / (ray @ camera.rotation[2]))
    keep = (times > -0.024) & (times < 0.030)
    if keep.sum() < 3:
        return _features([])
    frames = frames[keep]
    background = np.median(frames, axis=0).astype("uint8")
    # The moving plane samples one millimeter per pixel in lateral and
    # vertical directions. Iterate row exposure time for every sample.
    y, x = np.mgrid[-75:76, -125:126].astype("float32")
    rows = []
    for frame, t in zip(frames, times[keep]):
        initial = t + camera.readout * ((xy[1] + 0.5) / 1080 - 0.5)
        if abs(initial) > 0.016:
            continue
        dt = np.full_like(x, initial)
        for _ in range(4):
            u = dt * (speed * 0.44704) * np.where(dt < 0, 1, 0.73)
            forward = u - (0.062 if wood else 0.032)
            lateral = -0.22 * u * u - 0.03 * u + x * 0.001
            height = 0.34 * u * u + (0.02 if wood else -0.035) * u - y * 0.001
            xyz = (
                np.stack((forward, lateral, height), axis=-1) @ camera.rotation + center
            )
            if (xyz[:, :, 2] <= 0.1).any():
                raise ValueError("Head plane leaves the camera view")
            shift = (xyz[:, :, :2] / xyz[:, :, 2:] - ray[:2]) * [
                2 * camera.focal,
                -2 * camera.focal,
            ]
            dt = t + camera.readout * ((xy[1] + shift[:, :, 1] + 0.5) / 1080 - 0.5)
        grid = (shift + (xy - origin)).astype("float32")
        patches = [
            cv2.remap(im, grid, None, cv2.INTER_LINEAR, borderMode=cv2.BORDER_REPLICATE)
            for im in (frame, background)
        ]
        rows.append([dt[75, 125] * 1000, *_match(*patches, wood)])
    return _features(rows)
