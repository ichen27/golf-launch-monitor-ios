"""Measured head inertia and local CT curvature for the shared impulse projection.

See docs/CLUBHEADS.md for the specimens, coordinates and unsurveyed assumptions.
"""

from dataclasses import dataclass

import numpy as np
from scipy.optimize import least_squares

from flight import RADIUS
from vision.hybrid import impact, local


@dataclass(frozen=True)
class Head:
    club: str
    mass_g: float
    depth_mm: float
    yaw_g_cm2: float
    pitch_g_cm2: float | None
    # Center, lower and upper trials, each (bulge, roll) in mm.
    radii: tuple[tuple[float, float], ...] = ()
    face_height_mm: float | None = None
    sweet_height_mm: float | None = None


PROFILES = {
    "tsi3": Head(
        "Driver",
        202.5,
        40.4,
        4895,
        3089,
        ((295, 250), (270, 225), (320, 275)),
        56.6,
        35.2,
    ),
    # The scan shows a Carbonwood. The Plus mass properties are separate.
    "stealth_plus": Head(
        "Driver",
        202.4,
        38.0,
        4364,
        None,
        ((282, 380), (270, 360), (285, 405)),
        56.4,
        34.1,
    ),
    "pro241": Head("7Iron", 265.5, 0.8, 2122, None),
}
VARIANTS = (
    "inertia",
    "flat",
    "profile",
    "pitch_low",
    "pitch_high",
    "registered",
    "radii_low",
    "radii_high",
    "restrained",
    "speed",
    "speed_flat",
)
_SPEED = ("speed", "speed_flat")
_RESTRAINED = ("restrained", *_SPEED)


def _lever(head, variant, offsets):
    """Return CG-to-strike lever in local normal, toe and up coordinates (m)."""
    # Approximate the front surface by a paraboloid in the center face frame.
    # The delivery already reports the local face angles. Rotate the lever only.
    p = offsets / 1000
    slope = np.zeros_like(p)
    if head.radii and variant not in ("inertia", "flat", "speed_flat"):
        i = {"radii_low": 1, "radii_high": 2}.get(variant, 0)
        slope = offsets / np.asarray(head.radii[i])
    depth = head.depth_mm / 1000 - 0.5 * impact._dot(p, slope)
    if variant == "registered" and head.face_height_mm is not None:
        # Sensitivity only: face bounding-box midpoint as strike origin.
        p[:, 1] -= (head.sweet_height_mm - head.face_height_mm / 2) / 1000
    cosine = 1 / np.sqrt(1 + impact._dot(slope, slope))
    side = slope * cosine[:, None]
    projection = impact._dot(side, p)
    # Minimal rotation from center normal to local normal, transposed.
    tangent = p - side * (depth + projection / (1 + cosine))[:, None]
    return np.column_stack((depth * cosine + projection, tangent))


def _mobility(head, variant, offsets, fractions=(1.0, 1.0)):
    """Inverse contact mass matrix, allowing yaw and pitch about the CG."""
    if variant not in VARIANTS:
        raise ValueError("Unknown head experiment")
    d, s, h = _lever(head, variant, offsets).T
    yaw = head.yaw_g_cm2 * 1e-7
    # Use the control's ratio of squared radii of gyration when unmeasured.
    pitch = head.pitch_g_cm2 * 1e-7 if head.pitch_g_cm2 else yaw * (38 / 50) ** 2
    pitch *= {"pitch_low": 0.75, "pitch_high": 1.25}.get(variant, 1)
    z = np.zeros_like(d)
    arms = np.stack(
        (np.c_[s, -d, z] / np.sqrt(yaw), np.c_[h, z, -d] / np.sqrt(pitch)), axis=1
    )
    if variant in _RESTRAINED:
        factors = np.asarray(fractions, float)
        if factors.shape != (2,) or not np.all((factors >= 0) & (factors <= 1)):
            raise ValueError("Expected two angular mobility fractions in [0,1]")
        arms *= np.sqrt(factors)[None, :, None]
    return np.eye(3) * (1000 / head.mass_g) + arms.transpose(0, 2, 1) @ arms


