"""A small offline detector for a controlled test of synthetic augmentation.

The input is one upright RGB frame. Positions, club data, timing and camera
calibration never reach the patch classifier. Candidate generation is fixed.
"""

import numpy as np

SEEDS = (41, 73, 137)
CUT = 0.50
RADIUS = 3.0


def proposals(rgb):
    """Return [column,row,scale] peaks in the local bright-object response."""
    import cv2

    if (
        rgb.ndim != 3
        or rgb.shape[-1] != 3
        or rgb.dtype != np.uint8
        or min(rgb.shape[:2]) < 40
    ):
        raise ValueError("Expected uint8 RGB image with room for a ball")
    # Includes yellow, orange and white. A dark or blue ball may be missed.
    red, green, blue = np.moveaxis(rgb.astype(np.float32), -1, 0)
    field = 0.54 * red + 0.35 * green + 0.11 * blue
    bank = []
    for scale in (3.5, 5.5, 8.5, 12.0):
        local = cv2.GaussianBlur(field, (0, 0), scale * 0.42)
        broad = cv2.GaussianBlur(field, (0, 0), scale * 1.1)
        bank.append(local - broad)
    best = np.max(bank, axis=0)
    y, x = np.where(
        (best >= 6) & (best >= cv2.dilate(best, np.ones((11, 11), np.uint8)))
    )
    good = (x >= 12) & (y >= 12) & (x < field.shape[1] - 12) & (y < field.shape[0] - 12)
    order = np.argsort(-best[y, x], kind="stable")
    take = order[good[order]][:72]
    x, y = x[take], y[take]
    scale = np.array([3.5, 5.5, 8.5, 12.0])[
        np.argmax(np.array([a[y, x] for a in bank]), axis=0)
    ]
    return np.column_stack([x, y, scale])


def features(rgb, peaks):
    """Radial profiles, colour, local contrast, angular symmetry and edge falloff."""
    import cv2

    if len(peaks) == 0:
        return np.empty((0, 0))
    angles = np.arange(24) * np.pi / 12
    radii = np.array([0, 0.35, 0.60, 0.80, 1.0, 1.20, 1.45, 1.85, 2.2])
    xy = np.stack([np.cos(angles), np.sin(angles)], axis=1)
    coords = (
        peaks[:, None, None, :2]
        + peaks[:, None, None, 2:] * radii[None, :, None, None] * xy
    )
    sample = cv2.remap(
        rgb,
        coords.astype(np.float32).reshape(len(peaks), -1, 2),
        None,
        cv2.INTER_LINEAR,
        borderMode=cv2.BORDER_REFLECT,
    )
    colors = sample.astype(np.float32).reshape(len(peaks), len(radii), 24, 3)
    brightness = colors @ np.array([0.54, 0.35, 0.11], dtype=np.float32)
    inside = colors[:, :3].mean((1, 2))
    outside = colors[:, -2:].mean((1, 2))
    avg = brightness.mean(2)
    delta = brightness[:, :3].mean(1) - brightness[:, -2:].mean(1)
    slope = brightness[:, 2:-1] - brightness[:, 3:]
    return np.column_stack(
        [
            inside,
            outside,
            inside - outside,
            inside.max(1) - inside.min(1),
            avg,
            avg - avg[:, 0:1],
            brightness.std(2),
            np.sort(delta, axis=1)[:, [0, 2, 5, 12, 18, 22, 23]],
            delta.std(1),
            (delta > 12).mean(1),
            (delta > 30).mean(1),
            slope.mean(2),
            slope.std(2),
            np.max(slope, axis=1).mean(1),
            np.argmax(slope, axis=1).std(1),
        ]
    ).astype(np.float32)


def examples(rgb, center):
    peaks = proposals(rgb)
    distance = (
        np.full(len(peaks), np.inf)
        if center is None
        else np.linalg.norm(peaks[:, :2] - center, axis=1)
    )
    selected = (distance <= RADIUS) | (distance >= 14)
    return features(rgb, peaks[selected]), (distance[selected] <= RADIUS).astype(
        np.int8
    )


def learn(groups, seed):
    from vision.scene_policy import deprecated

    deprecated("transfer_detector.learn")


def _learn_archived(groups, seed):
    """Hold tree budget and total weight fixed. Balance within each data source."""
    from sklearn.ensemble import ExtraTreesClassifier

    parts = []
    if not np.isclose(sum(weight for weight, _ in groups), 1):
        raise ValueError("Source weights must sum to one")
    for weight, rows in groups:
        if weight <= 0:
            raise ValueError("Nonpositive source weight")
        usable = [(a, b) for a, b in rows if len(b)]
        if not usable:
            raise ValueError("Empty training source")
        x = np.vstack([a for a, _ in usable])
        y = np.concatenate([b for _, b in usable])
        counts = np.bincount(y, minlength=2)
        if counts.min() == 0:
            raise ValueError("Need positive and negative proposals")
        w = weight * np.array([0.75, 0.25])[y] / counts[y]
        parts.append((x, y, w))
    data, labels, weights = zip(*parts)
    return ExtraTreesClassifier(
        n_estimators=96,
        max_features="sqrt",
        max_depth=12,
        min_samples_leaf=2,
        random_state=seed,
        n_jobs=1,
    ).fit(
        np.vstack(data), np.concatenate(labels), sample_weight=np.concatenate(weights)
    )


def detect(rgb, models):
    """Score the same blind proposals with every model, retaining explicit misses."""
    peaks = proposals(rgb)
    if not len(peaks):
        return {key: None for key in models}
    x = features(rgb, peaks)
    out = {}
    for name, model in models.items():
        scores = model.predict_proba(x)[:, 1]
        best = int(np.argmax(scores))
        out[name] = dict(
            point=peaks[best, :2].tolist(),
            radius=float(peaks[best, 2]),
            score=float(scores[best]),
        )
    return out


def accepted(row):
    return row is not None and np.isfinite(row["score"]) and row["score"] >= CUT


def score(prediction, center, radius=RADIUS):
    """Classify each point, false lock, abstention or quiet frame."""
    if not accepted(prediction):
        return ("quiet" if center is None else "miss"), None
    if center is None:
        return "false", None
    error = float(np.linalg.norm(np.subtract(center, prediction["point"])))
    return ("hit" if error <= radius else "wrong"), error
