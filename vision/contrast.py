"""Experimental short-flight tracker for calibrated 240 fps regulation bursts.

Use 960 by 540 analysis pixels, seconds and SI distances. Camera coordinates
are right, up and optical depth. The rows of the rotation matrix are the
target, right and gravity-up unit vectors expressed in camera coordinates.
"""

from dataclasses import dataclass

import numpy as np
from scipy.optimize import least_squares

from flight import FORCE_SCALE, RADIUS


@dataclass(frozen=True)
class BurstCamera:
    focal: float
    rotation: np.ndarray
    height_above_tee: float
    readout: float
    k1: float = 0.0

    def __post_init__(self):
        if not (
            np.isfinite(
                [self.focal, self.height_above_tee, self.readout, self.k1]
            ).all()
            and self.height_above_tee > RADIUS
            and self.focal > 0
            and abs(self.readout) <= 1 / 230
            and self.rotation.shape == (3, 3)
            and np.allclose(self.rotation @ self.rotation.T, np.eye(3), atol=1e-5)
        ):
            raise ValueError("Invalid burst calibration")

    def ray(self, pixel):
        uv = (np.asarray(pixel) - [479.5, 269.5]) / [self.focal, -self.focal]
        r = uv
        for _ in range(5):
            r = uv / (1 + self.k1 * (r @ r))
        return np.r_[r, 1]

    def transverse(self, left, right):
        """Aim perpendicular to a level line, e.g. the lower edge of a screen."""
        up = self.rotation[2]
        rays = [self.ray(p) for p in (left, right)]
        if (
            any(r @ up >= -0.005 for r in rays)
            or np.linalg.norm(np.subtract(left, right)) < 100
        ):
            raise ValueError("Use a wide, level edge below the horizon")
        a, b = [-r / (r @ up) for r in rays]
        across = (b - a) / np.linalg.norm(b - a)
        target = np.cross(across, up)
        if target @ self.rotation[0] <= 0:
            raise ValueError("Check endpoint order")
        return np.stack((target, across, up))


def candidates(img, back, *, scale=2, offset=(0, 0)):
    """Extract motion against a static BGR background at 1x or 2x resolution."""
    import cv2

    if (
        scale not in (1, 2)
        or img.shape != back.shape
        or img.ndim != 3
        or img.shape[2] != 3
    ):
        raise ValueError("Expected matching BGR images")
    # high-frequency motion after differencing a prior neighboring frame
    delta = cv2.subtract(img, back, dtype=cv2.CV_16S)
    avg = cv2.cvtColor(cv2.convertScaleAbs(delta), cv2.COLOR_BGR2GRAY)
    avg = cv2.GaussianBlur(avg, (5, 5), 1.0)
    pts = []
    for level in (23, 47):
        n, labels, stats, cents = cv2.connectedComponentsWithStats(
            cv2.threshold(avg, level, 255, cv2.THRESH_BINARY)[1]
        )
        for k in np.flatnonzero(
            (stats[:, 4] > 12 * scale**2)
            & (stats[:, 4] < 525 * scale**2)
            & (stats[:, 2] < 35 * scale)
            & (stats[:, 3] < 37.5 * scale)
            & (stats[:, 2] > 2.5 * scale)
            & (stats[:, 3] > 2.5 * scale)
        ):
            x, y, w, h, a = stats[k]
            region = np.s_[y : y + h, x : x + w]
            msk = labels[region] == k
            u = delta[region][msk].mean(axis=1)
            wt = (u.clip(min=0) if u.mean() > 0 else (-u).clip(min=0)).clip(max=100)
            if not wt.sum():
                continue
            yy, xx = np.where(msk)
            mu = wt @ xx / wt.sum()
            mv = wt @ yy / wt.sum()
            A = np.column_stack((xx - mu, yy - mv))
            cov = (A.T * wt) @ A / wt.sum()
            ev = np.linalg.eigvalsh(cov)
            if ev[0] < 0.25 * scale**2:
                continue
            diam = 4 * np.sqrt(ev) / scale
            _, g, _ = img[region][msk].mean(0)
            pts.append(
                [
                    (x + mu + 0.5) / scale - 0.5 + offset[0],
                    (y + mv + 0.5) / scale - 0.5 + offset[1],
                    *diam,
                    u.mean(),
                    g,
                    level,
                ]
            )
    return pts


