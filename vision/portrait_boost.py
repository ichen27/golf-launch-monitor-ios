"""Train trail-arm regressors and export a drop-in DTPS0001 solver.

From the repository root, with the versions in requirements.txt, run
python -m vision.portrait_boost PORTRAIT EVENTS OUTPUT
using the frozen portrait models and paired features/train and answers/train,
the locked events from vision.portrait_training, and an unused output folder.
The output contains training provenance, frozen Python models (standard and
zone/), and the corresponding PortraitSolver.bin and PortraitZone.bin files.
Use both alongside the matching existing portrait detector assets.
No renderer, field data, Swift toolchain or Node runtime is required to train.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
from pathlib import Path
from shutil import copytree

import numpy as np
import sklearn
from sklearn.ensemble import HistGradientBoostingRegressor
from sklearn.model_selection import KFold

from vision.dual_model import SEED, apply, load, preliminary, save, sha, spin_input
from vision.dual_study import dump, examples
from vision.portrait_export import export
from vision.portrait_training import camera_noise, simulation

PARAMETERS = dict(
    max_leaf_nodes=31,
    max_depth=7,
    min_samples_leaf=15,
    max_iter=100,
    learning_rate=0.09,
    early_stopping=False,
    l2_regularization=1,
)
CLUB_NOISE = 0.2
ZONE_NOISE = (3.0, 1.5, 2.0)  # mph, degrees up, degrees right
ZONE_BLEND = (0.0, 0.0, 1.0)
ZONE_CLUB_NOISE = 0.5


def shuffle_clubs(x, fraction=CLUB_NOISE):
    """Perturb coherent club metadata on a subset, preserving all pixel features."""
    mixed = x.copy()
    rows = np.random.default_rng(SEED).permutation(len(x))[: int(len(x) * fraction)]
    mixed[rows, 13:16] = x[np.roll(rows, 1), 13:16]
    return mixed


def pack(models):
    """Encode additive regression trees as the native mean of vector predictions.

    The pinned scikit-learn stores learning-rate-scaled leaves in preorder.
    Each tree contributes to one output, e.g. sine or cosine for spin axis.
    Repeat the intercept on every leaf and scale increments by the tree count.
    """
    count = sum(len(model._predictors) for model in models)
    baseline = [model._baseline_prediction.item() for model in models]
    trees, roots = [], []
    start = 0
    for column, model in enumerate(models):
        for (tree,) in model._predictors:
            n = tree.nodes
            leaf = n["is_leaf"].astype(bool)
            if (
                n["is_categorical"].any()
                or (n["depth"] > 14).any()
                or np.any(n["left"][~leaf] != np.flatnonzero(~leaf) + 1)
            ):
                raise ValueError("Unsupported regression tree layout")
            nodes = np.empty((len(n), 4 + len(models)))
            nodes[:, 0] = np.where(leaf, -1, n["feature_idx"])
            nodes[:, 1] = n["num_threshold"]
            nodes[:, 2] = n["left"] + start
            nodes[:, 3] = n["right"] + start
            nodes[:, 4:] = baseline
            nodes[leaf, 4 + column] += count * n["value"][leaf]
            roots.append(start)
            trees.append(nodes)
            start += len(n)
    return np.concatenate(trees), np.array(roots)


def boosted(x, y, seed):
    # Swift casts to Float before evaluating thresholds.
    features = np.asarray(x, dtype=np.float32)
    targets = np.asarray(y).reshape(len(x), -1)
    if not np.isfinite(features).all() or not np.isfinite(targets).all():
        raise ValueError("Non-finite training data")
    models = [
        HistGradientBoostingRegressor(random_state=seed + i, **PARAMETERS).fit(
            features, col
        )
        for i, col in enumerate(targets.T)
    ]
    forest = pack(models)
    # Fail closed if the training library changes its internal representation.
    sample = features[:1024]
    expected = np.column_stack([m.predict(sample) for m in models])
    np.testing.assert_allclose(apply(forest, sample), expected, rtol=0, atol=1e-8)
    return forest


def fit_heads(x, y):
    mixed = shuffle_clubs(x)
    return {
        f"target{i}": boosted(mixed[:, :19] if i < 3 else mixed, y[:, i], SEED + i)
        for i in range(10)
    }


def fit_spin(x, y, cross, sim):
    # Transfer the joint camera errors from the out-of-fold training strikes.
    predicted = camera_noise(x, y, cross, sim)
    metadata = np.zeros((len(sim), 14))
    metadata[:, 13] = sim[:, 12]
    inputs = np.vstack([cross, predicted])
    club = shuffle_clubs(np.vstack([x[:, :14], metadata]))
    features = spin_input(inputs, club, True)
    labels = np.vstack([y[:, 10:12], sim[:, 10:12]])
    axis = np.radians(labels[:, 1])
    return {
        "contactRate": boosted(features, labels[:, 0], SEED + 11),
        "contactAxis": boosted(
            features, np.column_stack([np.sin(axis), np.cos(axis)]), SEED + 12
        ),
    }


def fit_zone_delivery(sim):
    """Estimate delivery and impact from launch when silhouettes shift with setup.

    Simulate uncertain launch and club selection on the locked training events.
    The resulting estimates are conditional on launch, not direct club readings.
    """
    rng = np.random.default_rng(SEED)
    x = sim[:, [0, 1, 2, 12]].copy()
    x[:, :3] += rng.normal(size=(len(x), 3)) * ZONE_NOISE
    rows = rng.permutation(len(x))[: int(len(x) * ZONE_CLUB_NOISE)]
    x[rows, 3] = x[np.roll(rows, 1), 3]
    models = {}
    for i in range(3, 10):
        nodes, roots = boosted(x, sim[:, i], SEED + i)
        # Compact training column 3 is club loft. In DTPS0001 column 3
        # is the fitted impact time and club loft lives at column 13.
        if not np.isin(nodes[:, 0], [-1, 0, 1, 2, 3]).all():
            raise ValueError("Invalid zone delivery split")
        nodes[nodes[:, 0] == 3, 0] = 13
        models[f"target{i}"] = nodes, roots
    return models


def fit(folder, events, destination):
    from vision.scene_policy import deprecated

    deprecated("portrait_boost.fit")


def _fit_archived(folder, events, destination):
    """Use only training strikes. Keep the existing detector and flight settings."""
    source = folder / "models"
    models, _, flight = load(source, "portrait")
    x, y = examples(folder, "train")
    if (
        x.shape != (len(x), 99)
        or y.shape != (len(x), 14)
        or len(x) < 45
        or not np.isfinite(x).all()
        or not np.isfinite(y).all()
    ):
        raise ValueError("Insufficient or invalid portrait training strikes")
    destination.mkdir(parents=True)
    sim = simulation(events)
    cross = np.empty((len(x), 10))
    for train, val in KFold(3, shuffle=True, random_state=SEED).split(x):
        cross[val] = preliminary(fit_heads(x[train], y[train]), x[val])
    models.update(fit_heads(x, y))
    models.update(fit_spin(x, y, cross, sim))
    # Only the launch-spin comparison heads are retained from the Python model.
    # DTPS0001 packs neither. Launch heads predict absolute values, not residuals.
    copytree(source / "ball", destination / "ball")
    save(destination, models, np.ones(3), "portrait", flight)
    binary = destination / "PortraitSolver.bin"
    export(destination, binary)

    # Preserve the direction and spin regressors. Speed and elevation come
    # directly from the perspective fit when the camera is outside training.
    zone = destination / "zone"
    zone_binary = destination / "PortraitZone.bin"
    zone_models = models | fit_zone_delivery(sim)
    copytree(source / "ball", zone / "ball")
    save(zone, zone_models, np.array(ZONE_BLEND), "portrait", flight)
    export(zone, zone_binary)
    data = np.column_stack([x, y]).astype("<f8")
    dump(
        destination / "training.json",
        dict(
            seed=SEED,
            estimator="HistGradientBoostingRegressor",
            parameters=PARAMETERS,
            sklearn=sklearn.__version__,
            numpy=np.__version__,
            camera=len(x),
            simulated=len(sim),
            folds=3,
            clubShuffle=CLUB_NOISE,
            trainRowsSha256=hashlib.sha256(data.tobytes()).hexdigest(),
            eventsSha256=sha(events / "train.jsonl"),
            sourceManifestSha256=sha(source / "frozen.json"),
            solverSha256=sha(binary),
            zoneSha256=sha(zone_binary),
            zoneBlend=ZONE_BLEND,
            zoneLaunchNoiseStd=ZONE_NOISE,
            zoneClubShuffle=ZONE_CLUB_NOISE,
            crossFitMae=np.abs(cross - y[:, :10]).mean(axis=0).tolist(),
        ),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("portrait", type=Path)
    parser.add_argument("events", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    fit(args.portrait, args.events, args.output)
