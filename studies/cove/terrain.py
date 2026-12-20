"""Sample the current Dimple Unity practice map, in yards (east, up, north)."""

import gzip
import json
from pathlib import Path

import numpy as np

ASSETS = Path(__file__).resolve().parents[2] / "Unity" / "Assets"
RES = ASSETS / "Resources"
MODEL = json.loads((RES / "Cove.json").read_text())
BANKS = np.array(MODEL["heights"]).reshape(181, 101)
FIELD = (
    np.frombuffer(
        gzip.decompress((RES / "LinksRange.bytes").read_bytes()), dtype=np.uint8
    )
    .reshape(720, 400, 4)
    .astype(np.float32)
    - 128
) / 32


def smooth(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


def grid(data, u, v):
    u, v = np.clip(u, 0, data.shape[1] - 1.001), np.clip(v, 0, data.shape[0] - 1.001)
    i, j = np.int32(u), np.int32(v)
    a, b = u - i, v - j
    if data.ndim == 3:
        a, b = a[..., None], b[..., None]
    return ((1 - a) * data[j, i] + a * data[j, i + 1]) * (1 - b) + (
        (1 - a) * data[j + 1, i] + a * data[j + 1, i + 1]
    ) * b


def cuts(x, z):
    return np.moveaxis(grid(FIELD, (x + 100) * 2 - 0.5, (340 - z) * 2 - 0.5), -1, 0)


def height(x, z):
    """LinksTerrain.Height and LinksStyle.Bunker for Range, not Pin or Tour."""
    green, sand, _, shore = cuts(x, z)
    d = 1 + sand * 0.22
    lip = smooth(0.85, 1.03, d) * (1 - smooth(1.03, 1.45, d))
    bunker = (
        lip * (0.28 + 0.14 * np.sin(x * 0.84 + z * 0.45))
        - 0.91 * (1 - smooth(0.58, 1.02, d))
    ) * smooth(-0.3, 0.55, green)
    turf = smooth(0, 3.8, green)
    folds = 0.49 * np.sin(0.19 * x + 0.057 * z) + 0.38 * np.sin(0.22 * z - 0.068 * x)
    fan = smooth(3, 26, z + abs(x) * 0.48)
    valley = -7.4 * (1 - np.exp(-0.067 * np.maximum(0, z - 2.5))) + 5.65 * smooth(
        65, 322, z
    )
    banks = grid(BANKS, (x + 100) * 0.5, (340 - z) * 0.5)
    y = valley + fan * (
        banks
        + turf * folds * (0.7 + smooth(26, 78, abs(x)))
        + 0.32 * (1 - turf)
        + bunker
    )
    return -10.3 + (10.3 + y) * smooth(-2.2, 3.95, shore)
