"""Date-grouped development metrics. No model training or selection on transfer rows."""

from collections import defaultdict

import numpy as np

from flight import OUTPUTS
from vision.impact_sources import LAUNCH_FIELDS

FIELDS = {
    "impact": LAUNCH_FIELDS,
    "velocity_only": LAUNCH_FIELDS[:3],
    "air": OUTPUTS,
    "ground": ("rollout_yd",),
    "total": ("total_yd",),
}
# Scaling for choosing among candidates, not a claim about sensor noise.
SCALES = {
    "impact": [3, 1, 1, 600, 4],
    "air": [1, 1, 4, 0.2, 3],
    "ground": [3],
    "total": [3],
}


def errors(stage, pred, y):
    e = pred - y
    if stage in ("impact", "velocity_only"):
        for i in range(2, e.shape[1], 2):
            e[:, i] = (e[:, i] + 180) % 360 - 180
    return e


def misses(a, b):
    """Reconstruct the positive-forward coordinate from radial carry and right."""

    def point(z):
        r, side = z[:, :2].T
        return np.column_stack([np.sqrt(np.maximum(0, r**2 - side**2)), side])

    return np.linalg.norm(point(a) - point(b), axis=1)


def _summary(e):
    a = np.abs(e)
    return dict(
        mae=float(np.mean(a)),
        median=float(np.median(a)),
        p90=float(np.quantile(a, 0.9)),
        bias=float(np.mean(e)),
    )


def metrics(stage, pred, y):
    valid = np.isfinite(pred).all(axis=1)
    score = {"n": len(y), "reads": int(valid.sum()), "no_reads": int((~valid).sum())}
    if valid.any():
        e = errors(stage, pred[valid], y[valid])
        score.update(
            {name: _summary(col) for name, col in zip(FIELDS[stage], e.T, strict=True)}
        )
        if stage == "air":
            score["landing_yd"] = _summary(misses(pred[valid], y[valid]))
            del score["landing_yd"]["bias"]
    return score


def regions(row):
    x, y = (row["delivery"][k] for k in ("toe_mm", "high_mm"))
    if x is None or y is None:
        return "unknown"
    return ("heel" if x < -10 else "toe" if x > 10 else "mid") + (
        "/low" if y < -8 else "/high" if y > 8 else "/mid"
    )


def report(stage, rows, pred, y):
    groups = defaultdict(list)
    for i, r in enumerate(rows):
        for kind, label in (
            ("date", r["date"]),
            ("activity", r["activity"]),
            ("club", r["club"] or "unknown"),
            ("offset", regions(r)),
        ):
            groups[kind + "/" + label].append(i)
    return {
        "overall": metrics(stage, pred, y),
        "groups": {
            k: metrics(stage, pred[idx], y[idx]) for k, idx in sorted(groups.items())
        },
    }


def objective(stage, rows, pred, y):
    """After coverage, weight mean shot loss 50%, date means 35%, and P90 15%."""
    ok = np.isfinite(pred).all(axis=1)
    if not ok.any():
        return None
    val = np.abs(errors(stage, pred[ok], y[ok])) / SCALES[stage]
    loss = val.mean(axis=1)
    if stage == "air":
        loss = 0.5 * loss + 0.5 * misses(pred[ok], y[ok])
    dates = np.array([r["date"] for r in rows])[ok]
    macro = np.mean([loss[dates == d].mean() for d in np.unique(dates)])
    return float(0.5 * loss.mean() + 0.35 * macro + 0.15 * np.quantile(loss, 0.90))


def paired(stage, baseline, pred, y, rows):
    both = np.isfinite(baseline).all(1) & np.isfinite(pred).all(1)
    a, b, t = baseline[both], pred[both], y[both]
    result = {"control": metrics(stage, a, t), "candidate": metrics(stage, b, t)}
    if not both.any():
        return result
    # Paired signs by date show whether improvement is concentrated in one round.
    days = np.array([r["date"] for r in rows])[both]
    delta = np.abs(errors(stage, b, t)) - np.abs(errors(stage, a, t))
    fields = FIELDS[stage]
    if stage == "air":
        fields = (*fields, "landing_yd")
        delta = np.column_stack([delta, misses(b, t) - misses(a, t)])
    change = np.array([delta[days == d].mean(axis=0) for d in np.unique(days)])
    result["dates"] = len(change)
    result["dates_better"] = {
        k: int((v < 0).sum()) for k, v in zip(fields, change.T, strict=True)
    }
    return result
