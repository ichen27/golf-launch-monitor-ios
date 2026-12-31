"""Longitudinal Arc Lab turf response, fitted to the simulator distance proxy.

See docs/HYBRID-GROUND.md for the measurement contract and assumptions. The
inputs are a launch and first-landing summary. No totals enter prediction.
"""

import numpy as np
from scipy.optimize import least_squares
from scipy.special import expit, logit

import flight

NAMES = (
    "fairway",
    "global_l2",
    "global_robust",
    "conditional",
    "conditional_nonlinear",
    "conditional_joint",
    "conditioned_roll",
    "conditioned_decay",
    "conditioned_turf",
    "conditioned_turf_soft",
    "conditioned_turf_cauchy",
)

_G = 9.80665
_K = 0.4  # inertia / (mass * radius^2)
_STICK = _K / (1 + _K)
# Arc Lab fairway. Damping (s/m), friction, constant rolling deceleration
# (m/s²) and speed-dependent resistance (1/m). Bounds are modeling priors.
_PRIOR = np.array([0.03, 0.36, 1.55, 0.025])
_LOW = np.array([0.001, 0.15, 0.35, 0.004])
_HIGH = np.array([0.18, 0.95, 5.0, 0.095])
_BIAS = logit((_PRIOR - _LOW) / (_HIGH - _LOW))


def _landing(inputs):
    """Use the air solver terminal speed when supplied, else the fixed control."""
    x = np.asarray(inputs, dtype=float)
    if x.ndim != 2 or x.shape[1] not in (10, 11):
        raise ValueError(
            "Expected launch and flight outputs, ten columns plus optional terminal speed"
        )
    rpm, tilt, time, angle = x[:, [3, 4, 8, 9]].T
    valid = (
        flight.valid_launch(x[:, :5])
        & (time > 0)
        & (time <= 20)
        & (angle >= 0)
        & (angle <= 90)
    )
    if x.shape[1] == 11:
        valid &= np.isfinite(x[:, 10]) & (x[:, 10] >= 0)
    if not valid.any():
        return valid, np.empty((0, 3))
    terminal = (
        x[valid, 10]
        if x.shape[1] == 11
        else flight.simulate(x[valid, :5], dt=0.04, include_speed=True)[:, -1]
    )
    theta = np.deg2rad(angle[valid])
    rim = -rpm[valid] * np.pi / 30 * flight.RADIUS
    rim *= np.cos(np.deg2rad(tilt[valid])) * np.exp(-0.04 * time[valid])
    return valid, np.column_stack(
        [terminal * np.cos(theta), terminal * np.sin(theta), rim]
    )


def _rebound(u, down, rim, damping, mu):
    """Planar reduction of Arc Lab's experimental turf, m/s and rim = r omega_y."""
    up = 0.48 * down / (1 + 0.03 * down)
    retain = 1 / (1 + damping * down)
    u, rim = u * retain, rim * retain
    limit = mu * (down + up)
    impulse = np.clip((rim - u) * _STICK, -limit, limit)
    return u + impulse, up, rim - impulse / _K


def _rollout(landing, params):
    u, down, rim = landing.T
    damping, mu, a, b = params
    travel = np.zeros_like(u)
    # Incoming vertical speed is bounded by the launch and each rebound
    # retains at most 0.48. A malformed state cannot cause an infinite loop.
    for _ in range(16):
        u, up, rim = _rebound(u, down, rim, damping, mu)
        down = np.where(up**2 < 0.002 * _G, 0, up)
        if not down.any():
            break
        travel += u * 2 * down / _G
    else:
        raise ValueError("Invalid ground state or excessive rebounds")

    # Coulomb skid until no slip, then integrate dv/dt = -sign(v)(a+b v²).
    impulse = (rim - u) * _STICK
    travel += (u + 0.5 * impulse) * abs(impulse) / (mu * _G)
    roll_speed = u + impulse
    travel += np.sign(roll_speed) * np.log1p((b / a) * roll_speed**2) / (2 * b)
    return travel / 0.9144


