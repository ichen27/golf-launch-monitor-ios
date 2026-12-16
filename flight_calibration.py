"""Offline transfer of bounded air scales to measured virtual-range launches."""

import argparse
import json
import subprocess
from pathlib import Path

import numpy as np
from scipy.optimize import lsq_linear

from evaluate import fit as fit_profile
from evaluate import flight_date_folds, primary_flight_history
from flight import INITIAL, RADIUS, simulate
from vision.spin_evidence import read_session

BATCH = Path(__file__).resolve().parent / "course/engine/calibration-batch.js"


def engine(launch, scales):
    """Run the shared solver with lab scales or five game coefficients."""
    batch = np.column_stack((launch, scales))
    rows = [r.tolist() if np.isfinite(r).all() else None for r in batch]
    run = subprocess.run(
        ["node", str(BATCH)],
        input=json.dumps(rows, allow_nan=False),
        capture_output=True,
        check=True,
        text=True,
    )
    data = json.loads(run.stdout)
    return np.array([p if p is not None else [np.nan] * 3 for p in data])


def basis(launch):
    """Bilinear weights of launch speed and dimensionless spin ratio."""
    speed, _, _, rpm, _ = launch.T
    u = np.clip((speed - 50) / 100, 0, 1)
    ratio = RADIUS * (np.pi / 30) * rpm / np.maximum(speed * 0.44704, 1e-8)
    v = np.clip(ratio / 0.6, 0, 1)
    return np.c_[(1 - u) * (1 - v), (1 - u) * v, u * (1 - v), u * v]


def cartesian(landing):
    """The reference reports radial distance and signed side for forward shots."""
    carry, right = landing.T
    if np.any((carry <= 0) | (np.abs(right) > carry)):
        raise ValueError("Invalid first landing")
    return np.c_[np.sqrt(carry**2 - right**2), right]


def fit(x, landing, adaptive):
    """Bounded Gauss-Newton on first contact with a Huber loss on planar miss."""
    if len(x) < 20 or not np.isfinite(np.c_[x, landing]).all():
        raise ValueError("Need at least 20 finite training pairs")
    target = cartesian(landing)
    weights = basis(x) if adaptive else np.ones((len(x), 1))
    # Local derivatives with respect to two scales are sufficient for every
    # parameter. Bilinear interpolation gives the rest of the Jacobian exactly.
    pars = np.full((weights.shape[1], 2), 100.0)
    h = 0.25
    for _ in range(6):
        scales = weights @ pars
        runs = engine(
            np.tile(x, (3, 1)), np.vstack([scales, scales + [h, 0], scales + [0, h]])
        )
        if not np.isfinite(runs).all():
            raise ValueError("Unsupported calibration flight")
        p, drag, lift = np.split(runs[:, 1:], 3)
        r = p - target
        alpha = np.sqrt(8 / np.maximum(8, np.linalg.norm(r, axis=1)))
        local = np.stack((drag - p, lift - p), axis=2) / h
        jac = np.einsum("ijk,il,i->ijlk", local, weights, alpha).reshape(len(x) * 2, -1)
        rhs = jac @ pars.ravel() - (r * alpha[:, None]).ravel()
        if adaptive:
            # One yard of residual per 10 percentage points away from defaults.
            penalty = np.eye(pars.size) / 10
            jac = np.vstack((jac, penalty))
            rhs = np.r_[rhs, np.full(pars.size, 10.0)]
        result = lsq_linear(jac, rhs, bounds=(75, 125))
        if not result.success:
            raise RuntimeError("Air fit did not converge")
        change = np.linalg.norm(result.x - pars.ravel())
        pars = result.x.reshape(pars.shape)
        if change < 0.01:
            break
    return np.round(pars, 3)


def fit_models(x, targets):
    """Freeze all settings before applying any of them to evaluation shots."""
    return dict(
        constant=fit(x, targets[:, :2], False).tolist(),
        adaptive=fit(x, targets[:, :2], True).tolist(),
        older_landing=fit_profile(x, targets[:, :2], landing_only=True).tolist(),
        older_refit=fit_profile(x, targets).tolist(),
    )


def legacy(launch, params):
    """Older integrator with the same forward domain as game replays."""
    speed, up, right, rpm, axis = launch.T
    valid = (
        np.isfinite(launch).all(1)
        & (speed >= 1)
        & (speed <= 230)
        & (
            (up > 0)
            & (up < 90)
            & (abs(right) < 90)
            & (rpm >= 0)
            & (rpm <= 16000)
            & (abs(axis) <= 180)
        )
    )
    out = np.full((len(launch), 3), np.nan)
    if valid.any():
        p = simulate(launch[valid], params, include_forward=True)
        out[valid] = p[:, [0, 5, 1]]
    return out


def predict(settings, test):
    n = len(test)
    scales = {
        "default": np.full((n, 2), 100.0),
        "constant": np.broadcast_to(settings["constant"], (n, 2)),
        "adaptive": basis(test) @ settings["adaptive"],
    }
    results = engine(np.tile(test, (3, 1)), np.vstack(list(scales.values())))
    out = dict(zip(scales, np.split(results, 3), strict=True))
    out["older_default"] = legacy(test, INITIAL)
    for name in ("older_landing", "older_refit"):
        out[name] = legacy(test, settings[name])
    out["shared_refit"] = engine(test, np.broadcast_to(settings["older_refit"], (n, 5)))
    return out


