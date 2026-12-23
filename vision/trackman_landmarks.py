"""Reconstruct a recorded flight for playback only.

Use the shared engine's first flight as a shape prior. The monitor supplies
summary landmarks, so the intervening positions and apex time are inferred.
Keep this path out of prediction, accuracy scoring and training.
"""

import numpy as np
from scipy.interpolate import CubicHermiteSpline, CubicSpline
from scipy.optimize import brentq


def _clock(x, slope):
    """Monotone 0–1 rational quadratic with endpoint slopes slope and 1."""
    offset = (slope - 1) * x * (1 - x)
    return (x + offset) / (1 + offset)


def reconstruct(times, positions, velocity, target):
    """Return seconds and [forward, right, up] metres through first landing.

    Inputs start at the launch centre and end at the exact level-ground
    contact. Height is relative to launch. Descent is positive in degrees.
    The output includes 240 Hz keys, apex, contact and short tangent keys.
    """
    t, p, v = (np.asarray(x, dtype=float) for x in (times, positions, velocity))
    if (
        t.ndim != 1
        or len(t) < 3
        or p.shape != (len(t), 3)
        or v.shape != (3,)
        or not all(np.isfinite(a).all() for a in (t, p, v))
        or t[0] != 0
        or np.any(np.diff(t) <= 0)
        or np.any(p[0] != 0)
        or abs(p[-1, 2]) > 1e-8
        or np.any(np.diff(p[:, 0]) <= 0)
        or np.any(p[1:-1, 2] <= 0)
        or v[0] <= 0
        or v[2] <= 0
    ):
        raise ValueError("Expected an airborne, level flight with a forward launch")
    fields = ("forward", "right", "peak", "hang", "descent")
    if not isinstance(target, dict) or not all(
        isinstance(target.get(k), (int, float, np.floating, np.integer))
        and not isinstance(target[k], bool)
        and np.isfinite(target[k])
        for k in fields
    ):
        raise ValueError("Expected finite first-flight landmarks")
    forward, right, peak, hang, descent = (target[k] for k in fields)
    if not (forward > 0 and peak > 0 and 0 < hang <= 90 and 0 < descent < 90):
        raise ValueError("Impossible first-flight landmarks")

    # The solver records a fractional contact. Use the true launch derivative
    # and locate the peak between samples before stretching either half.
    path = CubicSpline(t, p, bc_type=((1, v), "not-a-knot"))
    terminal = path(t[-1], 1)
    if terminal[0] <= 0 or terminal[2] >= 0:
        raise ValueError("Expected a descending, forward landing")
    top = brentq(lambda s: path(s, 1)[2], 0, t[-1])
    apex = hang * (top / t[-1])
    scale = peak / path(top)[2]
    landing = np.array([forward, right, 0.0])
    end = terminal.copy()
    end[2] = -np.linalg.norm(end[:2]) * np.tan(np.deg2rad(descent))

    # Interpolated USD keys are linear. Include small tangent segments to
    # reproduce the two velocity directions even for very low trajectories.
    step = min(1e-5, apex / 8, (hang - apex) / 8)
    ticks = np.arange(int(hang * 240) + 1) / 240
    # Retiming can move an event within roundoff of a regular key. Keep
    # event time exact and avoid two USD keys collapsing onto one time code.
    ticks = ticks[(ticks > 0) & (ticks < hang - 1e-9) & (abs(ticks - apex) > 1e-9)]
    if not len(ticks) or hang - ticks[-1] > 2 * step:
        ticks = np.append(ticks, hang - step)
    keys = np.sort(np.r_[0, step, ticks, apex, hang])

    # A single cubic offsets the horizontal residual over the whole flight.
    # Fix the measured launch velocity and retain the engine's horizontal
    # arrival velocity. No reported arrival speed is available.
    rate = t[-1] / hang
    offset = CubicHermiteSpline(
        [0, hang],
        [[0, 0], landing[:2] - p[-1, :2]],
        (1 - rate) * np.array([v[:2], end[:2]]),
    )
    out = path(keys * rate)
    out[:, :2] += offset(keys)

    # Retime height monotonically on both sides of the apex. The two clocks
    # meet with the same derivative, so the vertical acceleration is continuous.
    up = keys <= apex
    clock = np.empty_like(keys)
    clock[up] = top * _clock(keys[up] / apex, 1 / (scale * rate))
    clock[~up] = t[-1] - (t[-1] - top) * _clock(
        (hang - keys[~up]) / (hang - apex), end[2] / (terminal[2] * scale * rate)
    )
    out[:, 2] = path(clock)[:, 2] * scale
    out[keys == apex, 2] = peak
    out[0], out[-1] = 0, landing
    out[1] = v * keys[1]
    out[-2] = landing - end * (hang - keys[-2])
    if (
        not np.isfinite(out).all()
        or np.any(np.diff(out[:, 0]) <= 0)
        or np.any(out[1:-1, 2] <= 0)
        or np.any(out[:, 2] > peak)
        or np.any(np.diff(out[up, 2]) < 0)
        or np.any(np.diff(out[~up, 2]) > 0)
    ):
        raise ValueError("Inconsistent flight shape and landmarks")
    return keys, out
