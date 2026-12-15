"""Offline multi-frame 3D pose fit. No reference labels enter the image search.

A calibrated camera sees generic head landmarks with a shared impact pose,
incoming motion and recoil. Unknown geometry, reflections and timing errors
can mimic pose changes. A successful fit is a hypothesis, not a measurement.
"""

import argparse
import json
from typing import NamedTuple

import numpy as np
from scipy.optimize import minimize
from scipy.spatial.transform import Rotation

from flight import RADIUS
from vision.club_rotation import read_burst
from vision.impact import MASS, MPH, direction

PARAMETERS = (
    "offset_m",
    "height_m",
    "face_deg",
    "loft_deg",
    "roll_deg",
    "club_mph",
    "attack_deg",
    "path_deg",
    "wx",
    "wy",
    "wz",
    "delta_wx",
    "delta_wy",
    "delta_wz",
    "recoil_scale",
    "vertical_release_mps",
    "vertical_arc",
    "lateral_arc",
)


class Geometry(NamedTuple):
    part: np.ndarray
    points: np.ndarray
    center: np.ndarray
    prior: np.ndarray
    spread: np.ndarray
    recoil: np.ndarray
    ball: np.ndarray
    wood: bool


class Pose(NamedTuple):
    parameters: np.ndarray
    support: np.ndarray
    wood: bool


def model(wood, nominal, scale=1.0):
    """Generic landmarks in millimeters converted to meters in the face frame.
    Part IDs index the five evidence maps in field(). The origin is the center
    strike. The positive transverse axis runs from heel to toe.
    """
    g = []

    def line(k, A, B, n):
        for p in np.linspace(A, B, n):
            g.append([k, *p])

    if not wood:
        # top band, sole, back plane, toe
        line(0, [-6, -35, 15], [-6, 35, 27], 18)
        line(1, [-19, -35, -16], [-19, 35, -16], 17)
        line(1, [-15, 39, -14], [-8, 39, 23], 10)
        line(1, [-15, -36, -13], [-10, -36, 12], 7)
        for z in [-10, 0, 10]:
            line(2, [-14, -31, z], [-14, 32, z], 10)
        center = [-10, 0, 0]
        joint = [-4, -41, 2]
    else:
        # Tilted elliptical contour with a broad highlight over the back.
        for phi in np.linspace(0, 2 * np.pi, 36, endpoint=False):
            g.append([1, -44 + 40 * np.sin(phi), 59 * np.cos(phi), 22 * np.sin(phi)])
        for z in [0, 12, 24]:
            line(2, [-57, -35, z], [-57, 35, z], 10)
        line(0, [-52, 4, 18], [-52, 28, 18], 8)
        center = [-43, 0, 0]
        joint = [-25, -47, 10]
    sh = direction(-90, 60)
    sh = Rotation.from_euler("y", nominal, degrees=True).apply(sh)
    line(3, joint + sh * 23, joint + sh * 72, 9)
    line(4, joint + sh * 77, joint + sh * 190, 18)
    g = np.array(g)
    return (
        g[:, 0].astype(int),
        g[:, 1:] * 0.001 * scale,
        np.array(center) * 0.001 * scale,
    )


def field(im, bg, wood):
    """Highlight, contour, back, hosel and shaft scores at each pixel."""
    import cv2

    img = cv2.GaussianBlur(im.astype("float32"), (5, 5), 1.0)
    ref = cv2.GaussianBlur(bg.astype("float32"), (5, 5), 1.0)
    d = img - ref
    mov = np.clip((np.abs(d) - 10) / 45, 0, 1)
    white = np.clip((img - 177) / 45, 0, 1) * np.clip((d - 4) / 20, 0, 1)
    edge = np.hypot(cv2.Sobel(img, -1, 1, 0), cv2.Sobel(img, -1, 0, 1))
    e = cv2.dilate(mov, np.ones((7, 7), "uint8")) * np.clip((edge - 20) / 160, 0, 1)
    # compare the shaft against its immediate surroundings
    a = np.clip(np.abs(img - cv2.GaussianBlur(img, (0, 0), 6)) / 30, 0, 1)
    dark = np.clip((-d - 10) / 42, 0, 1)
    if wood:
        white = np.clip((img - 145) / 85, 0, 1)
        dark = 0.4 * dark + 0.6 * mov
    return np.stack(
        [white, e, 0.8 * dark + 0.2 * mov, mov * (0.4 + 0.6 * a), mov * a], -1
    )


