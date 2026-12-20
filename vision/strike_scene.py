"""Small, streamed Strike-camera experiments, independent of launch benchmark v1.

The projected club meshes, lighting, readout and materials are synthetic
assumptions. Coordinates in metres are forward, golfer's right, up. The camera
sits across the target line on the right, with image x along the target.
"""

from collections.abc import Iterable
from dataclasses import dataclass
from math import atan, cos, degrees, radians, sin

import numpy as np

from vision.scene import FPS
from vision.shot_matrix import CLUBS, MatrixSwing, sample

WIDTH, HEIGHT = 960, 540
FRAMES, LEAD = 60, 34
CX, CY = (WIDTH - 1) / 2, (HEIGHT - 1) / 2
PANELS = ("core", "stress", "foam", "whiff")


@dataclass(frozen=True)
class Shot:
    """Launch and delivery truth, kept out of the image stream.

    Lateral contact is positive towards the toe. Height follows the face-up
    basis in MatrixSwing. Readout is top-to-bottom in seconds. For whiffs,
    contact coordinates describe the intended delivery before its miss offset.
    """

    seed: int
    panel: str
    speed_mps: float
    elevation_deg: float
    azimuth_deg: float
    spin_rpm: float
    axis_deg: float
    club_mps: float
    path_deg: float
    face_deg: float
    lateral_mm: float
    height_mm: float
    club: str
    name: str
    kind: str
    tee_m: float
    grams: float
    marked: bool
    dim: bool
    impact_seconds: float
    readout: float
    attack_deg: float
    loft_deg: float
    texture_seed: int

    def swing(self):
        # MatrixSwing normalizes the trial launch before suppressing motion
        # on a miss, so give its unused direction a nonzero length.
        miss = self.panel == "whiff"
        return MatrixSwing(
            dict(
                seed=self.texture_seed,
                club=self.name,
                length=CLUBS[self.name].length,
                loss=1.0,
                wind=0.0,
                foam=self.panel == "foam",
                miss=miss,
                speed=self.club_mps / 0.44704,
                path=self.path_deg,
                face=self.face_deg,
                attack=self.attack_deg,
                loft=self.loft_deg,
                side=self.lateral_mm,
                height=self.height_mm,
                tee=self.tee_m,
                grams=self.grams,
                shot=[
                    1.0 if miss else self.speed_mps / 0.44704,
                    self.elevation_deg,
                    self.azimuth_deg,
                    self.spin_rpm,
                    self.axis_deg,
                ],
            )
        )


def _delivery(seed, panel):
    if panel not in PANELS or seed < 0:
        raise ValueError("Expected a nonnegative seed and a supported Strike panel")
    rng = np.random.default_rng([seed, PANELS.index(panel), 0x5354524B])
    # Re-key the existing matrix sampler outside the frozen development/test ranges.
    key = int(rng.integers(500_000_000, 2_000_000_000))
    club = str(rng.choice(["Driver", "Driver", "4i", "6i", "7i", "9i", "PW"]))
    kind = str(rng.choice(["full", "full", "75%", "draw", "fade", "heel", "toe"]))
    if panel == "stress":
        cases = [
            ("Driver", "long-drive"),
            ("Driver", "low-face"),
            ("Driver", "high-face"),
            ("4i", "stinger"),
            ("6i", "pull"),
            ("7i", "push"),
            ("9i", "hook"),
            ("PW", "chip"),
            ("PW", "flop"),
            ("PW", "slice"),
        ]
        club, kind = cases[int(rng.integers(len(cases)))]
    if panel == "whiff":
        kind = "whiff"
    grams = int(rng.choice([4, 7, 9, 13])) if panel == "foam" else None
    return sample(club, kind, key, panel == "foam", foam_grams=grams), rng


