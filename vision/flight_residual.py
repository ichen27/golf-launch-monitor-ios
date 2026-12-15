"""Offline motion-blur fit and short-flight residuals for a frozen launch.

These image cues include timing, calibration, illumination and aerodynamic
effects. They do not independently determine spin. Keep launch estimates fixed.
"""

import numpy as np

from flight import INITIAL, RADIUS, acceleration, launch


def _project(camera, ball, shot, dt, readout):
    """Constant initial acceleration over a few meters, full-resolution pixels."""
    f = camera.focal * 2
    ray = camera.ray(ball)
    if ray @ camera.rotation[2] >= -0.005:
        raise ValueError("Ball must be below the horizon")
    origin = -(camera.height_above_tee - RADIUS) / (camera.rotation[2] @ ray) * ray
    v, axis, surface = launch([shot])
    a = acceleration(v, 0, axis, surface, INITIAL)
    t = dt
    for _ in range(5):
        p = (v.T * t[:, None] + 0.5 * t[:, None] ** 2 * a.T) @ camera.rotation + origin
        if np.any(p[:, 2] < 0.1):
            raise ValueError("Expected a forward trajectory")
        uv = p[:, :2] / p[:, 2:] * [f, -f] + [959.5, 539.5]
        t = dt + readout * ((uv[:, 1] + 0.5) / 1080 - 0.5)
    return uv, p[:, 2], t, RADIUS * f / p[:, 2]


def _spot(gray, bg, uv, r, velocity, f, exposure, rs):
    """Fit subpixel center and size using integrated disc coverage per row."""
    import cv2

    y, xp = np.mgrid[-28:29, -28:29]
    u, v = velocity
    rx, ry = (uv - [959.5, 539.5]) / f
    inv = 1 / (1 + rx**2 + ry**2)

    def dot(x, y, p, q):
        return x * p + y * q - (x * rx + y * ry) * (p * rx + q * ry) * inv

    vv = dot(u, v, u, v)
    if vv < 1e-6:
        return None

    def model(c):
        dx = xp - c[0]
        dy = y - c[1]
        cx = dx - u * dy * rs / 1080
        cy = dy - v * dy * rs / 1080
        tc = dot(cx, cy, u, v) / vv
        perp = np.maximum(dot(cx, cy, cx, cy) - tc**2 * vv, 0)
        half = np.sqrt(np.maximum((r * c[2]) ** 2 - perp, 0) / vv)
        left = np.maximum(tc - half, -exposure * 0.5)
        right = np.minimum(tc + half, exposure * 0.5)
        mask = np.clip((right - left) / exposure, 0, 1)
        ht = (left + right) * 0.5
        # Fit a local ball brightness gradient to handle reversals of contrast.
        basis = np.stack((mask, mask * (cx - u * ht) / r, mask * (cy - v * ht) / r), 2)
        return cv2.GaussianBlur(basis, (7, 7), 1.25).reshape(-1, 3)

    c = np.array([0.0, 0.0, 1.0])
    weights = np.ones(gray.size)
    diff = gray.astype(float).ravel() - bg.ravel()
    back = bg.ravel()
    for _ in range(8):
        m = model(c)
        target = diff + back * m[:, 0]
        coef = np.linalg.solve(
            m.T @ (weights[:, None] * m) + np.diag([0.01, 4.0, 4.0]),
            m.T @ (weights * target),
        )
        coef = np.clip(coef, [15, -70, -70], [260, 70, 70])
        resid = m @ coef - target
        columns = []
        for basis, h in zip(np.eye(3), [0.3, 0.3, 0.025]):
            delta = (model(c + h * basis) - m) / h
            columns.append(delta @ coef - back * delta[:, 0])
        jac = np.column_stack(columns)
        weights = 1 / np.sqrt(1 + (resid / 20) ** 2)
        prior = np.array([300, 300, 1e5])
        step = np.linalg.solve(
            jac.T @ (weights[:, None] * jac) + np.diag(prior),
            jac.T @ (weights * resid) + prior * (c - [0, 0, 1]),
        )
        c = np.clip(
            c - np.clip(step, [-2, -2, -0.1], [2, 2, 0.1]),
            [-10, -10, 0.75],
            [10, 10, 1.25],
        )
        if np.linalg.norm(step) < 0.015:
            break
    k = m[:, 0] > 0.15
    if not k.any():
        return None
    contrast = np.sqrt(np.mean((m[k] @ coef - back[k] * m[k, 0]) ** 2))
    noise = np.sqrt(np.mean(resid[k] ** 2))
    if not (0.8 < c[2] < 1.2 and contrast >= 14 and contrast > 1.6 * noise):
        return None
    weight = (
        min(contrast / 45, 1)
        * min(contrast / max(1, noise * 4), 1)
        * min(1.2 - abs(c[2] - 1) * 4, 1)
    )
    return c[:2], weight


