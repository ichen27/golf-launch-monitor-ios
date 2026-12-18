"""One right-handed 7-iron study. Source timing, controlled grip and rigid delivery."""

import argparse
import json
from pathlib import Path

import numpy as np
from scipy.interpolate import CubicSpline, PchipInterpolator
from scipy.ndimage import gaussian_filter1d
from scipy.spatial.transform import Rotation

from vision.swing_fingers import WRISTS_MM
from vision.video_club_assets import sweet_spot
from vision.video_club_export import head_vertices, write
from vision.video_club_motion import _axes
from vision.video_swing_rig import (
    _CALF,
    _LOWER,
    _THIGH,
    _UPPER,
    _body,
    _limb,
    _norm,
    _positions,
    _project,
    _unit,
)

FPS = 240
RADIUS = 0.04267 / 2


def smooth(x, sigma=4.0):
    return gaussian_filter1d(x, sigma, axis=0, mode="nearest")


def turn(p):
    return np.rad2deg(np.unwrap(np.arctan2(-p[:, 2], p[:, 0])))


def bend(a, b):
    return np.rad2deg(np.arccos(np.clip((_unit(a) * _unit(b)).sum(1), -1, 1)))


def curve(t, table, width=3):
    k, v = np.asarray(table, dtype=float).T
    return smooth(PchipInterpolator(k, v)(t.clip(k[0], k[-1])), width)


# Seconds from impact, then degrees of unwrapped swing, off-plane tilt
# and handle roll. The front-view shaft cues constrain the timing. Depth
# and roll are fitted, including a complete wrap instead of a reversal.
_DELIVERY = np.array(
    [
        [-1.21, -2.6, 2, 0],
        [-1.1, -42.63, 3.94, -15.95],
        [-0.98, -87.86, 3.97, -38.02],
        [-0.865, -121.98, 3.07, -57.84],
        [-0.71, -161.95, 5.95, -70.99],
        [-0.55, -195, 6.02, -81.03],
        [-0.4, -217.85, 6.97, -90.96],
        [-0.31, -222, 5.98, -93.9],
        [-0.27, -221.35, 4.6, -93.6],
        [-0.22, -214.5, 0.76, -91.63],
        [-0.157, -184.42, -0.56, -73.64],
        [-0.11, -150.6, -6.25, -73.16],
        [-0.075, -113.04, -5.9, -68.51],
        [-0.048, -77.52, -2.74, -55.06],
        [-0.026, -46, -0.09, -33.4],
        [0, -6.15, -0.27, 1.71],
        [0.025, 32.05, -0.29, 36.39],
        [0.05, 66.25, 2.13, 63.69],
        [0.075, 96.75, 2.79, 80.33],
        [0.11, 133.26, 1.46, 90.57],
        [0.155, 171.42, 0.81, 94.12],
        [0.19, 197.26, 0.98, 94.51],
        [0.26, 225.07, 1.19, 92.23],
        [0.35, 260.28, 11, 96.41],
        [0.4, 284.16, 27.18, 105.22],
        [0.47, 320.92, 40.8, 125],
        [0.53, 346.7, 43, 144],
        [0.57, 360.4, 46.5, 156],
        [0.61, 372.46, 44.91, 179],
        [0.68, 392.05, 39.48, 207],
        [0.8, 410.24, 39.5, 224],
        [0.94, 412.4, 43.1, 228],
        [1.12, 410.1, 44.2, 226],
    ]
)

# Small corrections to the arm reach and shoulder line at release. These
# share the shaft clock so the constrained wrists can decelerate together.
# Columns are time in seconds, trail flexion and shoulder tilt in degrees.
_RELEASE = np.array(
    [
        [-0.22, 0, 0],
        [-0.157, -2.23, 0.75],
        [-0.11, -1.75, 1.68],
        [-0.075, -1.31, 0.61],
        [-0.048, -0.01, -2.04],
        [-0.026, 1.01, -3.86],
        [0, 1.2, -1.7],
        [0.025, 0.1, 3.1],
        [0.05, -0.48, 4.07],
        [0.075, -0.4, 2.47],
        [0.11, -0.11, 0.32],
        [0.155, 0.03, -0.19],
        [0.19, 0, 0],
    ]
)


def _sample_controls(t, table):
    times = table[:, 0]
    return CubicSpline(times, table[:, 1:], bc_type="clamped")(
        t.clip(times[0], times[-1])
    ).T


