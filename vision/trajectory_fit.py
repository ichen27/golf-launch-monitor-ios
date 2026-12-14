"""Fit 3D velocity to timed observations from a calibrated 240 fps camera."""

import numpy as np
from scipy.optimize import least_squares

from flight import FORCE_SCALE, RADIUS
from vision.scene import FPS


def moving_points(cam, detections):
    ground = cam.project([0, 0, RADIUS])
    rest = []
    for frame in detections[:5]:
        valid = [
            r
            for r in frame
            if abs(r[0] - ground[0]) < 7
            and -27 < r[1] - ground[1] < 5
            and r[3] > 0.22
            and abs(r[2] - ground[2]) < 5
        ]
        if valid:
            rest.append(max(valid, key=lambda r: r[3]))
    if not rest:
        return None, []
    origin = np.median(rest, axis=0)
    paths = []
    stationary = set()
    for i, frame in enumerate(detections):
        additions = []
        for x, y, d, p, *unc in frame:
            if not 0.4 * ground[2] < d < 1.45 * ground[2] or p < 0.18:
                continue
            dx, dy = x - origin[0], y - origin[1]
            r = np.hypot(dx, dy)
            if r < 1.1 and p > 0.45 and abs(d - origin[2]) < 0.85:
                stationary.add(i)
            if r < 1 or dy > max(2, r * 0.35) or i < 2:
                continue
            best = []
            for seq in paths:
                j, u, v, diam, *_ = seq[-1]
                gap = i - j
                if gap < 1 or gap > 5:
                    continue
                old = np.hypot(u - origin[0], v - origin[1])
                if r < old + 0.25 or abs(d - diam) > 3.5 or r - old > gap * 170:
                    continue
                cross = abs((u - origin[0]) * dy - (v - origin[1]) * dx) / r
                if cross > 3.5 or dx * (u - origin[0]) + dy * (v - origin[1]) <= 0:
                    continue
                if len(seq) > 1:
                    k, a, b, *_ = seq[-2]
                    ratio = gap / (j - k)
                    deviation = np.hypot(
                        x - u - ratio * (u - a), y - v - ratio * (v - b)
                    )
                    if deviation > max(4, 0.42 * ratio * np.hypot(u - a, v - b)) * gap:
                        continue
                if len(seq) > len(best):
                    best = seq
            additions.append([*best, (i, x, y, d, p, *unc)])
        paths.extend(additions)
    # Motion elsewhere in the frame is not a launch if the ball stayed put.
    if len(stationary.intersection(range(len(detections) - 4, len(detections)))) >= 3:
        return origin, []
    best = max(paths, key=lambda path: sum(pt[4] + 0.15 for pt in path), default=[])
    if len(best) < 4 or np.linalg.norm(np.subtract(best[-1][1:3], origin[:2])) < 3:
        return origin, []
    return origin, best


