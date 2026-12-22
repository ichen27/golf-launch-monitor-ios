"""Export the frozen camera classifiers without sklearn or pickle at runtime.

RTG1 stores little-endian position, input width, tree count, node count and
threshold. A preorder node stores feature, right child and float64 cutoff.
A leaf uses two -1 sentinels and its strike probability. All left children
are implicit. Preserve the trained forest's original summation order.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import struct
from pathlib import Path

import numpy as np

from vision.temporal_features import HISTORY, STATES, STRIKE
from vision.temporal_stream import checksum

VIEWS = ("behind", "trail", "lead")
HEADER = struct.Struct("<4sIIIId")
NODE = struct.Struct("<iid")
TREES = 48


def encode(trees, view, single, threshold):
    width = 33 if single else (len(HISTORY) + 3) * 33
    if len(trees) != TREES or not 0 < threshold <= 1:
        raise ValueError("Invalid trigger ensemble")
    packed = []

    for tree in trees:
        if (
            tree.ndim != 2
            or tree.shape[1] != 4 + len(STATES)
            or not np.isfinite(tree).all()
            or not np.equal(tree[:, :3], np.floor(tree[:, :3])).all()
        ):
            raise ValueError("Malformed trigger nodes")

        def emit(i, depth):
            if i >= len(tree) or depth > 16:
                raise ValueError("Trigger tree exceeds bounds")
            left, right, feature = map(int, tree[i, :3])
            if left == right == -1:
                probs = tree[i, 4:]
                if np.min(probs) < 0 or np.max(probs) > 1 or abs(sum(probs) - 1) > 1e-6:
                    raise ValueError("Invalid leaf distribution")
                packed.append(NODE.pack(-1, -1, probs[STRIKE]))
                return i + 1
            if (
                left != i + 1
                or not left < right < len(tree)
                or not 0 <= feature < width
            ):
                raise ValueError("Invalid split node")
            at = len(packed)
            packed.append(None)
            if emit(left, depth + 1) != right:
                raise ValueError("Misaligned subtree")
            pivot = len(packed)
            end = emit(right, depth + 1)
            # Multiple states can have the same strike probability. A constant
            # subtree is exactly equivalent to one leaf for this binary output.
            if (
                pivot == at + 2
                and len(packed) == pivot + 1
                and packed[at + 1] == packed[pivot]
            ):
                packed[at:] = [packed[pivot]]
            else:
                packed[at] = NODE.pack(feature, pivot, tree[i, 3])
            return end

        if emit(0, 0) != len(tree):
            raise ValueError("Unreachable trigger nodes")
    header = HEADER.pack(
        b"RTG1", VIEWS.index(view), width, TREES, len(packed), threshold
    )
    return header + b"".join(packed)


def encode_registration(data, view):
    """Aligned classifier. Preserve input standardization and the fitted intercept."""
    threshold = float(data["threshold"])
    mean, scale, weights = (data[key] for key in ("mean", "scale", "weights"))
    if (
        data["threshold"].ndim != 0
        or not 0 < threshold <= 1
        or mean.shape != (41,)
        or scale.shape != (41,)
        or weights.shape != (42,)
        or not np.all(scale > 0)
        or not all(np.isfinite(x).all() for x in (mean, scale, weights))
    ):
        raise ValueError("Invalid aligned classifier")
    return struct.pack(
        "<4sI125d", b"RTR1", VIEWS.index(view), threshold, *mean, *scale, *weights
    )


def export(root, dest):
    assets = json.loads((root / "frozen.json").read_text())["assets"]

    def checked(path):
        if checksum(path) != assets[path.relative_to(root).as_posix()]:
            raise ValueError(f"Changed frozen trigger asset {path.name}")
        return path

    folder = dest / "temporal"
    folder.mkdir(parents=True, exist_ok=True)
    for view in VIEWS:
        with np.load(
            checked(root / "register" / f"{view}.npz"), allow_pickle=False
        ) as data:
            body = encode_registration(data, view)
        (folder / f"{view}-register.bin").write_bytes(body)
        src = root / "temporal" / view
        thresholds = json.loads(checked(src / "thresholds.json").read_text())
        for model in ("temporal", "single"):
            with np.load(checked(src / f"{model}.npz"), allow_pickle=False) as data:
                trees = [data[str(i)] for i in range(len(data.files))]
            body = encode(
                trees, view, model == "single", thresholds[model]["threshold"]
            )
            (folder / f"{view}-{model}.bin").write_bytes(body)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("dest", type=Path)
    args = parser.parse_args()
    export(args.root, args.dest)


if __name__ == "__main__":
    main()