def difference_field(im, bg, wood):
    """Detect changes in local contrast with no absolute brightness threshold."""
    import cv2

    img = cv2.GaussianBlur(im.astype("float32"), (5, 5), 0.85)
    d = img - cv2.GaussianBlur(bg.astype("float32"), (5, 5), 0.85)
    dark = np.clip((-d - 4) / 25, 0, 1)
    mov = np.clip((abs(d) - 5) / 25, 0, 1)
    contrast = np.clip(np.abs(img - cv2.GaussianBlur(img, (0, 0), 5)) / 10, 0, 1)
    ridge = np.hypot(cv2.Sobel(d, -1, 1, 0), cv2.Sobel(d, -1, 0, 1))
    edge = np.clip((ridge - 6) / 75, 0, 1)
    return np.stack(
        [
            edge,
            edge,
            0.8 * dark + 0.2 * mov,
            mov * (0.4 + 0.6 * contrast),
            mov * contrast,
        ],
        -1,
    )


def geometry(camera, ball):
    ray = camera.ray(ball)
    if ray @ camera.rotation[2] >= -0.005:
        raise ValueError("Ball must be below the horizon")
    return ray * ((RADIUS - camera.height_above_tee) / (ray @ camera.rotation[2]))


def setup(camera, ball, launch, speed, wood, scale=1.0):
    s, e, b = launch
    aa = 1 if wood else -3
    loft = np.clip(e + (e - aa) * 0.22, 8, 54)
    nominal = 12 if wood else 45 if e > 28 else 29 if e > 18 else 22
    k, body, com = model(wood, nominal, scale)
    # Regularization in the order of PARAMETERS. Rates are radians per second.
    prior = np.array(
        [
            0.0,
            0.0,
            b * 1.18,
            loft,
            0.0,
            speed,
            aa,
            -2.0,
            0.0,
            -24.0,
            -25.0,
            0.0,
            0.0,
            0.0,
            1.0,
            0.0,
            0.36,
            -0.22,
        ]
    )
    dev = np.array(
        [
            0.016,
            0.010,
            2.0,
            4.0,
            5.0,
            7.0,
            4.0,
            5.0,
            12.0,
            14.0,
            16.0,
            12.0,
            22.0,
            32.0,
            0.22,
            3.0,
            0.11,
            0.11,
        ]
    )
    kick = s * MPH * direction(b, e) * MASS / (0.203 if wood else 0.256)
    return Geometry(k, body, com, prior, dev, kick, geometry(camera, ball), wood)


def forward(camera, ctx, t, q):
    """Project a rigid model with contact anchored to the stationary ball."""
    body, com, kick, at = ctx.points, ctx.center, ctx.recoil, ctx.ball
    sy, sz, yaw, loft, lie, speed, aa, path = q[:8]
    mat = Rotation.from_euler("ZYX", [yaw, -loft, lie], degrees=True).as_matrix()
    center = at + ((com - [RADIUS, sy, sz]) @ mat.T) @ camera.rotation
    u = t * speed * MPH
    post = np.maximum(t, 0)
    dist = u - post * kick[0] * q[14]
    dv = -kick * q[14] + [0, 0, q[15]]
    pos = u[:, None] * direction(path, aa) + post[:, None] * dv
    pos[:, 1] += q[17] * dist**2
    pos[:, 2] += q[16] * dist**2
    ang = t[:, None] * q[8:11] + post[:, None] * q[11:14]
    basis = Rotation.from_rotvec(ang).as_matrix() @ mat
    world = pos[:, None, :] + (body - com) @ basis.transpose(0, 2, 1)
    xyz = world @ camera.rotation + center
    return xyz[:, :, :2] / np.maximum(0.12, xyz[:, :, 2:]) * [
        camera.focal * 2,
        -camera.focal * 2,
    ] + [959.5, 539.5]


def project(camera, ctx, t, q):
    """Interpolate the row exposure on either side of the impact impulse.

    Sample the smooth rigid motion every 3 ms, with a knot at impact.
    A quadratic through three knots on the same side avoids averaging the
    change in velocity across impact. Each landmark has its own row time.
    """
    if camera.readout == 0:
        return forward(camera, ctx, t, q)
    step = 0.003
    half = max(3, int(np.ceil((np.max(abs(t)) + abs(camera.readout)) / step)))
    knots = forward(camera, ctx, np.arange(-half, half + 1) * step, q)
    j = np.arange(len(ctx.points))
    x = t[:, None] / step
    for _ in range(4):
        mid = np.rint(abs(x)).astype(int).clip(1, half - 1) * np.where(x < 0, -1, 1)
        d = (x - mid)[:, :, None]
        a = knots[mid + half - 1, j]
        b = knots[mid + half, j]
        c = knots[mid + half + 1, j]
        pix = b + 0.5 * d * ((c - a) + d * (a + c - 2 * b))
        row = ((pix[:, :, 1] + 0.5) / 1080 - 0.5).clip(-0.5, 0.5)
        x = (t[:, None] + camera.readout * row) / step
    return pix


