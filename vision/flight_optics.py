"""Local, unmarked optical training samples, independent of the venue renderer.

A calibrated pinhole projects a moving regulation sphere. These are short sensor
experiments, not full-swing renders. All lights of a delivery share motion and
background. The training API accepts seeds only, never images or review paths.
"""

import numpy as np

RADIUS = 0.021335
REST = np.array([0.0, 0.0, RADIUS])
MID = np.array([479.5, 269.5])
VIEWS = ("behind", "trail", "lead")
LIGHTS = {
    "day": (1.0, 1.0),
    "dim": (0.25, 0.25),
    "dark": (0.0625, 0.0625),
    "lit": (0.25, 1.0),
}
TICKS = np.arange(-2, 25)


def make_camera(rng, view):
    # Vary mount distance, heading, height, focal length, and framing.
    x, y, z = {
        "behind": (-2.85, -0.16, 0.97),
        "trail": (-1.9, 0.76, 0.92),
        "lead": (0.21, 1.04, 1.53),
    }[view]
    eye = np.array([x, y, z]) * rng.uniform(0.84, 1.18, 3) + rng.uniform(-0.12, 0.12, 3)
    target = rng.uniform([-0.18, -0.09, 0.12], [0.18, 0.09, 0.44])
    if view == "behind":
        target[2] += 0.43
    forward = target - eye
    forward /= np.linalg.norm(forward)
    right = np.cross([0, 0, 1], forward)
    right /= np.linalg.norm(right)
    up = np.cross(forward, right)
    if view == "behind":
        right, up = -up, right
    return dict(
        eye=eye.tolist(),
        matrix=np.stack([right, up, forward]).tolist(),
        focal=rng.uniform(646, 777),
        width=960,
        height=540,
    )


def project(camera, positions):
    q = (np.asarray(positions) - camera["eye"]) @ np.asarray(camera["matrix"]).T
    scale = camera["focal"] / np.maximum(q[..., 2], 1e-5)
    xy = MID + q[..., :2] * [1, -1] * scale[..., None]
    return np.concatenate([xy, (2 * RADIUS * scale)[..., None]], axis=-1)


def sample(seed, view):
    """A new launch and exposure interval, shared across camera and light variants."""
    rng = np.random.default_rng(seed)
    v = rng.uniform(17, 72)
    el, az = np.deg2rad(rng.uniform([7, -11], [39, 11]))
    velocity = v * np.array(
        [np.cos(el) * np.cos(az), np.cos(el) * np.sin(az), np.sin(el)]
    )
    phase = rng.uniform(-0.48, 0.48)
    drag = rng.uniform(0.003, 0.006)
    lift = rng.uniform(0.0006, 0.0027)
    exposure = rng.uniform(0.00032, 0.00125)
    # Second order short-flight approximation, with drag opposing motion
    # and lift perpendicular to the initial direction. Never used past 101 ms.
    normal = np.array([-np.sin(el) * np.cos(az), -np.sin(el) * np.sin(az), np.cos(el)])
    acceleration = -drag * v * velocity + v * v * lift * normal - [0, 0, 9.80665]
    times = np.maximum(
        0, (TICKS[:, None] - phase) / 240 + exposure * np.linspace(-0.4, 0.4, 5)
    )
    t = times[..., None]
    positions = REST + t * velocity + 0.5 * t * t * acceleration
    camera = make_camera(np.random.default_rng([seed, VIEWS.index(view), 11]), view)
    return camera, positions, velocity


def _table(light):
    s = np.arange(256) / 255
    radiance = np.where(s < 0.04045, s / 12.92, ((s + 0.055) / 1.055) ** 2.4) * light
    rgb = np.where(
        radiance < 0.0031308, 12.92 * radiance, 1.055 * radiance ** (1 / 2.4) - 0.055
    )
    return np.rint(255 * rgb).astype(np.uint8)


LUT = {key: _table(pair[0]) for key, pair in LIGHTS.items()}


def sensor(image, light, rng):
    """Fixed shutter and response. Noise in approximate display codes."""
    import cv2

    if image.dtype != np.uint8 or image.ndim != 2 or light == "lit":
        raise ValueError("Expected a luma image under uniform light")
    # Shot noise is nearly constant in gamma space. Include a larger read
    # contribution in the shadows. This is not a measured phone response.
    a = cv2.LUT(image, LUT[light])
    noise = rng.standard_normal(a.shape, dtype=np.float32)
    sigma = 1.8 + 2.5 * np.exp(-a.astype(np.float32) / 25)
    return np.clip(np.rint(a + noise * sigma), 0, 255).astype(np.uint8)


def background(rng, shape):
    import cv2

    h, w = shape
    value = rng.uniform(43, 190)
    base = cv2.resize(
        rng.normal(value, 17, (5, 9)).astype(np.float32),
        (w, h),
        interpolation=cv2.INTER_CUBIC,
    )
    base += rng.standard_normal(shape, dtype=np.float32) * rng.uniform(1, 17)
    # A mix of flat, textured and brighter regions, including hard edges.
    if rng.random() < 0.55:
        base[: int(h * rng.uniform(0.15, 0.55))] = rng.uniform(172, 244)
    for _ in range(9):
        a, b = rng.integers([0, 0], [w, h], (2, 2))
        cv2.line(base, a, b, float(rng.uniform(43, 230)), int(rng.integers(1, 4)))
    return np.clip(base, 0, 255).astype(np.uint8)


