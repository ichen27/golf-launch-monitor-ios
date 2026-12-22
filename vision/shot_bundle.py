"""Package the exact synthetic RGB training inputs."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import zipfile
from pathlib import Path

import numpy as np

from vision.shot_matrix import training_plan as plan


def validate(data, expected):
    if set(data) != {"seeds", "positive", "x", "y"}:
        raise ValueError("Unexpected training fields")
    if not np.issubdtype(data["seeds"].dtype, np.integer) or not np.array_equal(
        data["seeds"], expected
    ):
        raise ValueError("Wrong training split or order")
    x, y, counts = data["x"], data["y"], data["positive"]
    if x.dtype != np.uint8 or x.ndim != 4 or x.shape[1:] != (32, 32, 3) or not len(x):
        raise ValueError("Expected 32 × 32 RGB crops")
    if y.dtype != np.float32 or y.shape != (len(x), 4) or not np.isfinite(y).all():
        raise ValueError("Invalid training targets")
    if (
        counts.shape != (len(expected),)
        or not np.issubdtype(counts.dtype, np.integer)
        or (counts < 0).any()
        or not np.isin(y[:, 0], [0, 1]).all()
        or counts.sum() != y[:, 0].sum()
    ):
        raise ValueError("Inconsistent positive counts")
    return len(x), int(counts.sum())


def package(root, output):
    seeds = [i for i, *_ in plan("train")]
    rows = positive = 0
    # Write only numeric inputs and targets, never copy a working directory.
    with zipfile.ZipFile(output, "x") as archive:
        for start in range(0, len(seeds), 128):
            path = root / "crops" / f"{start:05d}.npz"
            with np.load(path, allow_pickle=False) as data:
                block = {k: data[k] for k in data.files}
            size, hits = validate(block, seeds[start : start + 128])
            rows += size
            positive += hits
            info = zipfile.ZipInfo("data/crops/" + path.name)
            info.compress_type = zipfile.ZIP_DEFLATED
            with archive.open(info, "w") as stream:
                np.savez(stream, **block)
    print(len(seeds), "training clips,", rows, "crops,", positive, "positives")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("output", type=Path)
    a = parser.parse_args()
    package(a.root, a.output)
