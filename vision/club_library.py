"""Offline shaft motion and departure audit for annotated 30 fps portrait clips.

This measures event timing conditional on a supplied ball center. Never turn
published yardages, clip sections or player averages into shot measurements.
"""

import argparse
import csv
import json
from collections import defaultdict
from dataclasses import dataclass
from pathlib import Path

import numpy as np
from scipy.ndimage import uniform_filter1d


@dataclass(frozen=True)
class Clip:
    movie: Path
    shot: str
    source: str
    event: str
    club: str
    width: int
    height: int
    x: float
    y: float
    impact: int
    frames: int


def _rows(path):
    with Path(path).open(encoding="utf-8-sig", newline="") as f:
        return list(csv.DictReader(f))


def clips(directory, annotations):
    """Join IDs only. Fail closed on repeated events or mismatched sources."""
    root = Path(directory).resolve()
    marks = _rows(annotations)
    indexed = {m["shot_id"]: m for m in marks}
    if not marks or len(indexed) != len(marks):
        raise ValueError("Missing or duplicate starter annotations")
    events = set()
    selected = []
    for row in _rows(root / "Clips.csv"):
        if row["starter_set"] != "True":
            continue
        shot = row["shot_id"]
        mark = indexed.pop(shot, None)
        event = row["event_id"]
        if not mark or not event or mark["event_id"] != event or event in events:
            raise ValueError(f"Missing or repeated event at {shot}")
        events.add(event)
        path = (root / row["file"]).resolve()
        if (
            not path.is_relative_to(root)
            or path.suffix.lower() != ".mp4"
            or path.stem != shot
        ):
            raise ValueError(f"Unexpected clip path at {shot}")
        if (
            row["golfer"] != mark["source"]
            or not mark["group_id"]
            or mark["starter_set"] != "True"
            or row["view"] != mark["view"]
            or row["view"] not in {"down_the_line", "low_down_the_line"}
        ):
            raise ValueError(f"Source or viewpoint mismatch at {shot}")
        clip = Clip(
            path,
            shot,
            mark["group_id"],
            event,
            row["club"],
            int(mark["portrait_width"]),
            int(mark["portrait_height"]),
            float(mark["ball_x_px"]),
            float(mark["ball_y_px"]),
            int(mark["clip_impact_frame"]),
            int(mark["clip_frames"]),
        )
        if not (
            0 <= clip.x < clip.width < clip.height
            and 0 <= clip.y < clip.height
            and 30 <= clip.impact < clip.frames - 4
            and clip.frames <= 600
        ):
            raise ValueError(f"Invalid geometry or timing at {shot}")
        selected.append(clip)
    if indexed:
        raise ValueError("Unmatched starter annotations")
    return selected


def decode(clip):
    """Extract the entire clip, independent of annotated strike time."""
    import cv2

    cap = cv2.VideoCapture(str(clip.movie), cv2.CAP_FFMPEG, [cv2.CAP_PROP_N_THREADS, 1])
    scale = clip.width / 360
    matrix = np.float32(
        [[scale, 0, clip.x - 164 * scale], [0, scale, clip.y - 176 * scale]]
    )
    patches = []
    try:
        if not cap.isOpened() or not 29 <= cap.get(cv2.CAP_PROP_FPS) <= 31:
            raise ValueError(f"Expected 30 fps video at {clip.shot}")
        while True:
            ok, image = cap.read()
            if not ok:
                break
            if len(patches) >= clip.frames or image.shape[:2] != (
                clip.height,
                clip.width,
            ):
                raise ValueError(f"Unexpected frame or resolution at {clip.shot}")
            patch = cv2.warpAffine(
                image,
                matrix,
                (200, 200),
                flags=cv2.INTER_LINEAR | cv2.WARP_INVERSE_MAP,
                borderMode=cv2.BORDER_REPLICATE,
            )
            patches.append(cv2.cvtColor(patch, cv2.COLOR_BGR2GRAY))
    finally:
        cap.release()
    if len(patches) != clip.frames:
        raise ValueError(f"Short clip at {clip.shot}")
    return np.stack(patches)


def _rays():
    # Test lines extending up and left from the turf in this camera view.
    intercept, slope = np.meshgrid(np.arange(88, 190, 3), np.arange(0.1, 1.16, 0.035))
    y = np.arange(9, 116, 3)
    x = np.rint(intercept[..., None] - slope[..., None] * y).astype(int)
    good = x.min(axis=-1) > 5
    return x[good], 176 - y, intercept[good], slope[good]


