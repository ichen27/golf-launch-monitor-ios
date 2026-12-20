"""Image-plane Strike approach features for a high, rightward 58° capture.

The eight outputs are dimensionless. The first six describe trajectory and
silhouette, followed by the projected contact tangent and offset. Apparent
acceleration mixes perspective, path and rise. No individual value is a
measurement of attack, closure or impact height.
"""

from math import isfinite


def _line(x, y):
    n = len(x)
    a, b = sum(x) / n, sum(y) / n
    xx = sum((u - a) ** 2 for u in x)
    xy = sum((u - a) * (v - b) for u, v in zip(x, y, strict=True))
    slope = xy / max(1e-15, xx)
    return slope, b - slope * a


def features(p) -> list[float]:
    """Use only tracked leading-edge midpoints, spans, times and the rest ball."""
    points, ball = p.get("clubPoints", []), p.get("rest", [])
    absent = [0.0] * 8
    if len(ball) != 3 or not 3 <= len(points) <= 5 or any(len(r) != 4 for r in points):
        return absent
    if not all(isfinite(v) for r in [ball, *points] for v in r):
        return absent
    u0, v0, diameter = ball
    if not 10 <= diameter <= 84 or any(r[3] <= 0 for r in points):
        return absent
    scale = 0.04267 / diameter
    x = [(u - u0) * scale + 0.021335 for u, *_ in points]
    y = [(v - v0) * scale for _, v, *_ in points]
    width = [r[3] * scale for r in points]
    # Same top-to-bottom 3 ms scan prior as the 240 fps launch fit.
    t = [r[2] - points[-1][2] + (r[1] - points[-1][1]) * (0.003 / 540) for r in points]
    if any(
        x[i] <= x[i - 1] or not 0.002 < t[i] - t[i - 1] < 0.014
        for i in range(1, len(t))
    ):
        return absent
    speed = (x[-1] - x[0]) / -t[0]
    if x[-1] - x[0] < 0.08 or not 4 < speed < 85:
        return absent
    # Use chord travel instead of absolute time so bend is comparable across
    # swing speeds. Orthogonalizing z² against z gives the quadratic term.
    z = [time * speed for time in t]
    square = [u * u for u in z]
    m, c = _line(z, square)
    bend = [v - (m * u + c) for u, v in zip(z, square, strict=True)]
    ax, ay = _line(bend, x)[0], _line(bend, y)[0]
    growth, span = _line(x, width)
    # Stabilize the tangent on three-frame tracks by removing a nominal arc,
    # near the median -0.30/m transverse quadratic in the training images.
    tangent, offset = _line(x, [v + 0.30 * u * u for u, v in zip(x, y, strict=True)])
    values = [
        ax / 0.07,
        (ay + 0.30) / 0.09,
        growth / 0.05,
        (span - 0.09) / 0.01,
        ((479.5 - u0) * scale - 0.40) / 0.08,
        (speed - 36) / 14,
        tangent / 0.12,
        offset / 0.025,
    ]
    return [max(-3.0, min(3.0, value)) for value in values]
