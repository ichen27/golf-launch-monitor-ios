"""Causal color and motion measurements from a user-selected 192px setup zone."""

import numpy as np

from vision.tee_registration import locate

STATES = ("empty", "stationary", "obstructed", "practice", "strike", "departing")
HISTORY = (0, 1, 2, 3, 4, 5, 6, 8, 11, 16)
STRIKE = STATES.index("strike")


def anchors(pixels):
    """Refresh only after two sightings. A fast crossing cannot move the lock."""
    result = np.zeros((len(pixels), 5), dtype=np.float32)
    prev = None
    stable = (96, 105, 6, 0, 0)
    for i in range(0, len(pixels), 10):
        score, x, y, r = locate(pixels[i])
        if (
            prev is not None
            and min(prev[0], score) > 0.10
            and abs(x - prev[1]) + abs(y - prev[2]) <= 5
        ):
            stable = (x, y, r, score, i)
        result[i : i + 10] = stable
        prev = (score, x, y)
    return result


def lag(x, n):
    if n == 0:
        return x
    return np.concatenate([np.repeat(x[:1], n, axis=0), x[:-n]], axis=0)[: len(x)]


def signals(pixels):
    """Each row is observable by the time its own RGB frame is available."""
    if (
        pixels.dtype != np.uint8
        or pixels.ndim != 4
        or pixels.shape[1:] != (192, 192, 3)
        or len(pixels) < 1
    ):
        raise ValueError("Need at least one 192px RGB frame")
    a = anchors(pixels)
    n = len(a)
    t = np.arange(n)[:, None]
    x, y, r = a[:, :3].astype(int).T
    # Fixed circular probes get denser near the original ball silhouette.
    phi = np.arange(12) * np.pi / 6
    rad = np.array([0, 0.42, 0.82, 1.4, 2.2, 3.55, 5.0])
    dx = np.rint(r[:, None] * np.outer(rad, np.cos(phi)).ravel()).astype(int)
    dy = np.rint(r[:, None] * np.outer(rad, np.sin(phi)).ravel()).astype(int)
    u = x[:, None] + dx
    v = y[:, None] + dy
    roi = pixels[t, v, u].astype("f") / 255
    # Compare against the same coordinates to avoid turning a center refresh
    # into apparent motion. Never use timestamps or pose identifiers as inputs.
    before = pixels[np.maximum(0, t - 1), v, u].astype("f") / 255
    change = np.abs(roi - before).mean(2)
    groups = (slice(0, 36), slice(36, 60), slice(60, None))
    color = [roi[:, g].mean(1) for g in groups]
    features = [
        np.abs(color[0] - color[1]).mean(1),
        a[:, 3],
        r / 8,
        np.maximum(0, 1 - (np.arange(n) - a[:, 4]) / 60),
    ]
    for g, avg in zip(groups, color, strict=True):
        features.extend(
            [
                avg.mean(1),
                avg[:, 0] - avg[:, 1],
                avg[:, 0] - avg[:, 2],
                roi[:, g].mean(2).std(1),
                change[:, g].mean(1),
                (change[:, g] > 0.08).mean(1),
            ]
        )
    # Motion in each quadrant and in the full zone separates camera movement
    # and a broad passing object from a concentrated, directional burst.
    wide = pixels[:, 5::10, 5::10].astype("i2")
    delta = np.abs(wide - lag(wide, 1)).mean(3) / 255
    features.extend(
        [delta.mean((1, 2)), (delta > 0.09).mean((1, 2)), delta.max((1, 2))]
    )
    for part in (
        delta[:, :9, :9],
        delta[:, :9, 9:],
        delta[:, 9:, :9],
        delta[:, 9:, 9:],
    ):
        features.append(part.mean((1, 2)))
        features.append(part.max((1, 2)))
    return np.column_stack(features).astype("f"), a


def window(raw, history=HISTORY):
    """An ordered finite impulse response input plus pre/post contrasts."""
    if history == (0,):
        return raw
    return np.column_stack(
        [lag(raw, i) for i in history] + [raw - lag(raw, i) for i in (4, 8, 16)]
    )


def peaks(prob, threshold, dead=38):
    """A notification fires at threshold crossing. Suppress consecutive frames."""
    if not 0 < threshold <= 1 or dead < 1:
        raise ValueError("Invalid firing criteria")
    last = -dead
    for k in np.flatnonzero(prob >= threshold):
        if k >= last + dead:
            last = int(k)
            yield last
