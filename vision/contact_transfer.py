"""Evaluate numeric spin transfer across independent contact simulations.

Predictors see only launch speed and angles, club speed, attack, path and
the two strike coordinates. No club identity, face angle, loft or reference
spin enters the inference features. Velocities are mph, angles degrees, and
strike coordinates mm. Compare the same input perturbations within a split.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np
from sklearn.ensemble import ExtraTreesRegressor, HistGradientBoostingRegressor
from sklearn.linear_model import Ridge
from sklearn.multioutput import MultiOutputRegressor
from sklearn.neural_network import MLPRegressor
from sklearn.pipeline import make_pipeline
from sklearn.preprocessing import StandardScaler

from vision.burst_spin import tilt
from vision.strike_panel import CLUBS, COLUMNS, PROFILES, SPLITS

SOURCES = (*PROFILES, "range", "free")
FAMILIES = ("linear", "forest", "boost", "net", "residual")
NOISE = np.array([1.6, 0.9, 0.6, 5, 1.6, 2.1, 5, 7])
CONTACT_SEEDS = {"train": 120000000, "dev": 121000000, "test": 122000000}


HEADER = (
    "seed,club,speed,loft,attack,face,path,side,height,ball,elevation,direction,"
    "rpm,axis,control_ball,control_elevation,control_direction,control_rpm,control_axis"
)


def checked(path, record):
    if hashlib.sha256(path.read_bytes()).hexdigest() != record["sha256"]:
        raise ValueError(f"Checksum mismatch: {path.name}")


def panels(directory, split):
    first, limit = SPLITS[split]
    directory = Path(directory)
    path = directory / "joint" / (split + ".npz")
    desc = json.loads(path.with_suffix(".json").read_text())
    if (
        desc["version"] != "joint-spin-v2"
        or desc["split"] != split
        or desc["first_seed"] != first
        or desc["columns"] != list(COLUMNS)
        or desc["clubs"] != list(CLUBS)
    ):
        raise ValueError("Expected matching joint-spin-v2 manifest")
    checked(path, desc)
    with np.load(path, allow_pickle=False) as archive:
        out = {k: np.asarray(archive[k], float) for k in PROFILES}
        seed = archive["seed"]
        club = archive["club"]
    if (
        not 0 < len(seed) <= limit
        or not np.array_equal(club, np.arange(len(seed)) % len(CLUBS))
        or len(seed) != desc["count"]
        or not np.array_equal(seed, first + np.arange(len(seed)))
    ):
        raise ValueError("Unexpected joint seed range")
    folder = directory / "data"
    desc = json.loads((folder / "manifest.json").read_text())
    if desc["version"] != "paired-contact-v2":
        raise ValueError("Expected paired-contact-v2 manifest")
    record = desc["splits"][split]
    path = folder / (split + ".csv")
    checked(path, record)
    with path.open() as f:
        if f.readline().strip() != HEADER:
            raise ValueError("Unexpected contact columns")
    a = np.loadtxt(path, delimiter=",", skiprows=1, ndmin=2)
    if (
        a.shape != (len(seed), 19)
        or record["count"] != len(seed)
        or record["start"] != CONTACT_SEEDS[split]
        or not np.isfinite(a).all()
        or not np.array_equal(a[:, 1], a[:, 0] % 2)
        or not np.array_equal(a[:, 0], CONTACT_SEEDS[split] + np.arange(len(seed)))
    ):
        raise ValueError("Expected matching sizes and disjoint contact seed ranges")
    for k, i in [("range", 14), ("free", 9)]:
        out[k] = np.c_[a[:, i : i + 3], a[:, [2, 4, 6, 7, 8]], a[:, i + 3 : i + 5]]
    for table in out.values():
        if (
            table.shape != (len(seed), 10)
            or not np.isfinite(table).all()
            or (table[:, [0, 3]] <= 0).any()
            or (table[:, 8] < 0).any()
        ):
            raise ValueError("Invalid numeric impact records")
    return out


def perturb(rows, seed):
    rng = np.random.default_rng(seed)
    x = rows[:, :8] + rng.normal(size=(len(rows), 8)) * NOISE
    x[:, [0, 3]] = np.maximum(x[:, [0, 3]], 1)
    return x


def features(x):
    x = np.asarray(x, float)
    if (
        x.ndim != 2
        or x.shape[1] != 8
        or not np.isfinite(x).all()
        or (x[:, [0, 3]] <= 0).any()
    ):
        raise ValueError("Expected eight finite inputs with positive speeds")
    ball, elev, yaw, club, attack, path, side, height = x.T
    alpha = np.deg2rad(elev - attack)
    beta = np.deg2rad(yaw - path)
    # In-plane velocity and lateral velocity have different spin effects.
    vertical = club * np.sin(alpha)
    lateral = club * np.cos(np.deg2rad(attack)) * np.sin(beta)
    return np.c_[
        x,
        ball / club,
        vertical,
        lateral,
        np.abs(lateral),
        np.abs(side),
        np.abs(height),
        np.hypot(vertical, lateral),
    ]


def components(y):
    angle = np.radians(y[:, 1])
    return y[:, :1] * np.c_[np.cos(angle), np.sin(angle)]


def polar(pair):
    return np.c_[
        np.linalg.norm(pair, axis=1), np.degrees(np.arctan2(pair[:, 1], pair[:, 0]))
    ]


def prior(x):
    # Fixed approximate tangential-impulse baseline. This slope is a training
    # prior in rpm per mph of transverse club motion, not a measured constant.
    angle = tilt(x[:, :3], x[:, 4], x[:, 5])
    return components(np.c_[125 * np.linalg.norm(features(x)[:, 9:11], axis=1), angle])


class SpinModel:
    def __init__(self, family, seed=243):
        self.family = family
        if family == "linear":
            self.estimator = make_pipeline(StandardScaler(), Ridge(alpha=20))
        elif family == "forest":
            self.estimator = ExtraTreesRegressor(
                n_estimators=48, min_samples_leaf=12, n_jobs=2, random_state=seed
            )
        elif family == "boost":
            self.estimator = MultiOutputRegressor(
                HistGradientBoostingRegressor(
                    max_iter=95,
                    max_leaf_nodes=23,
                    l2_regularization=3,
                    early_stopping=False,
                    random_state=seed,
                )
            )
        elif family in ("net", "residual"):
            self.estimator = make_pipeline(
                StandardScaler(),
                MLPRegressor(
                    hidden_layer_sizes=(48, 24),
                    batch_size=512,
                    learning_rate_init=0.003,
                    max_iter=65,
                    n_iter_no_change=7,
                    tol=0.00002,
                    random_state=seed,
                ),
            )
        else:
            raise ValueError("Unknown spin architecture")

    def fit(self, x, y):
        inputs = features(x)
        y = np.asarray(y, float)
        if y.shape != (len(x), 2) or not np.isfinite(y).all() or (y[:, 0] < 0).any():
            raise ValueError("Expected paired nonnegative rates and signed axes")
        target = components(y)
        if self.family == "residual":
            target -= prior(x)
        self.estimator.fit(inputs, target / 3000)
        return self

    def predict(self, x):
        pair = self.estimator.predict(features(x)) * 3000
        if self.family == "residual":
            pair += prior(x)
        return polar(pair)


def measure(p, y):
    p, y = np.asarray(p, float), np.asarray(y, float)
    if (
        p.shape != y.shape
        or p.ndim != 2
        or p.shape[1] != 2
        or not len(p)
        or (p[:, 0] < 0).any()
        or (y[:, 0] < 0).any()
        or not np.isfinite(p).all()
        or not np.isfinite(y).all()
    ):
        raise ValueError("This synthetic benchmark requires complete estimates")
    delta = p - y
    delta[:, 1] = (delta[:, 1] + 180) % 360 - 180
    e = np.abs(delta)
    return dict(
        n=len(e),
        mae=e.mean(0).round(4).tolist(),
        bias=delta.mean(0).round(4).tolist(),
        passes=int((e < [100, 1]).all(1).sum()),
    )


def compare(data, family, source, *, phone=None):
    train = data["train"][source]
    model = SpinModel(family).fit(perturb(train, 5121), train[:, 8:])
    results = dict(family=family, training=source, count=len(train))
    for split, seed in (("dev", 6113), ("test", 7297)):
        results[split] = {}
        for name, table in data[split].items():
            results[split][name] = measure(
                model.predict(perturb(table, seed)), table[:, 8:]
            )
    if phone is not None:
        with np.load(phone, allow_pickle=False) as a:
            x = a["x"]
        results["predictions"] = model.predict(x).tolist()
    return results


def load_splits(directory):
    return {split: panels(directory, split) for split in SPLITS}


def run(directory, family, source, *, phone=None):
    return compare(load_splits(directory), family, source, phone=phone)


def dev_choice(scores, source):
    """Rank within one training source using only its matching dev panel."""

    def loss(row):
        rpm, degrees = row["dev"][source]["mae"]
        return rpm / 100 + degrees

    return min((r for r in scores if r["training"] == source), key=loss)["family"]


def benchmark(directory):
    data = load_splits(directory)
    scores = [compare(data, f, s) for f in FAMILIES for s in SOURCES]
    return dict(
        version="contact-transfer-v2",
        noise_std=NOISE.tolist(),
        dev_choice={s: dev_choice(scores, s) for s in SOURCES},
        scores=scores,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("family", choices=FAMILIES, nargs="?")
    parser.add_argument("source", choices=SOURCES, nargs="?")
    parser.add_argument(
        "--phone", type=Path, help="Private NPZ with x in the same eight-column order"
    )
    args = parser.parse_args()
    if args.family and args.source:
        result = run(**vars(args))
    elif args.family is None and args.phone is None:
        result = benchmark(args.directory)
    else:
        parser.error("Provide both family and source for an individual run")
    print(json.dumps(result, allow_nan=False, indent=2))