def _solve(
    cam, ctx, images, bg, t, origin, *, prior_strength=1.0, only=None, difference=False
):
    """Optimize a shared trajectory against progressively sharper response maps."""
    import cv2

    k, prior, dev = ctx.part, ctx.prior, ctx.spread
    # crop around prior centers
    pix = project(cam, ctx, t, prior) - origin
    centers = np.round(np.mean(pix[:, :40], axis=1)).astype(int)
    boxes = np.clip(centers - [135, 155], 0, np.array(bg.shape[::-1]) - [270, 260])
    evidence = difference_field if difference else field
    fields = []
    for (x, y), im in zip(boxes, images):
        sl = np.s_[y : y + 260, x : x + 270]
        fields.append(evidence(im[sl], bg[sl], ctx.wood))
    w = np.array(
        [2.0, 0.7, 1.0, 1.1, 1.4] if not ctx.wood else [2.8, 1.6, 0.7, 1.2, 1.3]
    )[k]
    if only is not None:
        w *= np.isin(k, only)
    if not np.any(w):
        raise ValueError("Expected at least one active part")
    w = w * 40 / w.sum()
    w = (
        w[None, :]
        * np.clip(1.3 - abs(t[:, None]) * 22, 0.35, 1.0)
        * np.where(abs(t[:, None]) < 0.0015, 0.28, 1)
    )
    j = np.arange(len(t))[:, None]

    def sample(a, p):
        x, y = p.transpose(2, 0, 1)
        ix = x.astype(int).clip(0, 268)
        iy = y.astype(int).clip(0, 258)
        dx = np.clip(x - ix, 0, 1)
        dy = np.clip(y - iy, 0, 1)
        p00 = a[j, iy, ix, k]
        p01 = a[j, iy, ix + 1, k]
        p10 = a[j, iy + 1, ix, k]
        p11 = a[j, iy + 1, ix + 1, k]
        x0 = p00 + dx * (p01 - p00)
        x1 = p10 + dx * (p11 - p10)
        inside = (x >= 0) & (x <= 269) & (y >= 0) & (y <= 259)
        value = x0 + dy * (x1 - x0)
        gradient = np.stack([(p01 - p00) * (1 - dy) + (p11 - p10) * dy, x1 - x0], -1)
        return np.where(inside, value, 0.0), gradient * inside[:, :, None]

    def locations(z):
        return project(cam, ctx, t, prior + dev * z) - origin - boxes[:, None, :]

    z = np.zeros(len(prior))

    for sig, steps in [(12, 18), (5, 22), (2.2, 28)]:
        f = np.array([cv2.GaussianBlur(a, (0, 0), sig) for a in fields])

        def obj(z):
            p = locations(z)
            m, grad = sample(f, p)
            # maximize brightness/edge evidence while bounding each point's influence
            cost = -np.sum(w * np.log(0.15 + m)) * 0.13 + prior_strength * 0.5 * (z @ z)
            dp = (-0.13 * w / (0.15 + m))[:, :, None] * grad
            dz = (
                np.array(
                    [
                        np.sum(dp * (locations(z + v) - p))
                        for v in np.eye(len(z)) * 0.001
                    ]
                )
                / 0.001
            )
            return cost, dz + prior_strength * z

        res = minimize(
            obj,
            z,
            jac=True,
            method="L-BFGS-B",
            bounds=[(-2.7, 2.7)] * len(z),
            options={"maxiter": steps, "ftol": 1e-6, "maxls": 10},
        )
        z = res.x
        if not np.isfinite(z).all():
            return None
    m, _ = sample(f, locations(z))
    by_frame = np.column_stack([np.mean(m[:, k == i], axis=1) for i in range(5)])
    # A time stamp alone is insufficient. Verify moving head and shaft
    # evidence independently on both sides, away from ball overlap.
    seen = (
        (by_frame[:, 1] >= 0.05)
        & (by_frame[:, 2] >= 0.10)
        & (by_frame[:, 3:].sum(1) >= 0.08)
    )
    if (seen & (t < -0.001)).sum() < 2 or (seen & (t > 0.001)).sum() < 2:
        return None
    support = by_frame.mean(0)
    # A stationary background or one bright line cannot support a full pose.
    if np.any(support[:3] < [0.12, 0.095, 0.18]) or support[3:].sum() < 0.15:
        return None
    return Pose(prior + dev * z, support, ctx.wood)


