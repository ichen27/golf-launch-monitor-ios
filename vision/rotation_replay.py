"""Does projected club rotation add information to frozen estimates?

Supply chronologically ordered shots. Only the correction is cross-fitted.
The base predictions must already be frozen. A missing cue keeps the base
prediction. A missing base prediction or reference is never imputed.
"""

import argparse
import json

import numpy as np


def _wrap(degrees):
    return (degrees + 180) % 360 - 180


def _residual(truth, base):
    error = truth - base
    error[:, 3] = _wrap(error[:, 3])
    return error


def _adjust(base, truth, x, splits):
    """Fixed ridge shrinkage, centered to remove any intercept-only advantage."""
    available = np.isfinite(x).all(axis=1)
    known = np.isfinite(truth) & np.isfinite(base)
    out = base.copy()
    applied = np.zeros(base.shape, dtype=bool)
    residual = _residual(truth, base)
    for pool, held in splits:
        for j in range(base.shape[1]):
            train = pool[available[pool] & known[pool, j]]
            test = held[available[held] & np.isfinite(base[held, j])]
            if len(train) < 10 or not len(test):
                continue
            mean = x[train].mean(0)
            sd = x[train].std(0)
            z = (x - mean) / np.where(sd < 1e-6, 1, sd)
            a = z[train]
            weights = np.linalg.solve(
                a.T @ a + 20 * np.eye(a.shape[1]), a.T @ residual[train, j]
            )
            out[test, j] += np.clip(z[test], -3, 3) @ weights
            applied[test, j] = True
    out[:, 2] = np.maximum(out[:, 2], 0)
    out[applied[:, 3], 3] = _wrap(out[applied[:, 3], 3])
    return out, applied


def _report(pred, truth, mask):
    err = abs(_residual(truth, pred))
    cols = [v[m & np.isfinite(v)] for v, m in zip(err.T, mask.T)]
    return dict(
        n=[len(c) for c in cols],
        mae=[float(c.mean()) if len(c) else None for c in cols],
        joint_spin_passes=int(
            np.sum((err[:, 2] < 100) & (err[:, 3] < 1) & mask[:, 2:].all(axis=1))
        ),
    )


def compare(base, truth, cue, *, forward=False):
    """Columns: lateral mm, height mm, rpm, axis deg. Cue: pre angle,
    pre rate, change in rate, excess tilt at +8 ms (degrees and deg/ms).
    """
    base, truth, cue = [np.asarray(v, dtype=float) for v in (base, truth, cue)]
    if (
        base.ndim != 2
        or base.shape[1] != 4
        or len(base) < 15
        or any(v.shape != base.shape or np.isinf(v).any() for v in (truth, base, cue))
        or any((v[:, 2] < 0).any() for v in (truth, base))
    ):
        raise ValueError(
            "Need at least 15 aligned N by 4 rows, positive or zero spin, NaN for missing"
        )
    ids = np.arange(len(base))
    whole = np.ones_like(base, dtype=bool)
    if forward:
        cut = len(base) * 2 // 3
        splits = [(ids[:cut], ids[cut:])]
        whole[:cut] = False
    else:
        splits = [(np.setdiff1d(ids, held), held) for held in np.array_split(ids, 5)]
    available = np.isfinite(cue).all(axis=1)
    cue = cue.copy()
    cue[~available] = np.nan
    out = {}
    for name, x in [("before", cue[:, :2]), ("change", cue[:, 2:]), ("both", cue)]:
        pred, applied = _adjust(base, truth, x, splits)
        out[name] = dict(
            all_shots=_report(pred, truth, whole),
            before_adjustment=_report(base, truth, applied),
            after_adjustment=_report(pred, truth, applied),
        )
    return dict(
        attempts=int(whole[:, 0].sum()),
        cue_reads=int((whole[:, 0] & available).sum()),
        baseline=_report(base, truth, whole),
        models=out,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("replay", help="NPZ containing base, truth and cue")
    args = parser.parse_args()
    with np.load(args.replay, allow_pickle=False) as data:
        arrays = {k: data[k] for k in ("base", "truth", "cue")}
    print(
        json.dumps(
            dict(blocks=compare(**arrays), last_third=compare(**arrays, forward=True)),
            indent=2,
            allow_nan=False,
        )
    )
