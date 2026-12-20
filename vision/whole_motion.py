"""Whole-swing ground truth from the same motion that drives Arc Lab's Unity replay.

Positions in meters from the ball footprint, X downrange, Y right, Z up.
This is a kinematic training rig, with no measured joint forces or torques.
"""

import json
import subprocess
from pathlib import Path

import numpy as np
from scipy.interpolate import CubicSpline

from vision.engine_video import EngineSwing, club_name, event_tee
from vision.omni_equipment import tee_height
from vision.scene import Camera, rotation, unit
from vision.shot_matrix import ENGINE_CLUBS

FPS = 240
IMPACT = 2.0
UP = np.array([0.0, 0.0, 1.0])
X = np.array([1.0, 0.0, 0.0])
Y = np.array([0.0, 1.0, 0.0])


def ease(t, lo, hi):
    x = min(1.0, max(0.0, (t - lo) / (hi - lo)))
    return x * x * (3 - 2 * x)


def facing(angle, up=UP):
    front = np.sin(angle) * X + np.cos(angle) * Y
    left = unit(np.cross(front, up))
    return np.stack((left, np.cross(up, left), up))


def bend(a, b, pole, length):
    span = b - a
    line = unit(span)
    offset = pole - (pole @ line) * line
    reach = np.sqrt(max(0.0, length**2 - (span @ span) * 0.25))
    return 0.5 * (a + b) + unit(offset) * reach


def camera(
    portrait,
    radius=2.5,
    angle=15.0,
    height=0.90,
    tilt=2.0,
    focal=1354.5454,
    readout=0.0,
    aim_y=-0.48,
):
    if not np.isfinite(
        [radius, angle, height, tilt, focal, readout, aim_y]
    ).all() or not (
        1.6 <= radius <= 5
        and 0 <= angle <= 90
        and 0.35 <= height <= 1.6
        and abs(tilt) <= 20
        and 600 <= focal <= 2500
        and abs(readout) <= 0.00417
    ):
        raise ValueError("Check lens position, focal length and readout")
    a = np.radians(angle)
    eye = np.array([-radius * np.cos(a), radius * np.sin(a), height])
    forward = unit(np.array([0, aim_y, height]) - eye)
    aim = eye + forward + np.tan(np.radians(tilt)) * UP
    w, h = (1080, 1920) if portrait else (1920, 1080)
    return Camera(eye, aim, focal, w, h, readout=readout)


def clip_xy(cam, xyz):
    points = np.asarray(xyz)
    depth = (points - cam.eye) @ cam.matrix[2]
    u, v = cam.project(points)[..., :2].T
    return (depth > 0) & (u >= 0) & (v >= 0) & (u < cam.width) & (v < cam.height)


