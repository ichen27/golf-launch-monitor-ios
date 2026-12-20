"""Paired 95% intervals for the three-view camera study, one strike per family."""

from collections import defaultdict

import numpy as np

from vision.camera_calibration import _difference
from vision.measurement_score import FIELDS, GATES


def _error(obs, ref, field):
    return (
        abs(_difference(field, obs[field]["value"], ref[field]))
        if field in obs and field in ref
        else np.nan
    )


def _intervals(x, seed=27, draws=10000):
    rng = np.random.default_rng(seed)
    n = len(x)
    measured = np.isfinite(x)
    counts = measured.sum(0)
    sums = np.nan_to_num(x)
    data = []
    # Keep changes on exactly the same resampled swings, including no-reads.
    for first in range(0, draws, 200):
        weights = rng.multinomial(
            n, np.full(n, 1 / n), size=min(200, draws - first)
        ).astype(float)
        denom = weights @ measured
        data.append(
            np.divide(
                weights @ sums, denom, out=np.full_like(denom, np.nan), where=denom > 0
            )
        )
    sample = np.vstack(data)
    return [
        dict(
            n=int(count),
            change=float(sums[:, idx].sum() / count),
            ci95=np.nanpercentile(sample[:, idx], [2.5, 97.5]).tolist(),
        )
        if count >= 2
        else dict(n=int(count))
        for idx, count in enumerate(counts)
    ]


def compare(roster, baseline, candidate):
    """Score after the measurement contract is validated. Pair by ID, never read order."""

    def key(row):
        return row["event_id"], row["view"]

    before, after = (
        {key(row): row["values"] for row in doc["rows"]}
        for doc in (baseline, candidate)
    )
    groups = defaultdict(dict)
    for r in roster["rows"]:
        if r["kind"] != "strike":
            continue
        panel = groups[r["view"]]
        if r["family_id"] in panel or r["ball"] != "regulation":
            raise ValueError("expected one regulation strike per family per camera")
        ref = r["reference"]
        a, b = before[key(r)], after[key(r)]
        errors = {k: (_error(a, ref, k), _error(b, ref, k)) for k in FIELDS}
        deltas = [new - old for old, new in errors.values()]
        for limits in GATES.values():
            if not limits.keys() <= ref.keys():
                raise ValueError("missing simulation labels")
            passed = [
                all(errors[k][i] <= lim for k, lim in limits.items()) for i in (0, 1)
            ]
            deltas.append(100 * (int(passed[1]) - int(passed[0])))
        panel[r["family_id"]] = deltas
    output = {}
    for view, panel in groups.items():
        stats = _intervals(np.asarray([panel[f] for f in sorted(panel)]))
        output[view] = dict(
            mae_on_common=dict(zip(FIELDS, stats[: len(FIELDS)], strict=True)),
            joint_percentage_points=dict(zip(GATES, stats[len(FIELDS) :], strict=True)),
        )
    return output
