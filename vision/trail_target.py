"""Trail address candidates and three-frame selection for the offline ablation."""

import numpy as np

from .indoor_target import caps, geometry
from .transfer_detector import RADIUS, SEEDS, features, learn

OFFSETS = (60, 116, 172)
ARMS = ("base", "room")


def colored_caps(rgb):
    """Trace the upper rim in red excess, including bright and shaded covers."""
    import cv2

    r, g, b = cv2.split(rgb)
    red = cv2.subtract(r, cv2.addWeighted(g, 0.7, b, 0.3, 0))
    red = cv2.GaussianBlur(red, (3, 3), 0.6)
    out = []
    for cut in (55, 85, 115):
        _, _, items, _ = cv2.connectedComponentsWithStats((red >= cut).astype("uint8"))
        for x, y, w, h, count in items[1:]:
            if 6 <= w <= 36 and 0.23 * w <= h <= 1.55 * w and count > 0.39 * w * h:
                out.append((x + (w - 1) / 2, y + (w - 1) / 2, w / 2))
    return np.asarray(out, dtype=np.float32).reshape(-1, 3)


def extract(rgb, view):
    if (
        view not in ("behind", "trail", "lead")
        or rgb.ndim != 3
        or rgb.shape[-1] != 3
        or rgb.dtype != np.uint8
        or min(rgb.shape[:2]) < 80
    ):
        raise ValueError("Expected RGB8 and a known view")
    start = rgb.shape[0] // 2 if view == "behind" else 0
    crop = rgb[start:]
    spots = np.vstack([caps(crop, view), colored_caps(crop)])
    if not len(spots):
        return spots, np.empty((0, 0))
    _, keep = np.unique(np.rint(spots), axis=0, return_index=True)
    spots = spots[np.sort(keep)]
    spots[:, 1] += start
    return spots, np.column_stack([features(rgb, spots), geometry(rgb, spots)])


def examples(rgb, view, center):
    spots, x = extract(rgb, view)
    dist = (
        np.full(len(x), np.inf)
        if center is None
        else np.linalg.norm(spots[:, :2] - center, axis=1)
    )
    use = (dist <= RADIUS) | (dist >= 14)
    return x[use], (dist[use] <= RADIUS).astype("int8")


def train(packs):
    from vision.scene_policy import deprecated

    deprecated("trail_target.train")


def _train_archived(packs):
    # Keep the real budget fixed. Transfer half the rendered weight to the room.
    real = (0.5, packs["real"])
    return {
        arm: [learn(groups, s) for s in SEEDS]
        for arm, groups in (
            ("base", [real, (0.5, packs["indoor"])]),
            ("room", [real, (0.25, packs["indoor"]), (0.25, packs["room"])]),
        )
    }


def consensus(rows):
    """At most one vote per frame. A fleeting highlight needs stronger evidence."""
    if not any(len(a) for a in rows):
        return None
    best = None
    for x, y, r, _ in np.vstack(rows):
        votes = []
        for a in rows:
            near = a[np.hypot(a[:, 0] - x, a[:, 1] - y) <= 4]
            if len(near):
                votes.append(near[near[:, 3].argmax()])
        cx, cy, radius = np.median(np.array(votes)[:, :3], axis=0)
        peak = max(v[3] for v in votes)
        quality = 0.65 * peak + 0.35 * np.mean([v[3] for v in votes])
        bias = np.exp(
            -7 * ((cx / 960 - 0.5) ** 2 + (cy / 540 - 0.65) ** 2)
            - 0.4 * np.log(radius / 8) ** 2
        )
        rank = quality * bias * (0.55 + 0.45 * len(votes) / len(rows))
        if best is None or rank > best["rank"]:
            best = dict(
                point=[float(cx), float(cy)],
                radius=float(radius),
                score=float(quality),
                votes=len(votes),
                rank=float(rank),
            )
    return best if best["rank"] >= 0.18 and best["score"] >= 0.32 else None


def cap_support(rgb, spots, *, orange=False):
    """Measure upper-rim contrast when the iron hides the lower half."""
    import cv2

    angle = np.deg2rad(np.linspace(199, 341, 15))
    xy = np.stack([np.cos(angle), np.sin(angle)], axis=1)
    uv = (
        spots[:, None, None, :2]
        + spots[:, None, None, 2:] * np.array([0.63, 1.3])[None, :, None, None] * xy
    )
    pix = cv2.remap(
        rgb,
        uv.astype(np.float32).reshape(len(spots), -1, 2),
        None,
        cv2.INTER_LINEAR,
        borderMode=cv2.BORDER_REFLECT,
    )
    inner, outer = pix.astype(float).reshape(len(spots), 2, 15, 3).transpose(1, 0, 2, 3)
    if orange:
        # Red excess must fall sharply across the rim, not just be strong inside.
        ci = inner[:, :, 0] - inner[:, :, 1:].max(axis=2)
        co = outer[:, :, 0] - outer[:, :, 1:].max(axis=2)
        return ((ci > 64) & (ci - co > 46)).mean(1)
    white = (
        (inner.min(2) > 180)
        & (np.ptp(inner, axis=-1) < 35)
        & ((inner - outer).mean(2) > 18)
    )
    return white.mean(1)


def cover_scores(p, white, orange, spots):
    """Favor a complete orange rim and abstain on poorly supported neutral blobs."""
    red = np.clip((orange - 0.60) / 0.34, 0, 1)
    red = np.where((spots[:, 2] >= 4) & (spots[:, 1] >= 270), red, 0.0)
    # Keep weak shoe, mat-label and club highlights out of the neutral list.
    neutral = np.where((white >= 0.48) & (p >= 0.64), p, 0.0)
    tinted = np.where((p >= 0.055) & (red > 0), p + 0.79 * (1 - p) * red, 0.0)
    return np.maximum(neutral, tinted)


def locate(frames, models, *, refine=False, combined=False):
    if len(frames) != len(OFFSETS) or any(
        frame.shape != (540, 960, 3) for frame in frames
    ):
        raise ValueError("Need all three 960 by 540 address frames")
    observations = {a: [] for a in models}
    for frame in frames:
        spots, x = extract(frame, "trail")
        support = cap_support(frame, spots) if len(spots) else None
        if refine and len(spots):
            orange = cap_support(frame, spots, orange=True)
        for arm, trees in models.items():
            if not len(x):
                observations[arm].append(np.empty((0, 4)))
                continue
            p = np.median([m.predict_proba(x)[:, 1] for m in trees], axis=0)
            # The selection score is a ranking signal, not a calibrated probability.
            # A near-complete upper arc can rescue a partly hidden white cover.
            strength = np.clip((support - 0.75) * 4, 0, 1)
            p = p + 0.46 * (1 - p) * strength * (p >= 0.055)
            if refine:
                gated = cover_scores(p, support, orange, spots)
                # Keep partial white balls eligible. Apply the new evidence
                # as a bonus to orange covers, not a veto on neutral covers.
                p = np.maximum(p, gated) if combined else gated
            ids = np.flatnonzero(p >= 0.12)
            select = ids[np.argsort(-p[ids], kind="stable")[:36]]
            observations[arm].append(np.column_stack([spots[select], p[select]]))
    return {arm: consensus(rows) for arm, rows in observations.items()}