def make_shot(seed: int, panel: str) -> Shot:
    """Sample a club delivery and its launch. Whiffs keep the ball at rest."""
    spec, rng = _delivery(seed, panel)
    mph, elevation, azimuth, rpm, axis = [0.0] * 5 if spec["miss"] else spec["shot"]
    return Shot(
        seed,
        panel,
        mph * 0.44704,
        elevation,
        azimuth,
        rpm,
        axis,
        spec["speed"] * 0.44704,
        spec["path"],
        spec["face"],
        spec["side"],
        spec["height"],
        "driver" if spec["club"] == "Driver" else "iron",
        spec["club"],
        spec["kind"],
        spec["tee"],
        spec["grams"],
        bool(rng.random() < 0.65),
        bool(rng.integers(2)),
        (LEAD + rng.random()) / FPS,
        rng.uniform(0.0024, 0.0039),
        spec["attack"],
        spec["loft"],
        spec["seed"],
    )


class _Camera:
    def __init__(self, swing, tilt, rng):
        s, c = sin(radians(tilt)), cos(radians(tilt))
        self.matrix = np.array([[1.0, 0.0, 0.0], [0.0, s, -c], [0.0, -c, -s]])
        self.f = rng.uniform(710, 790)
        self.eye = (
            swing.origin
            + [rng.uniform(0.33, 0.47), 0, 0]
            - self.matrix[2] * rng.uniform(1.78, 2.0)
        )

    def project(self, xyz):
        p = (xyz - self.eye) @ self.matrix.T
        return p[..., :2] * (self.f / np.maximum(p[..., 2:], 0.15)) + (CX, CY)


