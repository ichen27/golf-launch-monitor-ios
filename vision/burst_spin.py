"""Offline spin priors for primary launch and optional video club readings."""

import numpy as np
from sklearn.ensemble import ExtraTreesRegressor, HistGradientBoostingRegressor

from vision.paired_contact import direction


def tilt(launch, attack, path):
    """Normal to the delivery and launch plane, in the ball's frame."""
    ball = direction(launch[:, 2], launch[:, 1])
    right = direction(launch[:, 2] + 90, np.zeros(len(ball)))
    up = np.cross(ball, right)
    plane = np.cross(direction(path, attack), ball)
    result = np.degrees(np.arctan2((plane * up).sum(1), -(plane * right).sum(1)))
    return np.where(np.linalg.norm(plane, axis=1) < 1e-6, 0, result)


def features(x):
    speed, elevation, yaw = x[:, :3].T
    attack, path = x[:, 4:6].T
    axis = tilt(x, attack, path)
    return np.column_stack(
        (speed, elevation, yaw, abs(yaw), yaw - path, abs(yaw - path), axis, abs(axis))
    )


def check_labels(x, y):
    if (
        y.shape != (len(x), 2)
        or not len(x)
        or not np.isfinite(x).all()
        or not np.isfinite(y).all()
        or np.any(x[:, 0] <= 0)
        or np.any(y[:, 0] < 0)
    ):
        raise ValueError("Need complete training inputs and spin labels")


def launch_features(x, detailed):
    s, e, b = x.T
    if not detailed:
        return np.column_stack((s, e, b, abs(b)))
    path = np.zeros(len(b))
    axis = tilt(x, np.full(len(b), -3.0), path)
    return np.column_stack(
        (
            s,
            e,
            b,
            abs(b),
            s * np.sin(np.radians(e)),
            s * np.sin(np.radians(b)),
            axis,
        )
    )


def fallback_models(x, y):
    """Median of five launch-only candidates chosen on earlier validation data."""
    mirrored = np.vstack((x, x * [1, 1, -1]))
    labels = np.vstack((y, y * [1, -1]))
    for data, target, detail in [
        (mirrored, labels, True),
        (x, y, True),
        (mirrored, labels, False),
    ]:
        tree = HistGradientBoostingRegressor(
            max_iter=65,
            loss="absolute_error",
            max_leaf_nodes=10,
            min_samples_leaf=15,
            random_state=33,
        )
        yield tree.fit(launch_features(data, detail), target[:, 0] / 100), detail
    noisy = np.tile(mirrored.astype(float), (6, 1))
    noisy += np.random.default_rng(925).normal(size=noisy.shape) * [1.6, 0.8, 0.6]
    angle = np.radians(labels[:, 1])
    components = labels[:, :1] * np.column_stack((np.cos(angle), np.sin(angle)))
    for detail in (False, True):
        tree = ExtraTreesRegressor(
            n_estimators=70, min_samples_leaf=4, random_state=100
        )
        yield (
            tree.fit(launch_features(noisy, detail), np.tile(components, (6, 1))),
            detail,
        )


class BurstSpin:
    """Estimate rate with trees and axis from smoothed club delivery.

    Supply training data in spin_study.FEATURES order (first three or six
    columns) and rate/axis labels. Use a fresh batch for each session.
    """

    def fit(self, launch, spin, motion, motion_spin):
        if (
            launch.ndim != 2
            or launch.shape[1] != 3
            or motion.ndim != 2
            or motion.shape[1] != 6
        ):
            raise ValueError(
                "Need launch and motion datasets with three and six columns"
            )
        check_labels(launch, spin)
        check_labels(motion, motion_spin)
        self.launch = list(fallback_models(launch, spin))
        self.motion = ExtraTreesRegressor(
            n_estimators=70, min_samples_leaf=4, random_state=100
        ).fit(features(motion), motion_spin / [100, 1])
        return self

    def predict(self, launch, delivery):
        """Process one chronological session. Use NaN for missing club fields."""
        if (
            launch.ndim != 2
            or launch.shape[1] != 3
            or not len(launch)
            or not np.isfinite(launch).all()
            or np.any(launch[:, 0] <= 0)
        ):
            raise ValueError("Expected complete launches with positive speed")
        if delivery.shape != launch.shape or np.isinf(delivery).any():
            raise ValueError("Expected club speed, attack and path per shot")
        ok = np.isfinite(delivery).all(1)
        rate = np.empty(len(launch))
        if not ok.all():
            predictions = []
            for model, detail in self.launch:
                p = model.predict(launch_features(launch[~ok], detail))
                predictions.append(
                    np.linalg.norm(p, axis=1) if p.ndim == 2 else p * 100
                )
            rate[~ok] = np.maximum(0, np.median(predictions, axis=0))
        if ok.any():
            x = np.column_stack((launch[ok], delivery[ok]))
            rate[ok] = self.motion.predict(features(x))[:, 0] * 100
        # Blend each reading with earlier readings only. This assumes a stable
        # session. A change of player or pose requires restarting the history.
        history = []
        angles = []
        for valid, row in zip(ok, delivery):
            prior = (
                np.median(history, axis=0)
                if len(history) >= 4
                else np.array([-3.0, 0.0])
            )
            angles.append((row[1:] + prior) * 0.5 if valid else prior)
            if valid:
                history.append(row[1:])
        attack, path = np.array(angles).T
        return np.column_stack((rate, tilt(launch, attack, path)))
