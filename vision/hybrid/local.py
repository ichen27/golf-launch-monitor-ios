"""Kernel ridge on local impulse errors, with a bounded-size training dictionary."""

import numpy as np
from scipy.linalg import solve
from scipy.spatial.distance import cdist

NAMES = ("contact_local", "contact_smooth", "contact_robust", "contact_gear")
_MAX_CENTERS = 384


def _coordinates(x, clubs, smooth):
    v, attack, path, face, loft, toe, height = x.T
    family = np.array([c[2] for c in clubs])
    group = family[:, None] == ["driver", "wood", "hybrid", "iron", "wedge"]
    return np.c_[
        (v - 75) / 25,
        attack / (9 if smooth else 8),
        (face - path) / (20 if smooth else 10),
        (loft - attack) / (40 if smooth else 24),
        toe / 20,
        height / 15,
        (loft - 25) / 18,
        group * (0.65 if smooth else 1),
    ]


def _kernel(x, centers, smooth):
    d = cdist(x, centers, "sqeuclidean" if smooth else "euclidean")
    return np.exp(-d / (2 if smooth else 4))


def fit(name, x, clubs, residual):
    """Nyström approximation above the cap. Fit spin and velocity masks separately."""
    smooth = name == "contact_smooth"
    coords = _coordinates(x, clubs, smooth)
    heads = []
    for block in (residual[:, :3], residual[:, 3:]):
        ok = np.isfinite(block).all(1)
        a, b = coords[ok], block[ok]
        if not len(b):
            raise ValueError("Missing contact labels")
        centers = np.unique(a, axis=0)
        if len(centers) > _MAX_CENTERS:
            ix = np.random.default_rng(42).choice(
                len(centers), _MAX_CENTERS, replace=False
            )
            centers = centers[ix]
        gram = _kernel(centers, centers, smooth)
        penalty = (0.3 if smooth else 0.03) * gram + 1e-8 * np.eye(len(gram))
        weights = np.ones(len(b))
        for _ in range(4 if name in ("contact_robust", "contact_gear") else 1):
            lhs = penalty.copy()
            rhs = np.zeros((len(centers), b.shape[1]))
            for lo in range(0, len(a), 512):
                sl = slice(lo, lo + 512)
                k = _kernel(a[sl], centers, smooth)
                weighted = k.T * weights[sl]
                lhs += weighted @ k
                rhs += weighted @ b[sl]
            coef = solve(lhs, rhs, assume_a="pos")
            if name in ("contact_robust", "contact_gear"):
                err = abs(_apply(a, centers, coef, smooth) - b)
                scales = np.maximum(1e-6, np.median(err, axis=0))
                weights = 1 / np.sqrt(1 + np.mean((err / (2 * scales)) ** 2, axis=1))
        heads.append(dict(centers=centers.tolist(), coef=coef.tolist()))
    return {"name": name, "heads": heads}


def _apply(a, centers, coef, smooth):
    return np.vstack(
        [_kernel(a[i : i + 512], centers, smooth) @ coef for i in range(0, len(a), 512)]
    )


def predict(model, x, clubs):
    smooth = model["name"] == "contact_smooth"
    a = _coordinates(x, clubs, smooth)
    return np.column_stack(
        [
            _apply(a, np.asarray(h["centers"]), np.asarray(h["coef"]), smooth)
            for h in model["heads"]
        ]
    )