def _mat(cv2, rng, shot, camera, swing):
    low, high = (30, 70) if shot.dim else (68, 111)
    noise = rng.normal(0, 9, (HEIGHT, WIDTH)).astype(np.float32)
    mat = np.linspace(low, high, WIDTH, dtype=np.float32) + noise
    if rng.integers(2):
        mat += 9 * (np.arange(WIDTH) // 79 % 2)
    else:
        mat += 6 * np.sin(np.arange(HEIGHT)[:, None] * 0.09)
    mat = np.clip(mat, 0, 255).astype(np.uint8)
    cv2.line(mat, (0, 437), (959, 437), 138, 2)
    cv2.line(mat, (172, 0), (172, 539), 29, 3)
    base = tuple(np.rint(camera.project(np.zeros(3))).astype(int))
    cv2.ellipse(mat, base, (11, 5), 0, 0, 360, 28, -1, cv2.LINE_AA)
    if shot.tee_m > 0.01:
        top = tuple(np.rint(camera.project(swing.origin)).astype(int))
        cv2.line(mat, base, top, 120, 2, cv2.LINE_AA)
    return mat


# Asymmetric marker locations on the sphere, expressed in the ball's own frame.
_i = np.arange(14)
_z = 1 - 2 * (_i + 0.5) / len(_i)
_phi = 2.4 * _i + 0.19 * np.cos(1.7 * _i)
_MARKS = np.array(
    [np.sqrt(1 - _z**2) * np.cos(_phi), np.sqrt(1 - _z**2) * np.sin(_phi), _z]
)


def _ball(swing, camera, shot, t, offsets):
    """Ray/sphere intersections at each row's exposure time, including spin."""

    def center(time):
        j = np.clip(time * FPS * 4, 0, len(swing.samples) - 1.00001)
        i = j.astype(int)
        return (
            swing.samples[i]
            + (swing.samples[i + 1] - swing.samples[i]) * (j - i)[..., None]
        )

    u, v = camera.project(center(np.asarray(t)))
    pad = 25 + int(shot.speed_mps * 1000 * (abs(offsets[0]) + shot.readout * 0.3))
    if u < -pad or u > WIDTH + pad or v < -pad or v > HEIGHT + pad:
        return None
    # Locate the center in the rolling scan before allocating a small raster.
    u, v = camera.project(center(np.asarray(t + (v - CY) / HEIGHT * shot.readout)))
    pad = 24 + int(shot.speed_mps * 750 * abs(offsets[0]))
    x0, x1 = max(0, int(u) - pad), min(WIDTH, int(u) + pad + 1)
    y0, y1 = max(0, int(v) - pad), min(HEIGHT, int(v) + pad + 1)
    if x1 <= x0 or y1 <= y0:
        return None
    yy, xx = np.mgrid[y0:y1, x0:x1]
    time = t + offsets[:, None, None] + (yy[None, :, :1] - CY) * shot.readout / HEIGHT
    p = (center(time) - camera.eye) @ camera.matrix.T
    rays = np.stack(
        ((xx - CX) / camera.f, (yy - CY) / camera.f, np.ones_like(xx)), axis=-1
    )
    rays /= np.linalg.norm(rays, axis=-1, keepdims=True)
    delta = (rays * np.sum(rays * p, axis=-1, keepdims=True) - p) / swing.radius
    rr = np.sum(delta * delta, axis=-1)
    scale = camera.f * swing.radius / np.maximum(p[..., 2], 0.1)
    alpha = np.clip(0.5 + (1 - np.sqrt(rr)) * scale, 0, 1)
    sample, row, col = np.nonzero(alpha)
    if not len(row):
        return None
    normal = (
        delta[sample, row, col]
        - rays[row, col] * np.sqrt(np.maximum(0, 1 - rr[sample, row, col]))[:, None]
    ) @ camera.matrix
    # Inverse Rodrigues rotation puts each visible normal in the printed texture.
    angle = swing.omega * np.maximum(time[sample, row, 0], 0)[:, None]
    axis = swing.axis
    local = (
        np.cos(angle) * normal
        - np.sin(angle) * np.cross(axis, normal)
        + (1 - np.cos(angle)) * (normal @ axis)[:, None] * axis
    ) @ swing.texture
    shade = (174 if shot.dim else 219) + normal @ [-12.0, 4.0, 25.0]
    shade += 6 * np.prod(np.cos(34 * local), axis=1)
    if shot.marked:
        ink = np.clip(((local @ _MARKS).max(axis=1) - 0.974) * 68, 0, 1)
        shade += (34 - shade) * ink
    light = np.zeros_like(alpha)
    light[sample, row, col] = alpha[sample, row, col] * shade
    return np.s_[y0:y1, x0:x1], alpha.mean(axis=0), light.mean(axis=0)


def _head(shot):
    # Local millimetres in the face normal, heel-to-toe and face-up frame.
    if shot.club == "driver":
        face = [(0, -48, -21), (0, 48, -21), (0, 50, 24), (0, -50, 24)]
        shell = [
            (-35, -57, 10),
            (-82, -44, 6),
            (-98, -19, 0),
            (-98, 20, 0),
            (-79, 47, 6),
            (-35, 58, 11),
        ]
    else:
        face = [(0, -42, -8), (0, 44, -8), (0, 43, 39), (0, -42, 27)]
        shell = [(-19, -40, 0), (-19, 42, 0), (-9, 42, 38), (-9, -41, 26)]
    return np.asarray(face + shell, dtype=float) / 1000


def _club(cv2, image, swing, camera, shot, mesh, t, offsets):
    def project(time):
        center, rot = swing.head(time)
        basis = rot @ swing.basis
        face = center - basis @ swing.local_center
        head = face + mesh @ basis.T
        hosel = face - 0.011 * basis[:, 0] - 0.043 * basis[:, 1]
        end = hosel + rot @ swing.shaft * 0.76
        return camera.project(np.vstack([head, hosel, end]))

    # Over a few milliseconds a vertex follows a locally linear track.
    # Intersect it with the scanline clock to skew both head and shaft.
    p = project(t)
    velocity = (project(t + 0.0005) - project(t - 0.0005)) / 0.001
    rate = shot.readout / HEIGHT
    times = ((p[:, 1] - CY) * rate + offsets[:, None]) / np.maximum(
        0.3, 1 - velocity[:, 1] * rate
    )
    points = p + times[:, :, None] * velocity
    x0, y0 = np.maximum(0, np.floor(points.min(axis=(0, 1))).astype(int) - 7)
    x1, y1 = np.minimum(
        [WIDTH, HEIGHT], np.ceil(points.max(axis=(0, 1))).astype(int) + 8
    )
    if x0 >= x1 or y0 >= y1:
        return
    region = image[y0:y1, x0:x1]
    accum = np.zeros(region.shape, dtype=np.float32)
    wood = shot.club == "driver"
    for q in np.rint(16 * (points - (x0, y0))).astype(np.int32):
        layer = region.copy()
        heel, tip = tuple(q[-2]), tuple(q[-1])
        cv2.line(layer, heel, tip, 34, 5, cv2.LINE_AA, 4)
        cv2.line(layer, heel, tip, 101 if wood else 163, 2, cv2.LINE_AA, 4)
        hull = cv2.convexHull(q[:-2])
        cv2.fillConvexPoly(layer, hull, 35 if wood else 104, cv2.LINE_AA, 4)
        cv2.polylines(layer, [hull], True, 84 if wood else 161, 1, cv2.LINE_AA, 4)
        cv2.fillConvexPoly(layer, q[:4], 90 if wood else 145, cv2.LINE_AA, 4)
        for j in (1, 2, 3):
            a, b = (q[:2] * (4 - j) + q[3:1:-1] * j) // 4
            cv2.line(layer, tuple(a), tuple(b), 58 if wood else 106, 1, cv2.LINE_AA, 4)
        cv2.line(
            layer, tuple(q[0]), tuple(q[1]), 172 if shot.dim else 207, 2, cv2.LINE_AA, 4
        )
        cv2.accumulate(layer, accum)
    region[:] = cv2.convertScaleAbs(accum, alpha=1 / len(offsets))


def render(
    shot: Shot, tilt: float = 58.0, shutter: float = 1 / 6000
) -> tuple[float, float, float, Iterable[np.ndarray]]:
    """Return horizontal FOV in degrees, noisy tap x/y and a stream of luma.

    Frame i has center-row timestamp i/240 s. Tilt is below horizontal and
    shutter is exposure duration in seconds.
    """
    import cv2

    if not (35 <= tilt <= 90 and 0 < shutter <= 1 / FPS):
        raise ValueError("Invalid camera angle or exposure")
    swing = shot.swing()
    rng = np.random.default_rng([shot.seed, PANELS.index(shot.panel), 0x4D4154])
    camera = _Camera(swing, tilt, rng)
    tap = camera.project(swing.origin) + rng.uniform(-4, 4, 2)
    mat = _mat(cv2, rng, shot, camera, swing)
    mesh = _head(shot)
    # Midpoint exposure samples, with more steps when the ball smears.
    count = min(13, max(3, int(shutter * max(shot.speed_mps, shot.club_mps) * 480)))
    offsets = ((np.arange(count) + 0.5) / count - 0.5) * shutter
    still = _ball(swing, camera, shot, -0.01, np.zeros(1))
    noise = rng.normal(0, 4 if shot.dim else 1.7, (HEIGHT + 160, WIDTH + 160)).astype(
        np.int8
    )

    def frames():
        for i in range(FRAMES):
            t = i / FPS - shot.impact_seconds
            frame = mat.copy()
            if -1.32 < t * shot.club_mps < 2.3:
                _club(cv2, frame, swing, camera, shot, mesh, t, offsets)
            ball = still
            if shot.panel != "whiff" and t > -0.5 * (shot.readout + shutter):
                ball = _ball(swing, camera, shot, t, offsets)
            if ball is not None:
                region, opacity, light = ball
                frame[region] = frame[region] * (1 - opacity) + light
            y, x = rng.integers(0, 160, 2)
            cv2.GaussianBlur(frame, (3, 3), 0.84 if shot.dim else 0.6, dst=frame)
            yield cv2.add(frame, noise[y : y + HEIGHT, x : x + WIDTH], dtype=cv2.CV_8U)

    return (
        degrees(2 * atan(WIDTH / (2 * camera.f))),
        float(tap[0]),
        float(tap[1]),
        frames(),
    )
