"""Trainable impulse architectures sharing the frozen hybrid contact constraints."""

import numpy as np
from scipy.linalg import solve
from scipy.spatial.distance import cdist
from scipy.special import softmax

from vision.hybrid import impact as law

NAMES = (
    "impulse_mlp",
    "impulse_resnet",
    "impulse_experts",
    "impulse_forest",
    "impulse_multiscale",
)
DETERMINISTIC = ("impulse_multiscale",)
_SCALE = np.array([0.08, 0.008, 0.02, 0.025, 0.012])
_KNOTS = 384


def _coordinates(x, clubs):
    v, attack, path, face, loft, toe, height = x.T
    family = np.array([c[2] for c in clubs])
    group = family[:, None] == ["driver", "wood", "hybrid", "iron", "wedge"]
    return np.column_stack(
        (
            (v - 70) / 20,
            attack / 8,
            (face - path) / 10,
            (loft - attack) / 25,
            toe / 20,
            height / 15,
            (loft - 25) / 18,
            group,
        )
    )


def _features(z):
    # Include strike magnitude for partial pooling of toe and heel response.
    return np.c_[
        z, z[:, 4:6] ** 2, z[:, 4:6] * z[:, 7:8], z[:, 0] * z[:, 3], np.ones(len(z))
    ]


def _forward(name, p, x):
    """Return predictions and a reverse-mode gradient for each trainable matrix."""
    a, b, c = p
    if name == "impulse_experts":
        gate = softmax(x @ a, axis=1)
        linear = x @ b
        experts = linear.reshape(len(x), gate.shape[1], 5)
        mixed = np.sum(gate[:, :, None] * experts, axis=1)

        def backward(errors):
            dg = (
                np.sum((experts - mixed[:, None, :]) * errors[:, None, :], axis=2)
                * gate
            )
            de = gate[:, :, None] * errors[:, None, :]
            return [x.T @ dg, x.T @ de.reshape(linear.shape), x.T @ errors]

        return mixed + x @ c, backward

    skip = name == "impulse_resnet"
    h = np.tanh(x @ a)
    g = np.tanh(np.c_[h, np.ones(len(h))] @ b)
    out = np.c_[g + h if skip else g, np.ones(len(g))]

    def backward(errors):
        d = errors @ c[:-1].T
        dg = d * (1 - g * g)
        dh = (dg @ b[:-1].T + (d if skip else 0)) * (1 - h * h)
        return [x.T @ dh, np.c_[h, np.ones(len(h))].T @ dg, out.T @ errors]

    return out @ c, backward


def _network(name, x, y, seed):
    rng = np.random.default_rng(seed)
    width = 32
    if name == "impulse_experts":
        epochs, penalty = 100, 0.04
        dims = [(x.shape[1], 4), (x.shape[1], 20), (x.shape[1], 5)]
    else:
        epochs, penalty = 200, 0.004
        dims = [(x.shape[1], width), (width + 1, width), (width + 1, 5)]
    params = [rng.normal(0, 0.5 / np.sqrt(a), (a, b)) for a, b in dims]
    mean = [np.zeros_like(w) for w in params]
    square = [np.zeros_like(w) for w in params]
    step = 0
    for epoch in range(epochs):
        order = rng.permutation(len(x))
        rate = 0.009 / (1 + epoch / 50)
        for start in range(0, len(x), 256):
            ix = order[start : start + 256]
            pred, backward = _forward(name, params, x[ix])
            error = np.where(np.isfinite(y[ix]), pred - y[ix], 0)
            # Smoothed absolute error with independently masked spin coordinates.
            gradients = backward(error / np.sqrt(0.4**2 + error**2) / len(ix))
            step += 1
            for w, m, v, d in zip(params, mean, square, gradients, strict=True):
                d += penalty * w
                m *= 0.9
                m += 0.1 * d
                v *= 0.999
                v += 0.001 * d * d
                w -= (
                    rate
                    * (m / (1 - 0.9**step))
                    / (np.sqrt(v / (1 - 0.999**step)) + 1e-8)
                )
    return [a.tolist() for a in params]


def _forest(x, y, seed):
    from sklearn.ensemble import ExtraTreesRegressor

    heads = []
    for labels in (y[:, :3], y[:, 3:]):
        mask = np.isfinite(labels).all(1)
        model = ExtraTreesRegressor(
            n_estimators=40,
            min_samples_leaf=4,
            max_features=0.8,
            max_depth=8,
            random_state=seed,
            n_jobs=1,
        )
        model.fit(x[mask], labels[mask])
        trees = []
        for estimator in model.estimators_:
            t = estimator.tree_
            trees.append(
                [
                    a.tolist()
                    for a in (
                        t.feature,
                        t.threshold,
                        t.children_left,
                        t.children_right,
                        t.value[:, :, 0],
                    )
                ]
            )
        heads.append(trees)
    return heads


