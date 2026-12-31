"""Export private train-only BallNet RGB crops from engine-video-v2 movies."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import re
from pathlib import Path

import numpy as np

from vision.engine_video import CLOCK, HEIGHT, WIDTH, verify


def labels(row):
    if (
        row.get("variant") != "engine-video-v2"
        or row.get("split") != "train"
        or not re.fullmatch("[0-9a-f]{20}", row["id"])
    ):
        raise ValueError(
            "Only v2 training rows have usable visibility and split labels"
        )
    frames = np.asarray(row["frames"], dtype=float)
    visible = np.asarray(row["visibility"], dtype=float)
    if (
        frames.ndim != 2
        or frames.shape[1] != 5
        or len(frames) < 120
        or visible.shape != (len(frames),)
        or not np.isfinite(frames).all()
        or not np.isfinite(visible).all()
        or (visible < 0).any()
        or (visible > 1).any()
        or (frames[:, 3] <= 0).any()
    ):
        raise ValueError("Invalid frame geometry or exposure coverage")
    # Pixel centers move by half a pixel before and after a 2x area resize.
    return np.column_stack(
        (
            (frames[:, 1:3] + 0.5) / 2 - 0.5,
            frames[:, 3] / 2,
            visible,
            frames[:, 0] / CLOCK,
        )
    )


def extract(movie, row):
    import cv2

    from vision.color_train import examples

    truth = labels(row)
    verify(movie, [f[0] for f in row["frames"]])
    # Keep the same contact window for whiffs. Their stationary ball is still
    # a detector positive. A whiff is a negative only for an impact classifier.
    window = slice(len(truth) - 63, len(truth) - 33)
    frames = []
    video = cv2.VideoCapture(str(movie))
    try:
        for i in range(window.stop):
            if not video.grab():
                raise ValueError(f"Missing training frame {i} in {movie}")
            if i >= window.start:
                ok, bgr = video.retrieve()
                if not ok or bgr.shape != (HEIGHT, WIDTH, 3):
                    raise ValueError(f"Invalid training frame {i} in {movie}")
                frame = cv2.resize(
                    bgr, (WIDTH // 2, HEIGHT // 2), interpolation=cv2.INTER_AREA
                )
                frames.append(cv2.cvtColor(frame, cv2.COLOR_BGR2RGB))
    finally:
        video.release()
    truth = truth[window]
    x, y = examples(movie, decoded=(frames, None, truth, dict(seed=row["seed"])))
    x, y = x.reshape(-1, 32, 32, 3), y.reshape(-1, 4)
    # As in shot_train, retain airborne examples missed by initial proposals.
    if not row["miss"]:
        indices = [
            i
            for i, (u, v, _, seen, t) in enumerate(truth)
            if t > row["impactSeconds"]
            and seen >= 0.72
            and 16 <= u < 944
            and 16 <= v < 524
        ]
        rng = np.random.default_rng(row["seed"] + 332)
        for i in rng.choice(indices, min(3, len(indices)), replace=False):
            u, v, d = truth[i, :3]
            a, b = np.round([u, v]) + rng.integers(-2, 3, 2) - 0.5
            crop = cv2.getRectSubPix(frames[i], (32, 32), (a, b))
            target = np.array(
                [[1, (u - a) / 4, (v - b) / 4, (d - 11) / 6]], dtype=np.float32
            )
            x = np.concatenate([x, crop[None]])
            y = np.concatenate([y, target])
    return x, y


def export(root, output):
    import cv2

    cv2.setNumThreads(1)
    source = root / "inputs" / "train"
    answers = root / "answers" / "train.jsonl"
    if (
        source.is_symlink()
        or answers.is_symlink()
        or output.resolve().is_relative_to((root / "inputs").resolve())
    ):
        raise ValueError("Keep private training labels outside blind replay inputs")
    output.mkdir(exist_ok=False, parents=True)
    seen = set()
    total = positive = 0
    with answers.open() as rows:
        for line in rows:
            row = json.loads(line)
            code = row["id"]
            movie = source / code / "swing.mp4"
            if code in seen or movie.is_symlink() or movie.parent.is_symlink():
                raise ValueError("Duplicate or linked training movie")
            x, y = extract(movie, row)
            seen.add(code)
            total += len(x)
            positive += int(y[:, 0].sum())
            np.savez(output / f"{code}.npz", x=x, y=y)
    if not seen or not positive:
        raise ValueError("No positive training crops")
    stats = dict(
        clips=len(seen), crops=total, positive=positive, negative=total - positive
    )
    (output / "summary.json").write_text(json.dumps(stats, indent=2) + "\n")
    return stats


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("capture", type=Path)
    p.add_argument("output", type=Path)
    args = p.parse_args()
    print(export(args.capture, args.output))
