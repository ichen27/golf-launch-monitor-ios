"""Research-only spin alternatives for a frozen dual-pose replay.

The estimator never reads reference fields. A missing baseline stays missing.
One camera session informed model selection and the cue and blend constants.
No method here observes actual ball rotation or changes live scoring.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from pathlib import Path

import numpy as np
from sklearn.linear_model import Ridge

from vision.contact_transfer import SpinModel, panels, perturb

FIELDS = ("launch", "base", "pose", "difference", "flight")


def historical_rate(history, observed, rate):
    """Learn a rate residual from predictions held out by date.

    Rows are [0.5/radius_m, offset_mm, height_mm, attack_deg, rate_error_rpm].
    The last column is reference minus a prior fit excluding that row's date.
    Normalize each new shot with unlabeled observations up to and including it.
    """
    history = np.asarray(history, float)
    if (
        history.ndim != 2
        or history.shape[1] != 5
        or len(history) < 2
        or np.isinf(history).any()
        or not np.isfinite(history[:, 4]).all()
        or not np.isfinite(history[:, :4]).any(axis=0).all()
    ):
        raise ValueError("Expected four historical cues and a finite rate error")
    x, y = history[:, :4], history[:, 4]
    center = np.nanmedian(x, axis=0)
    scale = np.maximum(np.nanstd(x, axis=0), 1e-4)
    z = np.nan_to_num((x - center) / scale).clip(-3, 3)
    beta = Ridge(alpha=0.35 * len(x)).fit(z, (y - y.mean()).clip(-3000, 3000)).coef_
    result = rate.copy()
    for i, row in enumerate(observed):
        t = i / (i + 12)
        seen = observed[: i + 1].copy()
        missing = ~np.isfinite(seen).any(axis=0)
        seen[:, missing] = center[missing]
        mu = center * (1 - t) + np.nanmedian(seen, axis=0) * t
        std = scale * (1 - t) + np.nanstd(seen, axis=0) * t
        result[i] += np.nan_to_num((row - mu) / std).clip(-3, 3) @ beta
    return np.maximum(result, 0)


def replay(model, launch, base, pose, difference, flight, *, history=None):
    """Return five launch inputs per shot, with fallback and coverage masks."""
    launch, base, pose, d, flight = [
        np.asarray(a, float) for a in (launch, base, pose, difference, flight)
    ]
    if (
        launch.ndim != 2
        or not len(launch)
        or any(
            a.shape != (len(launch), width) or np.isinf(a).any()
            for a, width in zip((launch, base, pose, d, flight), (3, 4, 18, 18, 4))
        )
        or (base[:, 2] < 0).any()
        or (launch[:, 0] <= 0).any()
    ):
        raise ValueError("Expected aligned pose replay arrays with NaN for missing")
    baseline = np.c_[launch, base[:, 2:]]
    inputs = np.c_[launch, d[:, 5:8], pose[:, 0] * 1000, d[:, 1] * 1000]
    valid = np.isfinite(baseline).all(1) & np.isfinite(inputs).all(1) & (d[:, 5] > 0)
    free = baseline.copy()
    if valid.any():
        free[valid, 3:] = model.predict(inputs[valid])
    # Recoil scale, vertical swing arc, release and anchored flight residual.
    # Signs and scales were chosen after looking at one replay session.
    cue = np.c_[
        (0.94 - d[:, 14]) / 0.05,
        (pose[:, 16] - 0.37) / 0.03,
        d[:, 15] - 1,
        (5 - flight[:, 0]) / 6,
    ]
    rate = np.maximum(0, base[:, 2] + 1000 * np.nan_to_num(cue).clip(-3, 3).mean(1))

    def replace_rate(rpm):
        a = free.copy()
        a[valid, 3] = rpm[valid]
        return a

    result = dict(
        baseline=baseline,
        free=free,
        cue=replace_rate(rate),
        blend=replace_rate((rate + free[:, 3]) / 2),
        used_pose=valid,
        used_flight=valid & np.isfinite(flight[:, 0]),
    )
    if history is not None:
        observed = np.c_[
            np.hypot(pose[:, 16], pose[:, 17]), inputs[:, 6:8], inputs[:, 4]
        ]
        result["historical"] = replace_rate(
            historical_rate(history, observed, base[:, 2])
        )
    return result


def export(directory, source, output, history=None):
    train = panels(directory, "train")["free"]
    model = SpinModel("linear").fit(perturb(train, 5121), train[:, 8:])
    with np.load(source, allow_pickle=False) as data:
        result = replay(
            model,
            **{k: data[k] for k in FIELDS},
            history=(
                np.load(history, allow_pickle=False) if history is not None else None
            ),
        )
    with Path(output).open("xb") as f:
        np.savez_compressed(f, **result)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("source", type=Path, help="Frozen dual-pose NPZ")
    parser.add_argument("output", type=Path, help="New private NPZ")
    parser.add_argument(
        "--history", type=Path, help="Earlier date-held-out residuals in NPY format"
    )
    export(**vars(parser.parse_args()))
