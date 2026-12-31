"""Export a real-only regulation spin prior from a private TrackMan shot CSV.

The deprecated v1 mixed curriculum and optical ranker are unsupported.
"""

import argparse
import hashlib
import json
from collections import Counter
from datetime import date
from pathlib import Path

import numpy as np
from sklearn.ensemble import ExtraTreesRegressor

from evaluate import read_records
from vision.spin_source import RECEIPT, SOURCE, VERSION, verify_spin


def export(records: Path, out: Path):
    receipt = out.parent / RECEIPT
    if out.exists() or receipt.exists() or out == receipt:
        raise ValueError("Choose a fresh spin export directory")
    dates, real, _ = read_records(records)
    if any(date.fromisoformat(d).isoformat() != d for d in set(dates)):
        raise ValueError("Expected ISO recording dates")
    # Preserve the most recent date for evaluation. No simulated rows, club
    # labels, optical model or camera inputs enter this launch-only prior.
    held = max(dates)
    x = real[dates != held]
    tilt = np.deg2rad(x[:, 4])
    y = x[:, 3, None] * np.column_stack([np.cos(tilt), np.sin(tilt)])
    forest = ExtraTreesRegressor(
        n_estimators=120, min_samples_leaf=5, random_state=42
    ).fit(x[:, :3], y)
    trees = []
    for estimator in forest.estimators_:
        t = estimator.tree_
        trees.append(
            [
                dict(
                    feature=int(t.feature[i]),
                    threshold=t.threshold[i],
                    left=int(t.children_left[i]),
                    right=int(t.children_right[i]),
                    back=t.value[i, 0, 0],
                    side=t.value[i, 1, 0],
                )
                for i in range(t.node_count)
            ]
        )
    payload = dict(
        version=VERSION,
        training_source=SOURCE,
        trees=trees,
        lower=x[:, :3].min(0).tolist(),
        upper=x[:, :3].max(0).tolist(),
    )
    raw = json.dumps(payload, separators=(",", ":"), allow_nan=False).encode()
    check = real[dates == held]
    provenance = dict(
        training_source=SOURCE,
        sha256=hashlib.sha256(raw).hexdigest(),
        records_sha256=hashlib.sha256(records.read_bytes()).hexdigest(),
        train_counts=dict(Counter(dates[dates != held].tolist())),
        holdout=str(held),
        holdout_rows=len(check),
    )
    out.parent.mkdir(parents=True, exist_ok=True)
    with out.open("xb") as f:
        f.write(raw)
    with receipt.open("x") as f:
        json.dump(provenance, f, indent=2, sort_keys=True)
    verify_spin(out)
    valid = (
        (check[:, :3] >= payload["lower"]) & (check[:, :3] <= payload["upper"])
    ).all(1)
    print(
        f"Trained on {len(x)} real records. Last date {held}, {sum(valid)}/{len(check)} in bounds."
    )
    if valid.any():
        back, side = forest.predict(check[valid, :3]).T
        print(
            "Spin magnitude MAE (rpm)",
            abs(np.hypot(back, side) - check[valid, 3]).mean(),
        )


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("records", type=Path, help="Private real TrackMan shot CSV")
    p.add_argument("out", type=Path, help="SpinModels.json in a fresh directory")
    args = p.parse_args()
    export(args.records, args.out)


if __name__ == "__main__":
    main()