def fit(cam, origin, track, *, foam_grams=None):
    if foam_grams is not None and not 3 <= foam_grams <= 14:
        raise ValueError("Expected a configured foam mass in grams")

    idx, u, v, d, confidence, *unc = np.array(track).T
    idx = idx + cam.readout * FPS * ((v + 0.5) / cam.height - 0.5)
    obs = np.stack([u, v, d], 1)
    ground = cam.project([0, 0, RADIUS])
    slope = cam.project([0, 0, RADIUS + 0.05]) - ground
    z = np.clip(RADIUS + 0.05 * (origin[1] - ground[1]) / slope[1], RADIUS, 0.085)
    weight = np.clip(confidence, 0.2, 1)[:, None] ** 1.5
    scale = np.array([0.28, 0.28, 0.45])
    if unc:
        scale = np.maximum(np.stack(unc, axis=1) * 1.6, [0.095, 0.095, 0.16])
    rot = cam.matrix

    def errors(q, rolling=False):
        velocity = q[:3]
        speed = np.linalg.norm(velocity)
        # A partly obscured resting ball can move a few pixels before the strike.
        # Allow these observations to predate the fitted impact.
        t = np.maximum(idx - q[3], 0) / FPS
        # Short-flight expansion. Unknown spin, so approximate lift normal to
        # the initial direction and use a lower coefficient at driver speed.
        horizontal = max(1e-6, np.hypot(*velocity[:2]))
        normal = np.array(
            [
                -velocity[0] * velocity[2] / horizontal,
                -velocity[1] * velocity[2] / horizontal,
                horizontal,
            ]
        )
        drag = 0.23 + 0.12 / (1 + (speed / 32) ** 6)
        lift = 0.25 / (1 + (speed / 65) ** 3)
        acceleration = FORCE_SCALE * speed * (lift * normal - drag * velocity)
        acceleration[2] -= 9.80665
        pos = t[:, None] * (velocity + 0.5 * t[:, None] * acceleration)
        if foam_grams is not None:
            # Same short-flight approximation as PracticeBall.travelTime on iOS.
            rate = 0.5 * 1.184 * 0.35 * np.pi * 0.0213**2 * 1000 / foam_grams * speed
            travel_time = np.log1p(rate * t) / max(rate, 1e-12)
            pos = travel_time[:, None] * velocity
            pos[:, 2] -= 4.903325 * t**2
        pos[:, 2] += q[4]
        if rolling and acceleration[2] < 0:
            # Intersect the low arc with the ground. Approximate the simulator's
            # ground phase by exponential horizontal deceleration, no bounce.
            g = -acceleration[2]
            landing = (
                velocity[2] + np.sqrt(velocity[2] ** 2 + 2 * g * (q[4] - RADIUS))
            ) / g
            elapsed = np.maximum(0, t - landing)
            rate = 2.88
            travel = -np.expm1(-rate * elapsed) / rate
            pos[:, :2] -= (elapsed - travel)[:, None] * velocity[:2]
            pos[:, 2] = np.maximum(pos[:, 2], RADIUS)
        proj = cam.project(pos)
        delta = (proj - obs) * weight / scale
        rest = cam.project([0, 0, q[4]])
        return np.concatenate([delta.ravel(), (rest[:2] - origin[:2]) / 0.15])

    travel = np.hypot(u - origin[0], v - origin[1])
    vr = np.polyfit(idx, travel, 1)[0]
    lag = np.clip(travel[0] / max(vr, 0.1), 0.1, 10)
    imp = idx[0] - lag
    dist = np.linalg.norm(cam.eye)
    ray = rot.T @ np.array(
        [(u[-1] - origin[0]) / cam.focal, (origin[1] - v[-1]) / cam.focal, 0]
    )
    vz = np.clip(
        (ground[2] / np.mean(d[-3:]) - 1) * dist * FPS / max(idx[-2] - imp, 0.5), 0, 95
    )
    vel = (
        ray * (dist + vz * (idx[-1] - imp) / FPS) * FPS / max(idx[-1] - imp, 0.5)
        + vz * rot[2]
    )
    # Limit the estimate to forward launches at or above the horizon.
    init = np.r_[
        np.clip(vel, [0.01, -99, 0], [109, 99, 105]), np.clip(imp, -0.49, idx[0]), z
    ]
    settings = dict(
        bounds=([0, -110, 0, -0.5, RADIUS], [115, 110, 115, idx[-4] + 0.25, 0.09]),
        loss="soft_l1",
        max_nfev=100,
        x_scale=[30, 20, 20, 2, 0.01],
    )
    result = least_squares(errors, init, **settings)
    if foam_grams is None and result.x[2] < 0.9:
        # Try a second physical hypothesis only for low trajectories.
        guess = result.x.copy()
        guess[2] = np.clip(guess[2], 0.08, 0.4)
        rolling = least_squares(errors, guess, args=(True,), **settings)
        if rolling.success and rolling.cost < result.cost:
            result = rolling
    x, y, w, impact, _ = result.x
    speed = np.linalg.norm(result.x[:3]) / 0.44704
    err = float(np.median(abs(result.fun)))
    if not result.success or err > 4 or speed > 245:
        return None
    return [
        float(speed),
        float(np.degrees(np.arctan2(w, np.hypot(x, y)))),
        float(np.degrees(np.arctan2(y, x))),
        float(impact),
        err,
    ]


def measure(cam, detections):
    rest, track = moving_points(cam, detections)
    return track, fit(cam, rest, track) if track else None
