"""Report blind ball localization on both orientations of a timed synthetic swing."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import math
from pathlib import Path

import numpy as np

FPS = 240
IMPACT = 2
CENTER = FPS * IMPACT
RADIUS = 12
WINDOW = range(CENTER - RADIUS, CENTER + RADIUS + 1)
CONFIDENCE = 0.18
SIZES = ((1920, 1080), (1080, 1920))


def read_window(movie):
    """Read the protocol window from frame zero, with no truth-based seeking."""
    import cv2

    stream = cv2.VideoCapture(str(movie))
    frames = []
    try:
        if not stream.isOpened() or not math.isclose(
            stream.get(cv2.CAP_PROP_FPS), FPS, abs_tol=0.01
        ):
            raise ValueError("Expected a 240 fps swing video")
        count = int(stream.get(cv2.CAP_PROP_FRAME_COUNT))
        for i in range(WINDOW.stop):
            if not stream.grab():
                raise ValueError(f"Missing frame {i}")
            if i in WINDOW:
                ok, bgr = stream.retrieve()
                if (
                    not ok
                    or bgr.shape[1::-1] not in SIZES
                    or bgr.ndim != 3
                    or bgr.shape[2] != 3
                ):
                    raise ValueError("Expected upright Full HD frames")
                frames.append(cv2.cvtColor(bgr, cv2.COLOR_BGR2RGB))
    finally:
        stream.release()
    return frames, count


def inputs(frames):
    """Keep each display axis and halve dimensions twice without stretching."""
    import cv2

    def half(rgb):
        return cv2.resize(rgb, None, fx=0.5, fy=0.5, interpolation=cv2.INTER_AREA)

    detail = [half(f) for f in frames]
    return detail, np.stack([half(f) for f in detail])


def select(candidates):
    """Keep full-resolution pixels and rank solely by detector confidence."""
    accepted = []
    for x, y, d, p, *_ in candidates:
        if not np.isfinite([x, y, d, p]).all():
            raise ValueError("Non-finite detector output")
        if p >= CONFIDENCE and d > 0:
            # cv2.resize maps centers by (x+0.5)*scale-0.5.
            accepted.append([2 * x + 0.5, 2 * y + 0.5, 2 * d, p])
    return sorted(accepted, key=lambda a: -a[3])


def infer(movie, weights):
    """Run both nets before loading any annotations or projected ball positions."""
    from vision.trajectory import DenseBall, PrecisionNet, detect, load_model, refine

    frames, count = read_window(movie)
    detail, small = inputs(frames)
    dense = weights / "dense-15.pt"
    precision = weights / "precision.pt"
    a = load_model(DenseBall(), dense, "cpu")
    b = load_model(PrecisionNet(), precision, "cpu")
    hits = refine(b, detail, detect(a, small, "cpu"), "cpu")
    h, w = frames[0].shape[:2]
    return dict(
        width=w,
        height=h,
        count=count,
        weights={
            p.name: hashlib.sha256(p.read_bytes()).hexdigest()
            for p in (dense, precision)
        },
        detections=[select(frame) for frame in hits],
    )


def summarize(rows):
    distances = [
        r["center_error_px"] for r in rows if r["visible"] and r["selected"] is not None
    ]
    sizes = [r["diameter_px"] for r in rows if r["visible"]]
    return dict(
        total=len(rows),
        in_frame=sum(r["in_frame"] for r in rows),
        visible=sum(r["visible"] for r in rows),
        candidate_hits=sum(r["candidate_hit"] for r in rows),
        selected_hits=sum(r["selected_hit"] for r in rows),
        within_2px=sum(d <= 2 for d in distances),
        no_reads=sum(r["selected"] is None for r in rows),
        visible_no_reads=sum(r["visible"] and r["selected"] is None for r in rows),
        selected_mae_px=float(np.mean(distances)) if distances else None,
        median_ball_px=float(np.median(sizes)) if sizes else None,
    )


def score(prediction, truth):
    w, h = prediction["width"], prediction["height"]
    if (
        (w, h) not in SIZES
        or (w, h) != (truth["width"], truth["height"])
        or truth["fps"] != FPS
        or truth["impact"] != IMPACT
        or prediction["count"] != len(truth["frames"])
        or len(truth["frames"]) < WINDOW.stop
    ):
        raise ValueError(
            "Video and truth must share dimensions, timebase and frame count"
        )
    rows = []
    for i, candidates in zip(WINDOW, prediction["detections"], strict=True):
        target = truth["frames"][i]
        x, y, d = target["ball"]
        fraction = target["visible"]
        if (
            not np.isfinite([x, y, d, fraction]).all()
            or not 0 <= fraction <= 1
            or (fraction > 0 and d <= 0)
        ):
            raise ValueError(f"Invalid ball label at frame {i}")
        inside = 0 <= x < w and 0 <= y < h and d > 0
        visible = inside and fraction >= 0.5
        chosen = candidates[0] if candidates else None
        errors = [math.hypot(px - x, py - y) for px, py, *_ in candidates]
        rows.append(
            dict(
                frame=i,
                in_frame=inside,
                visible=visible,
                diameter_px=d,
                candidates=len(candidates),
                selected=chosen,
                center_error_px=errors[0] if visible and chosen else None,
                candidate_hit=visible and any(e <= d / 2 for e in errors),
                selected_hit=visible and bool(errors) and errors[0] <= d / 2,
            )
        )
    return dict(
        width=w,
        height=h,
        fps=FPS,
        impact_seconds=IMPACT,
        weights=prediction["weights"],
        all=summarize(rows),
        pre=summarize(rows[:RADIUS]),
        impact=summarize(rows[RADIUS : RADIUS + 1]),
        post=summarize(rows[RADIUS + 1 :]),
        frames=rows,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("movie", "truth", "weights", "output"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    prediction = infer(args.movie, args.weights)
    result = score(prediction, json.loads(args.truth.read_text()))
    with args.output.open("x") as dst:
        json.dump(result, dst, allow_nan=False, indent=2)
        dst.write("\n")
    print(json.dumps(result["post"]))


if __name__ == "__main__":
    main()
