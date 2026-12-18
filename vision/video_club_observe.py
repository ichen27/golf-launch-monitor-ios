"""Sparse shaft directions in the original video pixel space.

Run python -m vision.video_club_observe DATASET observations.json.
The input is the local shortlist, source movies and landmark cache.
Keys are local animation indices. Screen Y increases downward.
No gaps are filled. Confidence is a heuristic, not a probability.
Length is the supported reach in pixels, not club length. Only an explicit
head_x/head_y annotation indicates a visually selected head centre.
Use --review for optional source annotations. See apply_review().
"""

import argparse
import csv
import json
from pathlib import Path

import numpy as np


def _lines(image, background, hand, torso):
    """Find straight edges whose extensions approach the grip."""
    import cv2

    detector = cv2.createLineSegmentDetector(cv2.LSD_REFINE_STD, min(1.0, 80 / torso))
    candidates = []
    for channel in (image, cv2.absdiff(image, background)):
        lines = detector.detect(channel)[0]
        if lines is not None:
            candidates.append(lines.reshape(-1, 2, 2) - hand)
    if not candidates:
        return None
    points = np.concatenate(candidates)
    points = points[np.linalg.norm(points[:, 1] - points[:, 0], axis=1) > 0.32 * torso]
    delta = points[:, 1] - points[:, 0]
    unit = delta / np.linalg.norm(delta, axis=1, keepdims=True)
    # The edge must run out on one side, well beyond the hands.
    unit[(unit * points.mean(axis=1)).sum(1) < 0] *= -1
    normal = np.column_stack((-unit[:, 1], unit[:, 0]))
    offset = (points[:, 0] * normal).sum(1)
    along = np.einsum("nki,ni->nk", points, unit) / torso
    keep = (
        (abs(offset) < 0.21 * torso)
        & (along.min(1) > -0.08)
        & (along.min(1) < 1.6)
        & (along.max(1) > 0.75)
    )
    if not keep.any():
        return None
    # Each edge may be on either side of the shaft centre.
    offsets = offset[keep, None] + np.linspace(-1, 1, 5) * max(1.2, torso * 0.013)
    return (
        np.repeat(unit[keep], 5, axis=0),
        np.repeat(normal[keep], 5, axis=0),
        offsets.ravel(),
    )


def _sample(image, grid):
    import cv2

    return cv2.remap(
        image, grid.astype("f"), None, cv2.INTER_LINEAR, borderMode=cv2.BORDER_REPLICATE
    ).astype(float)


def shaft_ray(image, background, hand, torso):
    """Measure one supported shaft ray, or return None on weak/ambiguous evidence."""
    hand = np.asarray(hand, dtype=float)
    if not np.isfinite(hand).all() or not np.isfinite(torso) or torso < 16:
        return None
    lines = _lines(image, background, hand, torso)
    if lines is None:
        return None
    unit, normal, offset = lines
    origin = hand + normal * offset[:, None]
    distance = np.arange(0.27, 2.68, 0.04)
    centre = origin[:, None, :] + distance[None, :, None] * torso * unit[:, None, :]
    # Reject broad limbs, single-sided edges and static lines. Both flanks
    # must be darker than the centre or both must be brighter.
    span = max(1.85, torso * 0.025)
    flank = normal[:, None, :] * span
    centre_v = _sample(image, centre)
    left = centre_v - _sample(image, centre + flank)
    right = centre_v - _sample(image, centre - flank)
    contrast = np.where(left * right > 0, np.minimum(abs(left), abs(right)), 0)
    bg_line = _sample(background, centre)
    motion = abs(centre_v - bg_line)
    far_left = centre_v - _sample(image, centre + 1.8 * flank)
    far_right = centre_v - _sample(image, centre - 1.8 * flank)
    wider = np.where(
        (left * far_left > 0) & (right * far_right > 0),
        np.minimum(abs(far_left), abs(far_right)),
        0,
    )
    contrast = np.minimum(contrast, wider)
    # Static edge contrast must change at the current position.
    old = bg_line - 0.5 * (
        _sample(background, centre + flank) + _sample(background, centre - flank)
    )
    contrast = np.minimum(contrast, abs((left + right) * 0.5 - old))
    valid = ((centre > span) & (centre < np.array(image.shape[::-1]) - span - 1)).all(2)
    support = np.minimum(contrast, motion) * valid
    strength = np.clip((support - 5) / 25, 0, 1)
    # Require support both near and well past the hands.
    score = strength.sum(1)
    coherent = abs((strength * np.sign(left)).sum(1))
    far = strength[:, distance > 1].sum(1)
    near = strength[:, distance < 1].sum(1)
    eligible = (far >= 7) & (near >= 5) & (coherent >= score * 0.7)
    if not eligible.any():
        return None
    score[~eligible] = 0
    pick = score.argmax()
    second = score[unit @ unit[pick] < 0.97].max(initial=0)
    if score[pick] < 18 or second > 0.78 * score[pick]:
        return None
    direction = unit[pick]
    origin = origin[pick]
    last = np.flatnonzero(strength[pick] > 0.4)
    if len(last) < 3:
        return None
    reach = distance[last[-3]] * torso
    return dict(
        dx=float(direction[0]),
        dy=float(direction[1]),
        hand_x=float(origin[0]),
        hand_y=float(origin[1]),
        confidence=round(min(0.98, 0.55 + (score[pick] - 16) / 50), 4),
        length=round(float(reach), 2),
    )


