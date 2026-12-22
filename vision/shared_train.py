"""Fit a common reconstruction and spin residual. Separate fit and held-out scoring commands."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import numpy as np

from iOS.Tools.shared_schema import fingerprint, validate
from vision.shared_confidence import simulated_confidence
from vision.shared_data import (
    CONFIDENCE_VERSION,
    FIELDS,
    OFFSET_VERSION,
    SEEDS,
    VERSION,
    VIEWS,
    generate,
)
from vision.shared_impact import (
    DELTA,
    components,
    delivery_gain,
    inputs,
    load_model,
    physical,
    predict,
)


def _measurements(data, version):
    args = data.view, data.club, data.values, data.sigma, data.source
    if version == 2:
        return (*args, simulated_confidence(data))
    return args


def _generator_version(split):
    if split.endswith("3"):
        return CONFIDENCE_VERSION
    return OFFSET_VERSION if split.endswith("2") else VERSION


def fit_network(x, y, epochs, seed):
    import torch
    from torch import nn

    torch.set_num_threads(2)
    torch.manual_seed(seed)
    if not (len(x) and np.isfinite(x).all() and np.isfinite(y).all()):
        raise ValueError("Training requires finite paired examples")
    # V2 delivery training scores the residual actually applied at inference.
    # A trust of one locks the observation without dividing by a vanishing gain.
    gain = None
    if x.shape[1] == 67:
        gain = torch.tensor(delivery_gain(x), dtype=torch.float32)
    x, y = (torch.tensor(a, dtype=torch.float32) for a in (x, y))
    net = nn.Sequential(
        nn.Linear(x.shape[1], 64),
        nn.ReLU(),
        nn.Linear(64, 48),
        nn.ReLU(),
        nn.Linear(48, y.shape[1]),
    )
    optimizer = torch.optim.AdamW(net.parameters(), lr=0.004)
    schedule = torch.optim.lr_scheduler.CosineAnnealingLR(
        optimizer, epochs, eta_min=0.0004
    )
    loss = nn.SmoothL1Loss(beta=0.35)
    for _ in range(epochs):
        for ids in torch.randperm(len(x)).split(1024):
            optimizer.zero_grad(set_to_none=True)
            predicted = net(x[ids])
            if gain is not None:
                predicted = predicted * gain[ids]
            loss(predicted, y[ids]).backward()
            optimizer.step()
        schedule.step()
    return [
        {"weights": layer.weight.tolist(), "bias": layer.bias.tolist()}
        for layer in net
        if isinstance(layer, nn.Linear)
    ]


def train(count, epochs, recipe):
    from vision.scene_policy import deprecated

    deprecated("shared_train.train")


def _train_archived(count, epochs, recipe):
    if not 928 <= count <= 100_000 or epochs < 1:
        raise ValueError("Use 928 to 100000 independent events and positive epochs")
    splits = {
        "primary": "train",
        "paired": "train",
        "varied": "train2",
        # Keep the original architecture as a same-data control.
        "unweighted": "train3",
        "confidence": "train3",
    }
    if recipe not in splits:
        raise ValueError("Unknown training recipe")
    split = splits[recipe]
    version = 2 if recipe == "confidence" else 1
    data = generate(split, count)
    # Randomize the collision law once per event. All views share a label,
    # and the network gets no indicator of which simulator generated it.
    draw = np.random.default_rng(982).random(count)[data.seed - SEEDS[split]]
    if recipe != "primary":
        laws = ["control"] if recipe == "paired" else ["control", "offset"]
        for i, law in enumerate(laws):
            alternate = generate(split, count, **{law: True})
            mask = np.floor(draw * (1 + len(laws))) == i
            for key in ("values", "source", "sigma", "quality", "truth"):
                getattr(data, key)[mask] = getattr(alternate, key)[mask]
            del alternate
    x, base, valid = inputs(*_measurements(data, version))
    # Split by entire 44-event club blocks. The second stage learns on
    # genuinely unseen reconstructions, including their correlated errors.
    first = ((data.seed - SEEDS[split]) // 44) % 3 != 2
    use = valid & ~data.whiff
    a, b = use & first, use & ~first
    delivery = fit_network(x[a], (data.truth[a, 3:10] - base[a]) / DELTA, epochs, 971)
    _, spin, z, ok = physical(delivery, data.club[b], data.values[b], x[b], base[b])
    target = components(data.truth[b, 10:]) - spin
    correction = fit_network(z[ok], target[ok] / 1000, epochs, 973)
    networks = dict(delivery=delivery, correction=correction)
    model = dict(version=version, modelID=fingerprint(networks), **networks)
    validate(model)
    return model, {
        "generator": _generator_version(split),
        "recipe": recipe,
        "events": count,
        "epochs": epochs,
        "firstEvent": SEEDS[split],
        "modelID": model["modelID"],
        "deliveryRows": int(a.sum()),
        "correctionRows": int(ok.sum()),
        "motionFields": list(FIELDS[3:]),
    }


def summary(pred, truth, whiff):
    returned = np.isfinite(pred).all(1)
    valid = returned & ~whiff
    delta = pred[valid] - truth[valid, 3:]
    delta[:, -1] = (delta[:, -1] + 180) % 360 - 180
    errors = np.abs(delta)
    return {
        "strikes": int((~whiff).sum()),
        "returns": int(valid.sum()),
        "jointPasses": int((errors[:, -2:] <= [300, 5]).all(1).sum()),
        "whiffs": int(whiff.sum()),
        "whiffReturns": int((returned & whiff).sum()),
        "mae": dict(zip([*FIELDS[3:], "rpm", "axis"], errors.mean(0).round(3).tolist()))
        if len(errors)
        else None,
    }


def agreement(seed, view, whiff, predictions):
    """Compare independent estimates from the same swing, without pooling camera views."""
    from itertools import combinations

    result = {}
    for left, right in combinations(VIEWS, 2):
        a = np.flatnonzero((view == left) & ~whiff)
        b = np.flatnonzero((view == right) & ~whiff)
        events, i, j = np.intersect1d(seed[a], seed[b], return_indices=True)
        diff = predictions[a[i], -2:] - predictions[b[j], -2:]
        delta = diff[np.isfinite(diff).all(1)]
        delta[:, 1] = (delta[:, 1] + 180) % 360 - 180
        mean = np.abs(delta).mean(0) if len(delta) else (None, None)
        result[left + "-" + right] = dict(
            strikes=len(events),
            commonReturns=len(delta),
            meanAbsoluteRpmGap=mean[0],
            meanAbsoluteAxisGap=mean[1],
        )
    return result


def _diagnostics(data, x, predictions, mask):
    """Compare raw and reconstructed delivery on the same individual readings."""
    strikes = mask & ~data.whiff
    returned = strikes & np.isfinite(predictions).all(1)
    delta = predictions[returned, -2:] - data.truth[returned, -2:]
    delta[:, 1] = (delta[:, 1] + 180) % 360 - 180
    bias = delta.mean(0).round(3).tolist() if len(delta) else [None, None]
    result = {}
    for i, field in enumerate(FIELDS[3:], 3):
        visible = strikes & (x[:, 10 + i] == 1)
        trust = x[:, 57 + i]
        result[field] = {}
        for name, group in (
            ("unknown", trust < 0),
            ("below0.75", (trust >= 0) & (trust < 0.75)),
            ("atLeast0.75", trust >= 0.75),
        ):
            available = visible & group
            common = available & returned
            ref = data.truth[common, i]
            paired = np.column_stack(
                (data.values[common, i], predictions[common, i - 3])
            )
            mae = (
                np.abs(paired - ref[:, None]).mean(0).round(3).tolist()
                if len(ref)
                else [None, None]
            )
            result[field][name] = dict(
                available=int(available.sum()),
                paired=len(ref),
                inputMAE=mae[0],
                modelMAE=mae[1],
            )
    return {"spinBias": dict(rpm=bias[0], axis=bias[1]), "deliveryByConfidence": result}


def score(model, data):
    args = _measurements(data, model["version"])
    predictions = predict(model, *args)
    # Compare on the same physical returns before and after spin correction.
    x, base, valid = inputs(*args)
    uncorrected = np.full_like(predictions, np.nan)
    delivery, spin, _, ok = physical(
        model["delivery"], data.club[valid], data.values[valid], x[valid], base[valid]
    )
    at = np.flatnonzero(valid)[ok]
    uncorrected[at] = np.column_stack(
        (
            delivery[ok],
            np.linalg.norm(spin[ok], axis=1),
            np.rad2deg(np.arctan2(spin[ok, 1], spin[ok, 0])),
        )
    )
    results = {}
    # Group by directly usable club evidence. Missing flight stays in the overall denominator.
    has_club = x[:, 13:20].any(1)
    for view in VIEWS:
        mask = data.view == view
        paired = (
            mask & np.isfinite(predictions).all(1) & np.isfinite(uncorrected).all(1)
        )

        def report(rows, selection):
            return summary(
                rows[selection], data.truth[selection], data.whiff[selection]
            )

        results[view] = {
            "all": report(predictions, mask),
            "withClub": report(predictions, mask & valid & has_club),
            "launchOnly": report(predictions, mask & valid & ~has_club),
            "pairedPhysics": report(uncorrected, paired),
            "pairedCorrected": report(predictions, paired),
        }
        if model["version"] == 2:
            results[view]["all"].update(_diagnostics(data, x, predictions, mask))
    return results, agreement(data.seed, data.view, data.whiff, predictions)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="task", required=True)
    fit = sub.add_parser("fit")
    fit.add_argument("output", type=Path)
    fit.add_argument("--events", type=int, default=66000)
    fit.add_argument(
        "--recipe",
        choices=["primary", "paired", "varied", "unweighted", "confidence"],
        default="varied",
    )
    fit.add_argument("--epochs", type=int, default=32)
    evaluate = sub.add_parser("score")
    evaluate.add_argument("model", type=Path)
    evaluate.add_argument("--events", type=int, default=11000)
    evaluate.add_argument(
        "--split",
        choices=["dev", "test", "dev2", "test2", "dev3", "test3"],
        default="dev2",
    )
    args = parser.parse_args()
    if args.task == "fit":
        args.output.mkdir(mode=0o700, parents=True, exist_ok=False)
        model, report = train(args.events, args.epochs, args.recipe)
        for name, value in [("SharedImpact", model), ("training", report)]:
            (args.output / (name + ".json")).write_text(
                json.dumps(value, allow_nan=False)
            )
    else:
        model = load_model(args.model)
        report = {
            "modelID": model["modelID"],
            "split": args.split,
            "events": args.events,
            "generator": _generator_version(args.split),
            "firstEvent": SEEDS[args.split],
        }
        laws = ["primary", "control"]
        if args.split.endswith(("2", "3")):
            laws.append("offset")
        report["agreement"] = {}
        for law in laws:
            options = {} if law == "primary" else {law: True}
            report[law], report["agreement"][law] = score(
                model, generate(args.split, args.events, **options)
            )
    print(json.dumps(report, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