def _apply_forest(heads, x):
    def tree(a):
        features, threshold, left, right, values = map(np.asarray, a)
        node = np.zeros(len(x), int)
        for _ in range(9):
            active = np.flatnonzero(left[node] >= 0)
            if not len(active):
                return values[node]

            i = node[active]
            node[active] = np.where(
                x[active, features[i]] <= threshold[i], left[i], right[i]
            )
        raise ValueError("Invalid depth in serialized impact tree")

    # Fitting trees convert features to single precision before splitting.
    x = x.astype(np.float32)
    return np.column_stack(
        [sum(tree(a) for a in trees) / len(trees) for trees in heads]
    )


def _kernel(x, centers):
    return np.exp(-((cdist(x, centers) / 3) ** 1.5))


def _channels(z):
    # Energy transfer depends strongly on speed. Smaller angular and rotational
    # corrections favor neighbours with similar dynamic loft.
    yield (
        z
        * np.array([20 / 11, 8 / 5, 0.5, 0.5, 20 / 35, 15 / 26, 18 / 12, *([1.6] * 5)]),
        slice(1),
    )
    yield np.c_[z, 3 * z[:, 6]], slice(1, 3)
    yield np.c_[z, 3 * z[:, 6]], slice(3, 5)


def _multiscale(z, y):
    heads = []
    for features, sl in _channels(z):
        valid = np.isfinite(y[:, sl]).all(axis=1)
        x = features[valid]
        target = y[valid, sl]
        centers = np.unique(x, axis=0)
        if len(centers) > _KNOTS:
            centers = centers[
                np.random.default_rng(13).choice(len(centers), _KNOTS, replace=False)
            ]
        ridge = 0.08 * _kernel(centers, centers) + 1e-8 * np.eye(len(centers))
        weights = np.ones(len(target))
        for _ in range(3):
            gram = ridge.copy()
            rhs = np.zeros((len(centers), target.shape[1]))
            for i in range(0, len(x), 512):
                batch = slice(i, i + 512)
                basis = _kernel(x[batch], centers)
                wt = basis.T * weights[batch]
                gram += wt @ basis
                rhs += wt @ target[batch]
            beta = solve(gram, rhs, assume_a="pos")
            err = _smooth(x, centers, beta) - target
            width = np.maximum(1e-6, np.median(np.abs(err), axis=0))
            weights = 1 / np.sqrt(1 + np.mean((err / (2 * width)) ** 2, axis=1))
        heads.append([centers.tolist(), beta.tolist()])
    return heads


def _smooth(x, centers, beta):
    return np.vstack(
        [_kernel(x[i : i + 512], centers) @ beta for i in range(0, len(x), 512)]
    )


def fit(name, inputs, y, dates, seed):
    take, x, clubs = law._read(inputs)
    y = np.asarray(y, float)
    if (
        name not in NAMES
        or y.shape != (len(inputs), 5)
        or np.shape(dates) != (len(inputs),)
    ):
        raise ValueError(
            "Expected known impact architecture and aligned targets and dates"
        )
    if not len(take):
        raise ValueError("No supported contact samples")
    labels = y[take]
    labels[~np.isfinite(labels[:, 3:]).all(1), 3:] = np.nan
    residual = (
        law._encode(x, law._basis(x, clubs), labels) - law._gear_prior(x, clubs)
    ) / _SCALE
    if not np.isfinite(residual).all(1).any():
        raise ValueError("No usable joint spin targets")
    z = _coordinates(x, clubs)
    if name == "impulse_multiscale":
        weights = _multiscale(z, residual)
    elif name == "impulse_forest":
        weights = _forest(_features(z), residual, seed)
    else:
        weights = _network(name, _features(z), residual, seed)
    return {"name": name, "weights": weights}


def predict(state, inputs):
    name = state["name"]
    if name not in NAMES:
        raise ValueError("Unknown impact architecture")
    take, x, clubs = law._read(inputs)
    output = np.full((len(inputs), 5), np.nan)
    if not len(x):
        return output
    z = _coordinates(x, clubs)
    weights = state["weights"]
    if name == "impulse_multiscale":
        delta = np.column_stack(
            [
                _smooth(v, np.asarray(c), np.asarray(b))
                for (v, _), (c, b) in zip(_channels(z), weights, strict=True)
            ]
        )
    elif name == "impulse_forest":
        delta = _apply_forest(weights, _features(z))
    else:
        delta, _ = _forward(name, list(map(np.asarray, weights)), _features(z))
    output[take] = law._contact(
        x, law._basis(x, clubs), law._gear_prior(x, clubs) + delta * _SCALE
    )
    return output