def observations(movie, row, data):
    """Only evaluate frames with corresponding measured wrist landmarks."""
    import cv2

    start = int(row["source_start"])
    keys = data["frame"] - start
    p = data["obs"][:, :, 3:5]
    if (
        row["timing"] != "encoded_playback"
        or keys.ndim != 1
        or len(keys) < 3
        or keys[0] != 0
        or keys[-1] != int(row["source_end"]) - start
        or keys[-1] + 1 != int(row["frames"])
        or np.any(np.diff(keys) <= 0)
        or p.shape != (len(keys), 33, 2)
    ):
        raise ValueError("Inconsistent source and animation keys")
    top, impact = int(row["top_key"]), int(row["impact_key"])
    if not 0 <= top < impact <= keys[-1] or not np.all(np.isin([top, impact], keys)):
        raise ValueError("Missing or unordered events")
    if not np.isfinite(p[:, [11, 12, 23, 24]]).all((1, 2)).any():
        return []
    torso = np.nanmedian(np.linalg.norm((p[:, 11:13] - p[:, 23:25]).mean(1), axis=1))
    if not np.isfinite(torso) or torso < 16:
        return []
    cap = cv2.VideoCapture(str(movie))
    cap.set(cv2.CAP_PROP_POS_FRAMES, start)
    images = []
    try:
        prev = -1
        for key in keys:
            for _ in range(prev + 1, key):
                if not cap.grab():
                    raise ValueError("Missing video frame")
            good, frame = cap.read()
            if not good:
                raise ValueError("Missing video frame")
            images.append(cv2.cvtColor(frame, cv2.COLOR_BGR2GRAY))
            prev = key
    finally:
        cap.release()
    # Prefer frames near the swing so prolonged address does not bake
    # a stationary shaft into the background.
    ix = np.where((keys > top - 14) & (keys < impact + 15))[0]
    selection = np.rint(np.linspace(ix[0], ix[-1], 11)).astype(int)
    bg = np.median(np.stack([images[i] for i in selection]), 0).astype("uint8")
    results = []
    for i, (key, image) in enumerate(zip(keys, images, strict=True)):
        hand = p[i, 15:17].mean(0)
        if not np.isfinite(hand).all() or key > impact + 15:
            continue
        if key < top - 24 and key % 4:
            continue
        radius = round(2.85 * torso)
        x, y = np.maximum(0, np.round(hand).astype(int) - radius)
        xx, yy = np.round(hand).astype(int) + radius
        if xx <= x or yy <= y or min(image[y:yy, x:xx].shape) < 32:
            continue
        ray = shaft_ray(image[y:yy, x:xx], bg[y:yy, x:xx], hand - [x, y], torso)
        if ray and (key >= top - 12 or ray["dy"] > 0):
            # A crease or highlight tracking a limb is not sufficient evidence.
            core = hand + np.linspace(0.55, 1.65, 16)[:, None] * torso * np.array(
                [ray["dx"], ray["dy"]]
            )
            a, b = (
                p[i, [11, 12, 13, 14, 23, 24, 25, 26]],
                p[i, [13, 14, 15, 16, 25, 26, 27, 28]],
            )
            delta = b - a
            foot = ((core[:, None] - a) * delta).sum(2) / np.maximum(
                (delta**2).sum(1), 1
            )
            gap = np.linalg.norm(
                core[:, None] - a - delta * np.clip(foot, 0, 1)[:, :, None], axis=2
            )
            if np.max((gap < 0.2 * torso).sum(0)) > 10:
                continue
            ray["hand_x"] += float(x)
            ray["hand_y"] += float(y)
            results.append(dict(key=int(key), **ray))
    return results


