"""Pack the audited 14 single-camera regression forests for the Dimple runtime."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import struct
from pathlib import Path

import numpy as np

from vision.rtx_metrics import DEPTH, FIELDS, TREES, verify
from vision.temporal_stream import checksum, read

MAGIC = b"RTXMEAS1"
VIEWS = ("behind", "trail", "lead")
VISUAL = 108
INPUTS = 1 + 2 * VISUAL


def pack_nodes(model):
    """8 bytes per node, with exact <= comparisons for every float32 input."""
    size = len(model["left"])
    names = ("left", "right", "feature", "cut", "value")
    if not size or any(model[key].shape != (size,) for key in names):
        raise ValueError("Malformed node arrays")
    here = np.arange(size)
    leaf = model["left"] == here
    jump = model["right"] - here
    feature = model["feature"]
    if (
        not np.array_equal(jump == 0, leaf)
        or (model["left"] != here + ~leaf).any()
        or (model["right"] >= size).any()
        or np.any((jump[~leaf] < 2) | (jump[~leaf] > 65535))
        or (feature < 0).any()
        or (feature >= INPUTS).any()
    ):
        raise ValueError("Expected pre-order binary trees")
    # The original cuts are double precision. Round down, never up. A rounded-up
    # cut would change decisions for a float32 input exactly at the next value.
    cut = model["cut"].astype(np.float32)
    higher = cut.astype(np.float64) > model["cut"]
    cut[higher] = np.nextafter(cut[higher], np.float32(-np.inf))
    cut[leaf] = model["value"][leaf]
    if not np.all(np.isfinite(cut)):
        raise ValueError("Non-finite node")
    nodes = np.empty(size, dtype=[("column", "<u2"), ("jump", "<u2"), ("value", "<f4")])
    nodes["column"] = np.where(leaf, 0, feature)
    nodes["jump"] = jump
    nodes["value"] = cut
    return nodes.tobytes()


def pack(view, model):
    clubs = model["clubs"].tolist()
    roots = model["roots"].ravel()
    if (
        view not in VIEWS
        or len(clubs) != 39
        or len(set(clubs)) != len(clubs)
        or not all(isinstance(k, str) and k for k in clubs)
        or model["centers"].shape != (len(clubs), VISUAL)
        or model["baseline"].shape != (len(clubs), len(FIELDS))
        or model["minimum"].shape != (len(FIELDS),)
        or model["maximum"].shape != (len(FIELDS),)
        or (model["minimum"] > model["maximum"]).any()
        or model["roots"].shape != (len(FIELDS), TREES)
        or roots[0] != 0
        or roots[-1] >= len(model["left"])
        or np.any(np.diff(roots) <= 0)
        or int(model["depth"]) != DEPTH
    ):
        raise ValueError("Incompatible single-camera regression schema")
    metadata = {
        "view": view,
        "fields": FIELDS,
        "clubs": clubs,
        "depth": DEPTH,
        "roots": roots.tolist(),
        **{k: model[k].tolist() for k in ("centers", "baseline", "minimum", "maximum")},
    }
    header = json.dumps(metadata, allow_nan=False, separators=(",", ":")).encode()
    return MAGIC + struct.pack("<I", len(header)) + header + pack_nodes(model)


def export(root, destination):
    folder = root / "metrics"
    verify(folder)
    frozen = read(root / "frozen.json")["assets"]
    target = destination / "metrics"
    target.mkdir(parents=True, exist_ok=True)
    for view in VIEWS:
        path = folder / (view + ".npz")
        if checksum(path) != frozen[f"metrics/{path.name}"]:
            raise ValueError("Modified measurement checkpoint")
        with np.load(path, allow_pickle=False) as data:
            blob = pack(view, dict(data))
        (target / (view + ".bin")).write_bytes(blob)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    export(args.root, args.destination)
