"""Offline delivery denoising and separate spin rate and axis estimates."""

import argparse
import json
from pathlib import Path

import numpy as np

from evaluate import contact_history
from vision.burst_spin import tilt
from vision.paired_contact import direction
from vision.spin_evidence import estimate, paired, read_session, score

# Illustrative independent measurement SDs, in SPIN-EVIDENCE column order.
# These are sensitivity assumptions, not a measured camera error distribution.
NOISE = np.array([2.0, 1.0, 1.0, 6.0, 2.0, 2.0, 3.0, 2.0, 4.0, 7.0])


def denoise(train, observed, noise=NOISE):
    """Linear minimum MSE predictor under independent additive errors.

    Learn the contact covariance from earlier days. Only change delivery
    estimates. The observed launch and strike coordinates remain frozen.
    Missing observations remain no-reads, never filled from reference labels.
    """
    noise = np.asarray(noise, float)
    if (
        train.ndim != 2
        or train.shape[1] != 10
        or len(train) < 2
        or not np.isfinite(train).all()
        or observed.ndim != 2
        or observed.shape[1] != 10
        or np.isinf(observed).any()
        or noise.shape != (10,)
        or not np.isfinite(noise).all()
        or (noise <= 0).any()
    ):
        raise ValueError("Need complete history, ten columns and positive noise SDs")
    center = train.mean(0)
    cov = np.cov(train, rowvar=False)
    gain = np.linalg.solve(cov + np.diag(noise**2), cov[:, 3:8])
    result = observed.astype(float, copy=True)
    ok = np.isfinite(result).all(1) & (result[:, [0, 3]] > 0).all(1)
    result[ok, 3:8] = center[3:8] + (result[ok] - center) @ gain
    return result


def transverse(x):
    """Ball speed perpendicular to the reported face normal, in mph."""
    launch = direction(x[:, 2], x[:, 1])
    face = direction(x[:, 7], x[:, 6])
    return x[:, 0] * np.linalg.norm(np.cross(launch, face), axis=1)


def coefficient(train, labels):
    velocity = transverse(train)
    ok = velocity > 1e-6
    if not ok.any():
        raise ValueError("Need a nonzero transverse velocity in training")
    return float(np.median(labels[ok, 0] / velocity[ok]))


def wrap(a):
    return (a + 180) % 360 - 180


def plane(x, *, face=False):
    """Signed tilt about launch. A degenerate plane supplies no axis."""
    pitch, yaw = x[:, 6:8].T if face else x[:, 4:6].T
    launch = direction(x[:, 2], x[:, 1])
    normal = np.cross(direction(yaw, pitch), launch)
    valid = (x[:, 0] > 0) & (np.linalg.norm(normal, axis=1) > 1e-6)
    axis = wrap(tilt(x, pitch, yaw) + (180 if face else 0))
    return np.where(valid, axis, np.nan)


def inferred_orientation(obs, rate, slope):
    """One-way diagnostic. Never feed this spin-derived pose back to spin."""
    ball = direction(obs[:, 2], obs[:, 1])
    club = direction(obs[:, 5], obs[:, 4])
    tangent = ball * (ball * club).sum(1)[:, None] - club
    length = np.linalg.norm(tangent, axis=1)
    scale = slope * obs[:, 0]
    ok = (length > 1e-6) & (scale > 0) & (rate >= 0) & (rate <= scale)
    s = (rate[ok] / scale[ok])[:, None]
    normal = ball[ok] * np.sqrt(1 - s**2) + tangent[ok] * s / length[ok, None]
    result = obs.astype(float, copy=True)
    result[:, 6:8] = np.nan
    result[ok, 6] = np.degrees(np.arcsin(normal[:, 2].clip(-1, 1)))
    result[ok, 7] = np.degrees(np.arctan2(normal[:, 1], normal[:, 0]))
    return result