def summarize(predictions, landing):
    xy = cartesian(landing)
    valid = np.isfinite(xy).all(1)
    reads = {}
    common = valid.copy()
    for k, a in predictions.items():
        ok = np.isfinite(a).all(1)
        reads[k] = int(ok.sum())
        common &= ok
    scores = {}
    for name, rows in predictions.items():
        if not common.any():
            scores[name] = None
            continue
        d = rows[common] - np.c_[landing[:, 0], xy][common]
        miss = np.linalg.norm(d[:, 1:], axis=1)
        scores[name] = dict(
            carry_mae=float(abs(d[:, 0]).mean()),
            side_mae=float(abs(d[:, 2]).mean()),
            carry_bias=float(d[:, 0].mean()),
            side_bias=float(d[:, 2].mean()),
            mean_miss=float(miss.mean()),
            p90_miss=float(np.percentile(miss, 90)),
            within_5yd=int((miss < 5).sum()),
        )
    comparison = {}
    if "shared_refit" in predictions and "older_refit" in predictions and common.any():
        diff = predictions["shared_refit"][common] - predictions["older_refit"][common]
        comparison["max_game_vs_python_miss"] = float(
            np.linalg.norm(diff[:, 1:], axis=1).max()
        )
    return dict(
        **comparison,
        total=len(landing),
        valid_target=int(valid.sum()),
        reads=reads,
        paired=int(common.sum()),
        scores=scores,
    )


def study(dates, x, targets, new_x, new_landing):
    landing = targets[:, :2]
    folds, pooled = {}, {}
    for day, train, test in flight_date_folds(dates):
        settings = fit_models(x[train], targets[train])
        results = predict(settings, x[test])
        for name, rows in results.items():
            if name not in pooled:
                pooled[name] = np.full((len(x), 3), np.nan)
            pooled[name][test] = rows
        folds[day] = dict(
            training=int(train.sum()),
            settings=settings,
            **summarize(results, landing[test]),
        )
    settings = fit_models(x, targets)
    session = predict(settings, new_x)
    report = dict(
        folds=folds,
        pooled=summarize(pooled, landing),
        session=dict(
            training=len(x), settings=settings, **summarize(session, new_landing)
        ),
    )
    return report, pooled, session


def spin_panels(replay, reference):
    """Change one or both spin measurements while holding phone launch fixed."""
    return {
        "replay": replay,
        "replay_reference_rate": np.c_[reference[:, 0], replay[:, 1]],
        "replay_reference_axis": np.c_[replay[:, 0], reference[:, 1]],
        "replay_reference_spin": reference,
    }


def axis_candidate(path, ids, phone, replay):
    """Reject mismatched archives and allow only the separate axis to change."""
    with np.load(path, allow_pickle=False) as data:
        candidate = data["split"]
        if (
            not np.array_equal(data["id"], ids)
            or not np.array_equal(data["phone_inputs"], phone, equal_nan=True)
            or not np.array_equal(data["replay"], replay, equal_nan=True)
            or candidate.shape != replay.shape
            or not np.array_equal(candidate[:, 0], replay[:, 0], equal_nan=True)
            or (np.abs(candidate[:, 1]) > 180).any()
        ):
            raise ValueError("Axis candidate must share the same session and rate")
        return candidate


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for field in ("history", "session", "output"):
        parser.add_argument(field, type=Path)
    parser.add_argument("--delivery", type=Path, help="Delivery study predictions.npz")
    args = parser.parse_args()
    args.output.mkdir(mode=0o700)
    day, attempts, ids, d = read_session(args.session)
    dates, x, targets = primary_flight_history(args.history, day)
    new_x = np.c_[d["reference"][:, :3], d["truth"]]
    summary, pooled, session = study(dates, x, targets, new_x, d["landing"])
    panels = spin_panels(d["replay"], d["truth"])
    if args.delivery:
        panels["replay_split"] = axis_candidate(
            args.delivery, ids, d["phone"], d["replay"]
        )
    for case, spin in panels.items():
        launch = np.c_[d["phone"][:, :3], spin]
        rows = predict(summary["session"]["settings"], launch)
        summary[case] = summarize(rows, d["landing"])
        np.savez(
            args.output / f"{case}.npz",
            id=ids,
            launch=launch,
            target=d["landing"],
            **rows,
        )
    summary.update(session_day=day, attempts=attempts)
    (args.output / "summary.json").write_text(
        json.dumps(summary, allow_nan=False, indent=2) + "\n"
    )
    np.savez(
        args.output / "history.npz",
        day=dates,
        launch=x,
        target=targets[:, :2],
        **pooled,
    )
    np.savez(
        args.output / "session.npz",
        id=ids,
        launch=new_x,
        target=d["landing"],
        **session,
    )


if __name__ == "__main__":
    main()
