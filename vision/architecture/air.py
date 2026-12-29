"""Learn bounded drag and lift corrections inside the shared flight ODE."""

import numpy as np
from scipy.interpolate import BSpline
from scipy.optimize import minimize
from scipy.special import softmax

import flight
from vision.hybrid import air

from . import tilt_weight

DETERMINISTIC = ("tensor_spline", "spline_dynamic")
NAMES = (*DETERMINISTIC, "neural_ode", "gated_ode")


def _coordinates(x):
    # Heading invariance and left/right reflection symmetry in still air.
    u = np.clip((x[:, 0] * 0.44704 - 40) / 20, -1.5, 1.5)
    elevation = np.sin(np.deg2rad(x[:, 1]))
    a = (elevation - 0.25) * 3
    # Spin axis is undefined at zero. Fade its effect smoothly at tiny spin.
    weight = tilt_weight(x[:, 3])
    tilt = np.cos(np.deg2rad(x[:, 4]))
    t = 3 * (1 - tilt).clip(0, 1) * weight
    w = 2 * (1 - tilt**2) * weight
    s = np.log1p(air._spin_ratio(x) / 0.05).clip(0, 2.8)
    knots = np.r_[np.zeros(3), np.linspace(0, 2.8, 9), np.full(3, 2.8)]
    spline = BSpline.design_matrix(s, knots, 3).toarray()
    terms = np.c_[np.ones(len(x)), u, a, t, w, u**2, a**2, u * a, u * w, a * w]
    return spline, terms


def _tensor(a, b):
    return (a[:, :, None] * b[:, None, :]).reshape(len(a), -1)


def _basis(name, coordinates, theta):
    spline, terms = coordinates
    if name in DETERMINISTIC:
        return _tensor(spline, terms), None
    x = np.c_[spline, terms]
    if name == "neural_ode":
        h = np.tanh(x @ theta)
        return np.c_[spline, h], h
    gate = softmax(x @ theta, axis=1)
    return np.c_[spline, _tensor(gate, terms)], gate


def _output_layer(features, rhs, local):
    """Ridge fit to trajectory sensitivities with bounded working storage."""
    n = local.shape[2] * features.shape[1]
    ridge = np.full(n, 6.0)
    if local.shape[2] == 4:
        ridge[n // 2 :] *= 6
    gram = np.diag(ridge**2)
    linear = np.zeros(n)
    for start in range(0, len(features), 512):
        batch = slice(start, start + 512)
        design = np.einsum("ijk,il->ijkl", local[batch], features[batch]).reshape(-1, n)
        gram += design.T @ design
        linear += design.T @ rhs[batch].ravel()
    weights = np.linalg.solve(gram, linear)
    return weights.reshape(local.shape[2], -1).T, np.sum((weights * ridge) ** 2)


def _objective(theta, name, coordinates, rhs, local, prior):
    """Exact variable-projection gradient of the linearized training loss."""
    features, activations = _basis(name, coordinates, theta)
    weights, penalty = _output_layer(features, rhs, local)
    error = np.einsum("ijk,ik->ij", local, features @ weights) - rhs
    adjoint = np.einsum("ijk,ij->ik", local, error) @ weights.T
    spline, terms = coordinates
    dh = adjoint[:, spline.shape[1] :]
    if name == "neural_ode":
        grad = dh * (1 - activations**2)
    else:
        dg = np.einsum("ijk,ik->ij", dh.reshape(len(dh), -1, terms.shape[1]), terms)
        grad = activations * (dg - (dg * activations).sum(axis=1, keepdims=True))
    value = np.sum(error**2) + penalty + 0.1 * np.sum((theta - prior) ** 2)
    gradient = np.c_[spline, terms].T @ grad + 0.1 * (theta - prior)
    return 0.5 * value, gradient


def _network(name, coordinates, rhs, local, seed):
    spline, terms = coordinates
    n = spline.shape[1] + terms.shape[1]
    rng = np.random.default_rng(seed)
    if name == "neural_ode":
        prior = rng.normal(0, 0.42, (n, 28))
    else:
        prior = rng.normal(0, 0.08, (n, 6))
        prior[: spline.shape[1]] = (
            -4 * (np.linspace(0, 5, spline.shape[1])[:, None] - np.arange(6)) ** 2
        )

    def loss(parameters):
        cost, grad = _objective(
            parameters.reshape(prior.shape), name, coordinates, rhs, local, prior
        )
        return cost, grad.ravel()

    result = minimize(
        loss, prior.ravel(), method="L-BFGS-B", jac=True, options={"maxiter": 25}
    )
    if result.status not in (0, 1) or not np.isfinite(result.fun):
        raise RuntimeError("Failed to fit air network")
    return result.x.reshape(prior.shape)


def fit(name, inputs, y, dates, seed):
    if name not in NAMES:
        raise ValueError("Unknown air architecture")
    x = np.asarray(inputs, float)
    y = np.asarray(y, float)
    if x.ndim != 2 or x.shape[1] != 5 or y.shape != x.shape:
        raise ValueError("Expected five launch inputs and five targets per shot")
    valid = flight.valid_launch(x) & np.isfinite(y[:, :2]).all(1)
    if not valid.any():
        raise ValueError("No usable launch and landing pairs")
    x, y = x[valid], y[valid]
    profile, pred, jac = air._profile(np.c_[x, y].tobytes())
    if name == "tensor_spline":
        jac = jac[:, :, :2]
        units = [0.45, 0.35, 6, 0.35, 6]
    else:
        units = [0.45, 0.35, 1.2, 0.07, 1.2]
    rhs = np.where(np.isfinite(y), (y - pred) / units, 0)
    local = np.where(
        np.isfinite(y)[:, :, None], jac / np.asarray(units)[None, :, None], 0
    )
    coordinates = _coordinates(x)
    state = {"name": name, "profile": profile.tolist()}
    theta = None
    if name not in DETERMINISTIC:
        theta = _network(name, coordinates, rhs, local, seed)
        state["hidden"] = theta.tolist()
    features, _ = _basis(name, coordinates, theta)
    weights, _ = _output_layer(features, rhs, local)
    state["weights"] = weights.tolist()
    return state


def predict(state, inputs, *, include_speed=False):
    """Reintegrate with the learned coefficient field at each midpoint."""
    name = state["name"]
    p = np.asarray(state["profile"], float)
    if (
        name not in NAMES
        or p.shape != (7,)
        or not np.all((p >= air._LOW) & (p <= air._HIGH))
    ):
        raise ValueError("Invalid air architecture")
    x = np.asarray(inputs, float)
    if x.ndim != 2 or x.shape[1] != 5:
        raise ValueError("Expected five launch inputs per shot")
    valid = flight.valid_launch(x)
    out = np.full((len(x), 5 + int(include_speed)), np.nan)
    if not valid.any():
        return out
    theta = None if name in DETERMINISTIC else np.asarray(state["hidden"], float)
    features, _ = _basis(name, _coordinates(x[valid]), theta)
    values = features @ np.asarray(state["weights"], float)
    static = name == "tensor_spline"
    if values.shape != (len(features), 2 if static else 4) or not np.all(
        np.isfinite(values)
    ):
        raise ValueError("Invalid force field")
    if static:
        forces = air._forces(p, np.exp(values.T.clip(-0.04, 0.04)))
    else:
        forces = air._dynamic(p, values.T)
    sim = flight.simulate(
        x[valid], forces, include_forward=True, include_speed=include_speed
    )
    sim[sim[:, 5] < 0] = np.nan
    out[valid] = np.delete(sim, 5, axis=1)
    return out
