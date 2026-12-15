"""Compare pose and flight cues on paired attempts in chronological order."""

import argparse
import json

import numpy as np

from vision.burst_spin import tilt
from vision.paired_contact import direction
from vision.rotation_replay import _adjust, _report, _wrap


def delivery_axis(launch, pose):
    """Plane normal for centered contact, with no correction for gear effect."""
    speed, elevation, yaw = launch.T
    attack, path = pose[:, 6:8].T
    ball = direction(yaw, elevation)
    club = direction(path, attack)
    angle = np.linalg.norm(np.cross(ball, club), axis=1)
    valid = (speed > 0) & (angle > 1e-6) & np.isfinite(pose).all(1)
    return np.where(valid, tilt(launch, attack, path), np.nan)


def predictions(
    base,
    truth,
    pose,
    flight,
    *,
    difference=None,
    launch=None,
    wood=None,
    forward=False,
    rolling=False,
):
    """Return held indices and predictions, retaining original missing values.

    Columns of base and truth are lateral mm, height mm, rpm and signed axis
    degrees. Pose follows club_pose.PARAMETERS. Flight uses the four residuals
    from flight_residual.replay. A missing cue leaves that target unchanged.
    """
    base, truth, pose, flight = [
        np.asarray(v, float) for v in (base, truth, pose, flight)
    ]
    if (
        base.ndim != 2
        or len(base) < 15
        or any(
            x.shape != (len(base), k) or np.isinf(x).any()
            for x, k in ((base, 4), (truth, 4), (pose, 18), (flight, 4))
        )
        or any((x[:, 2] < 0).any() for x in (base, truth))
    ):
        raise ValueError("Need 15+ aligned rows, nonnegative spin and NaN for missing")
    if forward and rolling:
        raise ValueError("Choose one evaluation protocol")
    rows = np.arange(len(base))
    if rolling:
        if len(rows) <= 15:
            raise ValueError("Rolling evaluation needs more than 15 shots")
        splits = [(rows[:i], rows[i : i + 6]) for i in range(15, len(rows), 6)]
        rows = rows[15:]
    elif forward:
        cut = len(rows) * 2 // 3
        rows = rows[cut:]
        splits = [(np.arange(cut), rows)]
    else:
        splits = [(np.setdiff1d(rows, h), h) for h in np.array_split(rows, 5)]

    q = pose.copy()
    q[~np.isfinite(q).all(1)] = np.nan
    f = flight.copy()
    f[~np.isfinite(f).all(1)] = np.nan
    out = {"baseline": base}
    direct = base.copy()
    strike = q[rows, :2] * 1000
    use = np.isfinite(base[rows, :2]) & np.isfinite(strike)
    direct[rows, :2] = np.where(use, strike, base[rows, :2])
    out["direct"] = direct
    for label, x in [
        ("pose", np.c_[q[:, :2], q[:, 11:16]]),
        ("recoil", q[:, 14:16]),
        ("anchored", f[:, :2]),
        ("free", f[:, 2:]),
        ("flight_recoil", np.c_[f[:, :2], q[:, 14:16]]),
    ]:
        out[label] = _adjust(base, truth, x, splits)[0]
    combined = out["pose"].copy()
    combined[:, 0] = direct[:, 0]
    combined[:, 2] = out["flight_recoil"][:, 2]
    out["combined"] = combined
    if difference is not None:
        other = np.asarray(difference, float)
        if other.shape != q.shape or np.isinf(other).any():
            raise ValueError("Expected a second aligned pose matrix")
        # Keep direct strike coordinates independent of reference labels.
        # Use motion gradients for height and recoil, highlights for lateral
        # displacement and tilt. An absent input retains the frozen target.
        use = np.isfinite(other).all(1)
        other = np.where(use[:, None], other, np.nan)
        mixed = combined.copy()
        good = rows[use[rows] & np.isfinite(base[rows, 1])]
        mixed[:, 1] = base[:, 1]
        mixed[good, 1] = other[good, 1] * 1000
        mixed[:, 2] = _adjust(base, truth, np.c_[f[:, :2], other[:, 14:16]], splits)[0][
            :, 2
        ]
        out["dual"] = mixed
    if launch is not None:
        launch = np.asarray(launch, float)
        if (
            launch.shape != (len(q), 3)
            or np.isinf(launch).any()
            or (launch[:, 0] <= 0).any()
            or difference is None
        ):
            raise ValueError(
                "Supply both poses and a frozen N by 3 positive-speed launch"
            )
        a = delivery_axis(launch, q)
        d = delivery_axis(launch, other)
        # These candidates leave the rate frozen. The final comparison
        # adds the calibrated rate while retaining the physical tilt.
        axis = base[:, 3]
        mid = d + 0.5 * _wrap(a - d)
        for name, candidate in (
            ("plane", d),
            ("blend", axis + 0.5 * _wrap(mid - axis)),
        ):
            result = base.copy()
            valid = rows[np.isfinite(axis[rows]) & np.isfinite(candidate[rows])]
            result[valid, 3] = _wrap(candidate[valid])
            out[name] = result
            joint = mixed.copy()
            joint[:, 3] = result[:, 3]
            out["dual_" + name] = joint
    if wood is not None:
        wood = np.asarray(wood, float)
        if (
            launch is None
            or wood.shape != (len(q),)
            or not (np.isnan(wood) | np.isin(wood, [0, 1])).all()
        ):
            raise ValueError("Need launch and one wood flag per row, 0, 1 or NaN")
        # Fixed scenario coefficients from shot_matrix.sample. These assume
        # the baseline rate approximates center contact. Fit no labels here.
        plain = mixed.copy()
        plain[:, 2:] = base[:, 2:]
        offset = q[:, 0] * 1000
        height = other[:, 1] * 1000
        usable = (
            np.isfinite(axis) & np.isfinite(wood) & np.isfinite(d) & np.isfinite(offset)
        )
        valid = rows[usable[rows]]
        plain[valid, 3] = _wrap(
            d[valid] - offset[valid] * np.where(wood[valid] == 1, 0.5, 0.12)
        )
        valid = rows[np.isfinite(height[rows])]
        plain[valid, 2] = np.maximum(0, base[valid, 2] - 35 * height[valid])
        out["gear"] = plain
        joint = mixed.copy()
        joint[:, 3] = plain[:, 3]
        out["dual_gear"] = joint
    return rows, out


