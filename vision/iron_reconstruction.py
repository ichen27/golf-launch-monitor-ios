"""Offline inverse delivery for a right-handed seven iron. All outputs inferred."""

import argparse
import json
import math
from datetime import date
from pathlib import Path

import numpy as np
from scipy.optimize import least_squares

from vision.engine_video import DELIVERY

_FIELDS = ("clubSpeed", "dynamicLoft", "side", "height")
_LOW = (15, 4, -32, -17)
_HIGH = (135, 67, 32, 17)


def _finite(v):
    return type(v) in (int, float) and math.isfinite(v)


def _allowed(d):
    return (
        isinstance(d, dict)
        and d.get("club") == "7 Iron"
        and all(_finite(d.get(k)) for k in DELIVERY)
        and all(
            lo <= d[k] <= hi for k, lo, hi in zip(_FIELDS, _LOW, _HIGH, strict=True)
        )
        and -15 <= d["attack"] <= 12
        and max(abs(d["face"]), abs(d["path"])) <= 20
        and math.hypot(d["side"] / 32, d["height"] / 17) <= 1.04
    )


def _projection(loft, attack, relative_face):
    a, b, c = map(math.radians, (loft, attack, relative_face))
    return math.sin(a) * math.sin(b) + math.cos(a) * math.cos(b) * math.cos(c)


def _forward(x, d, coeff):
    speed, loft, toe, high = x
    centered, lateral_loss, vertical_loss, shear, gear = coeff
    cosine = _projection(loft, d["attack"], d["face"] - d["path"])
    transfer = (
        centered - lateral_loss * (toe / 25) ** 2 - vertical_loss * (high / 14) ** 2
    )
    return np.array(
        [speed * transfer * cosine, loft - shear * (loft - d["attack"]) + gear * high]
    )


def _launch(row):
    if set(row) - {"delivery", "launch", "id", "day", "view", "trace"}:
        raise ValueError("Unexpected input. Keep labels and spin outside inference.")
    if set(row.get("delivery") or {}) - {"club", *DELIVERY}:
        raise ValueError("Unexpected delivery field")
    ball = row["launch"]
    if ball is None:
        return None
    if set(ball) - {"speed", "loft", "direction"}:
        raise ValueError("Expected ball launch only")
    v, e = ball.get("speed"), ball.get("loft")
    if not (_finite(v) and 0 < v <= 200 and _finite(e) and -10 <= e < 80):
        return None
    return np.array([v, e])


def _check_id(row):
    if (
        not isinstance(row["id"], str)
        or not row["id"].strip()
        or date.fromisoformat(row["day"]).isoformat() != row["day"]
    ):
        raise ValueError("Need event ID and recording day")


def calibrate(rows, development):
    """Fit two launch relations from earlier monitor measurements, without spin."""
    valid = []
    seen = set()
    for row in rows:
        _check_id(row)
        if row["id"] in seen:
            raise ValueError("Duplicate calibration event")
        seen.add(row["id"])
        y = _launch(row)
        d = row["delivery"]
        if y is not None and _allowed(d):
            valid.append(([d[k] for k in _FIELDS], d, y))
    if len(valid) < 12:
        raise ValueError("Too few valid historical strikes")
    # Regularize weakly identified losses toward nonnegative offset penalties.
    center = np.array([1.51, 0.07, 0.10, 0.18, 0.12])
    scale = np.array([0.06, 0.06, 0.06, 0.04, 0.06])

    def residual(p):
        return np.concatenate(
            [(p - center) / scale]
            + [(_forward(x, d, p) - y) / [4, 1] for x, d, y in valid]
        )

    fit = least_squares(
        residual,
        center,
        bounds=([1.25, 0, 0, 0.05, 0], [1.7, 0.24, 0.25, 0.32, 0.30]),
        loss="soft_l1",
    )
    if not fit.success:
        raise RuntimeError("Launch calibration failed")
    # Shrink toward the prior using later historical days. Never use spin or
    # the phone replay to select the regularization strength.
    through = max(r["day"] for r in rows)
    hold = []
    for row in development:
        _check_id(row)
        if row["id"] in seen or row["day"] <= through:
            raise ValueError("Overlapping development data")
        seen.add(row["id"])
        y = _launch(row)
        d = row["delivery"]
        if y is not None and _allowed(d):
            hold.append(([d[k] for k in _FIELDS], d, y))
    if not hold:
        raise ValueError("No eligible development deliveries")

    def error(alpha):
        p = (1 - alpha) * center + alpha * fit.x
        return float(
            np.mean([np.abs(_forward(x, d, p) - y) / [4, 1] for x, d, y in hold])
        )

    strength = min([i / 5 for i in range(6)], key=error)
    return dict(
        coeff=((1 - strength) * center + strength * fit.x).tolist(),
        fitted=fit.x.tolist(),
        strength=strength,
        n=len(valid),
        development_n=len(hold),
        through=max(r["day"] for r in development),
        ids=sorted(seen),
    )