def shaft_frame(t):
    phase, tilt, roll = np.deg2rad(_sample_controls(t, _DELIVERY))
    lie = np.deg2rad(62.5)
    base = np.array([0, -np.sin(lie), np.cos(lie)])
    normal = np.array([0, np.cos(lie), np.sin(lie)])
    x = np.array([1.0, 0, 0])
    angle = phase[:, None]
    nominal = np.cos(angle) * base + np.sin(angle) * x
    radial = np.cos(angle) * x - np.sin(angle) * base
    shaft = nominal * np.cos(tilt[:, None]) + normal * np.sin(tilt[:, None])
    return _axes(shaft, radial, roll), np.rad2deg(phase)


def torso(t, p):
    n = len(t)
    r = np.tile(np.eye(3), (n, 21, 1, 1))
    # Map initial IMU yaw to the square address of this study, retaining
    # distinct shoulder / pelvis reversal timing and the upper body tilt.
    upper = smooth(p[:, 6] - p[:, 10], 6)
    lower = smooth(p[:, 13] - p[:, 17], 6)
    sy, hy = turn(upper), turn(lower)
    sy -= np.mean(sy[:20])
    hy -= hy[0]
    sy *= curve(t, [(-1.3, 0.97), (-0.26, 0.97), (0, 0.87), (0.15, 1.0)])
    root = np.column_stack(
        [
            curve(
                t,
                [
                    (-1.3, 0.016),
                    (-0.52, -0.032),
                    (-0.35, -0.023),
                    (-0.22, 0.005),
                    (-0.08, 0.055),
                    (0.08, 0.101),
                    (0.42, 0.164),
                    (0.78, 0.176),
                ],
            ),
            curve(
                t,
                [
                    (-1.3, 0.897),
                    (-0.42, 0.882),
                    (-0.15, 0.852),
                    (0, 0.864),
                    (0.23, 0.907),
                    (0.60, 0.932),
                ],
            ),
            curve(
                t,
                [
                    (-1.3, -0.125),
                    (-0.45, -0.132),
                    (-0.16, -0.155),
                    (0.08, -0.116),
                    (0.38, -0.061),
                    (0.7, -0.029),
                ],
            ),
        ]
    )
    lean = curve(
        t,
        [
            (-1.3, 33),
            (-0.42, 30),
            (-0.13, 35.5),
            (0, 34),
            (0.12, 30),
            (0.31, 15),
            (0.60, 6),
            (0.86, 4),
        ],
    )
    side = curve(
        t,
        [
            (-1.3, -4),
            (-0.49, -6),
            (-0.28, -7),
            (-0.08, -12),
            (0.025, -13),
            (0.25, -5),
            (0.56, -6),
            (0.82, -9),
        ],
    )

    def along(f):
        return _unit(
            np.stack(
                [
                    np.tan(np.deg2rad(side * f)),
                    np.ones(n),
                    np.tan(np.deg2rad(lean * f)),
                ],
                axis=1,
            )
        )

    def line(yaw):
        return Rotation.from_euler("y", yaw, degrees=True).as_matrix()[:, :, 0]

    # A projection of a horizontal vector onto the plane perpendicular
    # to a tilted spine can bias its yaw. Solve only the vertical component.
    pelvis = line(hy)
    up = along(0.51)
    pelvis[:, 1] = -(pelvis * up).sum(1) / up[:, 1]
    r[:, 0] = _body(pelvis, up)
    r[:, 1] = _body(line((hy + sy) / 2), along(1.36))
    slant = np.rad2deg(np.arcsin(_unit(upper)[:, 1]))
    slant += curve(
        t,
        [
            (-1.35, 7.6),
            (-1.13, 5.93),
            (-0.78, 2),
            (-0.40, 2),
            (-0.12, 1),
            (0, 6.9),
            (0.11, 7),
            (0.35, 0),
            (0.8, 0),
        ],
    )
    slant += _sample_controls(t, _RELEASE)[1]
    x = line(sy) * np.cos(np.deg2rad(slant[:, None]))
    x[:, 1] = np.sin(np.deg2rad(slant))
    y = _unit(_project(along(1.0), x))
    r[:, 2] = r[:, 5] = r[:, 9] = np.stack([x, y, np.cross(x, y)], axis=2)
    yaw = curve(
        t,
        [
            (-1.3, 0),
            (-0.43, -10),
            (-0.08, -4),
            (0.025, 0),
            (0.14, 21),
            (0.38, 76),
            (0.63, 93),
        ],
    )
    r[:, 3] = _body(line(yaw), along(0.99))
    pitch = curve(
        t,
        [
            (-1.3, 44),
            (-0.33, 39),
            (-0.065, 48),
            (0.04, 45),
            (0.21, 29),
            (0.44, 6),
            (0.65, -1),
        ],
    )
    r[:, 4] = Rotation.from_euler(
        "YX", np.stack([yaw, pitch], 1), degrees=True
    ).as_matrix()
    return root, r


