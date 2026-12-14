"""Shared club and ball contact equations and scenario parameters."""

import numpy as np

MATERIALS = ("Soft sponge", "EVA", "Polyurethane", "Compressed foam")
# Scenario assumptions. Rebound and compliance need physical validation by ball.
REBOUND = np.array([0.28, 0.42, 0.47, 0.56])
WEIGHT = np.array([4.0, 9.0, 9.0, 13.0])


def unit(v):
    return v / np.linalg.norm(v, axis=1, keepdims=True)


def direction(yaw, pitch):
    a, b = np.deg2rad([yaw, pitch])
    return np.column_stack([np.cos(a) * np.cos(b), np.sin(a) * np.cos(b), np.sin(b)])


def impact(velocity, normal, head_mass, mass, radius, cor, friction, grip):
    """Centered impact with a tangential impulse limited by slip and compliance."""
    vn = (velocity * normal).sum(1)
    inv = 1 / mass + 1 / head_mass
    jn = (1 + cor) * vn / inv
    jt = (velocity - normal * vn[:, None]) * (grip / (inv + 2.5 / mass))[:, None]
    jt *= np.minimum(1, friction * jn / np.maximum(1e-10, np.linalg.norm(jt, axis=1)))[
        :, None
    ]
    v = (jn[:, None] * normal + jt) / mass[:, None]
    w = np.cross(-normal, jt) * (2.5 / (radius * mass))[:, None]
    return v, w


def launch_values(v, w):
    right = unit(np.cross([0.0, 0.0, 1.0], v))
    up = np.cross(unit(v), right)
    return np.column_stack(
        [
            np.linalg.norm(v, axis=1) / 0.44704,
            np.rad2deg(np.arcsin(unit(v)[:, 2])),
            np.rad2deg(np.arctan2(v[:, 1], v[:, 0])),
            np.linalg.norm(w, axis=1) * 30 / np.pi,
            np.rad2deg(np.arctan2((w * up).sum(1), -(w * right).sum(1))),
        ]
    )
