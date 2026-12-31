"""Translate a Dimple camera and presentation clock into timed USD samples."""

import math

import numpy as np

if __package__:
    from .omni_exposure import schedule
else:
    from omni_exposure import schedule


def sensor_pose(camera, ball):
    """Native raster, before track rotation. Reflect Dimple +Y into stage -Y."""
    r = np.array(camera["matrix"], dtype=float)
    eye = np.array(camera["eye"], dtype=float)
    anchor = np.array(ball, dtype=float)
    if (
        r.shape != (3, 3)
        or eye.shape != (3,)
        or anchor.shape != (3,)
        or not np.isfinite([eye, anchor]).all()
        or not np.allclose(r @ r.T, np.eye(3), atol=1e-6)
        or np.linalg.det(r) < 0
    ):
        raise ValueError("Require a right/up/forward orthonormal camera")
    w, h, f = (float(camera[k]) for k in ("width", "height", "focal"))
    if (w, h) != (1920, 1080) or not math.isfinite(f) or f <= 0:
        raise ValueError("Expected a native 1080p sensor with positive focal length")
    transform = np.eye(4)
    transform[:3, :3] = np.diag([1, 1, -1]) @ r @ np.diag([1, -1, 1])
    transform[3, :3] = eye * [1, -1, 1] + anchor * [1, 1, 0]
    return transform, 36 * f / w


def projected(camera, stage_xyz, ball, *, allow_behind=False):
    m, mm = sensor_pose(camera, ball)
    ray = (np.array(stage_xyz) - m[3, :3]) @ m[:3, :3].T
    if ray[2] >= 0:
        if allow_behind:
            return None
        raise ValueError("Position behind camera")
    return [959.5, 539.5] + np.array([-1, 1]) * ray[:2] * mm * (1920 / 36) / ray[2]


def plan(profile, before, after, *, scale=1):
    """Input clock uses integer units and an impact between adjacent observations."""
    stamp = np.asarray(profile["pts"])
    n = profile["last_rest"]
    unit = profile["timescale"]
    if (
        stamp.ndim != 1
        or stamp.dtype.kind not in "iu"
        or not isinstance(unit, int)
        or unit <= 0
        or not isinstance(n, int)
        or not all(type(k) is int and k > 0 for k in (before, after, scale))
        or n - before + 1 < 0
        or n + after >= len(stamp)
        or np.any(np.diff(stamp.astype(float)) <= 0)
    ):
        raise ValueError("Missing, nonmonotone or insufficient capture timing")
    exposure = profile["exposure_s"]
    readout = profile["readout_s"]
    if readout is None:
        readout = 0.0
    if not (0 < exposure <= 1 / 240 and abs(readout) <= 1 / 240):
        raise ValueError("Invalid exposure or signed row scan duration")
    contact = (float(stamp[n]) + float(stamp[n + 1])) / 2
    rows = []
    start = n - before + 1
    for i in range(start, n + after + 1):
        tick = 324 + 240 * (int(stamp[i]) - contact) / unit
        # Denser sampling where the shaft is fastest and the ball is airborne.
        count = 9 if -5 <= tick - 324 <= 13 else 3
        count = scale * max(count, math.ceil((abs(readout) + exposure) / exposure))
        offsets, _ = schedule(1080, exposure, readout, count)
        ticks = tick + 240 * offsets
        if ticks.min() < 0 or ticks.max() > 592:
            raise ValueError("Selected clock falls outside the 240 Hz swing")
        rows.append(
            dict(pts=int(stamp[i]) - int(stamp[start]), mid=tick, ticks=ticks.tolist())
        )
    return rows