def feet(t, root, r):
    # Rotation about the toe of a rigid shoe as the trail heel lifts.
    ankles = []
    for k, sign in [(13, 1), (17, -1)]:
        yaw = (
            np.full_like(t, 18.0)
            if sign == 1
            else curve(t, [(-0.11, -8), (0.04, 3), (0.21, 31), (0.42, 70), (0.67, 99)])
        )
        pitch = (
            np.zeros_like(t)
            if sign == 1
            else curve(
                t,
                [
                    (-0.12, 0),
                    (-0.055, 2),
                    (0, 11),
                    (0.12, 29),
                    (0.31, 52),
                    (0.59, 76),
                    (0.85, 78),
                ],
            )
        )
        q = Rotation.from_euler(
            "YX", np.stack([yaw, pitch], 1), degrees=True
        ).as_matrix()
        r[:, k + 2] = r[:, k + 3] = q
        rest = np.array([sign * 0.205, 0.07, 0.0])
        # Preserve the pivot at the toe. Compensate for the small bevel.
        pivot = np.array([0.0, -0.07, 0.200])
        ankle = rest + q[0] @ pivot - q @ pivot
        a = np.deg2rad(pitch)
        ankle[:, 1] = np.maximum.reduce(
            [
                (0.07 - y) * np.cos(a) + z * np.sin(a)
                for y, z in [
                    (0, 0.185),
                    (0.003, 0.194),
                    (0.011, 0.205),
                    (0.016, 0.206),
                    (0.025, 0.206),
                ]
            ]
        )
        ankles.append(ankle)
        hip = r[:, 0, :, 0] * sign * 0.098
        reach = np.sqrt(
            np.maximum(
                0.1,
                (_THIGH + _CALF - 0.003) ** 2
                - np.sum((root[:, [0, 2]] + hip[:, [0, 2]] - ankle[:, [0, 2]]) ** 2, 1),
            )
        )
        ceiling = ankle[:, 1] + reach - hip[:, 1]
        root[:, 1] = np.minimum(root[:, 1], ceiling)
    root[:, 1] = smooth(root[:, 1], 2)
    for i, (k, sign) in enumerate([(13, 1), (17, -1)]):
        hip = root + r[:, 0, :, 0] * sign * 0.098
        heading = curve(
            t,
            [
                (-1.3, 12 * sign),
                (-0.33, -5 if sign == 1 else -16),
                (0, 22 if sign == 1 else 29),
                (0.33, 31 if sign == 1 else 60),
                (0.75, 27 if sign == 1 else 78),
            ],
        )
        pole = Rotation.from_euler("y", heading, degrees=True).as_matrix()[:, :, 2]
        a, b, h = _limb(
            hip, (hip + ankles[i]) * 0.5 + pole * 0.15, ankles[i], _THIGH, _CALF, pole
        )
        for j, v in [(k, a), (k + 1, b)]:
            x = -h
            y = -_unit(v)
            r[:, j] = np.stack([x, y, np.cross(x, y)], axis=2)