def candidates(train, y, observations):
    if (
        y.shape != (len(train), 2)
        or not np.isfinite(y).all()
        or (y[:, 0] <= 0).any()
        or (train[:, [0, 3]] <= 0).any()
    ):
        raise ValueError("Need positive speeds and aligned positive spin labels")
    filtered = denoise(train, observations)
    slope = coefficient(train, y)
    # A through-origin fit preserves the center-contact axis. The slope is a
    # historical association, not an identified head-specific gear coefficient.
    residual = wrap(y[:, 1] - plane(train))
    valid = np.isfinite(residual)
    toe = train[valid, 8]
    gear = float(toe @ residual[valid] / (toe @ toe + 1))

    def predict(x):
        rate = slope * transverse(x)
        axis = wrap(plane(x) + x[:, 8] * gear)
        rate[x[:, 0] <= 0] = np.nan
        axis[~(x[:, 3] > 0)] = np.nan
        return np.c_[rate, axis]

    has_launch = np.isfinite(observations[:, :3]).all(1) & (observations[:, 0] > 0)
    return filtered, {
        "constant": np.where(has_launch[:, None], np.median(y, axis=0), np.nan),
        "forest": estimate(train, y, "full", observations),
        "raw": predict(observations),
        "filtered": predict(filtered),
    }


def delivery_scores(x, truth):
    report = {}
    for i, name in enumerate(
        ("speed", "attack", "path", "loft", "face", "toe", "height"), 3
    ):
        ok = np.isfinite(x[:, i]) & np.isfinite(truth[:, i])
        delta = x[ok, i] - truth[ok, i]
        report[name] = dict(
            n=len(delta),
            mae=float(abs(delta).mean()) if len(delta) else None,
            bias=float(delta.mean()) if len(delta) else None,
        )
    return report


def forward(dates, x, y):
    """Test each whole day after the first using only preceding dates."""
    days = np.unique(dates)
    if len(days) < 2 or (dates == days[0]).sum() < 2:
        raise ValueError("Need at least two initial contacts and a later date")
    rng = np.random.default_rng(87)
    board = {}
    for panel in ("measured", "perturbed"):
        daily, guesses, inputs, corrections, targets = {}, [], [], [], []
        for day in days[1:]:
            before, test = dates < day, dates == day
            obs = x[test].copy()
            if panel == "perturbed":
                obs += rng.normal(size=obs.shape) * NOISE
            corrected, predictions = candidates(x[before], y[before], obs)
            daily[str(day)] = dict(
                train=int(before.sum()),
                test=len(obs),
                spin={k: score(v, y[test]) for k, v in predictions.items()},
            )
            guesses.append(predictions)
            inputs.append(obs)
            corrections.append(corrected)
            targets.append(x[test])
        truth = np.vstack([y[dates == day] for day in days[1:]])
        board[panel] = dict(
            dates=daily,
            pooled={
                k: score(np.vstack([g[k] for g in guesses]), truth) for k in guesses[0]
            },
            raw=delivery_scores(np.vstack(inputs), np.vstack(targets)),
            filtered=delivery_scores(np.vstack(corrections), np.vstack(targets)),
        )
    return board


