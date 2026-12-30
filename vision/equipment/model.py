"""Learn a speed-dependent rebound and a tangential response inside contact_gear."""

import numpy as np
from scipy.optimize import least_squares

from flight import RADIUS
from vision.hybrid import impact, local

from .reference import HEADS, PRO_V1, Ball, effective_mass

VARIANTS = (
    "specimen",
    "generic_response",
    "reference_response",
    "reference_rebound",
    "reference_grip",
    "pooled_response",
    "pooled_rebound",
    "pooled_grip",
)
_GENERIC = Ball("generic", impact._BALL, RADIUS)


def _prepare(variant, inputs):
    if variant not in VARIANTS:
        raise ValueError("Unknown equipment study variant")
    take, x, clubs = impact._read(inputs)
    reference = variant != "generic_response"
    ball = PRO_V1 if reference else _GENERIC
    heads = [HEADS.get(inputs[i]["club"]) if reference else None for i in take]
    # The frozen projection uses mass only as ball / head. Preserve that ratio
    # exactly, without modifying pinned source or changing the reference solver.
    m = effective_mass(x, clubs, heads)
    head = m * (impact._BALL / ball.kg)
    u, _, n, right, up, _ = impact._basis(x, clubs)
    groups = [
        (f"{h.name}/{h.structure}", f"{h.name}/{h.surface}") if h else (c[2], c[2])
        for c, h in zip(clubs, heads, strict=True)
    ]
    return take, x, clubs, ball, (u, head, n, right, up), groups


def _terms(x, frame):
    u, head, n, _, _ = frame
    approach = impact._dot(u, n)
    ratio = impact._BALL / head
    speed = x[:, 0] * impact._MPH * approach
    closing = approach / (1 + ratio)
    stick = (u - approach[:, None] * n) / (3.5 + ratio[:, None])
    return speed, closing, stick


def _design(groups, speed, channel, levels, pooled):
    labels = np.array([g[channel] for g in groups])
    group = (labels[:, None] == np.asarray(levels)).astype(float)
    z = (speed - 35) / 15
    if pooled:
        # A separate line per construction group, shrunk toward the same
        # dry contact prior. An unseen group receives exactly zero correction.
        return np.column_stack((group, group * z[:, None]))
    return np.column_stack((np.ones(len(speed)), z, group))


def _fit_curve(groups, speed, channel, magnitude, target, pooled):
    # Fit in impulse space. Grazing / near-normal strikes have little leverage
    # on the normal / spin fits respectively. No division by tiny approach or slip.
    levels = sorted({g[channel] for g in groups})
    a = _design(groups, speed, channel, levels, pooled)
    prior, scale = (0.80, 0.04) if channel == 0 else (0.78, 0.015)
    if pooled:
        # Pseudo-observations regularize each group toward e=.80, grip=.78.
        penalty = np.full(a.shape[1], 0.02 if channel == 0 else 0.06)
    else:
        penalty = np.array([0.10, 0.06] + [0.04] * len(levels)) * (
            1 if channel == 0 else 3
        )

    def residual(beta):
        return np.r_[(magnitude * (prior + a @ beta) - target) / scale, beta / penalty]

    upper = np.full(a.shape[1], np.inf)
    lower = -upper
    initial = np.zeros_like(upper)
    if channel == 0:
        slopes = slice(len(levels), None) if pooled else 1
        upper[slopes] = 0.0
        if pooled:
            # USGA/R&A R22-04, table 3 motivates the scale of this
            # sensitivity bound. Extending it beyond drivers is an assumption.
            lower[slopes] = -0.05
        initial[slopes] = -0.01
    result = least_squares(residual, initial, bounds=(lower, upper), loss="soft_l1")
    if not result.success:
        raise RuntimeError("Equipment fit did not converge")
    return dict(levels=levels, coef=result.x.tolist(), pooled=pooled)


def _fit_response(x, frame, groups, y, variant):
    family, channel = variant.split("_")
    pooled = family == "pooled"
    speed, closing, stick = _terms(x, frame)
    n = frame[2]
    direction = impact._unit(y[:, 2], y[:, 1])
    observed = impact._dot(direction, n) * y[:, 0] / x[:, 0]
    _, _, _, lat, up = impact._frame(direction)
    angle = np.deg2rad(y[:, 4, None])
    rotation = -np.cos(angle) * lat + np.sin(angle) * up
    # y has already been converted to the solver's equivalent spin units.
    spin = y[:, 3] * RADIUS / (impact._RPM * 2.5 * x[:, 0] * impact._MPH)
    w = np.cross(stick, n)
    size = np.linalg.norm(w, axis=1)
    along = impact._dot(w, rotation) * spin / np.maximum(size, 1e-12)
    return [
        None
        if channel == "grip"
        else _fit_curve(groups, speed, 0, closing, observed - closing, pooled),
        None
        if channel == "rebound"
        else _fit_curve(groups, speed, 1, size, along, pooled),
    ]


def _basis(x, frame, groups, curves):
    speed, closing, stick = _terms(x, frame)
    e, grip = 0.80, 0.78
    if curves:
        de, dg = [
            0.0
            if c is None
            else _design(groups, speed, i, c["levels"], c["pooled"]) @ c["coef"]
            for i, c in enumerate(curves)
        ]
        e = np.clip(e + de, 0, 1)
        grip = np.clip(grip + dg, 0, 2)
    gain = closing * (1 + e)
    limit = (
        0.23 * np.maximum(gain, 0) / np.maximum(1e-12, np.linalg.norm(stick, axis=1))
    )
    prior = gain[:, None] * frame[2] + np.minimum(grip, limit)[:, None] * stick
    return (*frame, prior)


def fit(variant, inputs, y):
    """Fit on complete launch labels from training dates only."""
    take, x, clubs, ball, frame, groups = _prepare(variant, inputs)
    y = np.asarray(y, float)
    if not len(x) or y.shape != (len(inputs), 5) or not np.isfinite(y[take]).all():
        raise ValueError("Expected supported deliveries and complete impact targets")
    y = y[take]
    # Preserve R * omega in the angular impulse coordinate of the locked solver.
    y[:, 3] *= ball.radius_m / RADIUS
    curves = (
        [] if variant == "specimen" else _fit_response(x, frame, groups, y, variant)
    )
    basis = _basis(x, frame, groups, curves)
    delta = impact._encode(x, basis, y) - impact._gear_prior(x, clubs)
    return dict(
        variant=variant, curves=curves, local=local.fit("contact_gear", x, clubs, delta)
    )


def predict(state, inputs):
    """Return mph, launch, direction, rpm and spin axis. Keep all no-reads."""
    out = np.full((len(inputs), 5), np.nan)
    take, x, clubs, ball, frame, groups = _prepare(state["variant"], inputs)
    if len(x):
        basis = _basis(x, frame, groups, state["curves"])
        delta = local.predict(state["local"], x, clubs) + impact._gear_prior(x, clubs)
        pred = impact._contact(x, basis, delta)
        pred[:, 3] *= RADIUS / ball.radius_m
        out[take] = pred
    return out