def grasp(t, p, root, r, axes):
    shoulder = _positions(root, r)[:, [6, 10]]
    # Retarget the measured arm directions to the length of each rigid
    # link, then take the closest point on the two reach spheres.
    lead = bend(p[:, 7] - p[:, 6], p[:, 8] - p[:, 7])
    trail = bend(p[:, 11] - p[:, 10], p[:, 12] - p[:, 11])
    # At the finish the source wrists are farther apart than the two
    # sockets on the modeled grip. Allow extra lead-arm fold to reach
    # the filmed hand position while clearing the head and visor.
    lead = smooth(lead, 5) * 0.93 + curve(
        t,
        [
            (-1.3, 6),
            (-0.67, 5),
            (-0.22, 3),
            (0, 4),
            (0.15, 3),
            (0.36, 1),
            (0.62, 23),
            (0.78, 32),
            (1.05, 30),
        ],
    )
    trail = smooth(trail, 5) * 1.02 + curve(
        t,
        [
            (-1.3, 9),
            (-0.64, 5),
            (-0.30, 8),
            (-0.16, 4),
            (0, -3),
            (0.062, -7),
            (0.11, 1),
            (0.35, -1),
            (0.62, -9),
            (0.84, -6),
        ],
    )

    trail += _sample_controls(t, _RELEASE)[0]

    def radius(angle):
        return np.sqrt(
            _UPPER**2 + _LOWER**2 + 2 * _UPPER * _LOWER * np.cos(np.deg2rad(angle))
        )

    sockets = (WRISTS_MM * 0.001) @ axes.transpose(0, 2, 1)
    centers = shoulder - sockets
    left, right = centers[:, 0], centers[:, 1]
    desired = (
        centers
        + _unit(p[:, [8, 12]] - p[:, [6, 10]])
        * np.stack([radius(lead), radius(trail)], 1)[:, :, None]
    ).mean(1)
    desired[:, 2] += curve(
        t,
        [
            (-1.35, 0.134),
            (-1.12, 0.17),
            (-0.84, 0.13),
            (-0.54, 0.05),
            (-0.25, 0),
            (0.22, 0),
        ],
    )
    # Seat the new wrist centres behind the fingers while keeping the
    # face at the ball. The two arm lengths and shaft length stay fixed.
    desired[:, 2] += curve(
        t,
        [
            (-1.35, 0.150),
            (-1.13, 0.150),
            (-0.75, 0),
            (-0.30, 0),
            (-0.10, 0.185),
            (0, 0.185),
            (0.10, 0),
        ],
    )
    # Swing the grip around the trail side with room for the visor.
    desired[:, 2] += curve(t, [(0.43, 0), (0.67, 0.076), (0.80, 0.132), (1.12, 0.157)])
    axis = _unit(right - left)
    length = _norm(right - left)
    s = (radius(lead)[:, None] ** 2 - radius(trail)[:, None] ** 2 + length**2) / (
        2 * length
    )
    height_sq = radius(lead)[:, None] ** 2 - s**2
    if np.any(height_sq < 0) or not np.isfinite(height_sq).all():
        raise ValueError("Paired wrist targets are outside the shared reach")
    h = np.sqrt(height_sq)
    pole = _unit(_project(smooth(desired - left, 4), axis))
    grip = left + axis * s + pole * h
    return grip, shoulder, sockets


def arms(p, r, shoulder, wrists, t):
    for i, k in enumerate([6, 10]):
        sign = 1 - 2 * i
        aim = wrists[:, i] - shoulder[:, i]
        src = p[:, k + 2] - p[:, k]
        observed = _project(p[:, k + 1] - p[:, k], _unit(src))
        pole = smooth(observed, 7)
        if i == 0:
            pole -= 0.055 * r[:, 2, :, 2]
        else:
            # Keep the trail elbow behind the hands during the wrap.
            pole[:, 2] -= curve(
                t, [(0.40, 0), (0.61, 0.048), (0.80, 0.135), (1.12, 0.135)]
            )
        hint = shoulder[:, i] + 0.5 * aim + 0.13 * _unit(pole)
        a, b, _ = _limb(
            shoulder[:, i], hint, wrists[:, i], _UPPER, _LOWER, -r[:, 2, :, 2]
        )
        # Use the shortest turn from the parent segment for the circular
        # sleeve. A free twist here can fold the fitted shoulder inside out.
        parent = r[:, 2]
        for j, v in ((k, a), (k + 1, b)):
            start = parent[:, :, 0]
            end = sign * _unit(v)
            cos = np.sum(start * end, axis=1)
            if cos.min() < -0.99999:
                raise ValueError("Ambiguous upper-arm rotation")
            delta = Rotation.from_quat(np.column_stack((np.cross(start, end), 1 + cos)))
            parent = delta.as_matrix() @ parent
            r[:, j] = parent


