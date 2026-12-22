"""Fit spin components from a tracked club approach on a disjoint 58° block.

Optical matching is frozen. Selection uses calculated-only development shots.
Simulator club identity, delivery and spin are supervision and scoring data only.
The shot estimator consumes only Swift measurements in the prediction object.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import numpy as np

from flight import simulate
from vision.strike_approach import features as approach
from vision.strike_benchmark import BASE, PANELS
from vision.strike_delivery import angle_error, features, train
from vision.strike_network import export_network

# Compare static cues against the final 3-5 positions and auxiliary supervision.
# Output order is signed backspin followed by signed sidespin.
SPECS = [
    ("static", (16,), False, False),
    ("trajectory-linear", (), True, False),
    ("trajectory-small", (16,), True, False),
    ("trajectory-medium", (48, 24), True, False),
    ("joint-small", (24,), True, True),
    ("joint-medium", (48, 24), True, True),
]


def read(path, split):
    if split not in ("train", "dev"):
        raise ValueError("Only training and development data may select weights")
    accepted = []
    seen = set()
    lo, hi = (5000, 7400) if split == "train" else (1000, 1480)
    for line in path.read_text().splitlines():
        row = json.loads(line)
        ref = row["ref"]
        number = ref["seed"]
        offset = number - BASE[split] - PANELS.index(ref["panel"]) * 10000
        if (
            row["split"] != split
            or not lo <= offset < hi
            or number in seen
            or row["tilt"] != 58
            or row["shutter"] != 6000
            or row.get("optical") is not False
        ):
            raise ValueError("Duplicate or out-of-protocol Strike spin record")
        seen.add(number)
        if ref["panel"] == "core" and "speed_mps" in row["pred"]:
            accepted.append(row)
    return accepted


def inputs(pred):
    if "club_mps" in pred:
        return features(pred, "spin") + [1.0] + list(approach(pred))
    # No claim of club evidence when only the launch is available.
    return [
        pred["speed_mps"] / 50,
        pred["elevation_deg"] / 25,
        pred["azimuth_deg"] / 10,
    ] + [0.0] * 25


def labels(ref):
    angle = np.radians(ref["axis_deg"])
    spin = ref["spin_rpm"] / ref["speed_mps"]
    return [
        spin * np.cos(angle) / 80,
        spin * np.sin(angle) / 12,
        ref["attack_deg"] / 12,
        ref["loft_deg"] / 40,
        ref["lateral_mm"] / 35,
        ref["height_mm"] / 16,
    ]


def launch(rows, key):
    return np.asarray(
        [
            [
                r[key]["speed_mps"] / 0.44704,
                r[key]["elevation_deg"],
                r[key]["azimuth_deg"],
                r[key].get("spin_rpm", 0),
                r[key].get("axis_deg", 0),
            ]
            for r in rows
        ]
    )


def project(raw, baseline, policy):
    # Reject unsupported estimates rather than clipping them to a plausible value.
    mph, elevation, direction = baseline[:, :3].T
    back = raw[:, 0] * 80 * mph * 0.44704
    side = raw[:, 1] * 12 * mph * 0.44704
    rpm = np.hypot(back, side)
    axis = np.degrees(np.arctan2(side, back))
    low, cap = {"standard": (500, 50), "extended": (250, 75)}[policy]
    use = (
        (mph >= 25)
        & (mph <= 185)
        & (elevation >= 3)
        & (elevation <= 45)
        & (abs(direction) <= 16)
        & (rpm >= low)
        & (rpm <= 13000)
        & (abs(axis) <= cap)
    )
    result = baseline.copy()
    result[use, 3:] = np.column_stack((rpm, axis))[use]
    return result, int(use.sum())


def measure(actual, expected_landing, guess, groups):
    valid = guess[:, 3] > 0
    flight = simulate(guess)[:, :2]
    carry, side = abs(flight - expected_landing).T
    rpm = abs(guess[:, 3] - actual[:, 3])
    axis = angle_error(guess[:, 4] - actual[:, 4])
    # Rank the same launches, penalizing missing flights and large carry misses.
    penalty = np.where(valid, carry + side + rpm / 350 + axis / 6, 60)

    def stats(mask):
        ok = mask & valid
        if not ok.any():
            return {"n": 0}
        return dict(
            n=int(ok.sum()),
            carry=float(carry[ok].mean()),
            side=float(side[ok].mean()),
            rpm=float(rpm[ok].mean()),
            axis=float(axis[ok].mean()),
            p90_carry=float(np.quantile(carry[ok], 0.9)),
        )

    return dict(
        score=float(penalty.mean()),
        **{name: stats(mask) for name, mask in groups.items()},
    )


def compare(training, dev, destination):
    import torch

    if len(training) < 500 or len(dev) < 150:
        raise ValueError("Insufficient resolved training or development launches")
    torch.set_num_threads(1)
    x = np.array([inputs(r["pred"]) for r in training], dtype=np.float32)
    y = np.array([labels(r["ref"]) for r in training], dtype=np.float32)
    xd = np.array([inputs(r["pred"]) for r in dev], dtype=np.float32)
    actual, baseline = launch(dev, "ref"), launch(dev, "pred")
    goal = simulate(actual)[:, :2]
    driver = np.array([r["ref"]["club"] == "driver" for r in dev])
    plain = np.array([not r["ref"]["marked"] for r in dev])
    # Use the identical original reads for every guardrail. project() never
    # removes a baseline read. New projections appear in their own segment.
    paired = baseline[:, 3] > 0
    groups = dict(
        all=paired,
        driver=paired & driver,
        irons=paired & ~driver,
        plain=paired & plain,
        plain_driver=paired & plain & driver,
        no_head=paired & (xd[:, 19] == 0),
        recovered=~paired,
    )
    prior = measure(actual, goal, baseline, groups)
    result = dict(train_reads=len(x), dev_reads=len(dev), baseline=prior, models=[])
    candidates = []
    for key, widths, temporal, joint in SPECS:
        n = 28 if temporal else 20
        seeds = (19, 47, 83)
        models = []
        outputs = []
        for seed in seeds:
            model = train(x[:, :n], y if joint else y[:, :2], widths, seed)
            outputs.append(model(torch.from_numpy(xd[:, :n])).detach().numpy())
            models.append(model)
        for policy in ("standard", "extended"):
            scores = []
            for seed, out in zip(seeds, outputs, strict=True):
                predicted, used = project(out, baseline, policy)
                metrics = measure(actual, goal, predicted, groups)
                scores.append(dict(seed=seed, used=used, **metrics))
            losses = [a["score"] for a in scores]
            mid = int(np.argsort(losses)[1])
            representative = scores[mid]
            mean = float(np.mean(losses))
            result["models"].append(
                dict(
                    name=key,
                    policy=policy,
                    mean=mean,
                    median_seed=seeds[mid],
                    runs=scores,
                )
            )
            # Protect carry on plain balls and drivers. Keep the previous model
            # when the apparent improvement is marginal or coverage drops.
            if (
                mean < prior["score"] * 0.98
                and representative["score"] < prior["score"]
                and representative["all"]["n"] >= prior["all"]["n"]
                and all(
                    prior[k]["n"] > 0
                    and representative[k]["carry"] <= prior[k]["carry"]
                    for k in ["plain", "driver", "plain_driver", "all"]
                )
                and representative["all"]["axis"] <= prior["all"]["axis"] + 0.5
            ):
                candidates.append((mean, key, policy, models[mid], seeds[mid]))
    result["selected"] = None
    if candidates:
        _, name, policy, model, seed = min(candidates, key=lambda item: item[0])
        net = export_network(model)
        net["encoding"] = policy
        (destination / "approach.json").write_text(json.dumps(net, allow_nan=False))
        result["selected"] = dict(name=name, policy=policy, seed=seed)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("train", type=Path)
    parser.add_argument("dev", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    train_rows, dev_rows = read(args.train, "train"), read(args.dev, "dev")
    args.out.mkdir(parents=True, exist_ok=False)
    report = compare(train_rows, dev_rows, args.out)
    (args.out / "selection.json").write_text(
        json.dumps(report, indent=2, allow_nan=False) + "\n"
    )
    print(report["selected"])


if __name__ == "__main__":
    main()
