"""Legacy indoor simulator study, metres in the matched-camera convention.

Use vision.shared_scenes for matched golfer and club comparisons.
The view is pinhole-projected, with an analytic floor and ball shader. The
golfer, equipment, screen and lighting are procedural proxies. No recorded
image or label is sampled. This is an address and short impact stress test.
"""

import numpy as np

from .matched_camera import basis, project
from .swing_stage import BALL_RADIUS as R


def _station(view, rng):
    # Standard Trail, hands-line Behind and the 58-degree Lead mount.
    if view == "behind":
        width, height = 540, 960
        eye = [
            -rng.uniform(2.35, 2.95),
            rng.uniform(-0.51, -0.23),
            rng.uniform(0.81, 1.07),
        ]
        yaw, pitch = rng.uniform(-1, 6), rng.uniform(-8, -2)
    elif view == "trail":
        width, height = 960, 540
        eye = [
            -rng.uniform(1.60, 1.96),
            rng.uniform(0.49, 0.68),
            rng.uniform(0.80, 0.98),
        ]
        yaw = np.degrees(np.arctan2(-eye[1], -eye[0])) - rng.uniform(-2, 10)
        pitch = rng.uniform(-21, -12)
    elif view == "lead":
        width, height = 960, 540
        a = np.radians(58)
        eye = [rng.uniform(0.29, 0.47), 1.90 * np.cos(a), 1.90 * np.sin(a)]
        yaw, pitch = rng.uniform(-94, -86), rng.uniform(-61, -55)
    else:
        raise ValueError("Expected behind, trail or lead")
    angles = np.radians([yaw, pitch, rng.uniform(-1.7, 1.7)])
    return dict(
        width=width,
        height=height,
        eye=eye,
        matrix=basis(*angles),
        focal=rng.uniform(705, 790) if view == "lead" else rng.uniform(638, 740),
    )


def _screen(cv, rng, hard):
    # A projected fairway, trees, metrics and a vertical hole map.
    w, h = 672, 364
    y, x = np.mgrid[:h, :w].astype(np.float32)
    rim = 135 + 8 * np.cos(x * 0.014) + 3 * np.sin(x * 0.04)
    sky = np.array([85, 139, 218]) + np.minimum(y / 145, 1)[..., None] * [74, 60, 23]
    field = np.array([146, 181, 94]) + ((h - y) / h)[..., None] * [51, 42, 36]
    middle = w * 0.47 + 35 * np.cos(y * 0.026)
    rough = np.abs(x - middle) > ((y - 100) * 1.18 + 40)
    field[rough] *= 0.82
    sky[y > rim] = field[y > rim]
    sheet = sky.astype(np.uint8)
    if not hard:
        return sheet
    for _ in range(130):
        i = int(rng.integers(w))
        if abs(i - w / 2) > 95:
            tone = int(rng.integers(45, 98))
            cv.ellipse(
                sheet,
                (i, int(rim[0, i])),
                (int(rng.integers(2, 13)), int(rng.integers(4, 26))),
                0,
                0,
                360,
                (tone, tone + 42, tone + 7),
                -1,
            )
    cv.line(sheet, (334, 99), (334, 143), (212, 231, 229), 1)
    cv.fillConvexPoly(
        sheet, np.array([[334, 99], [349, 104], [334, 109]]), (223, 73, 49)
    )
    cv.line(sheet, (336, 334), (334, 150), (104, 211, 232), 1)
    cv.rectangle(sheet, (7, 230), (109, 353), (49, 60, 89), -1)
    cv.rectangle(sheet, (13, 12), (210, 29), (53, 65, 95), -1)
    cv.putText(
        sheet,
        "RANGE       |       PRACTICE",
        (19, 24),
        0,
        0.38,
        (211, 235, 242),
        1,
        cv.LINE_AA,
    )
    for j in range(6):
        k = 245 + 19 * j
        cv.line(sheet, (11, k + 4), (103, k + 4), (85, 103, 138))
        cv.putText(
            sheet,
            f"{rng.integers(70, 210)}.{rng.integers(10)}  yd",
            (23, k),
            0,
            0.39,
            (166, 224, 250),
            1,
            cv.LINE_AA,
        )
    cv.rectangle(sheet, (562, 198), (660, 354), (51, 78, 82), -1)
    cv.ellipse(sheet, (613, 277), (24, 69), 12, 0, 360, (150, 182, 90), -1)
    for j in range(5):
        cv.circle(sheet, (564, 219 + j * 29), 7, (72, 76, 93), -1)
        cv.circle(sheet, (564, 219 + j * 29), 3, (203, 230, 239), 1)
    cv.line(sheet, (596, 336), (627, 219), (192, 229, 255), 2)
    return sheet


