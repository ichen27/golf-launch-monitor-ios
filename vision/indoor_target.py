"""Offline candidate generation and active-ball selection for a simulator bay.

All coordinates refer to the supplied upright working raster. The detector
sees only RGB and a camera position, never the marked point or trigger.
"""

import numpy as np

from .transfer_detector import RADIUS, SEEDS, features, learn, proposals

ARMS = ("real", "simple", "indoor")
VIEWS = ("behind", "trail", "lead")


def caps(rgb, view):
    """Find bright ball tops, including partial discs resting against a club.

    Estimate the centre from the top and lateral span. A lower silhouette
    can merge with the clubhead, and the brightest pixel is often high.
    """
    import cv2

    # Favor both white and yellow covers, without requiring neutral illumination.
    field = cv2.addWeighted(rgb[:, :, 0], 0.55, rgb[:, :, 1], 0.45, 0)
    field = cv2.GaussianBlur(field, (3, 3), 0.65)
    candidates = []
    min_width, max_width = {"behind": (5, 25), "trail": (6, 40), "lead": (7, 90)}[view]
    for value in (232, 211, 185, 153, 120):
        _, _, stats, _ = cv2.connectedComponentsWithStats(
            cv2.threshold(field, value, 255, cv2.THRESH_BINARY)[1]
        )
        for x, y, w, h, count in stats[1:]:
            if (
                not min_width <= w <= max_width
                or not 0.24 * w <= h <= 1.6 * w
                or count < 0.38 * w * h
            ):
                continue
            if min(x, y, field.shape[1] - x - w, field.shape[0] - y - h) < 4:
                continue
            # Do not use height alone on a partially occluded silhouette.
            radius = max(0.48 * w, min(0.53 * w, h * 0.49))
            u = x + (w - 1) / 2
            v = y + radius - 0.5
            candidates.append((u, v, radius))
    return np.array(candidates, dtype=np.float32).reshape(-1, 3)


def geometry(rgb, spots):
    """Local top arc, nearby shaft/club contrast, and contact shadow."""
    import cv2

    t = np.arange(24) * np.pi / 12
    r = np.array([0.4, 0.7, 1.18, 1.55, 2.2, 3.2, 4.0], dtype=np.float32)
    xy = np.stack([np.cos(t), np.sin(t)], axis=1)
    uv = (
        spots[:, None, None, :2]
        + spots[:, None, None, 2:] * r[None, :, None, None] * xy
    )
    pix = cv2.remap(
        rgb,
        uv.astype(np.float32).reshape(len(spots), -1, 2),
        None,
        cv2.INTER_LINEAR,
        borderMode=cv2.BORDER_REFLECT,
    )
    field = pix.astype(np.float32).reshape(len(spots), len(r), 24, 3) @ np.array(
        [0.47, 0.42, 0.11], np.float32
    )
    # Raster y increases downward. Top half is more stable during address.
    top = field[:, :, 13:]
    bottom = field[:, :, 1:12]
    edge = top[:, 1] - top[:, 2]
    inner = top[:, :2].mean((1, 2))
    dark = inner[:, None, None] - field[:, 2:]
    contact = bottom[:, 2:4, 2:9]
    return np.column_stack(
        [
            top.mean(2),
            bottom.mean(2),
            top.std(2),
            bottom.std(2),
            top[:, :2].std((1, 2)),
            np.percentile(edge, [10, 50, 90], axis=1).T,
            (edge > 8).mean(1),
            inner - contact.mean((1, 2)),
            contact.std((1, 2)),
            (dark > 80).mean(2),
            np.max(dark, axis=2),
            np.min(dark, axis=2),
            np.ptp(field[:, 2:], axis=2),
        ]
    ).astype(np.float32)


def candidates(rgb, view):
    if (
        view not in VIEWS
        or rgb.dtype != np.uint8
        or rgb.ndim != 3
        or rgb.shape[2] != 3
        or min(rgb.shape[:2]) < 80
    ):
        raise ValueError("Expected an upright RGB8 image and known view")
    start = rgb.shape[0] // 2 if view == "behind" else 0
    roi = rgb[start:]
    spots = np.vstack([caps(roi, view), proposals(roi)])
    if len(spots) == 0:
        return spots, np.empty((0, 0), dtype=np.float32)
    # Multiple cuts of one bright disc must not dominate the training weights.
    _, keep = np.unique(np.rint(spots), return_index=True, axis=0)
    spots = spots[np.sort(keep)]
    matrix = np.column_stack([features(roi, spots), geometry(roi, spots)])
    spots[:, 1] += start
    return spots, matrix


def examples(rgb, view, center):
    spots, x = candidates(rgb, view)
    distance = (
        np.full(len(spots), np.inf)
        if center is None
        else np.linalg.norm(spots[:, :2] - center, axis=1)
    )
    use = (distance <= RADIUS) | (distance >= 14)
    return x[use], (distance[use] <= RADIUS).astype(np.int8)


def fit(packs):
    from vision.scene_policy import deprecated

    deprecated("indoor_target.fit")


def _fit_archived(packs):
    """Train the same classifier and seed schedule on all three mixtures."""
    models = {}
    for arm in ARMS:
        groups = (
            [(1.0, packs["real"])]
            if arm == "real"
            else [(0.5, packs["real"]), (0.5, packs[arm])]
        )
        models[arm] = [learn(groups, seed) for seed in SEEDS]
    return models


def prior(spots, shape, view):
    """Soft framing preference, never a tap or a hard-coded tee coordinate."""
    x = spots[:, 0] / shape[1]
    y = spots[:, 1] / shape[0]
    dy = y - (0.75 if view == "behind" else 0.55)
    return np.exp(-2.8 * (x - 0.5) ** 2 - 2.1 * dy**2)


def predict(rgb, view, models):
    spots, inputs = candidates(rgb, view)
    out = {}
    if not len(spots):
        return {arm: None for arm in models}
    bias = prior(spots, rgb.shape, view)
    for arm, trees in models.items():
        prob = np.median([m.predict_proba(inputs)[:, 1] for m in trees], axis=0)
        # Rank by appearance with a soft location prior. Apply the classifier
        # threshold to the selected point, without treating bias as confidence.
        i = int(np.argmax(prob * bias))
        out[arm] = dict(
            point=spots[i, :2].tolist(), radius=float(spots[i, 2]), score=float(prob[i])
        )
    return out
