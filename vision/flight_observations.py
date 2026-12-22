"""Learn to score airborne ball candidates and estimate diameter from luma.

The detector sees paired images. Neither the crop generator nor the 3D solver
passes its launch or projected path to the observation model.
"""

import numpy as np

from .flight_optics import MID, REST, VIEWS, local_pair, project


def proposals(base, frame):
    """Find small changes of either polarity against a pre-impact exposure."""
    import cv2

    if (
        base.shape != frame.shape
        or frame.ndim != 2
        or base.dtype != np.uint8
        or frame.dtype != np.uint8
    ):
        raise ValueError("Expected matching luma rasters")
    a, b = (cv2.GaussianBlur(im, (5, 5), 0.85) for im in (base, frame))
    diff = cv2.absdiff(a, b)
    mask = cv2.threshold(diff, 8, 255, cv2.THRESH_BINARY)[1]
    contours = cv2.findContours(mask, cv2.RETR_EXTERNAL, cv2.CHAIN_APPROX_SIMPLE)[0]
    for contour in contours:
        x, y, w, h = cv2.boundingRect(contour)
        area = cv2.contourArea(contour)
        if min(w, h) < 3 or max(w, h) > 46 or max(w, h) > min(w, h) * 2.8 or area < 4:
            continue
        roi = np.s_[y : y + h, x : x + w]
        inside = np.zeros((h, w), np.uint8)
        cv2.drawContours(inside, [contour], -1, 1, -1, offset=(-x, -y))
        delta = diff[roi] * inside
        moment = cv2.moments(delta)
        mass = moment["m00"]
        if mass <= 0:
            continue
        cx, cy = moment["m10"] / mass, moment["m01"] / mass
        diameter = np.sqrt(4 * inside.sum() / np.pi)
        values = frame[roi][inside == 1].astype(float)
        change = values - base[roi][inside == 1]
        xx, yy, xy = (moment[k] / mass for k in ("mu20", "mu02", "mu11"))
        eccentric = np.hypot(xx - yy, 2 * xy) / (xx + yy + 1e-6)
        edges = cv2.arcLength(contour, True)
        features = [
            w,
            h,
            diameter,
            area / (w * h),
            4 * np.pi * area / (edges * edges),
            eccentric,
            cx / (w - 1),
            cy / (h - 1),
            delta.max(),
            mass / len(values),
            np.mean(values),
            np.std(values),
            np.max(values),
            np.mean(change),
            np.std(change),
            np.sum(change) / (np.sum(abs(change)) + 1e-5),
            np.sqrt(xx + yy) / diameter,
        ]
        yield x + cx, y + cy, diameter, features


def fit(seeds):
    from vision.scene_policy import deprecated

    deprecated("flight_observations.fit")


def _fit_archived(seeds):
    """Exposure-matched arms. The dark model sees the same launch count."""
    return fit_groups(optical_groups(seeds))


def optical_groups(seeds):
    """Recreate the paired local exposures in deterministic training order."""
    groups = {"day": [], "mixed": []}
    for seed in seeds:
        for view in VIEWS:
            # Multiple near and far depths, paired with the same geometry.
            for j in (3, 5, 7, 9, 12, 16, 21, 26):
                light = ("day", "dim", "dark")[(seed + j + VIEWS.index(view)) % 3]
                for exposure in sorted({"day", light}):
                    pair = local_pair(seed, view, j, exposure)
                    if pair is None:
                        continue
                    base, image, target = pair
                    for x, y, d, features in proposals(base, image):
                        positive = target is not None and np.hypot(
                            x - target[0], y - target[1]
                        ) <= min(3, 0.29 * target[2])
                        truth = (
                            [target[0] - x, target[1] - y, target[2] / d]
                            if positive
                            else None
                        )
                        if exposure == "day":
                            groups["day"].append((features, truth))
                        if exposure == light:
                            groups["mixed"].append((features, truth))
    return groups


def fit_groups(groups):
    from vision.scene_policy import deprecated

    deprecated("flight_observations.fit_groups")


def _fit_groups_archived(groups):
    from sklearn.ensemble import ExtraTreesClassifier, ExtraTreesRegressor

    result = {}
    for key, rows in groups.items():
        X = np.array([x for x, _ in rows])
        pos = np.array([y is not None for _, y in rows])
        offsets = np.array([y for _, y in rows if y is not None])
        if min(pos.sum(), (~pos).sum()) < 50:
            raise ValueError("Not enough moving disks or negatives")
        opts = dict(
            n_estimators=48, min_samples_leaf=4, max_depth=15, n_jobs=1, random_state=73
        )
        result[key] = (
            ExtraTreesClassifier(**opts).fit(X, pos),
            ExtraTreesRegressor(**opts).fit(X[pos], offsets),
            dict(candidates=len(rows), disks=int(pos.sum())),
        )
    return result


def candidates(camera, ticks, frames):
    """Read all supplied pixels. No hidden search windows or reference crops."""
    base = None
    x0, y0, d0 = project(camera, REST)
    rows = []
    if not np.array_equal(ticks, np.arange(-2, 25)):
        raise ValueError("Require consecutive 240 Hz samples around event")
    for tick, frame in zip(ticks, frames, strict=True):
        if frame.shape != (540, 960) or frame.dtype != np.uint8:
            raise ValueError("Expected native 960 by 540 luma")
        if base is None:
            base = frame.copy()
        if tick < 1:
            continue
        for x, y, d, attrs in proposals(base, frame):
            distance = np.hypot(x - x0, y - y0)
            if (
                max(4, 0.52 * d0) < distance < (tick + 1) * d0 * 10
                and 0.14 * d0 <= d <= 1.95 * d0
            ):
                rows.append((int(tick), x, y, d, attrs))
    return rows, exposure_arm(base)


def exposure_arm(frame):
    """Choose from observed highlights before motion, without light metadata."""
    # A bright upper tail suggests the daylight classifier has support.
    # Fixed for the entire burst to avoid changing thresholds mid-track.
    return "day" if np.percentile(frame[::4, ::4], 98) >= 150 else "mixed"


def observe(offers, model):
    """One candidate per exposure. Swift checks multi-frame consistency."""
    if not offers:
        return []
    classifier, refiner, _ = model
    features = [p[-1] for p in offers]
    probs = classifier.predict_proba(features)[:, 1]
    refine = refiner.predict(features)
    chosen = {}
    for (tick, x, y, d, _), prob, (dx, dy, ratio) in zip(offers, probs, refine):
        if prob < 0.52 or not (-0.5 <= x + dx <= 959.5 and -0.5 <= y + dy <= 539.5):
            continue
        if tick not in chosen or prob > chosen[tick][-1]:
            chosen[tick] = [tick / 240, x + dx, y + dy, d * ratio, prob]
    return [chosen[k] for k in sorted(chosen)]


def mount(token, camera, observations):
    matrix = np.asarray(camera["matrix"])
    p = matrix @ (REST - camera["eye"])
    if (
        not np.allclose(matrix @ matrix.T, np.eye(3), atol=1e-6)
        or np.linalg.det(matrix) < 0
    ):
        raise ValueError("Invalid camera basis")
    if not np.all(np.abs(project(camera, REST)[:2] - MID) <= MID + 0.5):
        raise ValueError("Address outside capture")
    return dict(
        id=token,
        rest=p.tolist(),
        height=camera["eye"][2],
        focal=camera["focal"],
        up=matrix[:, 2].tolist(),
        forward=matrix[:, 0].tolist(),
        observations=observations,
    )