def solve(t, p, head):
    # This is a one-take reconstruction. Phase markers are in seconds
    # relative to the normalized hand crossing, before club fitting.
    if (
        t.ndim != 1
        or len(t) < 530
        or p.shape != (len(t), 21, 3)
        or head.ndim != 2
        or head.shape[1] != 3
        or not len(head)
        or not np.isfinite(p).all()
        or not np.isfinite(head).all()
        or not np.allclose(t, (np.arange(len(t)) - 324) / FPS, atol=1e-8, rtol=0)
    ):
        raise ValueError("Expected a complete 240 Hz reference and clubhead in metres")
    root, r = torso(t, p)
    axes, phase = shaft_frame(t)
    trial, _, _ = grasp(t, p, root, r, axes)
    sole = trial[:, 1] + np.min(head @ axes[:, 1, :].T, axis=0)
    hit = np.argmin(abs(t))
    root[:, 1] += (0.003 - sole[hit]) * np.exp(-((t / 0.11) ** 2))
    root[:, 1] += (0.003 - sole[0]) * curve(t, [(-1.35, 1), (-1.24, 1), (-0.95, 0)])
    feet(t, root, r)
    center, shoulder, sockets = grasp(t, p, root, r, axes)
    arms(p, r, shoulder, center[:, None] + sockets, t)
    r[:, 8] = r[:, 12] = axes
    body = _positions(root, r)
    if not np.isfinite(body).all() or not np.allclose(
        body[:, [8, 12]], center[:, None] + sockets, atol=1e-6, rtol=0
    ):
        raise ValueError("Could not seat both hands on the grip")
    return body, r, center, axes, phase


def landmarks(t, p, a, phase):
    hit = int(np.argmin(abs(t)))
    top = int(np.argmin(phase))
    arm = p[:, 8, 1] - p[:, 6, 1]

    def nearest(f, lo, hi):
        return lo + int(np.argmin(abs(f[lo:hi])))

    key2 = nearest(a[:, 1, 2], 0, top)
    key6 = nearest(a[:, 1, 2], top, hit)
    key8 = nearest(a[:, 1, 2], hit, hit + 36)
    events = [
        0,
        key2,
        nearest(arm, key2 + 1, top),
        top,
        nearest(arm, top + 1, key6),
        key6,
        hit,
        key8,
        nearest(arm, key8 + 1, hit + 72),
        len(t) - 1,
    ]
    if np.any(np.diff(events) <= 0):
        raise ValueError("Unordered phase markers")
    return {f"P{i + 1}": k for i, k in enumerate(events)}


def ball_center(face, normal):
    # Put a ball on the floor tangent to the lofted striking surface.
    xz = normal[[0, 2]]
    home = face.copy()
    home[1] = RADIUS
    home[[0, 2]] += xz * (RADIUS - normal[1] * (RADIUS - face[1])) / np.dot(xz, xz)
    return home


def capture(events):
    n = events["P10"] + 1
    k = events["P7"]
    keys = sorted(
        set(range(0, n, 4))
        | set(range(k - 80, k + 78, 2))
        | set(range(k - 40, k + 29))
        | set(events.values())
    )
    return dict(
        keys=keys,
        views={
            "front": dict(eye=[-0.06, 1.08, 9], aim=[-0.06, 1.08, 0], span=2.96),
            "line": dict(eye=[-9, 1.08, 0.12], aim=[0, 1.08, 0.12], span=2.72),
            "angle": dict(eye=[-6.6, 3.15, 5.3], aim=[0, 1.12, 0.05], span=2.95),
        },
    )


def build(source, dest):
    from vision.video_club_assets import _face

    with np.load(source, allow_pickle=False) as data:
        t, p = data["t"], data["xyz"]
    model = dest / "assets/blue_R.usdc"
    tool = dest / "assets/7i_R.usdc"
    b, r, g, a, phase = solve(t, p, head_vertices(tool))
    events = landmarks(t, b, a, phase)
    k = events["P7"]
    face = g + a @ sweet_spot("7i", False)
    ball = ball_center(face[k], a[k] @ _face("7i", False)[1][0])
    # Replay the launch reported for this take. Y is up and +Z points
    # to the right of a player looking downrange along +X.
    elevation, right = np.deg2rad([18.7, 2.9])
    speed = 38.8
    horizontal = speed * np.cos(elevation)
    shot = dict(
        ball_m=ball.tolist(),
        velocity_mps=[
            horizontal * np.cos(right),
            speed * np.sin(elevation),
            horizontal * np.sin(right),
        ],
        fps=FPS,
        impact=k,
        top=events["P4"],
    )
    write(dest / "animated/Iron.usdc", model, tool, FPS, b, r, g, a)
    for name, d in [("shot", shot), ("events", events), ("capture", capture(events))]:
        (dest / (name + ".json")).write_text(json.dumps(d, indent=2) + "\n")
    print(events, shot)


if __name__ == "__main__":
    args = argparse.ArgumentParser(description=__doc__)
    args.add_argument("source", type=Path)
    args.add_argument("dest", type=Path)
    options = args.parse_args()
    build(options.source, options.dest)
