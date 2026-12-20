"""Offline strike confirmation from loss of a resting ball and its outgoing path.

Inputs are 240 Hz grayscale at working resolution. Angles imply image orientation
only. A local peak disappearing is necessary but never sufficient. The reported
frame marks the onset of sustained loss. Physical contact can precede it.
"""

from collections import deque
from copy import deepcopy
from math import hypot

import numpy as np
from scipy import ndimage

_BEFORE = 4
_AFTER = 8
_WINDOW = _BEFORE + _AFTER
# Working pixel search extents from the address point (left, right, up, down).
_BOUNDS = {
    "behind": (165, 165, 240, 24),
    "trail": (190, 240, 275, 24),
    "lead": (24, 430, 230, 230),
}


def _blobs(previous, current, following, floor):
    """Compact bright components appearing and leaving the pixel on adjacent ticks."""
    difference = current.astype(np.int16) - np.maximum(previous, following)
    mask = (difference >= 18) & (current >= floor)
    labels, count = ndimage.label(mask, np.ones((3, 3)))
    if count > 900:
        # Unstable lighting, scene motion or noise. Never flood the link search.
        return []
    candidates = []
    for label, crop in enumerate(ndimage.find_objects(labels), 1):
        height, width = (s.stop - s.start for s in crop)
        if min(width, height) < 4 or max(width, height) > 52:
            continue
        y, x = np.nonzero(labels[crop] == label)
        size = len(x)
        if not 16 <= size <= 760 or size < 0.24 * width * height:
            continue
        # Reject a thin shaft or glint, in its own principal directions.
        minor, major = np.linalg.eigvalsh(np.cov(x, y))
        if minor < 1.4**2 or major > minor * 3.2**2:
            continue
        candidates.append(
            (size, float(crop[1].start + x.mean()), float(crop[0].start + y.mean()))
        )
    return sorted(candidates, reverse=True)[:12]


def _forward(view, dx, dy):
    if view == "lead":
        return dx > 0 and abs(dy) <= dx + 4
    return dy < 0 and abs(dx) <= -dy * 1.35 + 4


def _follow(detections, origin, view):
    """Link at least three observations to the same rest point. Times are relative to loss."""
    x, y = origin
    best = []
    best_key = ()
    for t in (-1, 0, 1, 2):
        for a, u, v in detections[t]:
            rx, ry = u - x, v - y
            if hypot(rx, ry) < 7 or not _forward(view, rx, ry):
                continue
            for b, i, j in detections[t + 1]:
                dx, dy = i - u, j - v
                speed = hypot(dx, dy)
                if (
                    not 7 <= speed <= 115
                    or not _forward(view, dx, dy)
                    or not 0.35 <= b / a <= 3
                ):
                    continue
                # Extend the initial velocity backwards. It must cross the ball
                # at rest near the measured disappearance, even on a skipped tick.
                offset = abs(rx * dy - ry * dx) / speed
                when = t - (rx * dx + ry * dy) / speed**2
                if offset > max(6, 0.2 * speed) or not -2.3 <= when <= 0.7:
                    continue
                path = [(t, u, v), (t + 1, i, j)]
                sizes = [a, b]
                for next_t in range(t + 2, 7):
                    last, i, j = path[-1]
                    gap = next_t - last
                    if gap > 2:
                        break
                    options = []
                    for size, cx, cy in detections[next_t]:
                        vx, vy = (cx - i) / gap, (cy - j) / gap
                        change = hypot(vx - dx, vy - dy)
                        if (
                            change <= max(3.8, 0.32 * hypot(dx, dy))
                            and 0.35 <= size / sizes[-1] <= 2.5
                            and _forward(view, vx, vy)
                        ):
                            options.append((change, size, cx, cy, vx, vy))
                    if options:
                        _, size, cx, cy, dx, dy = min(options)
                        sizes.append(size)
                        path.append((next_t, cx, cy))
                # Prefer long chains of ball-sized marks over small reflections.
                if len(path) >= 3 and hypot(path[-1][1] - x, path[-1][2] - y) >= 24:
                    key = (len(path), sum(sizes), -offset)
                    if key > best_key:
                        best_key, best = key, path
    return best


