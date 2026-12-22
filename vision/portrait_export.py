"""Pack frozen trail-arm delivery and contact regressors for PortraitSolver."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import struct
from pathlib import Path

import numpy as np

from vision.dual_model import load
from vision.shot_matrix import CLUBS

MAGIC = b"DTPS0001"
HEADS = tuple(f"target{i}" for i in range(10)) + ("contactRate", "contactAxis")


def _forest(nodes, roots, inputs, axis):
    """Each tree is preorder. Left children occupy the next record."""
    width = 6 if axis else 5
    if (
        nodes.shape != (len(nodes), width)
        or roots.ndim != 1
        or not 1 <= len(roots) <= 4096
        or not np.isfinite(nodes).all()
        or roots.dtype.kind not in "iu"
        or roots[0] != 0
        or np.any(roots[1:] <= roots[:-1])
        or not len(nodes) <= 2**31 - 1
        or roots[-1] >= len(nodes)
    ):
        raise ValueError("Invalid portrait forest")
    split = nodes[:, 0] >= 0
    feature, _, left, right = nodes[split, :4].T
    index = np.flatnonzero(split)
    end = np.r_[roots[1:], len(nodes)][np.searchsorted(roots, index, "right") - 1]
    if (
        np.any(feature >= inputs)
        or np.any(feature != np.floor(feature))
        or np.any(left != index + 1)
        or np.any(right <= left)
        or np.any(right >= end)
        or np.any(right != np.floor(right))
    ):
        raise ValueError("Invalid portrait split")
    # Each record stores a threshold for branches or the prediction at a leaf.
    records = np.zeros(len(nodes), dtype=f"<i4,<i4,<f8{',<f8' if axis else ''}")
    records["f0"] = np.where(split, nodes[:, 0], -1)
    records["f1"][split] = right
    records["f2"] = np.where(split, nodes[:, 1], nodes[:, 4])
    if axis:
        records["f3"] = nodes[:, 5]
    return (
        struct.pack("<II", len(roots), len(nodes))
        + roots.astype("<i4").tobytes()
        + records.tobytes()
    )


def export(folder, destination):
    """Check the frozen detector and model hashes before preparing the bundle."""
    models, blend, _ = load(folder, "portrait")
    if blend.shape != (3,) or not np.all((0 <= blend) & (blend <= 1)):
        raise ValueError("Invalid launch blend")
    out = bytearray(struct.pack("<8s3dI", MAGIC, *blend, len(CLUBS)))
    for name, club in CLUBS.items():
        label = name.encode()
        if len(label) > 8:
            raise ValueError(f"Club name too long {name}")
        out.extend(struct.pack("<8s3d", label, club.loft, club.length, club.mass))
    for i, key in enumerate(HEADS):
        inputs = 99 if 3 <= i < 10 else 19
        out.extend(_forest(*models[key], inputs, key == "contactAxis"))
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_bytes(out)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    export(args.folder, args.destination)
