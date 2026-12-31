"""Fit one impact-aligned, seven-frame strike classifier per RTX camera.

All arms get the same known window relative to nominal contact. This measures
strike versus practice or whiff classification, not continuous acquisition.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import shutil
from pathlib import Path

import numpy as np
from scipy.special import expit
from sklearn.linear_model import LogisticRegression

from vision.tee_registration import digest, extract
from vision.tee_registration import predict as original
from vision.tee_study import TICKS, VIEWS
from vision.temporal_stream import read, write

THRESHOLDS = np.arange(15, 91, 5) / 100


def vector(poses, *, indoor=False):
    """Sample fixed offsets. Never inspect the exact impact phase or object poses."""
    count, zero = (176, 128) if indoor else (27, 18)
    if poses.shape != (count, 192, 192, 3) or poses.dtype != np.uint8:
        raise ValueError("Invalid aligned RGB input")
    return extract(poses[zero + np.asarray(TICKS)])[0]


def measurements(root, role):
    from vision.rtx_data import clips

    result = {v: {} for v in VIEWS}
    for code, view, rgb in clips(root, role):
        if view not in result or code in result[view]:
            raise ValueError("Unexpected view or repeated sequence")
        result[view][code] = vector(rgb)
    ids = sorted(result[VIEWS[0]])
    if not ids or any(sorted(group) != ids for group in result.values()):
        raise ValueError("Missing camera sequence")
    return ids, {v: np.stack([g[k] for k in ids]) for v, g in result.items()}


def targets(truth, ids):
    if len(ids) != len(truth) or set(truth) != set(ids):
        raise ValueError("Wrong aligned attempt roster")
    kinds = [truth[i]["kind"] for i in ids]
    if not set(kinds) <= {"strike", "practice", "whiff"}:
        raise ValueError("Unknown attempt")
    return np.array(kinds) == "strike"


def fit(values, y):
    from vision.scene_policy import deprecated

    deprecated("rtx_register.fit")


def _fit_archived(values, y):
    """Use the original L2 penalty of four with the actual per-attempt labels."""
    mean = values.mean(axis=0)
    scale = np.maximum(values.std(axis=0), 0.02)
    model = LogisticRegression(C=0.25, max_iter=300, tol=1e-9)
    model.fit((values - mean) / scale, y)
    if model.n_iter_[0] >= model.max_iter:
        raise ValueError("Registration fit did not converge")
    return dict(mean=mean, scale=scale, weights=np.r_[model.intercept_, model.coef_[0]])


def probabilities(model, x):
    a = (x - model["mean"]) / model["scale"]
    p = expit(a @ model["weights"][1:] + model["weights"][0])
    if not np.isfinite(p).all():
        raise ValueError("Nonfinite registration output")
    return p


def counts(y, prediction):
    if y.shape != prediction.shape or y.dtype != bool or prediction.dtype != bool:
        raise ValueError("Expected paired binary decisions")
    return dict(
        tp=int((y & prediction).sum()),
        fn=int((y & ~prediction).sum()),
        fp=int((~y & prediction).sum()),
        tn=int((~y & ~prediction).sum()),
    )


def choose_threshold(y, probability):
    if not y.any() or y.all():
        raise ValueError("Development needs both strikes and controls")
    grid = []
    for threshold in THRESHOLDS:
        row = counts(y, probability >= threshold)
        grid.append(dict(threshold=float(threshold), **row))
    best = min(grid, key=lambda a: (a["fn"] + 3 * a["fp"], -a["threshold"]))
    return best["threshold"], grid


def train(root, baseline=None):
    from vision.scene_policy import deprecated

    deprecated("rtx_register.train")


def _train_archived(root, baseline=None):
    from vision.rtx_data import indoor, labels

    dest = root / "register"
    dest.mkdir()
    train_ids, train_x = measurements(root, "train")
    dev_ids, dev_x = measurements(root, "dev")
    if set(train_ids).intersection(dev_ids):
        raise ValueError("Training and development share an attempt")
    y = targets(labels(root, "train"), train_ids)
    dev_y = targets(labels(root, "dev"), dev_ids)
    manifest = dict(
        train_attempts=len(y),
        indoor_train_shots=1,
        development_attempts=len(dev_y),
        offsets=list(TICKS),
        objective="Minimize development misses + 3 times false positives, higher threshold on ties.",
        views={},
        files={},
    )
    if baseline is not None:
        path = dest / "previous.npz"
        shutil.copyfile(baseline, path)
        with np.load(path, allow_pickle=False) as old:
            original(old, dev_x[VIEWS[0]])
        manifest["files"][path.name] = digest(path)
    for view in VIEWS:
        # One extra synthetic indoor swing shared across all three models.
        sample = vector(indoor(root, view)[0], indoor=True)
        model = _fit_archived(np.vstack([train_x[view], sample]), np.r_[y, True])
        p = probabilities(model, dev_x[view])
        threshold, grid = choose_threshold(dev_y, p)
        path = dest / (view + ".npz")
        with path.open("xb") as out:
            np.savez(out, threshold=threshold, **model)
        manifest["files"][path.name] = digest(path)
        manifest["views"][view] = dict(threshold=threshold, grid=grid)
    write(dest / "training.json", manifest)


def verify(dest):
    manifest = read(dest / "training.json")
    for name, expected in manifest["files"].items():
        if digest(dest / name) != expected:
            raise ValueError("Registration model changed")
    return "previous.npz" in manifest["files"]


def predict(root):
    """Only immutable model bytes and RGB observation windows enter this step."""
    dest = root / "register"
    has_prior = verify(dest)
    ids, test_x = measurements(root, "test")
    result = dict(ids=ids, views={}, prior={})
    for view in VIEWS:
        with np.load(dest / (view + ".npz"), allow_pickle=False) as model:
            probs = probabilities(model, test_x[view])
            result["views"][view] = (probs >= model["threshold"]).tolist()
        if has_prior:
            with np.load(dest / "previous.npz", allow_pickle=False) as old:
                result["prior"][view] = original(old, test_x[view]).tolist()
    write(dest / "predictions.json", result)
    write(
        dest / "receipt.json",
        {k: digest(dest / k) for k in ("training.json", "predictions.json")},
    )


def summarize(ids, truth, views):
    y = targets(truth, ids)
    groups = np.array([truth[k]["club"] for k in ids])
    if set(views) != set(VIEWS):
        raise ValueError("Incomplete aligned decisions")
    predictions = {k: np.asarray(p) for k, p in views.items()}
    totals = {v: counts(y, p) for v, p in predictions.items()}
    per_club = {}
    for club in sorted(set(groups.tolist())):
        mask = groups == club
        per_club[club] = {v: counts(y[mask], p[mask]) for v, p in predictions.items()}
    return totals, per_club


def score(root):
    from vision.rtx_data import labels

    dest = root / "register"
    has_prior = verify(dest)
    receipt = read(dest / "receipt.json")
    for name in ("training.json", "predictions.json"):
        if receipt[name] != digest(dest / name):
            raise ValueError("Registration predictions or training record changed")
    pred = read(dest / "predictions.json")
    truth = labels(root, "test")
    result = dict(
        attempts_per_view=len(truth),
        inputs="Seven fixed 240 Hz samples relative to a known nominal contact window.",
        offsets=list(TICKS),
    )
    result["views"], result["by_club"] = summarize(pred["ids"], truth, pred["views"])
    if has_prior:
        result["baseline_views"], result["baseline_by_club"] = summarize(
            pred["ids"], truth, pred["prior"]
        )
    write(dest / "scores.json", result)
    print(result["views"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("action", choices=("train", "predict", "score"))
    parser.add_argument("--baseline", type=Path, help="Frozen tee_score candidate.npz")
    args = parser.parse_args()
    if args.action == "train":
        train(args.root, args.baseline)
    elif args.baseline is not None:
        parser.error("Select the baseline before fitting")
    elif args.action == "predict":
        predict(args.root)
    else:
        score(args.root)


if __name__ == "__main__":
    main()