def compare(
    base,
    truth,
    pose,
    flight,
    *,
    difference=None,
    launch=None,
    wood=None,
    forward=False,
    rolling=False,
):
    rows, out = predictions(
        base,
        truth,
        pose,
        flight,
        difference=difference,
        launch=launch,
        wood=wood,
        forward=forward,
        rolling=rolling,
    )
    mask = np.zeros_like(out["baseline"], dtype=bool)
    mask[rows] = True
    return dict(
        attempts=len(rows),
        pose_reads=int(np.isfinite(np.asarray(pose)[rows]).all(1).sum()),
        flight_reads=int(np.isfinite(np.asarray(flight)[rows]).all(1).sum()),
        difference_reads=None
        if difference is None
        else int(np.isfinite(np.asarray(difference)[rows]).all(1).sum()),
        models={key: _report(p, np.asarray(truth), mask) for key, p in out.items()},
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("replay", help="NPZ with base, truth, pose and flight")
    args = parser.parse_args()
    with np.load(args.replay, allow_pickle=False) as data:
        arrays = {k: data[k] for k in ("base", "truth", "pose", "flight")}
        for key in ("difference", "launch", "wood"):
            if key in data:
                arrays[key] = data[key]
    reports = dict(blocks=compare(**arrays), last_third=compare(**arrays, forward=True))
    if len(arrays["base"]) > 15:
        reports["rolling"] = compare(**arrays, rolling=True)
    print(json.dumps(reports, indent=2, allow_nan=False))
