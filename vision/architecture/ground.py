"""Contact parameterizations sharing the existing planar ground response."""

import numpy as np
from scipy.optimize import least_squares
from scipy.spatial.distance import cdist
from scipy.special import expit, softmax

from vision.hybrid import ground

from . import tilt_weight

NAMES = ("turf_mlp", "turf_experts", "turf_kernel", "turf_skip")
DETERMINISTIC = ("turf_experts", "turf_kernel", "turf_skip")
_CHANNELS = (0, 1, 3)  # damping, friction, speed-dependent resistance
_WIDTH = 5
_CENTERS = 12


def _features(landing, x):
    # Keep the original rim velocity and taper only the statistical tilt terms.
    features = x.copy()
    features[:, 4] *= tilt_weight(x[:, 3])
    return ground._features("conditioned_turf_soft", landing, features)


def smooth_control(state, inputs):
    """Continuous extension of the selected legacy law for the new bundle only."""
    x = np.asarray(inputs, dtype=float)
    valid, landing = ground._landing(x)
    result = np.full((len(x), 1), np.nan)
    if valid.any():
        result[valid, 0] = ground._model(
            state["name"],
            landing,
            _features(landing, x[valid]),
            np.asarray(state["weights"]),
        )
    return result


def _read(name, inputs):
    x = np.asarray(inputs, dtype=float)
    if name not in NAMES or x.ndim != 2 or x.shape[1] != 11:
        raise ValueError("Expected a ground architecture and 11 input columns")
    valid, landing = ground._landing(x)
    x = x[valid]
    # Signed backspin and absolute side spin are invariant under reflection
    # across the target line. Ignore arbitrary reported tilt at zero spin.
    v, w, s, speed, elevation, time, tilt = _features(landing, x)[
        :, [0, 1, 2, 9, 10, 11, 12]
    ].T
    side = abs(np.sin(np.deg2rad(x[:, 4]))) * x[:, 3]
    ratio = x[:, 10] / (x[:, 0] * 0.44704)
    vz = x[:, 0] * np.sin(np.deg2rad(x[:, 1]))
    z = np.column_stack(
        [
            v,
            w,
            s,
            speed,
            elevation,
            time,
            tilt,
            (x[:, 3] - 4000) / 2500,
            side / 2000,
            (ratio - 0.6) * 4,
            vz / 25 - 0.75,
            v * w,
            w**2,
        ]
    )
    return valid, landing, z.clip(-4, 4)


def _centers(z):
    # Cover large and small clusters. Only training shots can define centers.
    centers = [np.median(z, axis=0)]
    distances = np.full(len(z), np.inf)
    for _ in range(_CENTERS - 1):
        d = cdist(z, [centers[-1]], "sqeuclidean")[:, 0]
        distances = np.minimum(distances, d)
        if distances.max() == 0:
            break
        centers.append(z[distances.argmax()])
    return np.array(centers)


def _basis(name, z, centers):
    if name == "turf_kernel":
        if (
            centers.ndim != 2
            or centers.shape[1] != z.shape[1]
            or not (1 <= len(centers) <= _CENTERS and np.isfinite(centers).all())
        ):
            raise ValueError("Invalid training landmarks")
        d = cdist(z, centers, "sqeuclidean")
        return np.column_stack([z, np.exp(-d / 15)])
    if name == "turf_skip":
        # Shared pathway plus a residual expert for shallow landings.
        gate = softmax(-(((z[:, 1:2] - np.array([-1, 1])) / 1.4) ** 2), axis=1)
        return np.column_stack([z, z * gate[:, :1]])
    f = np.column_stack([z, np.ones(len(z))])
    if name == "turf_experts":
        # Shallow and steep contact specialists with shared support.
        angle = z[:, 1] + 0.3 * (z[:, 0] + z[:, 2])
        gates = softmax(-(((angle[:, None] - np.array([-1, 1])) / 1.4) ** 2), axis=1)
        return _outer(f, gates)
    return f


def _outer(a, b):
    return (a[:, :, None] * b[:, None, :]).reshape(len(a), a.shape[1] * b.shape[1])


def _initial(name, dim, seed):
    if name == "turf_mlp":
        start = np.random.default_rng(seed).normal(0, 0.55, dim * _WIDTH)
        return np.r_[np.zeros(4), start, np.zeros(_WIDTH * len(_CHANNELS))]
    return np.zeros(4 + dim * len(_CHANNELS))


def _response(landing, logits):
    params = ground._LOW + (ground._HIGH - ground._LOW) * expit(logits)
    return ground._rollout(landing, params.T)


def _model(name, landing, f, weights, *, jac=False):
    # The surface parameters are fixed through the hops of a shot.
    out = len(_CHANNELS)
    neural = name == "turf_mlp"
    if neural:
        h = np.tanh(f @ weights[4 : -_WIDTH * out].reshape(-1, _WIDTH))
    else:
        h = f
    head = weights[-h.shape[1] * out :].reshape(h.shape[1], out)
    logits = np.broadcast_to(ground._BIAS + weights[:4], (len(h), 4)).copy()
    logits[:, _CHANNELS] += h @ head
    prediction = _response(landing, logits)
    if not jac:
        return prediction
    # Four finite differences through contact. Differentiate the rest exactly.
    eps = 1e-5
    derivative = np.column_stack(
        [
            (_response(landing, logits + shift) - prediction) / eps
            for shift in eps * np.eye(4)
        ]
    )
    output = derivative[:, _CHANNELS]
    parts = [derivative]
    if neural:
        parts.append(_outer(f, (output @ head.T) * (1 - h**2)))
    return np.column_stack([*parts, _outer(h, output)])


def fit(name, inputs, y, dates, seed):
    """Fit effective contact parameters to training distance increments in yards."""
    valid, landing, z = _read(name, inputs)
    y = np.asarray(y, dtype=float)
    if (
        y.shape != (len(inputs), 1)
        or not valid.any()
        or not np.isfinite(y[valid]).all()
    ):
        raise ValueError("Expected valid landings and one finite rollout column")
    target = y[valid, 0]
    centers = _centers(z) if name == "turf_kernel" else np.empty((0, 0))
    f = _basis(name, z, centers)
    start = _initial(name, f.shape[1], seed)
    strength = 3.0 if name in ("turf_experts", "turf_skip") else 2.0
    shrink = strength * np.eye(len(start))

    def residual(w):
        return np.r_[_model(name, landing, f, w) - target, strength * w]

    def jacobian(w):
        return np.vstack([_model(name, landing, f, w, jac=True), shrink])

    result = least_squares(
        residual,
        start,
        jac=jacobian,
        loss="soft_l1",
        f_scale=1,
        ftol=2e-4,
        max_nfev=320,
    )
    if result.status < 0 or not np.isfinite(result.x).all():
        raise RuntimeError("Ground architecture fit failed")
    return dict(
        name=name,
        weights=result.x.tolist(),
        centers=centers.tolist(),
        converged=result.success,
        evaluations=result.nfev,
    )


def predict(state, inputs):
    """One signed rollout increment per flight, retaining no-reads."""
    name = state["name"]
    valid, landing, z = _read(name, inputs)
    f = _basis(name, z, np.asarray(state["centers"], float))
    w = np.asarray(state["weights"], float)
    if w.shape != _initial(name, f.shape[1], 0).shape or not np.isfinite(w).all():
        raise ValueError("Invalid ground weights")
    prediction = np.full((len(valid), 1), np.nan)
    if valid.any():
        prediction[valid, 0] = _model(name, landing, f, w)
    return prediction
