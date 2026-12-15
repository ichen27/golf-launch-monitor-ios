"""A calibrated pinhole camera, a club on a tilted swing plane and a spinning ball."""

import math
import sys
from dataclasses import dataclass
from pathlib import Path

import numpy as np

from flight import INITIAL, RADIUS, launch, step

FPS = 240
CLUBS = ("Driver", "Iron", "Wedge")


def unit(x):
    return x / np.linalg.norm(x)


def rotation(axis, theta):
    a, b, c = axis
    k = np.array([[0, -c, b], [c, 0, -a], [-b, a, 0]])
    return np.eye(3) + math.sin(theta) * k + (1 - math.cos(theta)) * (k @ k)


@dataclass
class Camera:
    eye: np.ndarray
    aim: np.ndarray
    focal: float
    width: int = 960
    height: int = 540
    k1: float = 0.0
    readout: float = 0.0

    @property
    def matrix(self):
        front = unit(self.aim - self.eye)
        right = unit(np.cross([0, 0, 1], front))
        return np.array([right, np.cross(front, right), front])

    def project(self, points):
        x, y, z = np.moveaxis((np.asarray(points) - self.eye) @ self.matrix.T, -1, 0)
        scale = 1 + self.k1 * (x * x + y * y) / (z * z)
        return np.stack(
            [
                self.width / 2 + self.focal * scale * x / z - 0.5,
                self.height / 2 - self.focal * scale * y / z - 0.5,
                2 * RADIUS * self.focal * scale / z,
            ],
            axis=-1,
        )


class Swing:
    """Infer a compatible impact from a launch. No club labels or per-golfer identity."""

    def __init__(self, shot, params=INITIAL, miss=False, detailed=False):
        v, spin, surface = launch(shot)
        self.detailed = detailed
        self.shot = np.asarray(shot)
        self.axis = spin[:, 0]
        self.omega = surface[0] / RADIUS
        self.miss = miss
        velocity = v[:, 0]
        speed = np.linalg.norm(velocity)
        # Uniform sphere: I*w = (-R*n) cross (m*v). Invert for a face normal n.
        angle = math.asin(0.4 * surface[0] / speed)
        self.normal = rotation(self.axis, angle) @ unit(velocity)
        loft = np.rad2deg(np.arcsin(self.normal[2]))
        self.club = 0 if loft < 18 else 1 if loft < 35 else 2
        self.origin = np.array(
            [0.0, 0.0, RADIUS + (0.035 if self.club == 0 else 0.002)]
        )
        lateral = unit(np.cross([0, 0, 1], self.normal))
        self.basis = np.column_stack(
            [self.normal, lateral, np.cross(self.normal, lateral)]
        )
        self.contact = self.origin - RADIUS * self.normal
        if miss:
            self.contact = self.contact + np.array([0, 0.18, 0.04])
        # Club velocity normal to the face follows a 1D restitution constraint.
        mass = (0.20, 0.26, 0.295)[self.club]
        if detailed and self.club == 0:
            mass = 0.203
        restitution = (0.80, 0.76, 0.72)[self.club]
        self.speed = (
            np.dot(velocity, self.normal)
            * (1 + 0.04593 / mass)
            / ((1 + restitution) * self.normal[0])
        )
        self.after = self.speed if miss else self.speed - 0.04593 * velocity[0] / mass
        inclination = np.deg2rad([54, 61, 65][self.club])
        if detailed:
            inclination = np.deg2rad([58.5, 62, 64][self.club])
        radial = np.array([0, np.cos(inclination), -np.sin(inclination)])
        self.arm = radial * [1.55, 1.42, 1.35][self.club]
        self.hinge = np.cross(radial, [1.0, 0.0, 0.0])
        self.samples = [self.origin]
        p = np.zeros_like(v)
        # Sub-frame samples for shutter integration.
        dt = 1 / (FPS * 8)
        for i in range(8 * 34):
            p, v = step(p, v, i * dt, dt, spin, surface, params)
            self.samples.append(self.origin + p[:, 0])
        self.samples = np.array(self.samples)

    def pose(self, t):
        velocity = self.speed if t < 0 else self.after
        theta = velocity * t / np.linalg.norm(self.arm)
        r = rotation(self.hinge, theta)
        face = self.contact + (r - np.eye(3)) @ self.arm
        shaft = r @ unit(-self.arm)
        index = 0 if self.miss else np.clip(t * FPS * 8, 0, len(self.samples) - 1.001)
        j = int(index)
        pos = self.samples[j] + (index - j) * (self.samples[j + 1] - self.samples[j])
        spin = rotation(self.axis, 0 if self.miss else max(t, 0) * self.omega)
        return pos, spin, face, r @ self.basis, shaft


