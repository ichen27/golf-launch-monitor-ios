"""Compare RGB plus operator settings against club and tee alone.

Fit a camera-independent control with the same forest learner, training
targets, per-club residuals, and global range clipping as rtx_metrics.
The control has no access to pixels or model predictions. Join the two
frozen sets of predictions only when scoring common held-out strike reads.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from pathlib import Path

import numpy as np

from vision import rtx_data as data
from vision import rtx_metrics as metrics
from vision.temporal_stream import checksum, read, write

NAME = "metadata.npz"


def design(params, ids, model):
    """Center tee clearance by the club's training median, retaining raw mm."""
    which = {c: i for i, c in enumerate(model["clubs"])}
    rows = [params[k] for k in ids]
    if any(
        set(r) != {"club", "teeMM"}
        or r["club"] not in which
        or type(r["teeMM"]) is not int
        or not 0 <= r["teeMM"] <= 102
        for r in rows
    ):
        raise ValueError("Expected a known club and integer tee clearance only")
    club = [which[r["club"]] for r in rows]
    tee = np.asarray([r["teeMM"] for r in rows])
    x = np.column_stack((tee, tee - model["centers"][club])).astype(np.float32)
    return x, model["baseline"][club]


def train(root):
    from vision.scene_policy import deprecated

    deprecated("rtx_control.train")


def _train_archived(root):
    truth = data.labels(root, "train")
    params = data.settings(root, "train")
    if truth.keys() != params.keys() or any(
        (t["club"], t["teeMM"]) != (params[k]["club"], params[k]["teeMM"])
        for k, t in truth.items()
    ):
        raise ValueError("Settings differ from training roster")
    ids = [k for k, t in truth.items() if t["kind"] == "strike"]
    clubs = sorted({r["club"] for r in params.values()})
    groups = [[k for k in ids if params[k]["club"] == club] for club in clubs]
    if len(clubs) != 39 or any(len(group) != 20 for group in groups):
        raise ValueError("Expected 20 training strikes for each of 39 clubs")
    strikes = {k: metrics.targets(truth[k]) for k in ids}
    y = np.stack(list(strikes.values()))
    model = dict(
        clubs=np.asarray(clubs),
        centers=np.array([np.median([params[k]["teeMM"] for k in g]) for g in groups]),
        baseline=np.stack([np.median([strikes[k] for k in g], axis=0) for g in groups]),
        minimum=y.min(axis=0),
        maximum=y.max(axis=0),
    )
    x, base = design(params, ids, model)
    model.update(metrics.fit(x, y - base))
    dest = root / "control"
    dest.mkdir()
    with (dest / NAME).open("xb") as f:
        np.savez_compressed(f, **model)
    write(
        dest / "training.json",
        dict(
            fields=metrics.FIELDS,
            inputs=["club", "teeMM"],
            train_strikes=len(ids),
            train_controls_excluded=len(truth) - len(ids),
            clubs=clubs,
            trees_per_field=metrics.TREES,
            depth=metrics.DEPTH,
            seed=metrics.SEED,
            files={NAME: checksum(dest / NAME)},
            transform="Club-specific median targets plus forest residuals from raw and club-centered tee clearance.",
        ),
    )
    print(
        len(ids), "training strikes", (dest / NAME).stat().st_size, "bytes", flush=True
    )


def verify(dest):
    manifest = read(dest / "training.json")
    if (
        manifest["fields"] != list(metrics.FIELDS)
        or checksum(dest / NAME) != manifest["files"][NAME]
    ):
        raise ValueError("Metadata control weights or fields changed")


def predict(root):
    dest = root / "control"
    verify(dest)
    with np.load(dest / NAME, allow_pickle=False) as f:
        model = dict(f)
    params = data.settings(root, "test")
    ids = list(params)
    x, base = design(params, ids, model)
    y = np.clip(base + metrics.residuals(model, x), model["minimum"], model["maximum"])
    outputs = {
        k: dict(**params[k], values=metrics.values(row))
        for k, row in zip(ids, y, strict=True)
    }
    write(dest / "predictions.json", outputs)
    write(
        dest / "receipt.json",
        {k: checksum(dest / k) for k in ("training.json", "predictions.json")},
    )


def compare(truth, control, rgb, views):
    if control.keys() != truth.keys() or any(
        (r["club"], r["teeMM"]) != (truth[k]["club"], truth[k]["teeMM"])
        or set(r["values"]) != set(metrics.FIELDS)
        for k, r in control.items()
    ):
        raise ValueError("Control predictions differ from the test roster or fields")
    rows = [dict(r, baseline=control[r["event_id"]]["values"]) for r in rgb]
    result = metrics.summarize(truth, rows, views)
    result["measurement"]["baseline"] = "club-tee-forest"
    result["comparison"] = (
        "Per-camera errors on common strike reads. Positive MAE gain favors RGB plus settings over "
        "the shared club and tee control. Paired 95% intervals use 2000 family resamples. "
        "Overall and by_club are descriptive counts with repeated camera views of the same swings."
    )
    return result


def score(root):
    dest = root / "control"
    verify(dest)
    metrics.verify(root / "metrics")
    for folder in (dest, root / "metrics"):
        receipt = read(folder / "receipt.json")
        for name in ("training.json", "predictions.json"):
            if receipt[name] != checksum(folder / name):
                raise ValueError("Changed frozen predictions or training record")
    original = read(root / "metrics/scores.json")
    result = compare(
        data.labels(root, "test"),
        read(dest / "predictions.json"),
        read(root / "metrics/predictions.json"),
        data.VIEWS,
    )
    if (
        original["measurement"]["roster_sha256"]
        != result["measurement"]["roster_sha256"]
    ):
        raise ValueError("RGB and control comparisons have different rosters")
    write(dest / "scores.json", result)
    print("Paired strikes", {v: r["reads"] for v, r in result["by_view"].items()})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("action", choices=("train", "predict", "score"))
    args = parser.parse_args()
    {"train": train, "predict": predict, "score": score}[args.action](args.root)


if __name__ == "__main__":
    main()
