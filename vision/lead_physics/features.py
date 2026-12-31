"""Check the real Lead Swift proposals without fitting weights or opening test labels."""

import argparse
import importlib
from collections import Counter
from pathlib import Path

import numpy as np

from vision.hybrid import data, experiment

from . import camera, dataset, source


def coverage(proposals, targets):
    """Apply the existing 103-feature Lead training association tolerances."""
    ball, club, moving, approach = targets
    if len(proposals) != len(camera.TICKS):
        raise ValueError("Missing Swift outputs")
    diameter = ball[0, 2]
    result = Counter(
        ball_targets=int(moving.sum()),
        club_targets=int(approach.sum()),
        ball_matches=0,
        club_matches=0,
        clips=1,
        proposals=0,
    )
    for i, candidates in enumerate(proposals):
        seen_ball = seen_club = False
        for row in candidates:
            if (
                len(row) != 107
                or row[0] != i
                or not np.isfinite(row).all()
                or row[3] <= 0
            ):
                raise ValueError("Expected indexed 103-feature Swift candidate")
            _, x, y, size = row[:4]
            result["proposals"] += 1
            if moving[i]:
                tx, ty, d = ball[i]
                if (
                    np.hypot(tx - x, ty - y) <= min(3.5, 0.34 * d)
                    and 0.35 < d / size < 3.2
                ):
                    seen_ball = True
            if (
                approach[i]
                and np.hypot(club[i, 0] - x, club[i, 1] - y) <= 1.18 * diameter
            ):
                seen_club = True
        result["ball_matches"] += int(seen_ball)
        result["club_matches"] += int(seen_club)
    return result


def check(root, measure):
    summary = {"train": Counter(), "dev": Counter()}
    clips = {}
    held = 0
    for folder in sorted(root.iterdir()):
        ident = folder.name
        directory, record = dataset._manifest(root, ident)
        if record["diagnostic"]:
            raise ValueError("Home diagnostics excluded")
        if record["split"] == "test":
            held += 1
            continue
        frames = dataset._frames(directory, record)
        if any(f[k + "_visible"] is None for f in frames for k in ("ball", "club")):
            raise ValueError("Visibility is unverified")
        # As in the archived training interface, address is supplied. The Swift
        # process gets no future locations, impact time, identities or outcomes.
        result = measure(
            dataset.pixels(root, ident),
            np.array(camera.TICKS) / camera.FPS,
            frames[0]["ball_px"],
            frames[0]["readout_s"],
        )
        scores = coverage(result, dataset.review_targets(root, ident))
        clips[ident] = scores
        summary[record["split"]].update(scores)
    if not clips:
        raise ValueError("No eligible training or development sequences")
    return dict(
        summary=summary,
        clips=clips,
        test_excluded=held,
        address="supplied from the synthetic address",
        model_weights_loaded=False,
        review_only=True,
    )


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("source", "clips", "binary", "output"):
        p.add_argument(name, type=Path)
    a = p.parse_args()
    api = source.load(a.source)
    bridge = importlib.import_module(api.__package__ + ".native_detector").bridge
    with bridge(a.binary) as measure:
        stats = check(a.clips, measure)
    experiment.dump(a.output, dict(**stats, bridge_sha256=data.digest(a.binary)))
    print(stats["summary"])


if __name__ == "__main__":
    main()