class Renderer:
    """Ray trace RGB with a separate alpha channel for visibility labels."""

    def __init__(self, width=960, height=540, detailed=False, *, whole=False):
        self.detailed = detailed
        import moderngl as gl

        self.ctx = gl.create_standalone_context(
            require=330,
            **({"backend": "egl"} if sys.platform.startswith("linux") else {}),
        )
        if detailed:
            # OpenGL still requires a complete texture when the plate branch is off.
            self.empty_plate = self.ctx.texture((1, 1), 3, bytes(3))
            self.empty_plate.use(0)
        self.size = (width, height)
        self.target = self.ctx.simple_framebuffer(self.size, components=4)
        self.program = self.ctx.program(
            vertex_shader="""#version 330
        void main(){
        vec2 p=vec2(gl_VertexID==1?3.:-1.,gl_VertexID==2?3.:-1.);
        gl_Position=vec4(p,0.,1.);}""",
            fragment_shader=Path(__file__)
            .with_name("optics.frag" if detailed else "range.frag")
            .read_text()
            .replace(
                "#version 330",
                "#version 330\n#define WHOLE" if whole else "#version 330",
                1,
            ),
        )
        self.vao = self.ctx.vertex_array(self.program, [])

    def frame(
        self,
        cam,
        swing,
        t,
        inside,
        seed,
        exposure=0.00045,
        samples=3,
        *,
        crop=None,
        marking=0,
    ):
        if crop is not None and not self.detailed:
            raise ValueError("Crops require the detailed renderer")
        if (
            crop is None and (cam.width, cam.height) != self.size
        ) or not 1 <= samples <= 255:
            raise ValueError("Check camera resolution and exposure samples")
        self.target.use()

        def setvar(k, val):
            if isinstance(val, np.ndarray):
                val = tuple(val.T.flatten().tolist())
            self.program[k].value = val

        for name, value in dict(
            res=np.array(self.size, dtype=float),
            eye=cam.eye,
            view=cam.matrix.T,
            f=cam.focal,
            indoor=inside,
            seed=float(seed),
            club=swing.club,
            tee=float(swing.origin[2] - getattr(swing, "radius", RADIUS)),
        ).items():
            setvar(name, value)
        if self.detailed:
            import cv2

            # Two linear segments meet at impact. Preserve the velocity change
            # even when the frame spans both sides of contact.
            span = (abs(cam.readout) + exposure) / 2
            lo, hi = t - span, t + span
            mid = 0.0 if lo < 0 < hi else t
            left, top = crop if crop is not None else (0, 0)
            for name, val in dict(
                offset=(float(left), float(cam.height - top - self.size[1])),
                res=(float(cam.width), float(cam.height)),
                R=float(getattr(swing, "radius", RADIUS)),
                marking=marking,
                spinStep=float(swing.omega),
                spinStart=float(t),
                spinAxis=swing.axis,
                k1=cam.k1,
                scan=cam.readout,
                shutter=exposure,
                count=samples,
                middle=mid - t,
            ).items():
                setvar(name, val)
            poses = list(zip(*(swing.pose(now) for now in (lo, mid, hi))))
            if marking:
                # Reference orientation at frame time, even when the shutter crosses impact.
                poses[1] = (swing.pose(t)[1],) * 3
            for key, values in zip(
                ("centers", "spins", "heads", "faces", "axes"), poses
            ):
                self.program[key].write(
                    np.array([v.T for v in values], dtype="f4").tobytes()
                )
            self.vao.render(vertices=3)
            raw = self.target.read(components=4, alignment=1)
            a = np.frombuffer(raw, np.uint8).reshape(self.size[1], self.size[0], 4)
            image = cv2.flip(a, 0)
            return cv2.cvtColor(image, cv2.COLOR_RGBA2RGB), cv2.extractChannel(image, 3)
        layers = []
        for j in range(samples):
            now = t + ((j + 0.5) / samples - 0.5) * exposure
            pos, spin, face, basis, shaft = swing.pose(now)
            for name, value in dict(
                ball=pos, turn=spin, head=face, face=basis, shaft=shaft
            ).items():
                setvar(name, value)
            self.vao.render(vertices=3)
            raw = self.target.read(components=4, alignment=1)
            layers.append(
                np.frombuffer(raw, np.uint8).reshape(cam.height, cam.width, 4)[::-1]
            )
        image = layers[samples // 2].copy()
        if samples > 1:
            image[:] = sum(a.astype(np.uint16) for a in layers) // samples
        return image[:, :, :3].copy(), image[:, :, 3].copy()