def _bounded(base, attempt):
    # Stop at the face boundary along the update. Do not rotate the contact point.
    def inside(x):
        return math.hypot(x[2] / 32, x[3] / 17) <= 1.04

    if inside(attempt):
        return attempt
    lo, hi = 0.0, 1.0
    for _ in range(40):
        mid = (lo + hi) * 0.5
        if inside(base + mid * (attempt - base)):
            lo = mid
        else:
            hi = mid
    return base + lo * (attempt - base)


def reconstruct(row, model, *, motion=None, face=None, use_trace=True, constrain=True):
    """Keep path, attack and face fixed. Estimate speed, loft and two face coordinates."""
    _check_id(row)
    if row["day"] <= model["through"] or row["id"] in model["ids"]:
        raise ValueError("Overlapping date or event")
    if row["view"] not in ("behind", "trail"):
        raise ValueError("No matching camera reconstruction")
    d = row["delivery"]
    y = _launch(row)
    if not _allowed(d):
        return dict(id=row["id"], delivery=None, reason="invalid original delivery")
    base = np.array([d[k] for k in _FIELDS], float)
    behind = row["view"] == "behind"
    cues = []

    def add(k, value, sigma):
        if not (
            _finite(value)
            and _LOW[k] <= value <= _HIGH[k]
            and _finite(sigma)
            and sigma > 0
        ):
            raise ValueError("Invalid optical cue")
        cues.append((k, value, sigma))

    for src in (motion, face):
        if src is not None and (src["id"] != row["id"] or behind):
            raise ValueError("Wrong Trail capture")
    if motion is not None and motion.get("clubSpeed") is not None:
        add(0, motion["clubSpeed"], max(5, motion["sensitivity_mph"]))
    if face is not None and face.get("side") is not None:
        add(2, face["side"], max(3, face["side_scale_mm"]))
        add(3, face["height"], max(4, face["height_scale_mm"]))
    if use_trace and row.get("trace") is not None:
        if not behind or len(row["trace"]) != len(DELIVERY):
            raise ValueError("Expected a Behind delivery from the pre-impact track")
        # Club-only estimates from five points are weak in depth.
        for i, (k, scale) in enumerate(zip(_FIELDS, [12, 5, 13, 12], strict=True)):
            add(i, row["trace"][DELIVERY.index(k)], scale)
    if y is None and not cues:
        return dict(id=row["id"], delivery=d, reason="no additional evidence")

    def residual(x):
        # Resolution assumptions in mph, degrees and mm. The portrait fallback
        # already uses launch, so give re-used launch less independent weight.
        anchor = (x - base) / ([3, 1.7, 10, 7] if behind else [5, 2, 4, 6])
        terms = [*anchor, *[(x[i] - v) / s for i, v, s in cues]]
        if constrain and y is not None:
            terms.extend(
                (_forward(x, d, model["coeff"]) - y)
                / ([5, 1.8] if behind else [3.5, 1.1])
            )
        return terms

    fit = least_squares(
        residual, base, loss="soft_l1", bounds=(_LOW, _HIGH), max_nfev=70
    )
    if not fit.success:
        return dict(id=row["id"], delivery=d, reason="fit failed, kept original")
    point = _bounded(base, fit.x)
    result = d | dict(zip(_FIELDS, point.tolist(), strict=True))
    if not _allowed(result):
        raise ValueError("Invalid correction")
    return dict(
        id=row["id"],
        delivery=result,
        cues=[_FIELDS[i] for i, _, _ in cues],
        launch_constraint=constrain and y is not None,
        limited=not np.array_equal(fit.x, point),
    )


def run(root):
    def read(name):
        return json.loads((root / f"{name}.json").read_text())

    def index(name):
        rows = read(name)
        data = {r["id"]: r for r in rows}
        if not data or len(data) != len(rows):
            raise ValueError("Duplicate or missing observations")
        return data

    model = calibrate(read("train"), read("dev"))
    blind, motion, face = map(index, ("blind", "motion", "face"))
    trail = {k for k, v in blind.items() if v["view"] == "trail"}
    if trail != motion.keys() or trail != face.keys():
        raise ValueError("Require all Trail attempts, including abstentions")
    out = dict(model=model)
    for mode in ("combined", "launch_only", "optics_only"):
        images = mode != "launch_only"
        out[mode] = [
            reconstruct(
                row,
                model,
                motion=motion.get(k) if images else None,
                face=face.get(k) if images else None,
                use_trace=images,
                constrain=mode != "optics_only",
            )
            for k, row in blind.items()
        ]
    return out


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inputs", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    report = run(args.inputs)
    with args.out.open("x") as dest:
        json.dump(report, dest, indent=2, allow_nan=False)
