"""Fresh nine-club regulation impact splits with matched single/joint strikes."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np

from vision.joint_strikes import CLUBS, rows

SPLITS = {
    "train": (92100000, 100000),
    "dev": (92300000, 10000),
    "test": (92500000, 10000),
}
COLUMNS = (
    "ball",
    "elevation",
    "direction",
    "speed",
    "attack",
    "path",
    "side",
    "height",
    "rpm",
    "axis",
)
PROFILES = ("original", "centered", "challenge")


def panel(split, count):
    seed, limit = SPLITS[split]
    if not 1 <= count <= limit:
        raise ValueError("Count outside reserved split")

    def sample(profile):
        for row in rows(count, seed, profile):
            yield [
                *row["shot"][:3],
                row["speed"],
                row["attack"],
                row["path"],
                row["side"],
                row["height"],
                *row["shot"][3:],
            ]

    data = {
        profile: np.asarray(
            list(sample(None if profile == "original" else profile)), dtype=np.float32
        )
        for profile in PROFILES
    }
    for table in data.values():
        if not np.isfinite(table).all() or not np.array_equal(
            table[:, 3:6], data["original"][:, 3:6]
        ):
            raise ValueError("Mismatched delivery or nonfinite simulator output")
    return dict(
        seed=np.arange(seed, seed + count), club=np.arange(count) % len(CLUBS), **data
    )


def write(directory, split, count=None):
    directory = Path(directory)
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / f"{split}.npz"
    manifest = path.with_suffix(".json")
    if path.exists() or manifest.exists():
        raise FileExistsError("Choose a fresh output directory")
    first, limit = SPLITS[split]
    data = panel(split, limit if count is None else count)
    with path.open("xb") as f:
        np.savez_compressed(f, **data)
    desc = dict(
        version="joint-spin-v2",
        split=split,
        first_seed=first,
        count=len(data["seed"]),
        clubs=CLUBS,
        columns=COLUMNS,
        both={
            key: int(np.all(np.abs(data[key][:, 6:8]) > [6, 4], axis=1).sum())
            for key in PROFILES
        },
        sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
    )
    with manifest.open("x") as f:
        json.dump(desc, f, indent=2)
        f.write("\n")
    return desc


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("split", choices=SPLITS)
    parser.add_argument("--count", type=int)
    print(write(**vars(parser.parse_args())))
