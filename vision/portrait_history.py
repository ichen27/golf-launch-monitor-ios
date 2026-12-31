"""Fit private launch-conditioned delivery and spin corrections for shadow replay.

No player, club average or shot identifier enters the estimator. Inputs are
noisy proxies for the three launch measurements and a fallible club selection.
Their error distribution is assumed. A later day of high-speed video paired
with actual shot measurements is needed before enabling any scoring change.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import csv
import hashlib
import json
import struct
from datetime import date
from pathlib import Path

import numpy as np
from sklearn.ensemble import HistGradientBoostingRegressor

from vision.dual_data import METRICS
from vision.dual_model import apply, load, preliminary, spin_guess, spin_input
from vision.portrait_boost import ZONE_CLUB_NOISE, ZONE_NOISE, pack
from vision.portrait_export import _forest
from vision.portrait_residual import LIMITS, MAGIC, WIDTH, choose, residual
from vision.shot_matrix import CLUBS

COLUMNS = (
    "ball_speed_mph",
    "launch_angle_deg",
    "launch_direction_deg",
    "club_speed_mph",
    "dynamic_loft_deg",
    "club_path_deg",
    "face_angle_deg",
    "attack_angle_deg",
    "impact_offset_mm",
    "impact_height_mm",
    "spin_rate_rpm",
    "spin_axis_actual_deg",
)
FIELDS = (
    "ballSpeed",
    "launchAngle",
    "launchDirection",
    "clubSpeed",
    "dynamicLoft",
    "clubPath",
    "faceAngle",
    "attackAngle",
    "impactOffset",
    "impactHeight",
    "spinRate",
    "spinAxisActual",
)
UNITS = np.array([0.44704, 1, 1, 0.44704, 1, 1, 1, 1, 0.001, 0.001, 1, 1])
NAMES = {"PitchingWedge": "PW", "50Wedge": "GW", "SandWedge": "SW", "LobWedge": "LW"}


def example(name, values):
    key = NAMES.get(
        name, name.replace("Iron", "i").replace("Wood", "W").replace("Hybrid", "H")
    )
    vals = np.asarray(values, dtype=float)
    if key not in CLUBS or not np.isfinite(vals[:3]).all() or vals[0] <= 0:
        return None
    if np.isinf(vals).any() or vals[3] <= 0 or vals[10] <= 0:
        raise ValueError("Invalid shot measurements")
    return np.r_[vals, CLUBS[key].loft]


def history(path, cutoff, exclude):
    seen = set()
    examples = []
    with path.open(encoding="utf-8-sig", newline="") as src:
        for row in csv.DictReader(src):
            day = date.fromisoformat(row["activity_date_et"])
            if (
                day >= cutoff
                or day in exclude
                or row["activity"] != "Virtual range"
                or row["reduced_accuracy"] not in ("", "[]")
            ):
                continue
            key = row["shot_key"]
            if not key or key in seen:
                raise ValueError("Invalid shot identity")
            seen.add(key)
            item = example(row["club"], [row[k] or np.nan for k in COLUMNS])
            if item is not None:
                examples.append(item)
    return np.asarray(examples)


def session(path, expected):
    from datetime import datetime
    from zoneinfo import ZoneInfo

    examples = []
    seen = set()
    for row in json.loads(path.read_text())["strokes"]:
        when = datetime.fromisoformat(row["time"])
        if (
            when.tzinfo is None
            or when.astimezone(ZoneInfo("America/New_York")).date() != expected
            or when in seen
        ):
            raise ValueError("Unexpected date or duplicate development shot")
        seen.add(when)
        m = row["measurement"]
        if m.get("reducedAccuracy"):
            continue
        item = example(
            row["club"], np.array([m.get(k) for k in FIELDS], dtype=float) / UNITS
        )
        if item is not None:
            examples.append(item)
    return np.asarray(examples)


def proxies(rows, models, seed):
    # Draw multiple proxy views only after partitioning by date. Treat duplicate
    # views as augmentations, never as independent players or events.
    if len(rows) < 20:
        raise ValueError("Too few measurements")
    rng = np.random.default_rng(seed)
    y = np.repeat(rows[:, :12], 12, axis=0)
    x = np.zeros((len(y), 99))
    x[:, :3] = y[:, :3] + rng.normal(size=(len(y), 3)) * ZONE_NOISE
    x[:, 0] = np.maximum(x[:, 0], 1)
    x[:, 13] = np.repeat(rows[:, 12], 12)
    ids = rng.permutation(len(x))[: int(ZONE_CLUB_NOISE * len(x))]
    x[ids, 13] = x[np.roll(ids, 1), 13]
    delivery = preliminary(models, x)
    # The zone delivery trees see measured launch and selected loft only. Avoid
    # fabricating unavailable camera features for a learned direction correction.
    delivery[:, :3] = x[:, :3]
    spin = spin_guess(models, "contact", spin_input(delivery, x, True))
    return np.c_[delivery, spin], y


def fit(train, dev, folder, destination):
    from vision.scene_policy import deprecated

    deprecated("portrait_history.fit")


def _fit_archived(train, dev, folder, destination):
    models, _, _ = load(folder, "portrait")
    x, y = proxies(train, models, 2111)
    a, b = proxies(dev, models, 2112)
    train_delta = residual(x, y)
    dev_delta = residual(a, b)
    body = bytearray()
    weights = np.zeros(12)
    stats = {}
    for i, limit in enumerate(LIMITS):
        if i < 3:
            body.extend(
                _forest(np.array([[-1, 0, 0, 0, 0]]), np.array([0]), WIDTH, False)
            )
            continue
        valid = np.isfinite(y[:, i])
        keep = np.isfinite(b[:, i])
        if valid.sum() < 12 * 20 or keep.sum() < 12 * 10:
            raise ValueError("Insufficient labels")
        model = HistGradientBoostingRegressor(
            max_iter=55,
            max_leaf_nodes=9,
            max_depth=4,
            min_samples_leaf=45,
            l2_regularization=5,
            learning_rate=0.06,
            early_stopping=False,
            random_state=226 + i,
        )
        model.fit(x[valid].astype("f"), np.clip(train_delta[valid, i], -limit, limit))
        nodes, roots = pack([model])
        raw = apply((nodes, roots), a[keep])[:, 0]
        np.testing.assert_allclose(
            raw, model.predict(a[keep].astype("f")), atol=1e-7, rtol=0
        )
        delta = np.clip(raw, -limit, limit)
        errors = dev_delta[keep, i]
        weights[i] = choose(errors, delta)
        nodes[:, 4] *= weights[i]
        body.extend(_forest(nodes, roots, WIDTH, False))
        stats[METRICS[i]] = dict(
            weight=weights[i],
            n=int(keep.sum() / 12),
            before=float(abs(errors).mean()),
            after=float(abs(errors - weights[i] * delta).mean()),
        )
    payload = struct.pack("<8s12d", MAGIC, *(weights * LIMITS)) + body
    destination.mkdir(parents=True)
    (destination / "PortraitShadow.bin").write_bytes(payload)
    info = dict(
        training=len(train),
        development=len(dev),
        development_proxy=stats,
        sha256=hashlib.sha256(payload).hexdigest(),
    )
    (destination / "study.json").write_text(json.dumps(info, indent=2))
    return info


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("csv", "session", "zone", "out"):
        parser.add_argument(key, type=Path)
    parser.add_argument("--day", type=date.fromisoformat, required=True)
    parser.add_argument(
        "--exclude", action="append", type=date.fromisoformat, default=[]
    )
    args = parser.parse_args()
    print(
        json.dumps(
            fit(
                history(args.csv, args.day, args.exclude),
                session(args.session, args.day),
                args.zone,
                args.out,
            ),
            indent=2,
        )
    )
