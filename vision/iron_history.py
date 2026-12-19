"""Conditional delivery from earlier seven irons and current camera evidence.

Historical spin and replay day observations have no role in the calibration.
"""

import argparse
import json
from pathlib import Path

import numpy as np

from vision.iron_reconstruction import (
    _FIELDS,
    _HIGH,
    _LOW,
    _allowed,
    _bounded,
    _check_id,
    _finite,
    _launch,
)


def _median(x, w):
    order = np.argsort(x)
    return float(x[order[np.searchsorted(np.cumsum(w[order]), w.sum() * 0.5)]])


def history(rows):
    """Use available labels per field instead of filling missing club readings."""
    used = set()
    samples = []
    for r in rows:
        _check_id(r)
        if r["id"] in used:
            raise ValueError("Duplicate historical observation")
        used.add(r["id"])
        launch = _launch(r)
        d = r["delivery"]
        if d["club"] != "7 Iron":
            raise ValueError("Expected seven iron")
        if launch is None or not all(
            _finite(d[k]) for k in ("height", "side", "attack", "path", "face")
        ):
            continue
        v, e = launch
        speed = d["clubSpeed"]
        loft = d["dynamicLoft"]
        samples.append(
            [
                d["side"],
                d["height"],
                d["attack"],
                abs(d["face"] - d["path"]),
                e,
                speed / v
                if _finite(speed) and speed > 0 and 0.8 < v / speed < 1.65
                else np.nan,
                loft - e if _finite(loft) and 0 < loft - e < 14 else np.nan,
            ]
        )
    if len(samples) < 12:
        raise ValueError("Insufficient history")
    return dict(data=np.array(samples), ids=used, through=max(r["day"] for r in rows))


def update(row, optical, archive):
    """Use a bounded local prior. Preserve current path, attack, face and lateral strike."""
    _check_id(row)
    if row["day"] <= archive["through"] or row["id"] in archive["ids"]:
        raise ValueError("Nonhistorical record")
    if row["view"] not in ("behind", "trail"):
        raise ValueError("Unsupported camera")
    if row["id"] != optical["id"]:
        raise ValueError("Inconsistent evidence")
    launch = _launch(row)
    d = optical["delivery"]
    if d is None or launch is None:
        return optical
    if not _allowed(d):
        raise ValueError("Invalid input delivery")
    v, e = launch
    x = archive["data"]
    # Approximate bandwidths in mm and degrees. A single uncertain strike cue
    # cannot force the neighborhood onto one extreme historical observation.
    q = np.array([d["side"], d["height"], d["attack"], abs(d["face"] - d["path"]), e])
    delta = (x[:, :5] - q) / [12, 7, 2.5, 5, 6]
    weights = np.exp(-0.5 * np.sum(np.minimum(9, delta**2), axis=1))
    base = np.array([d[k] for k in _FIELDS], float)
    new = base.copy()
    support = {}
    # Inverse smash is dimensionless. The offset is relative to ball elevation.
    # Bound the influence of either one on an unusual delivery.
    for i, column, limit in [(0, 5, 8), (1, 6, 4), (3, 1, 8)]:
        ok = np.isfinite(x[:, column])
        w = weights[ok]
        if len(w) < 5:
            continue
        effective = w.sum() ** 2 / (w @ w)
        support[_FIELDS[i]] = float(effective)
        location = _median(x[ok, column], w)
        target = location * v if i == 0 else location + e if i == 1 else location
        # Behind already has a launch-conditioned baseline, so count reused
        # launch more conservatively than in the Trail pose reconstruction.
        amount = 0.5 if row["view"] == "behind" else 2 / 3
        amount *= min(1.0, effective / 10)
        new[i] += amount * np.clip(target - base[i], -limit, limit)
    point = _bounded(base, np.clip(new, _LOW, _HIGH))
    return dict(
        id=row["id"],
        delivery=d | dict(zip(_FIELDS, point.tolist(), strict=True)),
        support=support,
    )


def run(root):
    def read(name):
        return json.loads((root / f"{name}.json").read_text())

    archive = history(read("train") + read("dev"))
    fits = read("frozen")
    fits["model"] = dict(through=archive["through"], n=len(archive["data"]))
    fits["combined"] = [
        update(r, optical, archive)
        for r, optical in zip(read("blind"), fits["optics_only"], strict=True)
    ]
    return fits


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    output = run(args.root)
    with args.out.open("x") as f:
        json.dump(output, f, indent=2, allow_nan=False)