def paint(image, samples, value):
    """Integrate the projected silhouette and diffuse shading across the shutter."""
    x, y, d = samples.T
    h, w = image.shape
    r = d / 2
    if r.max() > 45:
        return
    x0, y0 = max(0, int(min(x - r) - 2)), max(0, int(min(y - r) - 2))
    x1, y1 = min(w, int(max(x + r) + 3)), min(h, int(max(y + r) + 3))
    if x0 >= x1 or y0 >= y1:
        return
    tile = image[y0:y1, x0:x1]
    yy, xx = np.ogrid[y0:y1, x0:x1]
    u, v = (xx[..., None] - x) / r, (yy[..., None] - y) / r
    rr = u * u + v * v
    mask = np.clip(0.5 + r * (1 - np.sqrt(rr)), 0, 1)
    shade = np.clip(
        0.74 + 0.3 * np.sqrt(np.maximum(0, 1 - rr)) - 0.11 * v - 0.06 * u, 0.5, 1.0
    )
    tile[:] = np.rint(tile + (mask * (value * shade - tile[..., None])).mean(axis=2))


def clutter(image, rng, center, scale):
    import cv2

    # Swing-like streaks, bright glints and moving edges. No target annotations.
    xy = np.rint(center).astype(int)
    a = rng.uniform(0, 2 * np.pi)
    d = np.array([np.cos(a), np.sin(a)])
    color = int(rng.uniform(27, 252) * scale)
    end = np.rint(xy + rng.uniform(11, 90) * d).astype(int)
    cv2.line(image, xy, end, color, int(rng.integers(1, 6)), cv2.LINE_AA)
    cv2.ellipse(
        image,
        xy,
        (int(rng.integers(3, 16)), int(rng.integers(1, 6))),
        np.rad2deg(a),
        0,
        360,
        color,
        -1,
        cv2.LINE_AA,
    )


def local_pair(seed, view, index, light):
    """Independent 80 px patches for supervision only, never for scoring."""
    import cv2

    rng = np.random.default_rng([seed, VIEWS.index(view), index])
    camera, pts, _ = sample(seed, view)
    path = project(camera, pts[index])
    center = path[2].copy()
    if not (0 <= center[0] < 960 and 0 <= center[1] < 540):
        return None
    path[:, :2] += rng.uniform(17, 63, 2) - center[:2]
    base = background(rng, (80, 80))
    current = base.copy()
    for _ in range(2):
        clutter(current, rng, rng.uniform(1, 79, 2), 1.0)
    target = path[2] if rng.random() > 0.23 else None
    if target is not None:
        paint(current, path, rng.uniform(170, 255))
    blur = rng.uniform(0.32, 1.18)
    current = cv2.GaussianBlur(current, (5, 5), blur)
    base = cv2.GaussianBlur(base, (5, 5), blur)
    return sensor(base, light, rng), sensor(current, light, rng), target


def burst(seed, view, light, control=False):
    """Full 960 x 540 sensor window. Truth is returned separately for scoring."""
    import cv2

    rng = np.random.default_rng([seed, VIEWS.index(view), 99])
    camera, pts, velocity = sample(seed, view)
    if control:
        pts[:] = REST
        velocity[:] = 0
    tracks = project(camera, pts)
    static = background(rng, (540, 960))
    base = cv2.LUT(static, LUT[light])
    value = int(_table(LIGHTS[light][1])[int(rng.integers(180, 256))])
    # One fixed material and independently sampled shot noise per exposure.
    # A separately lit ball on the dim background is a synthetic special case.
    address = tracks[0, 2, :2]
    drift = rng.uniform([8, -31], [42, 32])
    offset = rng.uniform(-30, 30, 2)
    blur = rng.uniform(0.38, 0.96)
    scale = LIGHTS[light][0] ** 0.45
    noise = np.empty_like(base)
    # A stream must be reproducible even when iterated alongside another
    # stream on the same thread. OpenCV shares RNG state on each thread.
    seeds = np.random.default_rng([seed, VIEWS.index(view), 17]).integers(
        1, 2**31 - 1, len(tracks)
    )

    def frames():
        for tick, path, noise_seed in zip(TICKS, tracks, seeds, strict=True):
            image = base.copy()
            paint(image, path, value)
            clutter(image, rng, address + offset + drift * tick, scale)
            cv2.GaussianBlur(image, (5, 5), blur, dst=image)
            cv2.setRNGSeed(int(noise_seed))
            cv2.randn(noise, 128, 2.1 if light == "day" else 3.1)
            cv2.addWeighted(image, 1, noise, 1, -128, dst=image)
            yield image

    return (
        camera,
        TICKS,
        frames(),
        dict(velocity=velocity, positions=pts[:, 2], control=control),
    )