def motion(patches):
    """Return visual support, shaft intercept and slope for frames 5 through N-4."""
    if (
        patches.ndim != 3
        or patches.shape[1:] != (200, 200)
        or len(patches) < 9
        or patches.dtype != np.uint8
    ):
        raise ValueError("Expected at least nine 200 by 200 grayscale frames")
    x, y, start, slope = _rays()
    a = patches.astype(np.float32)
    # Reject static edges and background exposed by a passing club.
    band = uniform_filter1d(a, 3, axis=2) - uniform_filter1d(a, 19, axis=2)
    current = band[5:-3]
    residual = np.minimum.reduce(
        [np.abs(current), np.abs(current - band[4:-4]), np.abs(current - band[6:-2])]
    )
    energy = uniform_filter1d(np.clip(residual - 2, 0, 25), 5, axis=2)
    # Demand evidence across three shaft segments. A moving ball or hand
    # alone should not support a projected line.
    values = energy[:, y, x]
    curve = np.minimum.reduce([z.mean(axis=2) for z in np.split(values, 3, axis=-1)])
    best = np.argmax(curve, axis=1)
    return curve[np.arange(len(curve)), best], start[best], slope[best]


def departure(patches, dx=0, dy=0, *, stable=True):
    """Check the bright center against the local background across time."""
    grid = np.arange(-16, 17)
    rr = grid[:, None] ** 2 + grid[None, :] ** 2
    close = patches[:, 160 + dy : 193 + dy, 148 + dx : 181 + dx]
    signal = np.percentile(close[:, rr <= 36], 85, axis=1) - np.median(
        close[:, (rr > 81) & (rr <= 256)], axis=1
    )
    prior = np.median(np.stack([signal[:-8], signal[1:-7], signal[2:-6]]), axis=0)
    post = np.median(np.stack([signal[6:-2], signal[7:-1], signal[8:]]), axis=0)
    changed = (prior > 15) & (post < 0.6 * prior)
    if not stable:
        return changed
    # A slow waggle can hide a ball for multiple frames. Require a clean
    # address patch both before the passing shaft and after it exits.
    region = close[:, 7:26, 7:26].astype(np.float32)
    before = np.stack([region[:-8], region[1:-7], region[2:-6]])
    after = np.stack([region[6:-2], region[7:-1], region[8:]])
    steady = np.mean(np.ptp(before, axis=0), axis=(1, 2)) < 10
    clear = np.mean(np.ptp(after, axis=0), axis=(1, 2)) < 14
    return changed & steady & clear


def assess(patches, impact):
    support, start, slope = motion(patches)

    def pick(scores):
        best = int(scores.argmax())
        return best + 5 if scores[best] >= 1.5 else None

    def timely(frame):
        return frame is not None and abs(frame - impact) <= 1

    initial = np.where(departure(patches, stable=False), support, 0)
    combined = np.where(departure(patches), support, 0)
    frame = pick(combined)
    # Stop at t-6 so the 3-frame lookahead ends well before impact.
    before = impact - 10  # scores[0] corresponds to frame 5
    if not 0 < before < len(combined) or impact >= len(patches) - 4:
        raise ValueError("Impact marker outside scoring window")
    return {
        "shaft_only": timely(pick(support)),
        "shaft_early": pick(support[:before]) is not None,
        "initial": timely(pick(initial)),
        "initial_early": pick(initial[:before]) is not None,
        "timely": timely(frame),
        "early": pick(combined[:before]) is not None,
        "missing": frame is None,
        "stable": timely(frame)
        and all(
            timely(pick(np.where(departure(patches, dx, dy), support, 0)))
            for dx, dy in ((0, 2), (0, -2), (2, 0), (-2, 0))
        ),
        "frame": frame,
        "intercept": int(start[frame - 5]) if frame is not None else None,
        "slope": float(slope[frame - 5]) if frame is not None else None,
    }


def summarize(rows):
    metrics = (
        "shaft_only",
        "shaft_early",
        "initial",
        "initial_early",
        "timely",
        "early",
        "missing",
        "stable",
    )

    def counts(group):
        return {"n": len(group), **{k: sum(r[k] for r in group) for k in metrics}}

    groups = {}
    for key in ("source", "club"):
        buckets = defaultdict(list)
        for row in rows:
            buckets[row[key]].append(row)
        groups[key] = {name: counts(items) for name, items in buckets.items()}
    return {"all": counts(rows), **groups}


def evaluate(clip):
    return dict(
        shot=clip.shot,
        event=clip.event,
        source=clip.source,
        club=clip.club,
        impact=clip.impact,
        **assess(decode(clip), clip.impact),
    )


def main():
    from concurrent.futures import ThreadPoolExecutor

    import cv2

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("library", type=Path)
    parser.add_argument("starter", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    items = clips(args.library, args.starter)
    cv2.setNumThreads(1)
    with ThreadPoolExecutor(max_workers=2) as pool:
        rows = list(pool.map(evaluate, items))
    result = summarize(rows)
    with args.output.open("x", encoding="utf-8") as f:
        json.dump({"summary": result, "clips": rows}, f, indent=2, allow_nan=False)
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
