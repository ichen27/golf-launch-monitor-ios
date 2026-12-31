"""Offline strike-location sensitivity and transfer study. No app scoring.

Run python -m vision.strike_location for a synthetic ambiguity check. Optionally
pass a local NPZ with train_x, train_y, train_days, test_x, test_y and test_day.
X columns are ball speed (mph), elevation, direction, club speed (mph), attack
and path (degrees). Y contains signed horizontal and vertical offsets (mm).
Use unique unflagged primary references, ISO calendar dates and one later test
day. Use NaN for missing measurements. Zero denotes a measured center strike.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import numpy as np
from scipy.optimize import least_squares
from sklearn.ensemble import ExtraTreesRegressor
from sklearn.linear_model import HuberRegressor, Ridge
from sklearn.multioutput import MultiOutputRegressor
from sklearn.neighbors import KNeighborsRegressor
from sklearn.pipeline import make_pipeline
from sklearn.preprocessing import StandardScaler

from vision.impact import MPH, direction, offset_strike

MODELS = ("ridge", "huber", "knn", "extra", "extra-noise")


def ambiguity():
    """Vary unknown face delivery and rebound while matching the launch vector."""

    def impact(q, offset):
        yaw, loft, cor = q
        normal = direction(yaw, loft)
        right = direction(yaw + 90, 0)
        arm = 0.04 * normal + 0.001 * (
            offset[0] * right + offset[1] * np.cross(normal, right)
        )
        return offset_strike(
            [45, 0, 0], normal, 0.203, [0.0003, 0.0003, 0.00045], arm, cor, 0.22
        )[:2]

    first = [0, 12, 0.8]
    low, high = [-15, -7], [15, 7]
    reference = impact(first, low)[0]
    fit = least_squares(
        lambda q: impact(q, high)[0] - reference,
        first,
        bounds=([-15, 3, 0.65], [15, 25, 0.85]),
    )
    if not fit.success or np.linalg.norm(fit.fun) > 1e-6:
        raise RuntimeError("Could not match the two launch vectors")
    examples = []
    for q, offset in [(first, low), (fit.x.tolist(), high)]:
        v, w = impact(q, offset)
        examples.append(
            dict(
                offset_mm=offset,
                face_loft_restitution=q,
                ball_velocity_mps=v.tolist(),
                rpm=float(np.linalg.norm(w) * 30 / np.pi),
            )
        )
    return dict(club_mph_attack_path=[45 / MPH, 0, 0], examples=examples)


def features(x):
    speed, elevation, direction_deg = x[:, :3].T
    parts = [x, abs(direction_deg), speed * np.sin(np.radians(elevation))]
    if x.shape[1] == 6:
        head, attack, path = x[:, 3:].T
        parts.extend(
            [
                speed / head,
                elevation - attack,
                direction_deg - path,
                abs(direction_deg - path),
                speed / head - np.cos(np.radians(elevation - attack)),
            ]
        )
    return np.column_stack(parts)


def _predict(name, x, y, query):
    if name == "ridge":
        model = make_pipeline(StandardScaler(), Ridge(alpha=20))
    elif name == "huber":
        model = make_pipeline(
            StandardScaler(), MultiOutputRegressor(HuberRegressor(max_iter=500))
        )
    elif name == "knn":
        model = make_pipeline(
            StandardScaler(), KNeighborsRegressor(n_neighbors=min(16, len(x)))
        )
    else:
        model = ExtraTreesRegressor(
            min_samples_leaf=5, n_estimators=100, random_state=117
        )
        if name == "extra-noise":
            # Assumed input errors. Copies never cross a date boundary.
            x, y = np.tile(x, (8, 1)), np.tile(y, (8, 1))
            x += (
                np.random.default_rng(755).normal(size=x.shape)
                * [3, 1.25, 0.75, 6, 3, 3][: x.shape[1]]
            )
            x[:, ::3] = np.maximum(x[:, ::3], 3)
    return model.fit(features(x), y).predict(features(query))


def _fit(x, y, dates, query):
    usable = np.isfinite(x).all(1) & np.isfinite(y).all(1)
    x, y, dates = x[usable], y[usable], dates[usable]
    days = np.unique(dates)
    if len(days) < 2:
        raise ValueError("Need strike references on at least two earlier dates")
    baselines = {
        "center": np.zeros((len(query), 2)),
        "median": np.tile(np.median(y, axis=0), (len(query), 1)),
    }
    output = dict(baselines)
    cv = {}
    for name in MODELS:
        oof = np.empty_like(y)
        for day in days:
            held = dates == day
            oof[held] = _predict(name, x[~held], y[~held], x[held])
        cv[name] = abs(oof - y).mean(0).tolist()
        result = np.full((len(query), 2), np.nan)
        ok = np.isfinite(query).all(1)
        if ok.any():
            result[ok] = _predict(name, x, y, query[ok])
        output[name] = result
    choices = [min(MODELS, key=lambda name: cv[name][j]) for j in range(2)]
    output["selected"] = np.column_stack(
        [output[name][:, j] for j, name in enumerate(choices)]
    )
    return output, dict(
        rows=len(x), days=len(days), validation_mae_mm=cv, selected=choices
    )


def _summary(pred, truth, mask):
    y = truth[mask]
    if not len(y):
        return dict(n=0)
    errors = abs(pred[mask] - y)
    return dict(
        n=len(y),
        mae_mm=errors.mean(0).tolist(),
        p90_mm=np.percentile(errors, 90, axis=0).tolist(),
        within_5mm_both=int((errors <= 5).all(1).sum()),
    )


def compare(train_x, train_y, train_days, test_x, test_y, test_day):
    """Select learned estimates by date; compare with constant controls."""
    history, labels, x, y = [
        np.asarray(a, dtype=float) for a in (train_x, train_y, test_x, test_y)
    ]
    days = np.asarray(train_days, dtype="datetime64[D]")
    held = np.asarray(test_day, dtype="datetime64[D]")
    for a, b in [(history, labels), (x, y)]:
        if a.ndim != 2 or a.shape[1] != 6 or b.shape != (len(a), 2):
            raise ValueError("Expected N by 6 inputs and N by 2 offsets")
        if np.isinf(a).any() or np.isinf(b).any() or (a[:, ::3] <= 0).any():
            raise ValueError("Supply positive speeds and use NaN for missing values")
    if days.shape != (len(history),) or held.ndim or not (days < held).all():
        raise ValueError("Every training date must precede the test date")
    launch, three = _fit(history[:, :3], labels, days, x[:, :3])
    motion, six = _fit(history, labels, days, x)
    known = np.isfinite(y).all(1)
    available = np.isfinite(x[:, :3]).all(1)
    full = np.isfinite(x).all(1)
    rows = {}
    for name in launch:
        mixed = np.where(full[:, None], motion[name], launch[name])
        rows[name] = dict(
            launch=_summary(launch[name], y, known & available),
            motion=_summary(motion[name], y, known & full),
            fallback=_summary(mixed, y, known & available),
        )
    return dict(
        attempts=len(y),
        references=int(known.sum()),
        launch_reads=int(available.sum()),
        motion_reads=int(full.sum()),
        train_launch=three,
        train_motion=six,
        results=rows,
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("replay", type=Path, nargs="?")
    args = p.parse_args()
    results = {"synthetic": ambiguity()}
    if args.replay:
        with np.load(args.replay, allow_pickle=False) as data:
            results["replay"] = compare(
                **{
                    key: data[key]
                    for key in (
                        "train_x",
                        "train_y",
                        "train_days",
                        "test_x",
                        "test_y",
                        "test_day",
                    )
                }
            )
    print(json.dumps(results, indent=2, allow_nan=False))
