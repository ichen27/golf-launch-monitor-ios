"""Deprecated archive. Audit the nine-club numeric spin study with paired, two-axis face contacts."""

import argparse
import json
from collections import Counter

from vision.shot_matrix import FACE_SLOTS, STRIKE_PROFILES, sample

CLUBS = ("7i", "PW", "Driver", "4i", "6i", "9i", "3W", "5i", "8i")
SLOTS = (*FACE_SLOTS, "full", "full")
START = 89_301_200


def rows(count, seed, profile):
    """Yield complete synthetic rows. Identical seeds across profiles are siblings."""
    if type(count) is not int or type(seed) is not int or count <= 0 or seed < 0:
        raise ValueError("Expected a positive count and nonnegative start seed")
    if any(
        seed < base + 1_000_000 and seed + count > base
        for base in (8_000_000, 10_000_000)
    ):
        raise ValueError("Reserved benchmark seed range")
    for i in range(count):
        club = CLUBS[i % len(CLUBS)]
        kind = SLOTS[(i // len(CLUBS)) % len(SLOTS)]
        yield sample(club, kind, seed + i, strike_profile=profile)


def summarize(events):
    grid = [[0] * 3 for _ in range(3)]
    clubs = {name: dict(attempts=0, both=0) for name in CLUBS}
    rejected = Counter()
    for row in events:
        x, h = row["side"], row["height"]
        col = 0 if x < -6 else 2 if x > 6 else 1
        band = 0 if h < -4 else 2 if h > 4 else 1
        grid[band][col] += 1
        entry = clubs[row["club"]]
        entry["attempts"] += 1
        entry["both"] += int(col != 1 and band != 1)
        rejected.update(row.get("rejected", {}))
    return dict(
        attempts=sum(map(sum, grid)),
        lateral=sum(line[0] + line[2] for line in grid),
        vertical=sum(grid[0]) + sum(grid[2]),
        both=sum(c["both"] for c in clubs.values()),
        grid=grid,
        by_club=clubs,
        rejected_proposals=dict(rejected),
    )


def report(count, seed=START):
    return dict(
        study="numeric-face-v1",
        seed=seed,
        rows_per_profile=count,
        columns="heel < -6 mm, center, toe > 6 mm",
        rows="low < -4 mm, middle, high > 4 mm",
        original=summarize(rows(count, seed, None)),
        **{p: summarize(rows(count, seed, p)) for p in STRIKE_PROFILES},
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--count", type=int, default=100_000)
    parser.add_argument("--seed", type=int, default=START)
    args = parser.parse_args()
    try:
        result = report(args.count, args.seed)
    except ValueError as exc:
        parser.error(str(exc))
    print(json.dumps(result, indent=2, allow_nan=False))