def _fit(t, depth, focal, error, weight):
    """Absorb linear drift in the image. Also compare with a floating intercept."""
    features = []
    for anchored in [True, False]:
        design = np.column_stack((t, 0.5 * t * t))
        if not anchored:
            design = np.column_stack((np.ones(len(t)), design))
        design = design * focal / depth[:, None]
        w = weight
        for _ in range(4):
            coef = np.linalg.lstsq(design * w[:, None], error * w[:, None], rcond=None)[
                0
            ]
            residual = error - design @ coef
            w = weight / np.sqrt(1 + (np.linalg.norm(residual, axis=1) / 1.2) ** 2)
        features.extend(coef[-1])
    return np.array(features)


def _patches(movie, dt, idx, centers):
    import cv2

    targets = np.array([0.15, 0.12, 0.09])
    bgidx = [np.argmin(abs(dt + t)) for t in targets]
    if np.any(abs(dt[bgidx] + targets) > 0.008):
        return [], []
    cap = cv2.VideoCapture(str(movie), cv2.CAP_FFMPEG, [cv2.CAP_PROP_N_THREADS, 1])
    patches = []
    back = []
    try:
        if not cap.isOpened() or (cap.get(3), cap.get(4), cap.get(7)) != (
            1920,
            1080,
            len(dt),
        ):
            raise ValueError("Expected one timestamp per 1080p frame")
        for j in range(idx[-1] + 1):
            if not cap.grab():
                raise ValueError("Incomplete recording")
            if j in bgidx or j in idx:
                ok, frame = cap.retrieve()
                if not ok:
                    raise ValueError("Unreadable frame")
                g = cv2.cvtColor(frame, cv2.COLOR_BGR2GRAY)
                if j in bgidx:
                    back.append(
                        [g[y - 28 : y + 29, x - 28 : x + 29].copy() for x, y in centers]
                    )
                else:
                    x, y = centers[len(patches)]
                    patches.append(g[y - 28 : y + 29, x - 28 : x + 29].copy())
    finally:
        cap.release()
    return patches, np.median(back, axis=0).astype("uint8")


def replay(movie, config, shot):
    """Return cross/along residuals in m/s² (anchored, then free) or None.

    Supply a 240 fps calibrated recording and [mph, elevation, direction].
    The club rotation replay setup also needs exposure in seconds.
    """
    from vision.contrast import BurstCamera

    camera = BurstCamera(
        config["focal"],
        np.array(config["rotation"]),
        config["height_above_tee"],
        config["readout"],
        config.get("k1", 0.0),
    )
    ball = np.asarray(config["ball"], float)
    dt = np.asarray(config["times"], float) - config["impact_seconds"]
    exposure = config["exposure"]
    if (
        camera.k1 != 0
        or ball.shape != (2,)
        or not np.isfinite(ball).all()
        or np.any(ball < 0)
        or np.any(ball >= [960, 540])
        or np.shape(shot) != (3,)
        or not np.isfinite(shot).all()
        or not 0 < shot[0] < 250
        or dt.ndim != 1
        or len(dt) < 3
        or not np.isfinite(dt).all()
        or np.any(np.diff(dt) <= 0)
        or not 230 <= 1 / np.median(np.diff(dt)) <= 250
        or not 0 < exposure <= 1 / 230
    ):
        raise ValueError(
            "Expected ordered 240 fps timestamps and undistorted calibration"
        )
    if dt[0] > -0.15:
        return None
    idx = np.flatnonzero((dt >= 0.0005) & (dt <= 0.115))
    if len(idx) < 5:
        return None
    neutral = np.r_[shot, 4000, 0]
    uv, z, t, radius = _project(camera, ball, neutral, dt[idx], camera.readout)
    centers = np.rint(uv).astype(int)
    speed = shot[0] * 0.44704
    use = ((centers > 50) & (centers < [1870, 1030])).all(1) & (t * speed <= 3)
    if use.sum() < 5:
        return None
    uv, z, t, radius, centers = [a[use] for a in (uv, z, t, radius, centers)]
    tangent = uv[-1] - ball * 2 - 0.5
    if np.linalg.norm(tangent) < 1:
        return None
    tangent /= np.linalg.norm(tangent)
    basis = np.column_stack(([-tangent[1], tangent[0]], tangent))
    vel = (
        _project(camera, ball, neutral, t + 0.0001, 0)[0]
        - _project(camera, ball, neutral, t - 0.0001, 0)[0]
    ) / 0.0002
    patches, back = _patches(movie, dt, idx[use], centers)
    rows = []
    for j, (g, b) in enumerate(zip(patches, back)):
        if t[j] <= 0.003 or speed * t[j] > 2.8:
            continue
        spot = _spot(
            g, b, uv[j], radius[j], vel[j], camera.focal * 2, exposure, camera.readout
        )
        if spot is None:
            continue
        shift, w = spot
        err = centers[j] + shift - uv[j]
        if np.linalg.norm(err) < 9:
            rows.append([t[j], z[j], *(err @ basis), w])
    if len(rows) < 5 or (rows[-1][0] - rows[0][0]) * speed < 1.15:
        return None
    q = np.array(rows)
    return _fit(q[:, 0], q[:, 1], camera.focal * 2, q[:, 2:4], q[:, 4])