def _basis(x, clubs, head, variant, fractions=(1.0, 1.0)):
    """Replace the generic prior, retaining the solver's face basis and bounds."""
    u, _, n, right, up, _ = impact._basis(x, clubs)
    axes = np.stack((n, right, up), axis=1)
    mobility = _mobility(head, variant, x[:, 5:], fractions)
    mass = 1 / mobility[:, 0, 0]
    if variant == "inertia":
        # Isolate the measured normal mass. Retain legacy tangential response.
        mobility = np.eye(3) / mass[:, None, None]
    # For normalized impulse j = J / (ball mass * incoming speed), solve
    # nose-on restitution with a partial sticking impulse in the tangent plane.
    b = np.einsum("nij,nj->ni", axes, u)
    b[:, 0] *= 1.8
    lhs = impact._BALL * mobility + np.diag([1.0, 3.5, 3.5])
    lhs[:, 1:, 1:] /= 0.78
    j = np.linalg.solve(lhs, b[..., None])[..., 0]
    size = np.linalg.norm(j[:, 1:], axis=1)
    j[:, 1:] *= np.minimum(1, 0.23 * np.maximum(j[:, 0], 0) / np.maximum(size, 1e-12))[
        :, None
    ]
    velocity = np.einsum("nij,ni->nj", axes, j)
    return (u, mass, n, right, up, velocity), mobility


def _budget(x, basis, mobility, y):
    """Keep the projected impulse direction, bound recoil with rotating head.

    Reconstruct the effective normal from angular impulse. Scale linear and
    angular impulse together along the feasible ray. No read on an empty ray.
    """
    u, _, n, right, up, _ = basis
    axes = np.stack((n, right, up), axis=1)
    direction = impact._unit(y[:, 2], y[:, 1])
    mag = y[:, 0] / x[:, 0]
    _, _, _, lat, vert = impact._frame(direction)
    tilt = np.deg2rad(y[:, 4, None])
    spin_speed = y[:, 3] * RADIUS / (impact._RPM * x[:, 0] * impact._MPH)
    spin = (-np.cos(tilt) * lat + np.sin(tilt) * vert) * spin_speed[:, None]
    offset = np.cross(spin, direction) / (2.5 * np.maximum(mag[:, None], 1e-12))
    normal = (
        offset
        + direction * np.sqrt(np.maximum(0, 1 - impact._dot(offset, offset)))[:, None]
    )
    v = direction * mag[:, None]
    j = np.einsum("nij,nj->ni", axes, v)
    recoil = impact._BALL * np.einsum("nij,nj->ni", mobility, j)
    change = v + np.einsum("nij,ni->nj", axes, recoil)
    # 0 <= e <= 1, and translational + rotational energy cannot increase.
    closing = impact._dot(u, normal)
    response = impact._dot(change, normal)
    cost = impact._dot(change, v) + 0.4 * spin_speed**2
    low = closing / np.maximum(response, 1e-12)
    high = np.minimum(2 * low, 2 * impact._dot(u, v) / np.maximum(cost, 1e-12))
    scale = np.clip(1.0, low, high)
    out = y.copy()
    out[:, [0, 3]] *= scale[:, None]
    out[
        (response <= 0)
        | (closing <= 0)
        | (low > high + 1e-10)
        | ~np.isfinite(out).all(1)
    ] = np.nan
    return out


def _rows(inputs, head):
    take, x, clubs = impact._read(inputs)
    idx = np.asarray([inputs[i]["club"] == head.club for i in take], bool)
    return take, x, clubs, idx