def _features(name, landing, x):
    if name in NAMES[:3]:
        return np.empty((len(landing), 0))
    u, down, rim = landing.T
    s = (rim + 7) / 6
    if name.startswith("conditioned_"):
        v = (np.hypot(u, down) - 26) / 8
        w = (x[:, 9] - 30) / 15
    else:
        v = (u - 23) / 8
        w = (down - 13) / 8
    features = [v, w, s]
    if name != "conditional":
        features += [v**2, w**2, v * w, s * w, v * s, s**2]
    if name.startswith("conditioned_"):
        # Smoothly vary the contact law with incident trajectory. No date,
        # asset, file precision or post-contact information is available.
        launch = np.column_stack(
            [
                (x[:, 0] - 90) / 40,
                (x[:, 1] - 20) / 15,
                (x[:, 8] - 3) / 3,
                (np.where(x[:, 3] == 0, 0, abs(x[:, 4])) - 15) / 25,
            ]
        )
        rbf = np.exp(-((w[:, None] - np.array([-1, 0, 1])) ** 2))
        features += [launch, launch * w[:, None], rbf]
    return np.column_stack(features).clip(-4, 4)


def _channels(name):
    # Indices of contact parameters allowed to vary with the trajectory.
    if name == "conditional_joint":
        return (0, 1)
    if name == "conditioned_decay":
        return (0, 2)
    if name.startswith("conditioned_turf"):
        return (0, 1, 3)
    if name == "conditioned_roll":
        return (0, 3)
    return (0,)


def _model(name, landing, features, weights):
    channels = _channels(name)
    if (
        weights.shape != (4 + len(channels) * features.shape[1],)
        or not np.isfinite(weights).all()
    ):
        raise ValueError("Invalid ground parameters")
    logits = np.broadcast_to(_BIAS + weights[:4], (len(landing), 4)).copy()
    logits[:, channels] += features @ weights[4:].reshape(
        features.shape[1], len(channels)
    )
    params = _LOW + (_HIGH - _LOW) * expit(logits)
    return _rollout(landing, params.T)


def _jacobian(name, landing, features, w):
    # Every feature weight acts through one logit. Differentiate four
    # physical channels, then expand with the chain rule for each shot.
    base = _model(name, landing, features, w)
    delta = 1e-5
    deriv = np.column_stack(
        [
            (_model(name, landing, features, w + step) - base) / delta
            for step in np.eye(4, len(w)) * delta
        ]
    )
    learned = features[:, :, None] * deriv[:, None, _channels(name)]
    return np.column_stack((deriv, learned.reshape(len(landing), -1)))


def fit(name, inputs, y, dates):
    """Fit a fixed soft-bounded correction using training observations only."""
    if name not in NAMES:
        raise ValueError("Unknown ground model")
    if name == "fairway":
        return {"name": name, "weights": [0.0] * 4}
    valid, landing = _landing(inputs)
    y = np.asarray(y, dtype=float)
    if y.shape != (len(inputs), 1):
        raise ValueError("Expected one rollout column")
    target = y[valid, 0]
    if not len(target) or not np.isfinite(target).all():
        raise ValueError("Expected finite rollout targets")
    features = _features(name, landing, np.asarray(inputs)[valid])
    weights = np.zeros(4 + len(_channels(name)) * features.shape[1])

    def residual(w):
        # Shrink back toward the fairway reference in logit space.
        return np.r_[_model(name, landing, features, w) - target, 2 * w]

    def jacobian(w):
        return np.vstack([_jacobian(name, landing, features, w), 2 * np.eye(len(w))])

    roll = name.startswith("conditioned_")
    linear = name == "global_l2"
    result = least_squares(
        residual,
        weights,
        method="lm" if linear else "trf",
        loss="linear" if linear else "soft_l1",
        jac=jacobian if features.shape[1] else "2-point",
        f_scale=1.0 if name.endswith(("_soft", "_cauchy")) else 2.0 if roll else 1.5,
        max_nfev=350 if roll else 175,
        ftol=2e-5,
    )
    calls = result.nfev
    if name == "conditioned_turf_cauchy" and result.success:
        result = least_squares(
            residual,
            result.x,
            jac=jacobian,
            loss="cauchy",
            f_scale=1.0,
            max_nfev=200,
            ftol=2e-5,
        )
        calls += result.nfev
    if result.status < 0 or not np.isfinite(result.x).all():
        raise RuntimeError("Ground calibration failed")
    return {
        "name": name,
        "weights": result.x.tolist(),
        "converged": result.success,
        "evaluations": calls,
    }


def predict(state, inputs):
    """Signed simulated distance increment in yards, one column."""
    name = state["name"]
    if name not in NAMES:
        raise ValueError("Unknown ground model")
    valid, landing = _landing(inputs)
    result = np.full((len(inputs), 1), np.nan)
    if valid.any():
        features = _features(name, landing, np.asarray(inputs)[valid])
        result[valid, 0] = _model(name, landing, features, np.asarray(state["weights"]))
    return result