class WholeSwing(EngineSwing):
    def __init__(self, event, arc, seed=7123, stature=1.78, tempo=1.0):
        if not 1.60 <= stature <= 1.94 or not 0.82 <= tempo <= 1.16:
            raise ValueError("Stature or tempo outside rig limits")
        self.scale = stature / 1.78
        self.tempo = tempo
        self.chip = event.get("shape") == "Chip"
        club = club_name(event["club"])
        self.wood = ENGINE_CLUBS[club].family in ("wood", "driver")
        declared = event_tee(event)
        self.tee = tee_height(club, {}) if declared is None else declared
        super().__init__(event, seed, self.tee)
        step = FPS * 4
        bridge = Path(__file__).with_name("whole_motion.mjs")
        payload = dict(delivery=event["delivery"], shape=event.get("shape"), hz=step)
        result = json.loads(
            subprocess.check_output(
                ["node", bridge, arc],
                input=json.dumps(payload, allow_nan=False),
                text=True,
            )
        )
        a = np.asarray(result["samples"])
        if a.shape != (step * 4 + 1, 24) or not np.isfinite(a).all():
            raise ValueError("Incompatible Arc Lab motion")
        self.curve = CubicSpline(a[:, 23], a[:, :22], axis=0)
        # A spline through the 960 Hz poses can drift from the velocity at t=0.
        # A local Hermite correction on the adjacent subframes restores that
        # derivative, preserving the head, hosel and grip as one rigid unit.
        self.knot = 1 / step
        self.correction = self.velocity - self.curve(0.0, nu=1)[3:6]
        self.events = {k: float(v / tempo) for k, v in result["events"].items()}
        self.lift = UP * (self.origin[2] - self.radius)
        self.grip_length = (
            float(np.linalg.norm(a[2 * step, :3] - a[2 * step, 6:9])) + 0.10
        )
        if self.route[-1, 0] < 2.01:
            raise ValueError(
                "The engine event must include at least two seconds of flight and ground motion"
            )

    def motion(self, t):
        # Change tempo outside the strike. The bridge fixes contact velocity.
        u = t * (1 + (self.tempo - 1) * ease(abs(t), 0.025, 0.18))
        values = self.curve(np.clip(u, -2.0, 2.0))
        if abs(u) < self.knot:
            values[:9].reshape(3, 3)[:] += (
                self.correction * u * (1 - abs(u) / self.knot) ** 2
            )
        return values

    def pose(self, t):
        m = self.motion(t)
        normal = unit(m[12:15])
        toe = unit(np.cross(m[15:18], normal))
        basis = np.column_stack([normal, toe, np.cross(normal, toe)])
        ball = self.origin.copy()
        if t > 0:
            ball += np.array(
                [np.interp(t, self.route[:, 0], axis) for axis in self.route[:, 1:4].T]
            )
        return (
            ball,
            rotation(self.axis, max(0, t) * self.omega) @ self.texture,
            m[3:6] + self.lift,
            basis,
            unit(m[9:12]),
        )

    def body(self, t):
        p = self.motion(t)
        grip = p[:3] + self.lift
        shaft = unit(p[9:12])
        hips, chest, shift, rise = p[18:22]
        s = self.scale
        step = ease(t, 0.04, 0.4)
        pivot = ease(t, 0.08, 0.46) * (0.28 if self.chip else 1)
        watch = ease(t, 0.045, 0.42)
        depth = 1.105 if self.wood else 0.91 if self.chip else 0.985
        pelvis = np.array(
            [shift - (0.074 if self.wood else 0.0), -depth, 0.916 * s + 0.38 * rise]
        )
        lean = unit(
            np.array(
                [
                    -0.024 - 0.047 * np.sin(chest) * (1 - pivot),
                    0.255 - rise * 1.51,
                    0.436 + rise * 0.52,
                ]
            )
        )
        top = pelvis + 0.513 * s * lean
        waist = facing(hips, lean)
        upper = facing(chest, lean)
        face = facing(1.38 * watch + 0.09 * chest)
        face = face @ rotation(face[0], -0.64 * (1 - watch) - 0.06).T
        head = (
            top
            + np.array([0.083 * watch, 0.108 - 0.078 * watch, 0.191 + 0.026 * step]) * s
        )
        j = dict(
            nose=head + 0.104 * s * face[1],
            neck=top + 0.075 * s * lean,
            head=head,
            crown=head + 0.157 * s * face[2],
            pelvis=pelvis,
            chest=top,
            grip=grip,
            club=p[3:6] + self.lift,
        )
        feet = []
        for sign, name in [(1, "left"), (-1, "right")]:
            lead = sign == 1
            heel = 0 if lead else pivot
            coord = 0.225 if self.chip else 0.285 if self.wood else 0.25
            toe = np.array(
                [sign * coord * s - (0.07 if self.wood else 0.0), -depth + 0.188, 0.029]
            )
            foot = facing(0.30 if lead else -0.11 + heel * 0.91)
            foot = foot @ rotation(foot[0], -heel * 0.9).T
            ankle = toe + s * (-0.155 * foot[1] + 0.053 * foot[2])
            feet.append(foot)
            hip = pelvis + sign * 0.094 * s * waist[0]
            knee = bend(
                hip, ankle, Y + (0.1 if lead else 0.28 + 1.12 * pivot) * X, 0.449 * s
            )
            shoulder = top + s * (sign * 0.181 * upper[0] + 0.026 * upper[1])
            wrist = grip + sign * 0.041 * shaft
            pole = np.array([sign * 0.54, -0.46, -0.86])
            pole += pivot * np.array([0.68, 0.2 if lead else 1.03, -0.1])
            elbow = bend(shoulder, wrist, pole, 0.342 * s)
            for k, v in zip(
                ("Shoulder", "Elbow", "Wrist", "Hip", "Knee", "Ankle", "Toe"),
                (shoulder, elbow, wrist, hip, knee, ankle, toe),
                strict=True,
            ):
                j[name + k] = v
        return j, (waist, upper, face, *feet)
