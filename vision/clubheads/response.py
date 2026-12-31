"""A small joint normal and tangential response over the measured head model.

All parameters are effective properties of a head, ball and delivery convention.
See docs/CONTACT-RESPONSE.md for the experimental assumptions.
"""

import numpy as np
from scipy.optimize import least_squares

from flight import RADIUS
from vision.hybrid import impact, local

from . import model

# Fraction of the new speed, spin magnitude and spin direction, respectively.
# The direction is blended on the circle, never as raw degrees.
_MIX = {
    "combined": (0.15, 0.25, 0.75),
    "squared": (0.15, 0.25, 0.75),
    "load": (0.15, 0.25, 0.75),
    "axis": (0.0, 0.0, 1.0),
    "shrink": (0.0, 0.0, 0.40),
    "joint": (1.0, 1.0, 1.0),
    "normal": (1.0, 0.0, 0.0),
    "residual": (1.0, 0.0, 0.0),
    "residual_half": (0.5, 0.0, 0.0),
    "residual_load": (1.0, 0.0, 0.0),
}
VARIANTS = tuple(_MIX)
# Yaw/pitch mobilities, grip gains and coupling, restitution surface, grip slopes.
_CENTER = np.array([0.75, 0.75, 1.0, 1.0, 0, 0.8, 0, 0, 0, 0, 0, 0, 0, 0])
_SCALE = np.array(
    [
        0.4,
        0.4,
        0.22,
        0.22,
        0.06,
        0.06,
        0.04,
        0.035,
        0.035,
        0.025,
        0.025,
        0.025,
        0.2,
        0.2,
    ]
)
_LOW = np.array([0, 0, 0.4, 0.4, -0.18, 0.45, *([-0.18] * 6), -0.3, -0.3])
_HIGH = np.array([1, 1, 1.6, 1.6, 0.18, 0.95, *([0.18] * 6), 0.3, 0.3])


def _geometry(head, x, clubs):
    """Hold the observed local normal fixed, as in the original scan model."""
    u, _, n, right, up, _ = impact._basis(x, clubs)
    approach = impact._dot(u, n)
    slip = np.c_[impact._dot(u, right), impact._dot(u, up)]

    # The normal and tangential rows share the same head reaction. Precompute
    # two rank-one changes so every solver evaluation reuses the scan geometry.
    def mobility(f):
        return impact._BALL * model._mobility(head, "speed", x[:, 5:], f)

    k = mobility((0, 0))
    a, b = np.clip(x[:, 5:] / [20, 15], -2, 2).T
    load = np.clip((approach * x[:, 0] - 80) / 25, -1.5, 1.5)
    surface = np.c_[np.ones(len(x)), load, a * a, b * b, a * b, a, b]
    return (
        approach,
        slip,
        surface,
        k,
        mobility((1, 0)) - k,
        mobility((0, 1)) - k,
        np.stack((n, right, up), axis=1),
    )


def _mechanics(geometry, p):
    """Solve a normal rebound map and a symmetric tangent response together."""
    closing, slip, design, k0, yaw, pitch, axes = geometry
    k = k0 + p[0] * yaw + p[1] * pitch
    direct = 1 + k[:, 0, 0]
    cross = k[:, 0, 1:]
    inertia = 3.5 + k[:, [1, 2], [1, 2]]
    flex = np.clip(design @ p[5:12], 0, 1)
    grip = np.clip(p[2:4] + design[:, 1, None] * p[12:14], 0.35, 1.65)
    diagonal = grip / inertia
    coupling = p[4] / np.sqrt(inertia.prod(axis=1))

    def apply(v):
        return diagonal * v + coupling[:, None] * v[:, ::-1]

    # a*j_n + b^T*j_t = (1 + e_n)*u_n and j_t = L (u_t - b*j_n).
    rhs = (1 + flex) * closing
    gain = apply(cross)
    jn = (rhs - impact._dot(slip, gain)) / (direct - impact._dot(cross, gain))
    jt = apply(slip - jn[:, None] * cross)
    # Friction-limited branch. Preserve the normal equation along the new ray.
    length = np.linalg.norm(jt, axis=1)
    cap = length > 0.45 * np.maximum(jn, 0)
    ray = 0.45 * jt[cap] / np.maximum(length[cap, None], 1e-12)
    jn[cap] = rhs[cap] / np.maximum(direct[cap] + impact._dot(cross[cap], ray), 1e-12)
    jt[cap] = ray * jn[cap, None]
    velocity = np.einsum("nij,ni->nj", axes, np.c_[jn, jt])
    speed, _, _, lat, vert = impact._frame(velocity)
    rot = np.cross(velocity, axes[:, 0])
    # Spin in launch coordinates, scaled by R / (2.5 * club speed).
    return speed, np.c_[impact._dot(rot, vert), -impact._dot(rot, lat)]


def _spin(x, y):
    angle = np.deg2rad(y[:, 4])
    value = RADIUS * y[:, 3] / (2.5 * impact._RPM * impact._MPH * x[:, 0])
    return value[:, None] * np.c_[np.sin(angle), np.cos(angle)]


