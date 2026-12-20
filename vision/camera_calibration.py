"""Small bounded residual models on native camera returns, for offline comparison."""

from math import cos, radians, sin

import numpy as np

from vision.measurement_score import CONTACT, FIELDS, LAUNCH, SPIN
from vision.shot_matrix import CLUBS

# Maximum change allowed from each native estimate, in the scorecard's units.
CAP = dict(zip(FIELDS, (8, 3, 2, 18, 9, 7, 5, 7, 10, 10, 3500, 30), strict=True))


def features(view, club, raw, values):
    """Only camera observations, available setup and selected equipment."""
    selected = CLUBS[club]
    numbers = {k: item["value"] for k, item in values.items() if k in FIELDS}
    x = [numbers.get(k, 0) for k in FIELDS]
    x += [int(k in numbers) for k in FIELDS]
    speed, elev, direction, head, path, attack, face, loft, toe, height, rpm, axis = x[
        :12
    ]
    nominal = selected.loft
    x += [nominal, nominal**2, selected.speed, selected.mass, club == "Driver"]
    x += [
        speed**2,
        speed * sin(radians(elev)),
        speed * cos(radians(elev)),
        speed * nominal,
        speed * elev,
        speed * direction,
        speed * path,
        head * nominal,
        head * attack,
        head * loft,
        head * toe,
        head * height,
        elev * direction,
        elev * path,
        face - path,
        loft - attack,
        (face - path) / max(loft - attack, 10),
        rpm * sin(radians(axis)),
        rpm * cos(radians(axis)),
        rpm * speed,
        speed / max(head, 30),
    ]
    if view == "behind":
        station = raw.get("station") or []
        if len(station) != 128 or station[38] or station[39]:
            return None
        # Fit residual, track support, camera geometry and independent alternate fit.
        x += station[12:48]
    elif view == "trail":
        motion = raw.get("club") or {}
        track = raw.get("track") or []
        x += [
            motion.get("speedError", 0),
            motion.get("count", 0),
            len(track),
            (raw.get("launch") or {}).get("medianPixelError", 0),
        ]
    elif view == "lead":
        x += [raw.get("ballPx", 0), raw.get("positions", 0), raw.get("headCount", 0)]
    else:
        raise ValueError("unknown camera")
    features = np.array(x, dtype=float)
    return features if np.isfinite(features).all() else None


def _fit(x, y, penalty):
    """Ridge with robust residual weighting. Scale on training rows only."""
    center, spread = x.mean(0), x.std(0)
    spread[spread < 1e-7] = 1
    design = np.column_stack((np.ones(len(x)), np.clip((x - center) / spread, -4, 4)))
    w = np.ones(len(y))
    prior = np.diag([0] + [penalty] * x.shape[1])
    for _ in range(5):
        weighted = design.T * w
        beta = np.linalg.solve(weighted @ design + prior, weighted @ y)
        residual = abs(design @ beta - y)
        w = np.minimum(
            1.0, 1.5 * max(np.median(residual), 1e-5) / np.maximum(residual, 1e-8)
        )
    return dict(center=center.tolist(), spread=spread.tolist(), beta=beta.tolist())


def _estimate(model, x):
    z = np.clip((x - model["center"]) / model["spread"], -4, 4)
    return z @ model["beta"][1:] + model["beta"][0]


def _difference(k, a, b):
    return (a - b + 180) % 360 - 180 if k == "axis_deg" else a - b


def _eligible(field, values):
    if field not in values or values[field]["source"] in ("optical", "projected"):
        return False
    if field in SPIN:
        return values[field]["source"] == "inferred"
    # Never upgrade an unobserved club fallback to an image-supported value.
    return values[field]["source"] in ("image", "unknown")


def examples(rows, field):
    x, y = [], []
    for features, values, reference in rows:
        if features is None or field not in reference or not _eligible(field, values):
            continue
        x.append(features)
        y.append(_difference(field, reference[field], values[field]["value"]))
    return np.asarray(x), np.asarray(y)


def fit(train, dev):
    """Choose regularization and shrinkage on development only, including identity."""
    heads = {}
    for k in FIELDS:
        x, y = examples(train, k)
        z, residual = examples(dev, k)
        if min(len(x), len(z)) < 80:
            continue
        original = abs(residual)
        threshold = (LAUNCH | SPIN | CONTACT).get(k)
        best = original.mean()
        for penalty in (5.0, 50.0, 500.0):
            model = _fit(x, y, penalty)
            delta = np.clip(_estimate(model, z), -CAP[k], CAP[k])
            for scale in (0.5, 1.0):
                error = abs(_difference(k, residual, scale * delta))
                if error.mean() >= best or error.mean() > 0.985 * original.mean():
                    continue
                if np.percentile(error, 95) > 1.05 * np.percentile(original, 95):
                    continue
                if threshold and sum(error <= threshold) < sum(original <= threshold):
                    continue
                best = error.mean()
                heads[k] = dict(model, scale=scale, penalty=penalty, n=len(y))
    return heads


def correct(heads, x, values):
    """Preserve the field set and source tags. No generation on a missed track."""
    result = values.copy()
    if x is None:
        return result
    for field, model in heads.items():
        if not _eligible(field, values):
            continue
        change = np.clip(_estimate(model, x), -CAP[field], CAP[field])
        value = float(values[field]["value"] + model["scale"] * change)
        if field == "axis_deg":
            value = (value + 180) % 360 - 180
        elif field in ("ball_mph", "club_mph", "spin_rpm") and value <= 0:
            continue
        elif field.endswith("_deg") and abs(value) > 180:
            continue
        result[field] = dict(values[field], value=value)
    return result
