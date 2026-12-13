"""Recover a flight without knowing the launch frame, shot, environment or club."""

import numpy as np
from scipy.optimize import least_squares

from flight import RADIUS
from vision.scene import FPS


def associate(cam, detections, wide=False):
    # The calibrated mat origin is known. The tee height and impact time are not.
    origin = cam.project([0.0, 0.0, RADIUS])
    initial = []
    for items in detections[:5]:
        for x, y, d, p in items:
            if (
                abs(x - origin[0]) < 12
                and abs(y - origin[1]) < 24
                and d > origin[2] * 0.62
            ):
                initial.append((x, y, d))
                break
    if len(initial) < 2:
        return None, []
    rest = np.median(initial, axis=0)
    if wide:
        return rest, link_flight(rest, origin, detections)
    track = []
    for i, items in enumerate(detections):
        for x, y, d, p in items:
            rise = rest[1] - y
            if rise < 7 or abs(x - rest[0]) > rise * 0.98 + 4 or d > origin[2] * 1.15:
                continue
            if not track:
                if rise > 170:
                    continue
            else:
                j, u, v, diam = track[-1]
                gap = i - j
                if (
                    v - y < 1.2
                    or v - y > gap * 90
                    or abs(x - u) > gap * 42
                    or d > diam + 4
                ):
                    continue
                if len(track) > 1:
                    k, oldx, oldy, _ = track[-2]
                    pred = np.array([u, v]) + gap * np.array([u - oldx, v - oldy]) / (
                        j - k
                    )
                    if np.hypot(x - pred[0], y - pred[1]) > max(9, 6 * gap * gap):
                        continue
            track.append((i, x, y, d))
            break
    return rest, track


def link_flight(rest, origin, detections):
    """Launch can move across the image or upward. Keep the longest smooth path."""
    paths = []
    for i, items in enumerate(detections):
        additions = []
        for x, y, d, _ in items:
            dx, dy = x - rest[0], rest[1] - y
            distance = np.hypot(dx, dy)
            if dy < 0 or distance < 7 or d > origin[2] * 1.42:
                continue
            best = []
            for path in paths:
                j, u, v, diam = path[-1]
                gap = i - j
                if not 1 <= gap <= 3 or d > diam + 4:
                    continue
                if np.hypot(u - rest[0], v - rest[1]) + 1.2 > distance:
                    continue
                if np.hypot(x - u, y - v) > gap * 170 or y > v + 2:
                    continue
                # A perspective projection of a short straight launch passes
                # through the resting center. Reject unrelated highlights.
                relx, rely = u - rest[0], rest[1] - v
                if (
                    abs(relx * dy - rely * dx) > distance * 6
                    or relx * dx + rely * dy <= 0
                ):
                    continue
                if len(path) > 1:
                    k, oldx, oldy, _ = path[-2]
                    scale = gap / (j - k)
                    deviation = np.hypot(
                        x - u - (u - oldx) * scale, y - v - (v - oldy) * scale
                    )
                    if (
                        deviation
                        > max(8, 0.25 * scale * np.hypot(u - oldx, v - oldy)) * gap
                    ):
                        continue
                if len(path) > len(best):
                    best = path
            if best or distance < 280:
                additions.append([*best, (i, x, y, d)])
        paths.extend(additions)
    return max(paths, key=len, default=[])


def measure(cam, detections, wide=False, *, impact_lookback=5):
    """Fit launch allowing impact up to impact_lookback frames before the track."""
    if not np.isfinite(impact_lookback) or impact_lookback < 1:
        raise ValueError("Allow at least one frame before the first observation")
    rest, track = associate(cam, detections, wide)
    if len(track) < 5:
        return track, None
    indices = np.array(track)[:, 0]
    observations = np.array(track)[:, 1:]

    indices = indices + cam.readout * FPS * (
        (observations[:, 1] + 0.5) / cam.height - 0.5
    )

    def residual(params):
        speed, a, b, impact, z = params
        a, b = np.deg2rad([a, b])
        vel = (
            0.44704
            * speed
            * np.array([np.cos(a) * np.cos(b), np.cos(a) * np.sin(b), np.sin(a)])
        )
        t = (indices - impact) / FPS
        # Short-window drag approximation, independent of the forward integrator.
        travel = t / (1 + 0.0025 * 0.44704 * speed * t)
        pos = travel[:, None] * vel
        pos[:, 2] += z - 4.903325 * t * t
        error = (cam.project(pos) - observations) / [0.48, 0.48, 0.85]
        tee = (cam.project([0, 0, z])[:2] - rest[:2]) / 0.35
        return np.r_[error.ravel(), tee]

    first = indices[0]
    fit = least_squares(
        residual,
        [95, 19, 0, first - 1, 0.034],
        bounds=(
            [15, 0.1, -30, first - impact_lookback, RADIUS],
            [205, 60, 30, first, 0.075],
        ),
        loss="soft_l1",
        max_nfev=100,
    )
    if not fit.success or np.median(abs(fit.fun)) > 2.5:
        return track, None
    return track, fit.x[:4].tolist()


def descriptors(track, estimate):
    """Summarize the observed sequence, including ball shrinkage and track duration."""
    i, u, v, d = np.array(track).T
    s, a, b, _ = estimate
    elapsed = (i[-1] - i[0]) / FPS
    return np.array(
        [
            s,
            a,
            b,
            elapsed,
            d.mean(),
            d[0] - d[-1],
            (u[-1] - u[0]),
            v[0] - v[-1],
            s * elapsed,
            s * s,
            s * a,
        ]
    )


def corrected(track, estimate, model):
    if estimate is None or model is None:
        return estimate
    feat = (descriptors(track, estimate) - model["center"]) / model["scale"]
    adjustment = model["weights"] @ feat + model["intercept"]
    return [*(estimate[:3] + adjustment).tolist(), estimate[3]]