def _estimate(geometry, x, y, variant):
    target = _spin(x, y)
    target_size = np.linalg.norm(target, axis=1)
    target_direction = target / np.maximum(target_size[:, None], 1e-10)
    # Downweight ambiguous axes at low spin. The input speed here is club speed.
    confidence = np.minimum(target_size / 0.035, 1)
    active = 14 if variant in ("load", "residual_load") else 12

    def residual(values):
        p = _CENTER.copy()
        p[:active] = values
        ratio, spin = _mechanics(geometry, p)
        direction = spin / np.maximum(np.linalg.norm(spin, axis=1)[:, None], 1e-10)
        chord = (direction - target_direction) * confidence[:, None]
        return np.r_[
            (ratio - y[:, 0] / x[:, 0]) / 0.04,
            ((spin - target) / 0.009).ravel(),
            (chord / 0.2).ravel(),
            ((p - _CENTER) / _SCALE)[:active],
        ]

    result = least_squares(
        residual,
        _CENTER[:active],
        bounds=(_LOW[:active], _HIGH[:active]),
        x_scale=_SCALE[:active],
        loss="linear" if variant == "squared" else "soft_l1",
        max_nfev=150,
    )
    if not result.success or not np.isfinite(result.x).all():
        raise RuntimeError("Joint response did not converge")
    return np.r_[result.x, _CENTER[active:]].tolist()


def _calibrate(key, inputs, y, variant):
    head = model.PROFILES[key]
    take, x, clubs, mask = model._rows(inputs, head)
    if not mask.any():
        raise ValueError("Need supported training examples of this club")
    x = x[mask]
    labels = np.asarray(y, float)[take[mask]]
    if (labels[:, 0] <= 0).any() or (labels[:, 3] < 0).any():
        raise ValueError("Need positive speed and nonnegative spin")
    geometry = _geometry(head, x, [clubs[i] for i in np.flatnonzero(mask)])
    if (geometry[0] <= 0).any():
        raise ValueError("Training contact must be closing")
    return _estimate(geometry, x, labels, variant)


def _spin_prior(x, clubs):
    """Learn horizontal gear from strike data instead of a fixed yaw offset."""
    basis = impact._basis(x, clubs)
    prior = impact._contact(x, basis, np.zeros((len(x), 5)))
    prior[:, 3] = np.maximum(0, prior[:, 3] - 17.5 * x[:, 6])
    return impact._encode(x, basis, prior)


def _local(inputs, y):
    take, x, clubs = impact._read(inputs)
    obs = impact._encode(x, impact._basis(x, clubs), np.asarray(y, float)[take])
    return local.fit("contact_robust", x, clubs, obs - _spin_prior(x, clubs))


def fit(key, inputs, y, variant="combined"):
    """Fit one head using all supported complete rows for the common residual."""
    if variant not in VARIANTS:
        raise ValueError("Unknown contact response")
    base = model.fit(key, "speed", inputs, y)
    parameters = _calibrate(key, inputs, y, variant)
    state = dict(variant=variant, base=base, parameters=parameters)
    if variant.startswith("residual"):
        state["spin"] = _local(inputs, y)
    return state


def predict(state, inputs):
    """Return launch in the same units and no-read convention as model.predict."""
    variant = state["variant"]
    p = np.asarray(state["parameters"], float)
    if (
        variant not in VARIANTS
        or p.shape != _LOW.shape
        or not np.all((p >= _LOW) & (p <= _HIGH))
    ):
        raise ValueError("Invalid fitted response")
    base = state["base"]
    if base["variant"] != "speed":
        raise ValueError("Expected the restrained speed model")
    head = model.PROFILES[base["key"]]
    out = model.predict(base, inputs)
    take, x, clubs, mask = model._rows(inputs, head)
    mask &= np.isfinite(out[take]).all(axis=1)
    if not mask.any():
        return out
    x = x[mask]
    chosen = [clubs[i] for i in np.flatnonzero(mask)]
    ratio, spin = _mechanics(_geometry(head, x, chosen), p)
    target = out[take[mask]].copy()
    if variant.startswith("residual"):
        correction = local.predict(state["spin"], x, chosen) + _spin_prior(x, chosen)
        target[:, 3:] = impact._contact(x, impact._basis(x, chosen), correction)[:, 3:]
    mix_speed, mix_rate, mix_axis = _MIX[variant]
    target[:, 0] += mix_speed * (x[:, 0] * ratio - target[:, 0])
    rate = np.linalg.norm(spin, axis=1)
    rpm = rate * x[:, 0] * 2.5 * impact._RPM * impact._MPH / RADIUS
    target[:, 3] += mix_rate * (rpm - target[:, 3])
    tilt = np.rad2deg(np.arctan2(spin[:, 0], spin[:, 1]))
    delta = (tilt - target[:, 4] + 180) % 360 - 180
    target[:, 4] += mix_axis * np.minimum(1, rate / 0.01) * delta
    # Enforce exactly one impulse and the final model's shaft resistance.
    basis, mobility = model._basis(x, chosen, head, "speed", p[:2])
    raw = impact._contact(x, basis, impact._encode(x, basis, target))
    out[take[mask]] = model._budget(x, basis, mobility, raw)
    return out
