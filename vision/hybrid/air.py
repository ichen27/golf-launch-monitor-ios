"""Calibrate bounded drag and lift in the shared simulated flight.

Inputs are supplied normalized launch measurements, in flight.launch order.
Targets use flight.OUTPUTS (radial carry, signed side, peak, time, descent).
"""

from functools import lru_cache

import numpy as np
from scipy.optimize import least_squares

import flight

NAMES = ("physics", "global", "rbf_ridge", "rbf_robust", "rbf_balanced", "rbf_dynamic")

# Arc Lab order: drag base, spin, slow, lift slope and saturation, then
# drag saturation and low-spin lift. The last two vanish in the control.
_CONTROL = np.r_[flight.INITIAL, 0.0, 0.0]
_LOW = np.array([0.08, 0, 0, 0.4, 0.25, 0, 0])
_HIGH = np.array([0.38, 1.9, 0.4, 5, 12, 6, 5.75])
_UNITS = np.array([0.6, 0.4, 1.0, 0.06, 0.75])
_REGULARIZER = np.array([0.12, 0.5, 0.15, 1.5, 4, 2, 2])


def _forces(profile, scales=(1.0, 1.0)):
    """Extend the public Cd, Cl curves with Arc Lab's saturation and low-spin terms."""
    base, spin, slow, slope, limit, saturation, low = profile
    drag_scale, lift_scale = scales

    def coefficients(speed, ratio):
        drag = (
            base
            + spin * ratio / (1 + saturation * ratio)
            + slow / (1 + (speed / 28) ** 6)
        )
        lift = slope * ratio / (1 + limit * ratio) + low * ratio * np.exp(
            -ratio / 0.018
        )
        return drag * drag_scale, lift * lift_scale

    return coefficients


def _dynamic(profile, values):
    """A bounded airspeed interaction on top of the launch-conditioned profile."""
    base = _forces(profile)

    def coefficients(speed, ratio):
        drag, lift = base(speed, ratio)
        phase = np.clip((speed - 40) / 20, -1, 1)
        logs = np.clip(values[:2] + phase * values[2:], -0.06, 0.06)
        return drag * np.exp(logs[0]), lift * np.exp(logs[1])

    return coefficients


def _spin_ratio(x):
    return flight.RADIUS * np.pi / 30 * x[:, 3] / (x[:, 0] * 0.44704)


def _features(x):
    """Fixed radial basis network. No dependence on heading or axis sign."""
    z = np.log1p(_spin_ratio(x) / 0.05)
    knots, step = np.linspace(0.5, 2.75, 9, retstep=True)
    hidden = np.exp(-0.5 * ((z[:, None] - knots) / (0.8 * step)) ** 2)
    speed = np.clip((x[:, 0] * 0.44704 - 40) / 20, -1.25, 1.25)
    up = np.clip((np.sin(np.radians(x[:, 1])) - 0.25) * 3, -1, 1)
    # At zero spin the axis has no physical meaning, even for drag.
    tilt = np.where(x[:, 3] == 0, 1.0, np.cos(np.radians(x[:, 4])))
    back = np.clip((tilt - 0.9) * 3, -1, 1)
    side = np.clip((0.95 - tilt**2) * 3, -1, 1)
    terms = np.c_[
        np.ones(len(x)),
        speed,
        up,
        back,
        side,
        speed**2,
        up**2,
        speed * up,
        speed * side,
        up * side,
    ]
    return (terms[:, :, None] * hidden[:, None, :]).reshape(len(x), -1)


def _global(x, y):
    """Bounded trust-region fit, batching all coefficient sensitivities."""
    weights = np.where(_spin_ratio(x) < 0.07, 2.0, 1.0)[:, None] / _UNITS
    weights[~np.isfinite(y)] = 0.0
    target = np.where(np.isfinite(y), y, 0.0)

    def residual(p):
        d = flight.simulate(x, _forces(p), dt=0.04) - target
        return np.r_[(d * weights).ravel(), (p - _CONTROL) / _REGULARIZER]

    def jacobian(p):
        h = 1e-5
        profiles = np.vstack([p, p + h * np.eye(len(p))])
        diff = np.empty((len(p), len(x), 5))
        for start in range(0, len(x), 1024):
            batch = slice(start, start + 1024)
            k = len(x[batch])
            perturbed = np.repeat(profiles.T, k, axis=1)
            outputs = flight.simulate(
                np.tile(x[batch], (len(profiles), 1)), _forces(perturbed), dt=0.04
            )
            values = outputs.reshape(len(profiles), k, 5)
            diff[:, batch] = (values[1:] - values[0]) * weights[batch] / h
        return np.vstack([diff.reshape(len(p), -1).T, np.diag(1 / _REGULARIZER)])

    result = least_squares(
        residual,
        np.r_[flight.INITIAL, 1, 2],
        jac=jacobian,
        bounds=(_LOW, _HIGH),
        x_scale=_REGULARIZER,
        loss="soft_l1",
        f_scale=1,
        max_nfev=45,
        ftol=1e-5,
    )
    if not result.success or not np.isfinite(result.x).all():
        raise RuntimeError("Could not calibrate aerodynamic coefficients")
    return result.x


