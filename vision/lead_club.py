"""Research-only speed diagnostic from the pre-impact Lead track.

The 3D curve is a prior, not a measured shaft or clubface. This reports
agreement with a delivery reference independently of the game score.
"""

import argparse
import json
from pathlib import Path

import numpy as np

from . import model_source
from .flight_study import digest
from .lead_temporal import training_inventory
from .lead_temporal_score import play_status


def speed_mph(track, setup, impact):
    """Fit one speed to multiple sight lines around a known contact.

    Use only observations 2–27 ms before the measured ball impact. The
    assumed downswing is a near-target circular arc of radius 1.36 m with
    both vertical and lateral curvature. Distances to the observed rays
    are in camera metres. A track following the shaft can be smooth and
    still miss this envelope by many centimetres.
    """
    if impact is None or not np.isfinite(impact) or not track:
        return None
    samples = np.asarray(track, dtype=float)
    if samples.ndim != 2 or samples.shape[1] != 5 or not np.isfinite(samples).all():
        return None
    if np.any(np.diff(samples[:, 0]) <= 0):
        return None
    lag = impact - samples[:, 0]
    keep = (lag >= 0.002) & (lag < 0.027) & (samples[:, 4] >= 0.3)
    x, y = samples[keep, 1:3].T
    lag = lag[keep]
    if len(lag) < 3 or np.ptp(lag) < 0.007 or lag[-1] > 0.010:
        return None
    focal = setup["focal"]
    rays = np.column_stack(((x - 479.5) / focal, (269.5 - y) / focal, np.ones(len(x))))
    rays /= np.linalg.norm(rays, axis=1)[:, None]
    up, forward, rest = (
        np.asarray(setup[k], dtype=float) for k in ("up", "forward", "rest")
    )
    across = np.cross(up, forward)
    if abs(across @ rest) < 0.3:
        return None
    across *= np.sign(across @ rest)
    speeds = np.arange(7.0, 66.0, 0.25)
    arc = lag * speeds[:, None]
    run = 0.020 + 1.36 * np.sin(arc / 1.36)
    bend = 1 - np.cos(arc / 1.36)
    predicted = (
        rest
        - forward * run[..., None]
        + up * (1.14 * bend + 0.04 * arc - 0.008)[..., None]
        + across * (0.56 * bend)[..., None]
    )
    depths = (predicted * rays).sum(-1)
    residual = np.linalg.norm(predicted - rays * depths[..., None], axis=-1)
    best = int(np.argmin(np.mean(np.minimum(0.01, residual**2), axis=1)))
    if (
        best in (0, len(speeds) - 1)
        or np.any(depths[best] <= 0)
        or np.median(residual[best]) > 0.055
        or np.mean(residual[best] <= 0.075) < 0.7
        or np.std(speeds[residual.argmin(axis=0)]) > 5
    ):
        return None
    return float(speeds[best] / 0.44704)


def summarize(pairs):
    valid = [(p, ref) for p, ref in pairs if ref is not None and np.isfinite(ref)]
    errors = [p - ref for p, ref in valid if p is not None]
    return dict(
        attempts=len(pairs),
        references=len(valid),
        reads=len(errors),
        mae_mph=float(np.mean(np.abs(errors))) if errors else None,
        bias_mph=float(np.mean(errors)) if errors else None,
        within_5_mph=sum(bool(abs(e) <= 5) for e in errors),
    )


def simulation(root, frozen):
    items, _, audit = training_inventory(root)
    freeze = json.loads((frozen.parent / "freeze.json").read_bytes())
    source = model_source.provenance(audit["plans"])
    if (
        any(freeze.get(k) != v for k, v in source.items())
        or freeze.get("audit") != audit
        or freeze.get("baseline") is not False
        or freeze.get("predictions") != digest(frozen)
    ):
        raise ValueError("Expected checked coupled Lead predictions for this inventory")
    clips = {token: clip for token, _, clip in items}
    rows = json.loads(frozen.read_bytes())
    if len(set(r["id"] for r in rows)) != len(rows):
        raise ValueError("Repeated prediction")
    pairs = []
    for r in rows:
        clip = clips[r["id"]]
        if clip["stationary"]:
            continue
        estimate = None
        if play_status(r["fit"]) == "resolved":
            estimate = speed_mph(r["club_track"], r["setup"], r["fit"]["impact"])
        pairs.append((estimate, clip["delivery"]["club_speed_mps"] / 0.44704))
    return summarize(pairs)


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("root", type=Path)
    ap.add_argument("frozen", type=Path)
    args = ap.parse_args()
    print(json.dumps(simulation(args.root, args.frozen), allow_nan=False))