def _outgoing(window, view, point, base):
    x, y = point
    left, right, up, down = _BOUNDS[view]
    x0, y0 = max(0, x - left), max(0, y - up)
    region = np.s_[y0 : y + down, x0 : x + right]
    crop = [frame[region] for frame in window]
    detections = {}
    for t in range(-1, 7):
        k = _BEFORE + t
        blobs = _blobs(crop[k - 1], crop[k], crop[k + 1], max(70, base * 0.64))
        detections[t] = [(n, x0 + u, y0 + v) for n, u, v in blobs]
    return _follow(detections, point, view)


def _loss(trace):
    """Require a stable recent rest and sustained darkness at the same pixel."""
    prior = list(trace)[:_BEFORE]
    base = sorted(prior)[1]
    threshold = base - max(18, 0.13 * base)
    after = list(trace)[_BEFORE:]
    if base < 80 or prior[-1] < threshold or after[0] >= threshold:
        return None
    if sum(v < threshold for v in after) < 7:
        return None
    return base


def _result(reason, frame=None, path=()):
    return {
        "frame": frame,
        "path": [[frame + t, x, y] for t, x, y in path],
        "reason": reason,
    }


def track(frames, view, points):
    """Independently check each arm's [x,y] or None on one pass through frames.

    Results preserve the input keys. Both frame and path indices count from
    the first supplied raster. Each path row is [index, observed x, observed y].
    Only paths with outward motion and three or more observed points are accepted.
    The expected orientations are upright Behind and Trail, rightward Lead.
    """
    if view not in _BOUNDS:
        raise ValueError("Unknown camera view")
    centers = {}
    for arm, point in points.items():
        if point is None:
            centers[arm] = None
        elif np.shape(point) != (2,) or not np.isfinite(point).all():
            raise ValueError("Expected a finite address point")
        else:
            centers[arm] = tuple(map(round, point))
    # Integral locations share computation only when exactly identical.
    traces = {p: deque(maxlen=_WINDOW) for p in centers.values() if p is not None}
    results = {None: _result("no_address")}
    results.update({p: _result("insufficient_frames") for p in traces})
    window = deque(maxlen=_WINDOW)
    shape = None
    for tick, frame in enumerate(frames):
        if (
            frame.ndim != 2
            or frame.dtype != np.uint8
            or (shape and shape != frame.shape)
        ):
            raise ValueError("Expected equal-sized grayscale uint8 frames")
        shape = frame.shape
        if not traces:
            continue
        # Writable camera buffers may be reused by the caller.
        window.append(frame.copy() if frame.flags.writeable else frame)
        for p, trace in list(traces.items()):
            x, y = p
            if not (2 <= x < shape[1] - 2 and 2 <= y < shape[0] - 2):
                results[p] = _result("invalid_address")
                del traces[p]
                continue
            # The illuminated cap may be offset from a partially hidden center.
            # Averaging nine samples also keeps one hot pixel from defining rest.
            patch = frame[y - 2 : y + 3, x - 2 : x + 3].ravel()
            trace.append(float(np.partition(patch, -9)[-9:].mean()))
            if len(trace) < _WINDOW:
                continue
            if results[p]["reason"] == "insufficient_frames":
                results[p] = _result("no_sustained_loss")
            base = _loss(trace)
            if base is None:
                continue
            path = _outgoing(window, view, p, base)
            if path:
                results[p] = _result("outgoing_path", tick - _AFTER + 1, path)
                del traces[p]
            else:
                results[p] = _result("no_outgoing_path")
    return {arm: deepcopy(results[p]) for arm, p in centers.items()}