def apply_review(rays, review, frames):
    """Apply explicit visual vetoes and source-pixel annotations.

    review['reject'][id] is a list of keys or 'all'. A mark gives grip and
    a second visible point on the shaft, optionally the club head centre.
    Use the shaft point for direction even when the head is present because
    the centre of the club head lies off the shaft axis.
    """
    all_ids = set(frames)
    vetoes = review.get("reject", {})
    marks = review.get("marks", {})
    if not (set(vetoes) | set(marks) | set(rays)) <= all_ids:
        raise ValueError("Unknown clip in review")
    reviewed = {}
    for clip, values in rays.items():
        skip = vetoes.get(clip, [])
        if skip != "all" and not set(skip) <= {v["key"] for v in values}:
            raise ValueError(f"Review key missing from detections for {clip}")
        keep = {
            v["key"]: dict(v, source="detector")
            for v in values
            if skip != "all" and v["key"] not in skip
        }
        seen = set()
        for row in marks.get(clip, []):
            key = row["key"]
            if not isinstance(key, int) or not 0 <= key < frames[clip] or key in seen:
                raise ValueError("Invalid or duplicate review key")
            seen.add(key)
            confidence = float(row["confidence"])

            def pixel(name):
                point = np.asarray(row[name], dtype=float)
                if (
                    point.shape != (2,)
                    or not np.isfinite(point).all()
                    or (point < 0).any()
                ):
                    raise ValueError("Invalid annotated pixel")
                return point

            grip = pixel("grip")
            shaft = pixel("shaft") - grip
            length = np.linalg.norm(shaft)
            if length < 4 or not 0 < confidence <= 1:
                raise ValueError("Invalid source direction or confidence")
            dx, dy = shaft / length
            value = dict(
                key=key,
                hand_x=float(grip[0]),
                hand_y=float(grip[1]),
                dx=float(dx),
                dy=float(dy),
                length=float(length),
                confidence=confidence,
                source="manual",
            )
            if "head" in row:
                head = pixel("head")
                if (head - grip) @ shaft <= 0:
                    raise ValueError("Head annotation opposes shaft direction")
                value.update(head_x=float(head[0]), head_y=float(head[1]))
            keep[key] = value
        reviewed[clip] = [keep[i] for i in sorted(keep)]
    return reviewed


def main():
    import cv2

    from vision.video_swing_pose import digest

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--ids", nargs="+")
    parser.add_argument(
        "--review",
        type=Path,
        help="Visual vetoes and two-point annotations in original pixels",
    )
    args = parser.parse_args()
    cv2.setNumThreads(1)
    with (args.root / "delivery/Motion/shortlist.csv").open(newline="") as fp:
        rows = [r for r in csv.DictReader(fp) if r["speed"] == "Real-time"]
    ids = {r["id"] for r in rows}
    if len(ids) != len(rows) or not ids or (args.ids and not set(args.ids) <= ids):
        raise ValueError("Empty shortlist, duplicate or unknown clip ID")
    movies = {}
    for path in (args.root / "source").rglob("*.mp4"):
        if path.name in movies:
            raise ValueError("Ambiguous source filename")
        movies[path.name] = path
    results = {}
    for row in rows:
        key = row["id"]
        if args.ids and key not in args.ids:
            continue
        with np.load(
            args.root / "observations" / (key + ".npz"), allow_pickle=False
        ) as data:
            movie = movies[row["source_file"]]
            if "source_sha" in data and str(data["source_sha"]) != digest(movie):
                raise ValueError(f"Source and landmark cache differ for {key}")
            found = observations(movie, row, data)
        results[key] = found
        print(key, len(found), flush=True)
    if args.review:
        results = apply_review(
            results,
            json.loads(args.review.read_text()),
            {r["id"]: int(r["frames"]) for r in rows},
        )
    args.output.write_text(json.dumps(results, indent=2, allow_nan=False) + "\n")


if __name__ == "__main__":
    main()