@lru_cache(maxsize=2)
def _profile(training):
    # Only reuse derivatives for byte-identical training data. No held-out
    # launch or reference enters this cache.
    rows = np.frombuffer(training, dtype=float).reshape(-1, 10)
    x, y = rows[:, :5], rows[:, 5:]
    p = _global(x, y)
    h = 1e-5
    pred = np.empty_like(y)
    jac = np.empty((*y.shape, 4))
    for start in range(0, len(x), 1024):
        batch = slice(start, start + 1024)
        k = len(x[batch])
        perturb = np.repeat(np.vstack([np.zeros(4), h * np.eye(4)]).T, k, axis=1)
        runs = flight.simulate(
            np.tile(x[batch], (5, 1)), _dynamic(p, perturb), dt=0.018
        )
        pred[batch] = runs[:k]
        diff = runs[k:].reshape(4, k, 5) - pred[batch]
        jac[batch] = diff.transpose(1, 2, 0) / h
    return p, pred, jac


def _adapt(name, x, y, pred, jac):
    # Propagate both coefficients through the integrator before fitting
    # the output layer. The training linearization is never used in inference.
    units = {
        "rbf_balanced": _UNITS,
        "rbf_dynamic": [0.45, 0.35, 1.2, 0.07, 1.2],
    }.get(name, [0.45, 0.35, 6, 0.35, 6])
    basis = _features(x)
    rhs = np.where(np.isfinite(y), (y - pred) / units, 0.0)
    if name != "rbf_dynamic":
        jac = jac[:, :, :2]
    local = np.where(
        np.isfinite(y)[:, :, None], jac / np.asarray(units)[None, :, None], 0.0
    )
    n = local.shape[2] * basis.shape[1]
    ridge = np.full(n, 5.0)
    if name == "rbf_dynamic":
        ridge[n // 2 :] *= 3
    weights = np.ones(len(x))
    for _ in range(1 if name == "rbf_ridge" else 3):
        # Accumulate across small blocks as more sessions arrive.
        gram = np.diag(ridge**2)
        linear = np.zeros(n)
        for start in range(0, len(x), 512):
            batch = slice(start, start + 512)
            design = np.einsum("ijk,il->ijkl", local[batch], basis[batch]).reshape(
                -1, n
            )
            transpose = design.T * np.repeat(weights[batch], 5)
            gram += transpose @ design
            linear += transpose @ rhs[batch].ravel()
        solution = np.linalg.solve(gram, linear).reshape(local.shape[2], -1).T
        error = np.einsum("ijk,ik->ij", local, basis @ solution) - rhs
        weights = (1 + np.sum(error**2, axis=1) / 1.5**2) ** -0.5
    return solution


def fit(name, inputs, y, dates):
    """Learn only from the current training fold. Dates are never features."""
    if name not in NAMES:
        raise ValueError("Unknown air model")
    if name == "physics":
        return {"name": name, "profile": _CONTROL.tolist()}
    x = np.asarray(inputs, float)
    y = np.asarray(y, float)
    if x.ndim != 2 or x.shape[1] != 5 or y.shape != x.shape:
        raise ValueError("Expected five launch inputs and five flight targets per shot")
    keep = flight.valid_launch(x) & np.isfinite(y[:, :2]).all(1)
    if not keep.any():
        raise ValueError("No usable launch and landing pairs")
    x, y = x[keep], y[keep]
    p, pred, jac = _profile(np.c_[x, y].tobytes())
    state = {"name": name, "profile": p.tolist()}
    if name != "global":
        state["weights"] = _adapt(name, x, y, pred, jac).tolist()
    return state


def predict(state, inputs, *, include_speed=False):
    """Integrate the learned force field. Keep unsupported launches as no-reads."""
    x = np.asarray(inputs, float)
    if x.ndim != 2 or x.shape[1] != 5:
        raise ValueError("Expected five launch inputs per shot")
    valid = flight.valid_launch(x)
    out = np.full((len(x), 5 + int(include_speed)), np.nan)
    if valid.any():
        p = np.asarray(state["profile"], float)
        if (
            state["name"] not in NAMES
            or p.shape != (7,)
            or not np.all((p >= _LOW) & (p <= _HIGH))
        ):
            raise ValueError("Invalid air model")
        forces = _forces(p)
        if state["name"].startswith("rbf_"):
            dynamic = state["name"] == "rbf_dynamic"
            values = _features(x[valid]) @ np.asarray(state["weights"], float)
            if (
                values.shape != (valid.sum(), 4 if dynamic else 2)
                or not np.isfinite(values).all()
            ):
                raise ValueError("Invalid air model weights")
            if dynamic:
                forces = _dynamic(p, values.T)
            else:
                forces = _forces(p, np.exp(np.clip(values.T, -0.04, 0.04)))
        # Radial reference distances do not identify landings behind the tee.
        simulated = flight.simulate(
            x[valid], forces, include_forward=True, include_speed=include_speed
        )
        simulated[simulated[:, 5] < 0] = np.nan
        out[valid] = np.delete(simulated, 5, axis=1)
    return out
