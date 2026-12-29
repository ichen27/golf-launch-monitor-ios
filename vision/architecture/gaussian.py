"""Empirical Bayes fit of contact corrections with a shared Matérn covariance."""

import numpy as np
from scipy.linalg import cho_factor, cho_solve
from scipy.optimize import minimize
from scipy.spatial.distance import cdist

from vision.hybrid import impact, local

NAMES = ("impulse_gp",)
DETERMINISTIC = NAMES
_CAP = 384


def _summarize(features, targets):
    """Keep cubic cost bounded. Average training residuals in nearest-center cells."""
    if len(features) <= _CAP:
        return features, targets, np.ones(len(features))
    rng = np.random.default_rng(341)
    anchors = features[rng.choice(len(features), _CAP, replace=False)]
    data = np.column_stack([features, targets])
    total = np.zeros((_CAP, data.shape[1]))
    count = np.zeros(_CAP)
    for start in range(0, len(features), 512):
        sl = slice(start, start + 512)
        assignment = np.argmin(cdist(features[sl], anchors), axis=1)
        np.add.at(count, assignment, 1)
        np.add.at(total, assignment, data[sl])
    means = total[count > 0] / count[count > 0, None]
    return (
        means[:, : features.shape[1]],
        means[:, features.shape[1] :],
        count[count > 0],
    )


def _likelihood(logs, distances, z, count):
    # One regularized length scale for each continuous coordinate plus family.
    scaled = np.exp(-2 * logs[:-1])[:, None, None] * distances
    r = np.sqrt(3 * scaled.sum(axis=0))
    k = (1 + r) * np.exp(-r)
    noise = np.exp(2 * logs[-1]) / count
    diag = np.diag_indices_from(k)
    k[diag] += noise + 1e-7
    chol = cho_factor(k, lower=True)
    alpha = cho_solve(chol, z)
    outputs = z.shape[1]
    grad = (outputs * cho_solve(chol, np.eye(len(k))) - alpha @ alpha.T) * 0.5
    loss = 0.5 * (alpha * z).sum() + outputs * np.log(np.diag(chol[0])).sum()
    ds = 3 * np.exp(-r) * grad
    partial = np.r_[np.einsum("kij,ij->k", scaled, ds), 2 * noise @ grad.diagonal()]
    prior = logs - np.r_[np.ones(len(logs) - 1) * 0.5, -0.7]
    return loss + prior @ prior, partial + 2 * prior


def fit(name, inputs, y, dates, seed):
    if name not in NAMES:
        raise ValueError("Unknown GP")
    ids, x, clubs = impact._read(inputs)
    y = np.asarray(y, dtype=float)
    if not len(x) or y.shape != (len(inputs), 5) or not np.isfinite(y[ids]).all():
        raise ValueError("Complete launch labels required")
    coords = local._coordinates(x, clubs, False)
    residual = impact._encode(x, impact._basis(x, clubs), y[ids]) - impact._gear_prior(
        x, clubs
    )
    scale = np.maximum(1.0e-5, np.median(abs(residual), axis=0))
    # Compress the tails of errors such as extreme off-center strikes.
    a, z, count = _summarize(coords, np.arcsinh(residual / scale))
    distance = (a[:, None, :] - a[None, :, :]) ** 2
    d = np.concatenate(
        [distance[:, :, :7], distance[:, :, 7:].sum(axis=2, keepdims=True)], axis=2
    )
    opt = minimize(
        _likelihood,
        np.r_[np.full(8, 0.5), -0.7],
        args=(d.transpose(2, 0, 1), z, count),
        method="L-BFGS-B",
        jac=True,
        bounds=[(-1.5, 3.5)] * 8 + [(-3, 1)],
        options={"maxiter": 70},
    )
    if not opt.success:
        raise RuntimeError(f"GP fit failed: {opt.message}")
    length = np.exp(np.r_[opt.x[:7], np.repeat(opt.x[7], 5)])
    r = np.sqrt(3) * cdist(a / length, a / length)
    gram = (1 + r) * np.exp(-r) + np.diag(np.exp(2 * opt.x[-1]) / count + 1.0e-7)
    weights = cho_solve(cho_factor(gram, lower=True), z)
    return dict(
        name=name,
        centers=(a / length).tolist(),
        length=length.tolist(),
        scale=scale.tolist(),
        weights=weights.tolist(),
        noise=float(np.exp(opt.x[-1])),
    )


def predict(state, inputs):
    ids, x, clubs = impact._read(inputs)
    result = np.full((len(inputs), 5), np.nan)
    if len(ids):
        a = local._coordinates(x, clubs, False) / np.array(state["length"])
        corrections = []
        for i in range(0, len(a), 512):
            r = np.sqrt(3) * cdist(a[i : i + 512], state["centers"])
            corrections.append(((1 + r) * np.exp(-r)) @ state["weights"])
        delta = np.sinh(np.clip(np.vstack(corrections), -6, 6)) * state["scale"]
        delta += impact._gear_prior(x, clubs)
        result[ids] = impact._contact(x, impact._basis(x, clubs), delta)
    return result