def coupling(phone, reference, truth, slope):
    """Same-row controls for possible dependence among monitor fields."""
    predicted = np.c_[slope * transverse(reference), slope * transverse(phone)]
    mask = np.isfinite(predicted).all(1) & (phone[:, 0] > 0) & (reference[:, 0] > 0)
    predicted[~mask] = np.nan
    diff = abs(predicted[mask] - truth[mask, :1])
    # Isolate the ball speed and angle terms. The acute separation angle
    # corresponds to the same transverse speed on either side of 90 degrees.
    speed = np.c_[reference[mask, 0], phone[mask, 0]]
    angle = np.arcsin((predicted[mask] / (slope * speed)).clip(0, 1))
    mixed = slope * speed[:, ::-1] * np.sin(angle)
    swaps = abs(mixed - truth[mask, :1])
    sensitivity = slope * speed[:, 0] * np.cos(angle[:, 0])
    tolerance = np.degrees(100 / sensitivity[sensitivity > 1e-6])
    axes = np.c_[plane(reference), plane(reference, face=True)]
    both = np.isfinite(axes).all(1)
    labels = truth[both, 1]
    return dict(
        rpm_per_mph=slope,
        rate_pairs=int(mask.sum()),
        reference_rate_mae=float(diff[:, 0].mean()) if len(diff) else None,
        phone_rate_mae=float(diff[:, 1].mean()) if len(diff) else None,
        phone_speed_only_mae=float(swaps[:, 0].mean()) if len(swaps) else None,
        phone_angle_only_mae=float(swaps[:, 1].mean()) if len(swaps) else None,
        separation_mae=float(np.degrees(abs(angle[:, 0] - angle[:, 1])).mean())
        if len(angle)
        else None,
        median_degrees_per_100_rpm=float(np.median(tolerance))
        if len(tolerance)
        else None,
        axis_pairs=len(labels),
        plane_disagreement=float(abs(wrap(axes[both, 0] - axes[both, 1])).mean())
        if len(labels)
        else None,
        axis_mae=abs(wrap(axes[both] - labels[:, None])).mean(0).tolist()
        if len(labels)
        else None,
    ), predicted


def study(dates, x, y, data, hybrid=None):
    phone, truth = data["phone"], data["truth"]
    filtered, guesses = candidates(x, y, phone)
    if hybrid is not None:
        guesses["hybrid"] = hybrid
    replay = data["replay"]
    guesses["replay"] = replay
    guesses["split"] = np.c_[replay[:, 0], guesses["raw"][:, 1]]
    # The inferred pose is downstream of a spin estimate. Only score pose
    # agreement here. It is not a new measurement of contact or rotation.
    slope = coefficient(x, y)
    implied = inferred_orientation(phone, replay[:, 0], slope)
    reference = data["reference"]
    check, matched_rate = coupling(phone, reference, truth, slope)
    results = dict(
        history=len(x),
        days=len(np.unique(dates)),
        forward=forward(dates, x, y),
        coupling=check,
        phone={k: score(v, truth) for k, v in guesses.items()},
        vs_replay={k: paired(v, replay, truth) for k, v in guesses.items()},
        delivery={
            k: delivery_scores(v, reference)
            for k, v in {"raw": phone, "filtered": filtered, "implied": implied}.items()
        },
    )
    return results, dict(
        **guesses,
        phone_inputs=phone,
        filtered_inputs=filtered,
        implied_inputs=implied,
        paired_rate=matched_rate,
    )


def read_hybrid(path, ids, replay):
    with np.load(path, allow_pickle=False) as a:
        values = a["hybrid"]
        if (
            not np.array_equal(ids, a["id"])
            or not np.array_equal(replay, a["replay"], equal_nan=True)
            or values.shape != replay.shape
            or np.isinf(values).any()
            or (values[:, 0] < 0).any()
        ):
            raise ValueError("Hybrid archive does not match this session")
        return values


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("history", "session", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--archive", type=Path, help="Prior study spin.npz with Hybrid")
    args = parser.parse_args()
    day, attempts, ids, data = read_session(args.session)
    dates, x, y = contact_history(args.history, day, require_measurement=True)
    hybrid = read_hybrid(args.archive, ids, data["replay"]) if args.archive else None
    results, arrays = study(dates, x, y, data, hybrid)
    results.update(day=day, attempts=attempts, matched=len(ids))
    args.output.mkdir(mode=0o700)
    (args.output / "summary.json").write_text(
        json.dumps(results, allow_nan=False, indent=2) + "\n"
    )
    np.savez(args.output / "predictions.npz", id=ids, **arrays)


if __name__ == "__main__":
    main()
