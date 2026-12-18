"""Confirm a Trail departure on upright 240 Hz RGB frames at 960 by 540.

Require loss of a stationary bright or orange ball followed by a trajectory
extrapolating to its address. The frame is the onset of sustained loss, not
necessarily first contact. Path entries are observed, not interpolated.
"""

from collections import deque
from copy import deepcopy

import numpy as np
from scipy import ndimage

from .indoor_flight import _AFTER, _BEFORE, _WINDOW, _follow, _loss, _result


def _signals(rgb):
    """Luma and red excess. The latter survives blur on a dark hitting mat."""
    r, g, b = np.moveaxis(rgb.astype(np.int16), -1, 0)
    return (19 * r + 38 * g + 7 * b + 32) >> 6, np.minimum(r - g, r - b)


def _cap(values):
    return float(np.partition(values.ravel(), -9)[-9:].mean())


def _marks(before, current, after, orange, base):
    """Localized flashes with finite thickness, allowing a smeared ball image."""
    delta = current - np.maximum(before, after)
    if orange:
        mask = (current >= max(16, base * 0.12)) & (delta >= 9)
    else:
        mask = (current >= max(70, base * 0.54)) & (delta >= 18)
    labels, count = ndimage.label(mask, np.ones((3, 3)))
    if count > 900:
        return []
    candidates = []
    for label, crop in enumerate(ndimage.find_objects(labels), 1):
        height, width = (s.stop - s.start for s in crop)
        if min(width, height) < 4 or max(width, height) > 78:
            continue
        y, x = np.nonzero(labels[crop] == label)
        size = len(x)
        if not 14 <= size <= (1500 if orange else 900) or size < 0.14 * width * height:
            continue
        minor, major = np.linalg.eigvalsh(np.cov(x, y))
        if minor < 1.1**2 or major > minor * 6**2:
            continue
        candidates.append(
            (size, float(crop[1].start + x.mean()), float(crop[0].start + y.mean()))
        )
    return sorted(candidates, reverse=True)[:12]


def _departure(window, origin, base, orange):
    x, y = origin
    x0, y0 = max(0, x - 220), max(0, y - 275)
    region = np.s_[y0 : y + 24, x0 : x + 260]
    planes = [_signals(frame[region])[int(orange)] for frame in window]
    candidates = {}
    for t in range(-1, 7):
        k = _BEFORE + t
        marks = _marks(*planes[k - 1 : k + 2], orange, base)
        candidates[t] = [(n, u + x0, v + y0) for n, u, v in marks]
    return _follow(candidates, origin, "trail")


def track(frames, points):
    """Check independent named [x, y] addresses (or None) in one stream pass.

    Both the loss frame and [frame, x, y] path rows are zero based relative
    to the first supplied frame. Arms do not share results across locations.
    """
    centers = {}
    for arm, point in points.items():
        if point is None:
            centers[arm] = None
        elif np.shape(point) != (2,) or not np.isfinite(point).all():
            raise ValueError("Expected a finite address point")
        else:
            centers[arm] = tuple(map(round, point))
    traces = {
        p: (deque(maxlen=_WINDOW), deque(maxlen=_WINDOW))
        for p in centers.values()
        if p is not None
    }
    results = {None: _result("no_address")}
    results.update({p: _result("insufficient_frames") for p in traces})
    window = deque(maxlen=_WINDOW)
    shape = None
    for tick, frame in enumerate(frames):
        if (
            frame.ndim != 3
            or frame.shape[2] != 3
            or frame.dtype != np.uint8
            or (shape and shape != frame.shape)
        ):
            raise ValueError("Expected equal-sized RGB uint8 frames")
        shape = frame.shape
        if not traces:
            continue
        window.append(frame.copy() if frame.flags.writeable else frame)
        for p, (bright, red) in list(traces.items()):
            x, y = p
            if not (3 <= x < shape[1] - 3 and 3 <= y < shape[0] - 3):
                results[p] = _result("invalid_address")
                del traces[p]
                continue
            luma, excess = _signals(frame[y - 3 : y + 4, x - 3 : x + 4])
            bright.append(_cap(luma))
            red.append(_cap(excess))
            if len(window) < _WINDOW:
                continue
            if results[p]["reason"] == "insufficient_frames":
                results[p] = _result("no_sustained_loss")
            orange = sorted(list(red)[:_BEFORE])[1] >= 80
            base = _loss(red if orange else bright)
            if base is None:
                continue
            path = _departure(window, p, base, orange)
            if path:
                results[p] = _result("outgoing_path", tick - _AFTER + 1, path)
                del traces[p]
            else:
                results[p] = _result("no_outgoing_path")
    return {arm: deepcopy(results[p]) for arm, p in centers.items()}