def _room(cv, c, rng, hard, warm):
    # Recover floor coordinates from camera rays at quarter resolution.
    w, h = c["width"], c["height"]
    v, u = np.mgrid[2:h:4, 2:w:4].astype(np.float32)
    ray = np.stack(
        [(u - w / 2) / c["focal"], (h / 2 - v) / c["focal"], np.ones_like(u)], axis=-1
    ) @ c["matrix"].astype(np.float32)
    t = -c["eye"][2] / np.minimum(ray[..., 2], -0.001)
    x = c["eye"][0] + t * ray[..., 0]
    y = c["eye"][1] + t * ray[..., 1]
    edge = rng.uniform(2.65, 3.55)
    floor = (ray[..., 2] < 0) & (x < edge) & (np.abs(y) < 3.35)
    mat = (np.abs(x) < rng.uniform(0.75, 1.25)) & (np.abs(y + 0.32) < 1.19)
    light = 1.0
    if hard:
        spot = np.exp(
            -0.5
            * (
                ((x - rng.uniform(-0.37, 0.24)) / rng.uniform(0.7, 1.23)) ** 2
                + ((y - rng.uniform(-0.37, 0.08)) / rng.uniform(0.67, 1.02)) ** 2
            )
        )
        light = 0.35 + 0.72 * spot
    level = np.where(floor, light * np.where(mat, 1.0, 1.13), 0).astype(np.float32)
    size = w, h
    base = cv.resize(
        cv.GaussianBlur(level, (3, 3), 0.5), size, interpolation=cv.INTER_LINEAR
    )
    if hard:
        # Mat-scale wear, clumps and high frequency yarn grain. The same seed
        # always samples the same static pattern for an impact sequence.
        for step, amp in [(84, 0.044), (14, 0.019), (3, 0.032), (1, 0.071)]:
            variation = rng.standard_normal((h // step, w // step), dtype=np.float32)
            base *= 1 + amp * cv.resize(variation, size)
    tint = [131, 123, 86] if warm else [151, 168, 115]
    color = np.asarray(tint, np.float32) * rng.uniform(0.83, 1.18)
    image = np.clip(base[..., None] * color + [7, 9, 14], 0, 255).astype(np.uint8)
    if c["eye"][2] > 1.5:
        return image
    panel = project(
        c,
        [[edge, -2.8, 3.07], [edge, 2.8, 3.07], [edge, 2.8, 0.06], [edge, -2.8, 0.06]],
    )
    stencil = _screen(cv, rng, hard)
    source = np.float32([[0, 0], [671, 0], [671, 363], [0, 363]])
    transform = cv.getPerspectiveTransform(source, np.float32(panel))
    cv.warpPerspective(
        stencil, transform, size, dst=image, borderMode=cv.BORDER_TRANSPARENT
    )
    return image


def _sphere(img, c, xyz, color, rng, hard):
    """Shade a sphere with a small specular spot and a dark lower rim."""
    w, h = c["width"], c["height"]
    x, y = project(c, xyz)
    z = (np.asarray(xyz) - c["eye"]) @ c["matrix"][2]
    radius = R * c["focal"] / z
    x0, y0 = max(0, int(x - radius - 2)), max(0, int(y - radius - 2))
    x1, y1 = min(w, int(x + radius + 2)), min(h, int(y + radius + 2))
    if x1 <= x0 or y1 <= y0:
        return
    yy, xx = np.mgrid[y0:y1, x0:x1]
    u, v = (xx - x) / radius, (yy - y) / radius
    depth = np.sqrt(np.clip(1 - u * u - v * v, 0, 1))
    light = np.clip(0.32 * depth - 0.9 * v - 0.22 * u, 0, 1)
    gain = 0.78 + 0.30 * light + 0.09 * depth - 0.26 * np.maximum(0, v - 0.28)
    rgb = gain[..., None] * color
    if hard:
        rgb += rng.normal(0, 3.0, v.shape)[..., None]
        rgb += np.exp(-((u + 0.38) ** 2 + (v + 0.55) ** 2) * 22)[..., None] * 25
    opacity = np.clip(0.5 + radius - np.hypot(xx - x, yy - y), 0, 1)[..., None]
    region = img[y0:y1, x0:x1]
    region[:] = np.clip(region * (1 - opacity) + rgb * opacity, 0, 255)


def _pixel(c, xyz):
    return tuple(np.rint(project(c, xyz)).astype(int))


def _shadow(cv, img, c, xyz, extent, tone):
    p = _pixel(c, xyz)
    w, h = extent
    bounds = (
        slice(max(0, p[1] - h - 2), max(0, p[1] + h + 3)),
        slice(max(0, p[0] - w - 2), max(0, p[0] + w + 3)),
    )
    region = img[bounds]
    if not region.size:
        return
    mask = np.zeros(region.shape[:2], np.uint8)
    cv.ellipse(
        mask,
        (p[0] - bounds[1].start, p[1] - bounds[0].start),
        (w, h),
        0,
        0,
        360,
        tone,
        -1,
        cv.LINE_AA,
    )
    region[:] = region * (1 - cv.GaussianBlur(mask, (5, 5), 1.2)[..., None] / 255)


def _golfer(cv, img, c, rng, grip):
    # The silhouette provides clothing, footwear and cast-shadow distractors.
    def uv(a):
        return _pixel(c, a)

    def tube(a, b, r, s, paint):
        x, y = uv(a), uv(b)
        u = np.linspace(0, np.pi * 2, 20)
        unit = np.column_stack((np.cos(u), np.sin(u)))

        def ring(center, p, size):
            d = (np.asarray(p) - c["eye"]) @ c["matrix"][2]
            return center + size * c["focal"] / d * unit

        boundary = cv.convexHull(np.int32(np.vstack((ring(x, a, r), ring(y, b, s)))))
        # Screen-space rim light and folds, clipped to the projected limb.
        left, top, width, height = cv.boundingRect(boundary)
        x0, y0 = max(0, left), max(0, top)
        crop = img[y0 : max(top + height, 0), x0 : max(left + width, 0)]
        if not crop.size:
            return
        mask = np.zeros(crop.shape[:2], np.uint8)
        cv.fillConvexPoly(mask, boundary - np.int32([x0, y0]), 255, cv.LINE_AA)
        ly, lx = np.indices(mask.shape, dtype=np.float32)
        t = (lx + x0 - left) / width
        v = (ly + y0 - top) / height
        shade = (
            0.53
            + 0.38 * t
            + 0.18 * np.exp(-(((t - 0.78) / 0.18) ** 2))
            + 0.08 * np.sin(22 * t + 4 * v)
        )
        shade += 0.05 * np.sin(32 * v - 7 * t) * np.sin(13 * v)
        alpha = mask[..., None].astype(np.float32) / 255
        crop[:] = (
            crop * (1 - alpha)
            + np.clip(shade[..., None] * np.float32(paint), 0, 255) * alpha
        )

    trousers = (195, 182, 167) if rng.random() < 0.65 else (58, 63, 74)
    shirt = tuple(
        map(int, rng.choice([[27, 30, 40], [56, 79, 99], [71, 82, 79], [132, 70, 59]]))
    )
    skin = (176, 118, 88)
    _shadow(cv, img, c, [0, -1.08, 0], (109, 35), 115)
    for side in (1, -1):
        x = side * 0.235
        shoe = [x, -0.75, 0.055]
        hip = [side * 0.1, -0.85, 0.89]
        knee = [side * 0.18, -0.72, 0.47]
        ankle = [x, -0.84, 0.115]
        _shadow(cv, img, c, [x, -0.91, 0], (55, 15), 135)
        tube([x, -0.91, 0.055], [x, -0.65, 0.048], 0.056, 0.056, (144, 139, 128))
        tube([x, -0.91, 0.082], shoe, 0.055, 0.068, (216, 212, 202))
        tone = tuple(int(k * (0.78 if side > 0 else 0.94)) for k in trousers)
        tube(hip, knee, 0.132, 0.108, tone)
        tube(knee, ankle, 0.104, 0.088, tone)

    if c["eye"][2] > 1.5:
        return
    chest = [0, -0.61, 1.375]
    tube([0, -0.86, 0.91], chest, 0.178, 0.171, shirt)
    tube(chest, [0, -0.55, 1.52], 0.083, 0.07, skin)
    tube([0, -0.51, 1.53], [0, -0.54, 1.62], 0.103, 0.111, skin)
    tube([0, -0.56, 1.636], [0, -0.51, 1.666], 0.11, 0.082, shirt)
    tube([0, -0.49, 1.625], [0, -0.36, 1.568], 0.047, 0.023, shirt)
    for sign in [1, -1]:
        shoulder = [sign * 0.16, -0.61, 1.365]
        elbow = [sign * 0.122, -0.55, 1.04]
        hand = grip + [sign * 0.014, 0, sign * 0.041]
        tube(shoulder, elbow, 0.079, 0.055, skin)
        tube(elbow, hand, 0.052, 0.035, skin)
        tube(shoulder, [sign * 0.158, -0.575, 1.21], 0.093, 0.075, shirt)
        tube(hand, grip, 0.047, 0.05, (223, 221, 215) if sign == 1 else skin)


def _club(cv, img, c, head, grip, wood):
    # Iron or wood, a dark face, polished sole and a tapered shaft.
    def uv(a):
        return _pixel(c, a)

    pivot = head + [0, -0.043, 0.014]
    scale = c["focal"] / ((head - c["eye"]) @ c["matrix"][2])
    if c["eye"][2] < 1.5 and head[2] < 0.06:
        cv.line(
            img,
            uv(head * [1, 1, 0]),
            uv(grip * [1, 1, 0] + [-0.07, -0.13, 0]),
            (66, 69, 47),
            2,
            cv.LINE_AA,
        )
    for width, paint in [(0.011, (44, 48, 53)), (0.005, (185, 190, 193))]:
        cv.line(
            img, uv(pivot), uv(grip), paint, max(1, round(scale * width)), cv.LINE_AA
        )
    cv.line(
        img,
        uv(pivot),
        uv(0.90 * pivot + 0.10 * grip),
        (61, 61, 68),
        max(2, round(scale * 0.013)),
        cv.LINE_AA,
    )
    if wood:
        p = uv(head + [-0.044, 0, 0.006])
        for dx, dy, w, h, color in [
            (0, 0, 0.054, 0.040, (21, 23, 31)),
            (-0.007, -0.011, 0.044, 0.026, (46, 53, 58)),
            (-0.009, -0.023, 0.025, 0.009, (106, 114, 121)),
        ]:
            cv.ellipse(
                img,
                (round(p[0] + dx * scale), round(p[1] + dy * scale)),
                (round(w * scale), round(h * scale)),
                9,
                0,
                360,
                color,
                -1,
                cv.LINE_AA,
            )
    else:
        pts = np.asarray(
            [
                uv(head + d)
                for d in [
                    [-0.024, -0.046, 0.007],
                    [-0.021, 0.043, 0.020],
                    [-0.014, 0.052, 0.002],
                    [0, 0.044, -0.018],
                    [0, -0.039, -0.018],
                ]
            ]
        )
        cv.fillConvexPoly(
            img, cv.convexHull(pts.astype(np.int32)), (39, 41, 46), cv.LINE_AA
        )
        cv.line(
            img,
            tuple(pts[0]),
            tuple(pts[1]),
            (118, 117, 126),
            max(1, round(0.009 * scale)),
            cv.LINE_AA,
        )
        cv.line(
            img,
            tuple(pts[-2]),
            tuple(pts[-1]),
            (27, 27, 30),
            max(1, round(0.007 * scale)),
            cv.LINE_AA,
        )


def render(view, seed, hard=True, *, present=True, seconds=None):
    """Return the upright RGB8 frame and the projected target center or None.

    Same seed across views shares ball color, equipment and placement. Simple
    and cluttered variants preserve the target, camera and projected scale.
    Empty means no target. Clutter can still include inactive balls. For a
    short illustrative arc, seconds is relative to contact in [-.025, .04].
    The motion is approximate and unsuitable as launch ground truth.
    """
    import cv2 as cv

    if seconds is not None and not -0.025 <= seconds <= 0.04:
        raise ValueError("Use an impact window between -25 and 40 milliseconds")
    cam, scene, subject, light, clutter, person, detail, sensor = [
        np.random.default_rng(a) for a in np.random.SeedSequence(seed).spawn(8)
    ]
    c = _station(view, cam)
    warm = light.random() < (0.68 if view == "behind" else 0.21)
    img = _room(cv, c, scene, hard, warm)
    wood = subject.random() < 0.40
    color = subject.choice(
        [[240, 235, 242], [242, 219, 70], [249, 127, 31]], p=[0.80, 0.12, 0.08]
    )
    origin = np.array([0.0, 0.0, R + (0.037 if wood else 0)])
    target = origin.copy()
    head = np.array([-subject.uniform(0.023, 0.079), subject.uniform(-0.018, 0.018), R])
    if seconds is not None:
        dt = max(0, seconds)
        target += np.array([50 * dt, 1.5 * dt, 14 * dt - 4.905 * dt**2])
        x = 35 * seconds
        head = np.array([x - R, 0.095 * x * x, R + 0.43 * x * x])
    grip = np.array([0.08 + head[0] * 0.30, -0.435, 0.765])
    if hard:
        _golfer(cv, img, c, person, grip)
        n = clutter.integers(0, 4)
        distance = clutter.uniform(0.40, 0.86)
        for j in range(n):
            spare = [clutter.uniform(-0.38, 0.15), distance + 0.051 * j, R]
            _shadow(cv, img, c, [spare[0] - 0.013, spare[1] - 0.025, 0], (11, 6), 169)
            _sphere(img, c, spare, [240, 235, 242], detail, hard)
    if wood:
        cv.line(
            img,
            _pixel(c, [0, 0, 0]),
            _pixel(c, [0, 0, 0.041]),
            (209, 200, 161),
            2,
            cv.LINE_AA,
        )
    if present:
        radius = c["focal"] * R / ((origin - c["eye"]) @ c["matrix"][2])
        if hard and target[2] < 0.09:
            _shadow(
                cv,
                img,
                c,
                [target[0] - 0.013, target[1] - 0.015, 0],
                (round(radius * 1.25), max(2, round(radius * 0.67))),
                174,
            )
        _sphere(img, c, target, color, detail, hard)
    if hard:
        _club(cv, img, c, head, grip, wood)
    sensor_tint = np.array(
        [1.0, 0.92, 0.83] if warm else [1.0, 0.987, 0.99], np.float32
    )
    gain = sensor_tint * sensor.uniform(0.92, 1.11)
    blur = cv.GaussianBlur(img, (5, 5), sensor.uniform(0.42, 0.85))
    out = blur.astype(np.float32) * gain
    if hard:
        noise = sensor.uniform(2.2, 5.2)
        if seconds is not None:
            sensor = np.random.default_rng([seed, round(1_000_000 * (seconds + 0.025))])
        out += sensor.standard_normal(img.shape, dtype=np.float32) * noise
    center = project(c, target)
    visible = (
        present and np.all(center >= 0) and np.all(center < [c["width"], c["height"]])
    )
    return np.clip(out, 0, 255).astype(np.uint8), center.tolist() if visible else None