def _restraint(x, clubs, head, variant, y):
    """Estimate a reduced rotational response, not a shaft material property."""

    def residual(fractions):
        basis, _ = _basis(x, clubs, head, variant, fractions)
        # Local spin is in R * omega / (2.5 * club speed) units.
        spin = impact._encode(x, basis, y)[:, 3:]
        return np.r_[spin.ravel() / 0.008, (fractions - 1) / 0.5]

    result = least_squares(residual, [0.5, 0.5], bounds=(0, 1), loss="soft_l1")
    if not result.success:
        raise RuntimeError("Angular response did not converge")
    return result.x.tolist()


def fit(key, variant, inputs, y):
    """Refit the same residual learner on a training fold with one head changed."""
    head = PROFILES[key]
    take, x, clubs, idx = _rows(inputs, head)
    y = np.asarray(y, float)
    if not len(take) or y.shape != (len(inputs), 5) or not np.isfinite(y[take]).all():
        raise ValueError("Expected supported deliveries with complete launch labels")
    y = y[take]
    gear = impact._gear_prior(x, clubs)
    delta = impact._encode(x, impact._basis(x, clubs), y) - gear
    # Both fits use the same complete training fold. Fit before editing delta.
    control = local.fit("contact_gear", x, clubs, delta) if variant in _SPEED else None
    chosen = [clubs[i] for i in np.flatnonzero(idx)]
    fractions = [1.0, 1.0]
    if variant in _RESTRAINED and idx.any():
        fractions = _restraint(x[idx], chosen, head, variant, y[idx])
    basis, _ = _basis(x[idx], chosen, head, variant, fractions)
    delta[idx] = impact._encode(x[idx], basis, y[idx])
    if variant == "inertia":
        delta[idx] -= gear[idx]
    return dict(
        key=key,
        variant=variant,
        control=control,
        fractions=fractions,
        residual=local.fit("contact_gear", x, clubs, delta),
    )


def predict(state, inputs):
    """Predict only the requested club. Unrelated labels stay explicit no-reads."""
    head = PROFILES[state["key"]]
    variant = state["variant"]
    if variant not in VARIANTS or state["residual"].get("name") != "contact_gear":
        raise ValueError("Expected a known profile and contact_gear residual")
    out = np.full((len(inputs), 5), np.nan)
    take, x, clubs, idx = _rows(inputs, head)
    if not idx.any():
        return out
    selected = [clubs[i] for i in np.flatnonzero(idx)]
    x = x[idx]
    basis, mobility = _basis(x, selected, head, variant, state["fractions"])
    delta = local.predict(state["residual"], x, selected)
    if variant == "inertia":
        delta += impact._gear_prior(x, selected)
    raw = impact._contact(x, basis, delta)
    constrained = _budget(x, basis, mobility, raw)
    if variant in _SPEED:
        # Propose the original directions and spin, then enforce a single
        # physically admissible impulse again. Its final speed can change.
        targets = impact.predict(state["control"], [inputs[i] for i in take[idx]])
        targets[:, 0] = constrained[:, 0]
        delta = impact._encode(x, basis, targets)
        constrained = _budget(x, basis, mobility, impact._contact(x, basis, delta))
    out[take[idx]] = constrained
    return out


def swap(key, control_state, inputs):
    """Change just the head prior and recoil with the existing fitted residual."""
    return predict(
        dict(key=key, variant="profile", fractions=[1.0, 1.0], residual=control_state),
        inputs,
    )


def prior(key, inputs):
    """Unfitted mechanical estimate for one head. No private weights needed."""
    head = PROFILES[key]
    out = np.full((len(inputs), 5), np.nan)
    take, x, clubs, idx = _rows(inputs, head)
    if idx.any():
        selected = [clubs[i] for i in np.flatnonzero(idx)]
        basis, mobility = _basis(x[idx], selected, head, "profile")
        launch = impact._contact(x[idx], basis, np.zeros((idx.sum(), 5)))
        out[take[idx]] = _budget(x[idx], basis, mobility, launch)
    return out
