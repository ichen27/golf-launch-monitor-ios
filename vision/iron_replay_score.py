"""Score frozen delivery replays by view, with contact and spin coverage."""

import argparse
import json
from pathlib import Path

import numpy as np

from vision.measurement_score import score

_NAMES = {
    "clubSpeed": "club_mph",
    "dynamicLoft": "loft_deg",
    "path": "path_deg",
    "face": "face_deg",
    "attack": "attack_deg",
    "side": "lateral_mm",
    "height": "height_mm",
    "spin": "spin_rpm",
    "axis": "axis_deg",
}


def _values(record):
    if not record:
        return {}
    item = record["delivery"] | {k: record.get(k) for k in ("spin", "axis")}
    return {field: item[k] for k, field in _NAMES.items() if item.get(k) is not None}


def _spin_changes(pairs):
    """Descriptive interval, conditional on the shots that returned both estimates."""
    if not pairs:
        return dict(n=0)
    errors = np.array(pairs)
    gains = errors[:, 0] - errors[:, 1]
    result = dict(
        n=len(pairs),
        improved=int(np.sum(gains > 0)),
        mean_gain=float(gains.mean()),
        median_abs=np.median(errors, axis=0).tolist(),
        within500=np.sum(errors <= 500, axis=0).tolist(),
    )
    if len(gains) >= 10:
        # Resample whole pairs. Chunk the draws to bound temporary memory.
        rng = np.random.default_rng(21018)
        means = np.concatenate(
            [rng.choice(gains, (100, len(gains))).mean(axis=1) for _ in range(100)]
        )
        result["paired_interval_rpm"] = np.percentile(means, [2.5, 97.5]).tolist()
    return result


def compare(labels, predictions, method):
    meta = dict(
        schema=1,
        dataset="iron-replay",
        version="1",
        mode="replay",
        split="dev",
        stage="raw",
    )
    roster = dict(meta, rows=[])
    runs = {m: dict(meta, run=m, rows=[]) for m in ("baseline", method)}
    if len(runs) != 2:
        raise ValueError("Need a distinct candidate")
    truth = {(r["id"], r["view"]): r for r in labels}
    if len(truth) != len(labels):
        raise ValueError("Repeated attempt")
    changes = {}
    seen = set()
    for row in predictions:
        event, view = row["id"], row["view"]
        key = (event, view)
        if key not in truth or key in seen:
            raise ValueError("Mismatched attempt or view")
        seen.add(key)
        ref = _values(truth[key])
        ident = dict(event_id=event, view=view)
        roster["rows"].append(
            dict(
                ident,
                kind="strike",
                family_id=event,
                club="7i",
                ball="regulation",
                reference=ref,
            )
        )
        errors = []
        for name, run in runs.items():
            values = _values(row[name])
            # The front face and ball markings cannot be directly observed.
            readings = {k: dict(value=v, source="inferred") for k, v in values.items()}
            run["rows"].append(
                dict(ident, values=readings, reason="delivery study, launch not scored")
            )
            if "spin_rpm" in values and "spin_rpm" in ref:
                errors.append(abs(values["spin_rpm"] - ref["spin_rpm"]))
        if len(errors) == 2:
            changes.setdefault(view, []).append(errors)
    if truth.keys() != seen:
        raise ValueError("Include every attempt")
    report = score(roster, runs[method], runs["baseline"])
    for panel in report["panels"]:
        panel["spin_changes"] = _spin_changes(changes.get(panel["view"], []))
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("labels", type=Path)
    parser.add_argument("predictions", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    data = json.loads(args.predictions.read_text())
    truth = json.loads(args.labels.read_text())
    comparisons = {
        k: compare(truth, data, k)
        for k in ("combined", "optics_only", "launch_only", "strike", "loft", "speed")
    }
    with args.out.open("x") as dest:
        json.dump(comparisons, dest, indent=2, allow_nan=False)