def fit(
    camera,
    ball,
    images,
    seconds,
    origin,
    launch,
    speed,
    wood,
    *,
    scale=1.0,
    prior_strength=1.0,
    only=None,
    difference=False,
    known_family=False,
):
    """Fit a 1080p burst or crop. Times are relative to impact at mid-readout.

    Supply a 960x540 calibration and ball position, full-resolution crop origin,
    launch in mph and degrees, estimated club speed in mph and a wood hint.
    Set known_family for a supplied head type. Otherwise verify a wood hint
    against the images. Difference mode uses moving contours for the top band.
    """
    import cv2

    times = np.asarray(seconds, float)
    im = np.asarray(images)
    ball = np.asarray(ball, float)
    launch = np.asarray(launch, float)
    origin = np.asarray(origin, float)
    if (
        times.ndim != 1
        or im.ndim != 3
        or len(times) != len(im)
        or im.dtype != np.uint8
        or im.shape[1] < 260
        or im.shape[2] < 270
        or np.any(np.diff(times) <= 0)
        or not np.isfinite(times).all()
        or camera.k1 != 0
        or ball.shape != (2,)
        or origin.shape != (2,)
        or launch.shape != (3,)
        or not np.isfinite([*origin, *ball, *launch]).all()
        or np.any(ball < 0)
        or np.any(ball >= [960, 540])
        or not 0 < speed <= 160
        or not 0 < launch[0] < 250
        or not all(
            isinstance(flag, (bool, np.bool_))
            for flag in (wood, known_family, difference)
        )
        or not 0.7 <= scale <= 1.3
        or not 0 < prior_strength <= 20
    ):
        raise ValueError("Need an ordered grayscale burst and a calibrated launch")
    local = ball * 2 + 0.5 - origin
    if (
        np.any(origin < 0)
        or np.any(origin + im.shape[:0:-1] > [1920, 1080])
        or np.any(local < 0)
        or np.any(local >= im.shape[:0:-1])
    ):
        raise ValueError("Expected a crop containing the resting ball")
    window = (times > -0.024) & (times < 0.03)
    sel = abs(times) < 0.015
    t = times[sel]
    if (t < -0.001).sum() < 2 or (t > 0.001).sum() < 2:
        return None
    frames = im[sel]
    bg = np.median(im[window], axis=0).astype("uint8")
    ctx = setup(camera, ball, launch, speed, wood, scale)
    if wood and not known_family:
        # A fast iron can also cross a ball-speed threshold. Check for the
        # broad moving dark area of a wood, then choose one of two sizes.
        pix = project(camera, ctx, t, ctx.prior) - origin
        dark = []
        for p, frame, u in zip(pix, frames, t):
            if -0.014 < u < -0.003:
                center = tuple(p[ctx.part == 2].mean(0))
                delta = cv2.getRectSubPix(
                    frame.astype("float32") - bg, (160, 160), center
                )
                dark.append(np.sum(delta < -65))
        if not dark:
            return None
        area = np.median(dark)
        ctx = setup(
            camera,
            ball,
            launch,
            speed,
            area > 850,
            scale * (0.8 if 850 < area < 3000 else 1.0),
        )
    return _solve(
        camera,
        ctx,
        frames,
        bg,
        t,
        origin,
        prior_strength=prior_strength,
        only=only,
        difference=difference,
    )


def replay(movie, config, launch):
    """Run on a calibrated high-speed movie with a frozen camera launch."""
    burst = read_burst(movie, config)
    if burst is None:
        return None
    return fit(
        *burst,
        launch,
        config["club_mph"],
        config.get("wood", False),
        difference=config.get("difference", False),
        known_family=config.get("known_family", False),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("movie")
    parser.add_argument("setup")
    args = parser.parse_args()
    with open(args.setup, encoding="utf-8") as f:
        cfg = json.load(f)
    pose = replay(args.movie, cfg, cfg["launch"])
    print(
        json.dumps(
            None
            if pose is None
            else dict(
                parameters=dict(zip(PARAMETERS, pose.parameters.tolist())),
                support=pose.support.tolist(),
                wood=bool(pose.wood),
            ),
            allow_nan=False,
            indent=2,
        )
    )
