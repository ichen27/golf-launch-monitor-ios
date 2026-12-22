"""Deprecated archive. Score displayed-frame body landmarks against a separate synthetic answer key."""

import argparse
import json
import math
from pathlib import Path

JOINTS = ("nose",) + tuple(
    side + name
    for side in ("left", "right")
    for name in ("Shoulder", "Elbow", "Wrist", "Hip", "Knee", "Ankle")
)


def _numbers(value, size):
    if (
        not isinstance(value, list)
        or len(value) != size
        or not all(type(n) in (int, float) and math.isfinite(n) for n in value)
    ):
        raise ValueError("Expected finite landmark coordinates")
    return value


def observations(truth, pose, confidence):
    """Index by decoded frame and joint. Omitted keys represent offscreen landmarks."""
    if not 0 < confidence <= 1:
        raise ValueError("Confidence must be in (0, 1]")
    width, height = truth["width"], truth["height"]
    fps = truth["fps"]
    if (width, height) != (pose["width"], pose["height"]) or min(width, height) <= 0:
        raise ValueError("Displayed frame dimensions do not match")
    if (
        not math.isfinite(fps)
        or fps <= 0
        or not pose["frames"]
        or len(truth["frames"]) != pose["decoded"]
    ):
        raise ValueError("Missing frames or inconsistent movie length")
    if (
        pose["hz"] != 60
        or fps not in (60, 120, 240)
        or (
            [f["frame"] for f in pose["frames"]]
            != list(range(0, pose["decoded"], int(fps) // 60))
        )
    ):
        raise ValueError("Expected a complete fixed 60 Hz sample schedule")
    observations = {}
    for sample in pose["frames"]:
        i = sample["frame"]
        if (
            type(i) is not int
            or not math.isfinite(sample["t"])
            or abs(sample["t"] - i / fps) > 0.5 / fps
        ):
            raise ValueError("Sample time disagrees with the fixed-rate answer key")
        people = sample["people"]
        measured = sample["joints"]
        if type(people) is not int or people < 0 or (people != 1 and measured):
            raise ValueError("Ambiguous or missing person cannot supply joints")
        expected = truth["frames"][i]["joints"]
        if not set(JOINTS).issubset(expected):
            raise ValueError("Incomplete body truth")
        for joint in JOINTS:
            target = expected[joint]
            if target is None:
                continue
            x, y = _numbers(target, 2)
            if not (0 <= x < width and 0 <= y < height):
                continue
            # A projected point can be in frame but occluded. Retain those
            # misses instead of silently shrinking the coverage denominator.
            key = (i, joint)
            if joint not in measured:
                observations[key] = (None, None)
                continue
            u, v, c = _numbers(measured[joint], 3)
            if not all(0 <= n <= 1 for n in (u, v, c)):
                raise ValueError(
                    "Expected normalized landmark coordinates and confidence"
                )
            # Vision uses normalized image edges. The renderer indexes centers.
            error = math.hypot(u * width - 0.5 - x, v * height - 0.5 - y)
            observations[key] = (c, error if c >= confidence else None)
    return observations


def _mean(values):
    return sum(values) / len(values) if values else None


def _stats(data):
    errors = [e for _, e in data if e is not None]
    return dict(
        visibleJoints=len(data),
        readJoints=len(errors),
        lowConfidence=sum(c is not None and e is None for c, e in data),
        meanErrorPx=_mean(errors),
    )


def score(truth, pose, confidence=0.5):
    obs = observations(truth, pose, confidence)
    frames = []
    for f in pose["frames"]:
        index = f["frame"]
        sample = [obs[index, j] for j in JOINTS if (index, j) in obs]
        frames.append(dict(frame=index, t=f["t"], people=f["people"], **_stats(sample)))
    full = sum(f["visibleJoints"] == len(JOINTS) for f in frames)
    return dict(
        confidence=confidence,
        total=len(frames),
        fullyInFrame=full,
        truncated=len(frames) - full,
        noPose=sum(f["people"] == 0 for f in frames),
        multiple=sum(f["people"] > 1 for f in frames),
        noReads=sum(f["readJoints"] == 0 for f in frames),
        fullReads=sum(f["readJoints"] == len(JOINTS) for f in frames),
        **_stats(obs.values()),
        joints={
            name: _stats([v for (_, j), v in obs.items() if name == j])
            for name in JOINTS
        },
        frames=frames,
    )


def paired(first, second, confidence=0.5):
    """Compare only jointly observable landmarks and matched decoded times."""
    a, b = first[0], second[0]
    if (
        not a.get("event")
        or any(a.get(k) != b.get(k) for k in ("fps", "impact", "event"))
        or len(a["frames"]) != len(b["frames"])
    ):
        raise ValueError("Expected the same swing and capture times")
    if [f["frame"] for f in first[1]["frames"]] != [
        f["frame"] for f in second[1]["frames"]
    ]:
        raise ValueError("Views have different sample schedules")
    x, y = (observations(t, p, confidence) for t, p in (first, second))
    keys = sorted(x.keys() & y.keys())
    common = [k for k in keys if x[k][1] is not None and y[k][1] is not None]
    return dict(
        confidence=confidence,
        visibleBoth=len(keys),
        readBoth=len(common),
        first=_stats([x[k] for k in keys]),
        second=_stats([y[k] for k in keys]),
        firstMatchedMeanErrorPx=_mean([x[k][1] for k in common]),
        secondMatchedMeanErrorPx=_mean([y[k][1] for k in common]),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("truth", type=Path)
    parser.add_argument("pose", type=Path)
    parser.add_argument(
        "--pair", nargs=2, type=Path, metavar=("OTHER_TRUTH", "OTHER_POSE")
    )
    parser.add_argument("--confidence", type=float, default=0.5)
    args = parser.parse_args()

    def read(paths):
        return tuple(json.loads(p.read_text()) for p in paths)

    first = read((args.truth, args.pose))
    if args.pair:
        report = paired(first, read(args.pair), args.confidence)
    else:
        report = score(*first, args.confidence)
    print(json.dumps(report, allow_nan=False))


if __name__ == "__main__":
    main()
