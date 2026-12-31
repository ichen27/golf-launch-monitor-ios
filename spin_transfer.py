"""Test how a regulation impact model transfers from simulation to measured inputs."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import numpy as np
from sklearn.ensemble import (
    HistGradientBoostingClassifier,
    HistGradientBoostingRegressor,
)
from sklearn.multioutput import MultiOutputRegressor

from vision.curriculum import PAIRS
from vision.paired_contact import direction, unit
from vision.paired_impact import generate


def simulated(count, seed):
    rows = generate(count, seed, extended=True)
    shot = rows["regulation"]
    # Match spin_study.FEATURES. Keep contact labels and spin out of inference.
    features = np.column_stack(
        (
            shot[:, :3],
            rows["speed"] * rows["loss"],
            rows["attack"],
            rows["path"],
            rows["loft"],
            rows["face"] - rows["path"],
        )
    )
    return features, shot[:, 3:], rows["kind"]


def geometry(x):
    """Return a centered impact estimate and motion features for unusual strikes."""
    if (
        x.ndim != 2
        or x.shape[1] != 8
        or not np.isfinite(x).all()
        or np.any(x[:, [0, 3]] <= 0)
    ):
        raise ValueError("Expected eight finite measurements with positive speeds")
    mph, elevation, yaw, head, attack, path, loft, relative = x.T
    if np.any(np.abs(elevation) >= 90):
        raise ValueError("Launch elevation must be between -90 and 90 degrees")
    ball = direction(yaw, elevation)
    club = direction(path, attack)
    normal = direction(path + relative, loft)
    right = unit(np.cross([0, 0, 1], ball))
    up = np.cross(ball, right)
    # Uniform sphere with I=0.4 m R². Angular impulse about the center
    # is the cross product of the contact arm and the linear impulse.
    torque = np.cross(ball, normal)
    rpm = np.linalg.norm(torque, axis=1) * mph * 0.44704 * 2.5 / 0.021335 * 30 / np.pi
    # The simulated tangential impulse lies in the club and launch plane.
    plane = np.cross(club, ball)
    axis = np.rad2deg(np.arctan2((plane * up).sum(1), -(plane * right).sum(1)))
    sine = np.linalg.norm(plane, axis=1)
    features = np.column_stack(
        (
            x,
            sine,
            head * sine,
            mph * sine,
            elevation - attack,
            yaw - path,
            loft - elevation,
            mph / head,
            rpm,
            axis,
            head * np.sin(np.radians(loft - attack)),
            head * np.sin(np.radians(relative)),
        )
    )
    return rpm, axis, features


class Hybrid:
    """Learn when contact deviates from the reported face and substitute a rate."""

    def fit(self, x, y):
        rate, _, features = geometry(x)
        if y.shape != (len(x), 2) or not np.isfinite(y).all():
            raise ValueError("Expected a spin magnitude and axis for each shot")
        unusual = abs(rate - y[:, 0]) > 1.0
        if unusual.all() or not unusual.any():
            raise ValueError("Need both centered and nonstandard contacts in training")
        self.gate = HistGradientBoostingClassifier(max_iter=100, random_state=42).fit(
            features, unusual
        )
        self.fallback = HistGradientBoostingRegressor(
            max_iter=160, random_state=42
        ).fit(features[unusual], y[unusual, 0])
        return self

    def predict(self, x):
        rate, axis, features = geometry(x)
        mask = self.gate.predict(features)
        if mask.any():
            rate[mask] = self.fallback.predict(features[mask]).clip(min=0)
        return np.column_stack((rate, axis))


class MotionSpin:
    """Fit spin components using only launch and observable club motion."""

    @staticmethod
    def features(x):
        if (
            x.ndim != 2
            or not len(x)
            or x.shape[1] != 6
            or not np.isfinite(x).all()
            or np.any(x[:, 3] <= 0)
        ):
            raise ValueError(
                "Expected six finite measurements with positive club speed"
            )
        s, a, b, v, attack, path = x.T
        return np.column_stack(
            (
                x,
                s * np.sin(np.radians(a)),
                s * np.cos(np.radians(a)),
                s / v,
                a - attack,
                b - path,
                v * np.sin(np.radians(a - attack)),
                v * np.sin(np.radians(b - path)),
            )
        )

    def fit(self, x, y, *, copies=20, perturb=True):
        self.features(x)
        if y.shape != (len(x), 2) or not np.isfinite(y).all():
            raise ValueError("Expected a spin magnitude and axis for each shot")
        if np.any(x[:, 0] <= 0) or np.any(y[:, 0] < 0):
            raise ValueError("Expected positive ball speeds and nonnegative spin")
        # Perturb training inputs only. Keep all copies within the training split.
        if copies < 1:
            raise ValueError("Need at least one training copy")
        f = np.tile(x.astype(float), (copies, 1))
        if perturb:
            f += np.random.default_rng(101).normal(size=f.shape) * [5, 2, 3, 5, 2, 3.5]
            f[:, 3] = np.maximum(f[:, 3], 3)
        angle = np.radians(y[:, 1])
        components = y[:, :1] * np.column_stack((np.cos(angle), np.sin(angle)))
        self.model = MultiOutputRegressor(
            HistGradientBoostingRegressor(
                max_iter=100, max_leaf_nodes=15, min_samples_leaf=10, random_state=42
            )
        ).fit(self.features(f), np.tile(components, (copies, 1)))
        return self

    def predict(self, x):
        features = self.features(x)
        if np.any(x[:, 0] <= 0):
            raise ValueError("Expected positive ball speeds")
        p = self.model.predict(features)
        return np.column_stack(
            (np.linalg.norm(p, axis=1), np.degrees(np.arctan2(p[:, 1], p[:, 0])))
        )


def errors(pred, y):
    return np.column_stack(
        (abs(pred[:, 0] - y[:, 0]), abs((pred[:, 1] - y[:, 1] + 180) % 360 - 180))
    )


def summary(pred, y):
    if (
        y.ndim != 2
        or y.shape[1] != 2
        or pred.shape != y.shape
        or not len(y)
        or not np.isfinite([pred, y]).all()
    ):
        raise ValueError("Need complete predictions and references")
    e = errors(pred, y)
    return dict(
        n=len(e),
        mae=e.mean(0).tolist(),
        p90=np.percentile(e, 90, axis=0).tolist(),
        both=int(np.all(e < [100, 1], axis=1).sum()),
    )


def benchmark(model, count, seed):
    x, y, kinds = simulated(count, seed)
    # Illustrative independent measurement errors, in mph and degrees.
    noise = np.random.default_rng(3120).normal(size=x.shape) * [
        3,
        1.5,
        1.5,
        3,
        2,
        2,
        2,
        2,
    ]
    pred = model.predict(x)
    result = {"ideal": summary(pred, y)}
    for name in ("thin", "shank"):
        mask = kinds == name
        result[name] = summary(pred[mask], y[mask])
    for factor in (0.05, 0.1, 1.0):
        measured = x + factor * noise
        measured[:, [0, 3]] = np.maximum(measured[:, [0, 3]], 0.1)
        result[f"noise_{factor}"] = summary(model.predict(measured), y)
    return result


def run():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--reference", type=Path, help="NPZ with x (N,8) and y (N,2) in primary units"
    )
    parser.add_argument(
        "--motion",
        type=Path,
        help="NPZ containing train_x, train_y, test_x, test_y for six-input replay",
    )
    args = parser.parse_args()
    train, labels, _ = simulated(217500, 74101)
    model = Hybrid().fit(train, labels)
    result = {
        name: benchmark(model, n, s)
        for name, n, s in [
            ("development", 17400, 74151),
            ("spin_prior", *PAIRS["spin-prior-eval"][:2]),
            ("transfer", *PAIRS["transfer-test"][:2]),
            ("fresh", 43500, 74191),
        ]
    }
    if args.reference:
        with np.load(args.reference, allow_pickle=False) as data:
            pred = model.predict(data["x"])
            result["reference"] = summary(pred, data["y"])
    test, truth, _ = simulated(43500, 74191)
    checks = {"fresh": (test[:, :6], truth)}
    if args.motion:
        with np.load(args.motion, allow_pickle=False) as data:
            history, targets = data["train_x"], data["train_y"]
            checks["reference"] = (data["test_x"], data["test_y"])

    def score(estimator):
        return {
            name: summary(estimator.predict(x), y) for name, (x, y) in checks.items()
        }

    result["motion_clean"] = score(
        MotionSpin().fit(train[:, :6], labels, copies=1, perturb=False)
    )
    result["motion_noisy"] = score(MotionSpin().fit(train[:, :6], labels, copies=1))
    if args.motion:
        history_model = MotionSpin().fit(history, targets)
        result["motion_history"] = score(history_model)
        # Balance the two sources approximately, then perturb each copy independently.
        repeats = max(1, round(len(train) / len(history)))
        mixed_x = np.vstack((train[:, :6], np.tile(history, (repeats, 1))))
        mixed_y = np.vstack((labels, np.tile(targets, (repeats, 1))))
        mixed_model = MotionSpin().fit(mixed_x, mixed_y, copies=1)
        result["motion_mixed"] = score(mixed_model)
        result["motion_split"] = {
            name: summary(
                np.column_stack(
                    (history_model.predict(x)[:, 0], mixed_model.predict(x)[:, 1])
                ),
                y,
            )
            for name, (x, y) in checks.items()
        }
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    run()
