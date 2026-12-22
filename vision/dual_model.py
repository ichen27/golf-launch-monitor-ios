"""Independent paired camera models. Tree arrays keep inference free of pickles."""

import hashlib
import json

import numpy as np
from sklearn.ensemble import ExtraTreesRegressor
from sklearn.model_selection import KFold

from vision.whole_flight import predict as flight

SEED = 58199


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def tree_fit(x, y, seed=SEED, *, leaf=4):
    """Forest with an explicit flat, integer-indexed traversal format."""
    model = ExtraTreesRegressor(
        n_estimators=52,
        min_samples_leaf=leaf,
        max_features=0.62,
        max_depth=14,
        random_state=seed,
        n_jobs=1,
    )
    data = np.asarray(y).reshape(len(x), -1)
    model.fit(x, data if data.shape[1] > 1 else data[:, 0])
    forest = []
    starts = []
    cursor = 0
    for estimator in model.estimators_:
        t = estimator.tree_
        starts.append(cursor)
        forest.append(
            np.column_stack(
                [
                    t.feature,
                    t.threshold,
                    t.children_left + cursor,
                    t.children_right + cursor,
                    t.value[:, :, 0],
                ]
            )
        )
        cursor += t.node_count
    return np.concatenate(forest), np.array(starts)


def apply(forest, x):
    nodes, roots = forest
    batch = np.asarray(x, dtype=np.float32)
    at = np.tile(roots, (len(batch), 1))
    rows = np.arange(len(batch))[:, None]
    for _ in range(15):
        f = nodes[at, 0].astype(int)
        if (f < 0).all():
            return nodes[at, 4:].mean(axis=1)
        right = batch[rows, np.maximum(0, f)] > nodes[at, 1]
        at = np.where(f < 0, at, nodes[at, 2 + right.astype(int)].astype(int))
    raise ValueError("Tree exceeds model depth")


def fit_head(x, truth):
    # Units are mixed, so use separate regressors for flight angles, face and strike.
    return {
        f"target{i}": tree_fit(x if i >= 3 else x[:, :19], truth[:, i], SEED + i)
        for i in range(10)
    }


def preliminary(models, x):
    return np.column_stack([apply(models[f"target{i}"], x)[:, 0] for i in range(10)])


def spin_input(predictions, x, club):
    speed, loft, direction, v, dynamic, path, face, attack, side, height = predictions.T
    base = [speed, loft, direction, x[:, 13], speed * np.sin(np.radians(loft))]
    if club:
        base.extend(
            [
                v,
                dynamic,
                path,
                face,
                attack,
                side,
                height,
                dynamic - attack,
                face - path,
                v * np.sin(np.radians(dynamic - attack)),
                v * np.sin(np.radians(face - path)),
                speed / np.maximum(v, 1),
                loft - dynamic,
                direction - face,
            ]
        )
    return np.column_stack(base)


def spin_fits(features, truth):
    angle = np.radians(truth[:, 11])
    return (
        tree_fit(features, truth[:, 10], SEED + 11),
        tree_fit(features, np.column_stack([np.sin(angle), np.cos(angle)]), SEED + 12),
    )


def spin_guess(models, label, features):
    rate = apply(models[label + "Rate"], features)[:, 0]
    sin, cos = apply(models[label + "Axis"], features).T
    return np.column_stack([rate, np.degrees(np.arctan2(sin, cos))])


def train(x, y, dev, reference):
    from vision.scene_policy import deprecated

    deprecated("dual_model.train")


def _train_archived(x, y, dev, reference):
    """Stack on cross-fitted predictions. Never give spin a reference delivery."""
    if x.shape[1] != 99 or y.shape != (len(x), 14) or len(x) < 32:
        raise ValueError("Insufficient or malformed training data")
    if not all(np.isfinite(v).all() for v in (x, y, dev, reference)):
        raise ValueError("Non-finite features")
    models = fit_head(x, y)
    held = preliminary(models, dev)[:, :3]
    raw = dev[:, :3]
    # Freeze a dev-only shrinkage for each physical launch estimate.
    choices = np.linspace(0, 1, 11)
    losses = np.stack(
        [np.abs(raw + (held - raw) * b - reference[:, :3]).mean(0) for b in choices]
    )
    blend = choices[losses.argmin(0)]
    cross = np.empty((len(x), 10))
    for fit, predict in KFold(3, shuffle=True, random_state=SEED).split(x):
        cross[predict] = preliminary(fit_head(x[fit], y[fit]), x[predict])
    cross[:, :3] = x[:, :3] + blend * (cross[:, :3] - x[:, :3])
    for name, club in [("launch", False), ("contact", True)]:
        features = spin_input(cross, x, club)
        models[name + "Rate"], models[name + "Axis"] = spin_fits(features, y)
    return models, blend


def save(folder, models, blend, mode, flight_settings):
    data = {}
    for k, (nodes, roots) in models.items():
        data[k + "Nodes"] = nodes
        data[k + "Roots"] = roots
    path = folder / "delivery.npz"
    with path.open("xb") as fp:
        np.savez_compressed(fp, **data)
    files = ["delivery.npz", "ball/precision.pt", "ball/dense-15.pt"]
    manifest = dict(
        version=1,
        mode=mode,
        station="trailArm" if mode == "portrait" else "rear",
        blend=blend.tolist(),
        seed=SEED,
        flight=flight_settings,
        sha256={f: sha(folder / f) for f in files},
    )
    with (folder / "frozen.json").open("x") as fp:
        json.dump(manifest, fp, allow_nan=False, indent=2)


def load(folder, mode):
    params = json.loads((folder / "frozen.json").read_text())
    station = "trailArm" if mode == "portrait" else "rear"
    if (
        params["mode"] != mode
        or params["version"] != 1
        or params.get("station", "rear") != station
    ):
        raise ValueError("Wrong camera model")
    for f in ("delivery.npz", "ball/precision.pt", "ball/dense-15.pt"):
        if sha(folder / f) != params["sha256"][f]:
            raise ValueError("Changed model")
    with np.load(folder / "delivery.npz", allow_pickle=False) as z:
        models = {
            key[:-5]: (z[key], z[key[:-5] + "Roots"])
            for key in z.files
            if key.endswith("Nodes")
        }
    return models, np.array(params["blend"]), params["flight"]


def estimate(x, models, blend, settings):
    head = preliminary(models, x)
    head[:, :3] = x[:, :3] + blend * (head[:, :3] - x[:, :3])
    spin = spin_guess(models, "contact", spin_input(head, x, True))
    launch_only = spin_guess(models, "launch", spin_input(head, x, False))
    projected = np.column_stack([head[:, :3], spin])
    flat = flight(projected)
    tuned = flight(projected, settings)
    # The synthetic targets include wind, terrain and varying aerodynamic settings.
    return np.column_stack([head, spin, flat]), launch_only, tuned
