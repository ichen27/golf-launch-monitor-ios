"""Export the frozen optical ranker and a regulation-only spin prior for Swift."""

import argparse
import json
from pathlib import Path

import numpy as np
import torch
from sklearn.ensemble import ExtraTreesRegressor

from evaluate import estimate_spin, read_records


def export(weights, records, out):
    model = torch.load(weights, weights_only=True, map_location="cpu")
    params = model["rank"]
    optical = dict(
        mean=model["mean"].tolist(),
        scale=model["scale"].tolist(),
        layers=[
            dict(
                weights=params[f"{k}.weight"].tolist(),
                bias=params[f"{k}.bias"].tolist(),
            )
            for k in [0, 2, 4]
        ],
    )
    _, x, _ = read_records(records)
    tilt = np.deg2rad(x[:, 4])
    y = x[:, 3, None] * np.column_stack([np.cos(tilt), np.sin(tilt)])
    forest = ExtraTreesRegressor(
        n_estimators=120, min_samples_leaf=5, random_state=42
    ).fit(x[:, :3], y)
    check = estimate_spin(x, x)
    back, side = forest.predict(x[:, :3]).T
    np.testing.assert_allclose(
        check[:, 3:],
        np.column_stack([np.hypot(back, side), np.rad2deg(np.arctan2(side, back))]),
    )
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
        version=1,
        optical=optical,
        trees=trees,
        lower=x[:, :3].min(0).tolist(),
        upper=x[:, :3].max(0).tolist(),
    )
    out.write_text(json.dumps(payload, separators=(",", ":"), allow_nan=False))
    print("Regulation model rows", len(x), "limits", payload["lower"], payload["upper"])
    print("Check prediction", estimate_spin(x, np.array([[100.0, 15.0, 0.0]])))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("weights", type=Path)
    p.add_argument("records", type=Path)
    p.add_argument("out", type=Path)
    a = p.parse_args()
    export(a.weights, a.records, a.out)


if __name__ == "__main__":
    main()
