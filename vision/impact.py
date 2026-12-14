"""Independent club delivery and approximate oblique impact for optical experiments."""

import numpy as np

from flight import INITIAL, RADIUS, step
from vision.scene import FPS, rotation, unit

MPH = 0.44704
MASS = 0.04593


def direction(yaw, pitch):
    y, p = np.deg2rad([yaw, pitch])
    return np.array([np.cos(y) * np.cos(p), np.sin(y) * np.cos(p), np.sin(p)])


def collide(velocity, normal, mass, restitution, friction):
    """Rigid club with effective mass, stationary uniform sphere, Coulomb cap."""
    closing = velocity @ normal
    if closing <= 0 or min(mass, friction) <= 0 or not 0 <= restitution <= 1:
        raise ValueError(
            "Expected an approaching face with physical contact parameters"
        )
    inv = 1 / MASS + 1 / mass
    normal_impulse = (1 + restitution) * closing / inv
    tangent = (velocity - closing * normal) / (inv + 2.5 / MASS)
    tangent *= min(1, friction * normal_impulse / max(np.linalg.norm(tangent), 1e-9))
    impulse = normal_impulse * normal + tangent
    omega = np.cross(-normal, tangent) * (2.5 / (RADIUS * MASS))
    return impulse / MASS, omega, velocity - impulse / mass


class Delivery:
    """Generate only from club inputs. Position the geometric head proxy on an arc."""

    def __init__(self, seed):
        rng = np.random.default_rng(seed)
        self.club = k = int(rng.integers(3))
        speed = rng.uniform(*[(70, 117), (50, 100), (35, 83)][k])
        path = rng.uniform(-9, 9)
        attack = rng.uniform(*[(-3, 7), (-8, 2), (-10, 0)][k])
        loft = rng.uniform(*[(11, 19), (19, 32), (33, 51)][k])
        face = path + rng.uniform(-6, 6)
        self.velocity = direction(path, attack) * speed * MPH
        normal = direction(face, loft)
        lateral = direction(face + 90, 0)
        self.basis = np.column_stack([normal, lateral, np.cross(normal, lateral)])
        self.mass = [0.203, 0.26, 0.295][k]
        self.restitution = rng.uniform(0.68, 0.83)
        self.friction = rng.uniform(0.09, 0.30)
        v, omega, self.after = collide(
            self.velocity, normal, self.mass, self.restitution, self.friction
        )
        self.axis = unit(omega)
        self.omega = np.linalg.norm(omega)
        right = unit(np.cross([0, 0, 1], v))
        up = np.cross(unit(v), right)
        self.spin = [
            self.omega * 30 / np.pi,
            np.rad2deg(np.arctan2(omega @ up, -omega @ right)),
        ]
        self.metrics = [speed, path, attack]
        self.origin = np.array([0, 0, RADIUS + (0.035 if k == 0 else 0.002)])
        self.contact = self.origin - RADIUS * normal
        self.local_center = np.array(
            [-0.049, 0, 0] if k == 0 else [-0.008, 0, 0.014 if k == 1 else 0.019]
        )
        self.center = self.contact + self.basis @ self.local_center
        shaft = direction(path - 90, [58.5, 62, 64][k] + rng.uniform(-3, 3))
        self.shaft = shaft
        self.hinge = unit(np.cross(self.velocity, shaft))
        self.arm = unit(np.cross(self.velocity, self.hinge)) * rng.uniform(1.30, 1.63)
        # Sphere texture starts at a new, random orientation every strike.
        from scipy.spatial.transform import Rotation

        self.texture = Rotation.random(random_state=rng).as_matrix()
        self.samples = [self.origin]
        p = np.zeros((3, 1))
        v = v[:, None]
        dt = 1 / (FPS * 4)
        for i in range(56):
            p, v = step(
                p,
                v,
                i * dt,
                dt,
                self.axis[:, None],
                np.array([self.omega * RADIUS]),
                INITIAL,
            )
            self.samples.append(self.origin + p[:, 0])
        self.samples = np.array(self.samples)

    def head(self, t):
        rate = np.linalg.norm(self.velocity) / np.linalg.norm(self.arm)
        r = rotation(self.hinge, rate * t)
        center = self.center + (r - np.eye(3)) @ self.arm
        if t > 0:
            center += (self.after - self.velocity) * t
        return center, r

    def pose(self, t):
        center, r = self.head(t)
        basis = r @ self.basis
        j = np.clip(t * FPS * 4, 0, len(self.samples) - 1.0001)
        i = int(j)
        pos = self.samples[i] + (j - i) * (self.samples[i + 1] - self.samples[i])
        elapsed = max(0, t)
        decay = getattr(self, "decay", 0)
        if decay:
            elapsed = -np.expm1(-decay * elapsed) / decay
        spin = rotation(self.axis, elapsed * self.omega) @ self.texture
        return pos, spin, center - basis @ self.local_center, basis, r @ self.shaft


def offset_strike(velocity, normal, head_mass, inertia, arm, restitution, friction):
    """Rigid free head at rest in rotation, body axes aligned with world, SI.

    arm points from the head COM to contact. inertia is the principal moment
    vector in the same frame. Resolve normal and sticking tangential impulse
    jointly. If sliding, enforce restitution with a Coulomb friction cap.
    """
    v, n, moments, r = (np.asarray(x, float) for x in (velocity, normal, inertia, arm))
    if (
        any(x.shape != (3,) or not np.isfinite(x).all() for x in (v, n, moments, r))
        or not np.isclose(n @ n, 1)
        or v @ n <= 0
        or np.any(moments <= 0)
        or not np.isfinite([head_mass, restitution, friction]).all()
        or head_mass <= 0
        or friction < 0
        or not 0 <= restitution <= 1
    ):
        raise ValueError("Invalid strike geometry or mass")
    x, y, z = r
    skew = np.array([[0, -z, y], [z, 0, -x], [-y, x, 0]])
    tangent = np.eye(3) - np.outer(n, n)
    # Inverse effective mass at the contact, including head rotation.
    k = (
        (1 / MASS + 1 / head_mass) * np.eye(3)
        + 2.5 / MASS * tangent
        - skew @ np.diag(1 / moments) @ skew
    )
    target = v + restitution * (v @ n) * n
    j = np.linalg.solve(k, target)
    if n @ j <= 0:
        raise ValueError("Separating contact")
    if np.linalg.norm(tangent @ j) > friction * (n @ j):
        direction = n + friction * unit(tangent @ j)
        if n @ k @ direction <= 0:
            raise ValueError("Invalid sliding impulse")
        j = direction * ((n @ target) / (n @ k @ direction))
    ball = j / MASS
    spin = np.cross(-n, j) * (2.5 / (RADIUS * MASS))
    head = v - j / head_mass
    rotation = -np.cross(r, j) / moments
    return ball, spin, head, rotation