def link(frames, times, origin):
    """Link bright departures through either polarity of contrast.

    Search plausible onset and depth rates in frame units. Hypotheses imply
    radial travel proportional to elapsed / (1 + rate * elapsed). Use actual
    timestamps for dropped frames. Only one observation can vote in each frame.
    """
    times = np.asarray(times)
    if (
        len(times) != len(frames)
        or not np.isfinite(times).all()
        or np.any(np.diff(times) <= 0)
    ):
        raise ValueError("Expected strictly increasing timestamps")
    b = np.asarray(origin)
    a = np.array(
        [
            [j, *p]
            for j, frame in enumerate(frames)
            for p in frame
            if 3.1 < p[2] < 19 and p[3] < p[2] * 2.45 and abs(p[4]) >= 21
        ],
        float,
    )
    if not len(a):
        return np.empty((0, 6))
    u = a[:, 1:3] - b
    rad = np.linalg.norm(u, axis=1)
    ok = (rad >= 13) & (u[:, 1] < 2) & (a[:, 0] >= 0) & (a[:, 0] < 18)
    a = a[ok]
    u = u[ok]
    rad = rad[ok]
    if len(a) < 4:
        return np.empty((0, 6))
    t = (times[a[:, 0].astype(int)] - times[0]) * 240
    starts = (t <= 9) & (rad < 220) & (a[:, 5] > 0) & (a[:, 3] > 6) & (a[:, 6] > 122)
    if not starts.any():
        return np.empty((0, 6))
    if len(a) > 500 or starts.sum() > 80:
        return np.empty((0, 6))
    c = (
        np.array(
            np.meshgrid(
                np.flatnonzero(starts),
                np.arange(-1.2, 5.21, 0.2),
                [0.021, 0.038, 0.055, 0.072, 0.09, 0.11],
            )
        )
        .reshape(3, -1)
        .T
    )
    first = c[:, 0].astype(int)
    time = c[:, 1]
    rate = c[:, 2]
    ok = t[first] > time + 0.1
    first = first[ok]
    time = time[ok]
    rate = rate[ok]
    if not len(time):
        return np.empty((0, 6))
    tau = t[None, :] - time[:, None]
    dt = tau / (1 + rate[:, None] * tau)
    mag = dt[np.arange(len(dt)), first]
    v = u[first] / mag[:, None]
    e = np.linalg.norm(dt[:, :, None] * v[:, None, :] - u, axis=2)
    # motion weighted by extent, contrast and closeness
    qual = (
        np.clip(abs(a[:, 5]) / 55, 0.5, 1)
        * np.clip(a[:, 3] / 9, 0.55, 1)
        * (1 - 0.16 * (a[:, 7] > 30))
    )
    score = np.maximum(0, 1 - (e / 6) ** 2) * qual
    score *= ((np.linalg.norm(v, axis=1) < 100) & (np.linalg.norm(v, axis=1) > 5))[
        :, None
    ]
    js = [np.flatnonzero(t == h) for h in np.unique(t)]
    total = sum(score[:, j].max(1) for j in js)
    k = np.argmax(total)
    idx = [j[np.argmax(score[k, j])] for j in js if score[k, j].max() > 0.1]
    if len(idx) < 4 or total[k] < 2.6:
        return np.empty((0, 6))
    # Refit the image-space line with perspective then bridge missing portions
    for _ in range(2):
        j = np.array(idx)
        tm = t[j] - time[k]
        m = np.column_stack([np.ones(len(j)), tm, -tm * np.linalg.norm(u[j], axis=1)])
        poly = np.linalg.lstsq(m, rad[j], rcond=None)[0]
        v0 = np.linalg.svd(u[j], full_matrices=False)[2][0]
        if v0 @ u[j].mean(0) < 0:
            v0 *= -1
        lag = t - time[k]
        pred = (poly[0] + poly[1] * lag) / (1 + np.clip(poly[2], 0, 0.18) * lag)
        err = np.linalg.norm(pred[:, None] * v0 - u, axis=1)
        w = np.maximum(0, 1 - (err / 5) ** 2) * qual
        idx = [j[np.argmax(w[j])] for j in js if w[j].max() > 0.1]
        if len(idx) < 4:
            return np.empty((0, 6))
    return a[idx, :6]


def estimate(camera, origin, track, times):
    """Fit a launch from center motion. Never infer depth from blurred diameters."""
    if len(track) < 5:
        return None
    f = camera.focal
    matrix = camera.rotation
    ray = camera.ray(origin)
    if ray @ matrix[2] >= -0.005:
        return None
    center = ray * (-(camera.height_above_tee - RADIUS) / (ray @ matrix[2]))
    t = np.asarray(times)[track[:, 0].astype(int)]
    dt = t - t[0] + camera.readout * ((track[:, 2] - track[0, 2]) / 540)
    if np.any(np.diff(dt) <= 0) or dt[-1] < 0.015 or dt[-1] > 0.09:
        return None

    def residual(q):
        v = q[:3]
        speed = np.linalg.norm(v)
        tau = dt[:, None] + q[3] / 240
        horizontal = np.linalg.norm(v[:2])
        normal = np.r_[-v[:2] * v[2] / horizontal, horizontal]
        drag = 0.23 + 0.12 / (1 + (speed / 32) ** 6)
        lift = 0.25 / (1 + (speed / 65) ** 3)
        acceleration = FORCE_SCALE * speed * (normal * lift - drag * v) - [
            0,
            0,
            9.80665,
        ]
        pos = tau * (v + 0.5 * tau * acceleration)
        proj = pos @ matrix + center
        xy = proj[:, :2] / np.maximum(proj[:, 2:], 0.05)
        scale = 1 + camera.k1 * np.sum(xy**2, axis=1, keepdims=True)
        uv = xy * scale * [f, -f] + [479.5, 269.5]
        return (uv - track[:, 1:3]).ravel()

    result = least_squares(
        residual,
        [42.0, 0.0, 13.0, 1.0],
        bounds=([1, -80, -5, -0.5], [110, 80, 100, 8]),
        loss="soft_l1",
        f_scale=0.65,
        x_scale="jac",
        max_nfev=45,
    )
    x, y, z, lag = result.x
    speed = np.linalg.norm(result.x[:3]) / 0.44704
    elevation = np.degrees(np.arctan2(z, np.hypot(x, y)))
    direction = np.degrees(np.arctan2(y, x))
    error = np.median(abs(result.fun))
    if (
        not result.success
        or error > 1.2
        or not 3 <= speed <= 245
        or not 0 <= elevation <= 75
        or abs(direction) > 60
        or not 0 <= lag <= 6
    ):
        return None
    impact = t[0] + camera.readout * ((track[0, 2] + 0.5) / 540 - 0.5) - lag / 240
    return [speed, elevation, direction, impact, error]
