"""Fit SharedImpact v1 to out-of-family Omniverse video estimates.

Separate training families for delivery and spin correction. Only the ten
single-view launch and delivery estimates enter reconstruction. All are
estimated, with unknown error scales. Spin, carry, offline, camera poses and
simulator timing are never input features. No approximate club mappings.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from collections import Counter, defaultdict
from pathlib import Path

import numpy as np

from iOS.Tools.shared_schema import fingerprint, validate
from vision import rtx_data as data
from vision import rtx_metrics as metrics
from vision import shared_impact as impact
from vision.shared_data import CLUBS, FIELDS
from vision.shared_train import fit_network
from vision.temporal_stream import checksum, read, write

# Shared schema uses mph, degrees right/up positive, mm toe/high positive,
# then rpm and axis degrees. Face and dynamic loft are at face center.
INPUT = (
    "ball_mph",
    "elevation_deg",
    "direction_deg",
    "club_mph",
    "path_deg",
    "attack_deg",
    "face_deg",
    "loft_deg",
    "lateral_mm",
    "height_mm",
)
OUTPUT = (*INPUT[3:], "spin_rpm", "axis_deg")
CORRECTION = 3
EPOCHS = 32


def partition(truth):
    """Club-stratified deterministic four-fold assignment of whole families."""
    groups = defaultdict(set)
    owner = {}
    for r in truth.values():
        club, family = r["club"], r["family"]
        if owner.setdefault(family, club) != club:
            raise ValueError("Family shared between clubs")
        groups[club].add(family)
    if len(groups) != 39 or not set(CLUBS) <= groups.keys() or len(CLUBS) != 13:
        raise ValueError("Expected all clubs and all exact SharedImpact profiles")
    folds = {}
    # Family IDs are randomized at authoring. Assign four of each club's
    # fifteen families to correction, without looking at strikes or targets.
    for families in groups.values():
        if len(families) != 15:
            raise ValueError("Expected fifteen training families per club")
        for i, family in enumerate(sorted(families)):
            folds[family] = (i + CORRECTION) % 4
    return {k: folds[r["family"]] for k, r in truth.items()}


def cross_fit(params, pixels, truth, folds):
    """Fit 14-field RGB models per fold with entirely local preprocessing."""
    strikes = {k: metrics.targets(r) for k, r in truth.items() if r["kind"] == "strike"}
    records = []
    report = []
    for fold in range(4):
        # Delivery must never see correction labels, even indirectly via the
        # camera models producing its training features.
        train = [k for k in strikes if folds[k] not in (fold, CORRECTION)]
        held = [k for k in strikes if folds[k] == fold]
        groups = defaultdict(list)
        for k in train:
            groups[params[k]["club"]].append(k)
        clubs = sorted(groups)
        if len(clubs) != 39:
            raise ValueError("A camera training fold lacks club coverage")
        y = np.stack([strikes[k] for k in train])
        base = np.stack(
            [np.median([strikes[k] for k in groups[c]], axis=0) for c in clubs]
        )
        info = dict(fold=fold, fit_strikes=len(train), held_strikes=len(held), views={})
        for view in data.VIEWS:
            rows = pixels[view]
            fit_ids = [k for k in train if rows[k] is not None]
            held_ids = [k for k in held if rows[k] is not None]
            if not held_ids or {params[k]["club"] for k in fit_ids} != set(clubs):
                raise ValueError("Incomplete camera fold")
            centers = np.stack(
                [
                    np.median(
                        [rows[k] for k in groups[c] if rows[k] is not None], axis=0
                    )
                    for c in clubs
                ]
            )
            settings = dict(clubs=clubs, baseline=base, centers=centers)
            x, initial = metrics.design(params, rows, fit_ids, settings)
            forest = metrics.fit(x, np.stack([strikes[k] for k in fit_ids]) - initial)
            b, start = metrics.design(params, rows, held_ids, settings)
            estimates = np.clip(
                start + metrics.residuals(forest, b), y.min(axis=0), y.max(axis=0)
            )
            values = dict(zip(held_ids, map(metrics.values, estimates), strict=True))
            records.extend(
                dict(
                    event_id=k, view=view, club=params[k]["club"], values=values.get(k)
                )
                for k in held
            )
            info["views"][view] = dict(fit_reads=len(fit_ids), held_reads=len(held_ids))
            print("camera fold", fold, view, len(fit_ids), len(held_ids), flush=True)
        report.append(info)
    return records, report


def measurements(rows):
    """Return v1 inputs in the app order with no synthetic confidence."""
    view = np.array([r["view"] for r in rows])
    club = np.array([r["club"] for r in rows])
    values = np.array([[r["values"][k] for k in INPUT] for r in rows], dtype=float)
    if not len(rows) or not np.isfinite(values).all() or not np.isin(club, CLUBS).all():
        raise ValueError("Expected supported complete video estimates")
    return (
        view,
        club,
        values,
        np.full_like(values, np.nan),
        np.full(values.shape, "estimated"),
    )


def fit_shared(records, truth, folds):
    selected = [r for r in records if r["club"] in CLUBS and r["values"] is not None]
    args = measurements(selected)
    x, base, valid = impact.inputs(*args)
    ids = [r["event_id"] for r in selected]
    stages = np.array([folds[k] == CORRECTION for k in ids])
    a, b = valid & ~stages, valid & stages
    y = np.stack([metrics.targets(truth[k]) for k in ids])
    target = y[:, [metrics.FIELDS.index(f) for f in OUTPUT]]
    delivery = fit_network(x[a], (target[a, :7] - base[a]) / impact.DELTA, EPOCHS, 971)
    _, clubs, values, _, _ = args
    _, spin, z, ok = impact.physical(delivery, clubs[b], values[b], x[b], base[b])
    residual = impact.components(target[b, 7:]) - spin
    correction = fit_network(z[ok], residual[ok] / 1000, EPOCHS, 973)
    networks = dict(delivery=delivery, correction=correction)
    model = dict(version=1, modelID=fingerprint(networks), **networks)
    validate(model)

    def counts(mask):
        rows = [r for r, take in zip(selected, mask, strict=True) if take]
        return dict(
            rows=len(rows),
            strikes=len({r["event_id"] for r in rows}),
            families=len({truth[r["event_id"]]["family"] for r in rows}),
            by_view=dict(Counter(r["view"] for r in rows)),
            by_club=dict(Counter(r["club"] for r in rows)),
        )

    accepted = np.zeros_like(b)
    accepted[b] = ok
    return model, dict(
        delivery=counts(a),
        correction=counts(accepted),
        correction_rejected=int((~ok).sum()),
        invalid_inputs=int((~valid).sum()),
    )


def train(root):
    from vision.scene_policy import deprecated

    deprecated("rtx_shared.train")


def _train_archived(root):
    import cv2

    cv2.setNumThreads(1)
    truth = data.labels(root, "train")
    folds = partition(truth)
    params, pixels = metrics.observations(root, "train")
    if params.keys() != truth.keys() or any(
        params[k] != dict(club=r["club"], teeMM=r["teeMM"]) for k, r in truth.items()
    ):
        raise ValueError("Training settings mismatch")
    records, counts = cross_fit(params, pixels, truth, folds)
    model, run = fit_shared(records, truth, folds)
    dest = root / "shared"
    dest.mkdir()
    write(dest / "model.json", model)
    write(dest / "folds.json", folds)
    write(dest / "out_of_fold.json", records)
    write(
        dest / "training.json",
        dict(
            modelID=model["modelID"],
            epochs=EPOCHS,
            version=1,
            clubs=CLUBS,
            inputs=INPUT,
            outputs=OUTPUT,
            schema_fields=FIELDS,
            source="estimated",
            confidence=None,
            camera_folds=counts,
            correction_fold=CORRECTION,
            files={
                name: checksum(dest / name)
                for name in ("model.json", "folds.json", "out_of_fold.json")
            },
            **run,
        ),
    )
    print(run, flush=True)


def infer(model, params, records):
    pending = {(k, v) for k in params for v in data.VIEWS}
    selected = []
    results = []
    for r in records:
        key = (r["event_id"], r["view"])
        if key not in pending or r["club"] != params[key[0]]["club"]:
            raise ValueError("Unpaired video estimates")
        pending.remove(key)
        reason = None
        if r["club"] not in CLUBS:
            reason = "unsupported_club"
        elif r["values"] is None:
            reason = "missing_video"
        else:
            selected.append(r)
        results.append(
            dict(
                event_id=key[0], view=key[1], club=r["club"], values=None, reason=reason
            )
        )
    if pending:
        raise ValueError("Incomplete video estimates")
    if selected:
        predicted = impact.predict(model, *measurements(selected))
        available = (r for r in results if r["reason"] is None)
        for r, vector in zip(available, predicted, strict=True):
            if np.isfinite(vector).all():
                r["values"] = dict(zip(OUTPUT, vector.tolist(), strict=True))
            else:
                r["reason"] = "shared_rejection"
    return results


ARTIFACTS = (
    "shared/training.json",
    "shared/model.json",
    "shared/predictions.json",
    "metrics/predictions.json",
    "settings/test.json",
)


def predict(root):
    dest = root / "shared"
    metadata = read(dest / "training.json")
    if checksum(dest / "model.json") != metadata["files"]["model.json"]:
        raise ValueError("Changed shared impact model")
    model = impact.load_model(dest / "model.json")
    params = data.settings(root, "test")
    upstream = read(root / "metrics/predictions.json")
    results = infer(model, params, upstream)
    write(dest / "predictions.json", results)
    write(dest / "receipt.json", {k: checksum(root / k) for k in ARTIFACTS})


def panel(rows, intervals=False):
    # Keep the same family bootstrap and axis wrapping as the video arm.
    # Only score the nine updated fields. Other values merely preserve the
    # common metric layout and are removed from the returned scores.
    result = metrics.summary(rows, intervals=intervals)
    result["metrics"] = {k: result["metrics"][k] for k in OUTPUT}
    strikes = [r for r in rows if r["reference"]]
    supported = sum(r["club"] in CLUBS for r in strikes)
    reasons = Counter(r["reason"] for r in strikes if r["values"] is None)
    result.update(
        supported_strikes=supported,
        unsupported_strikes=len(strikes) - supported,
        supported_coverage=result["reads"] / supported if supported else None,
        missing=dict(reasons),
    )
    return result


def summarize(truth, upstream, results):
    original = {(r["event_id"], r["view"]): r for r in upstream}
    expected = {(k, v) for k in truth for v in data.VIEWS}
    if len(original) != len(upstream) or original.keys() != expected:
        raise ValueError("Incomplete original video returns")
    groups = defaultdict(list)
    for r in results:
        key = r["event_id"], r["view"]
        if key not in expected:
            raise ValueError("Unknown or duplicate shared return")
        expected.remove(key)
        label = truth[key[0]]
        rgb = original[key]
        if label["club"] != r["club"] or rgb["club"] != r["club"]:
            raise ValueError("Changed club")
        baseline = rgb["values"]
        estimate = r["values"]
        if estimate is not None and (
            r["club"] not in CLUBS or baseline is None or set(estimate) != set(OUTPUT)
        ):
            raise ValueError("Invalid shared output")
        ref = (
            metrics.values(metrics.targets(label))
            if label["kind"] == "strike"
            else None
        )
        groups[key[1]].append(
            dict(
                club=r["club"],
                family=label["family"],
                reference=ref,
                baseline=baseline,
                values=None if estimate is None else baseline | estimate,
                reason=r["reason"],
            )
        )
    if expected:
        raise ValueError("Missing shared returns")
    by_view = {}
    for view, rows in groups.items():
        clubs = defaultdict(list)
        for r in rows:
            clubs[r["club"]].append(r)
        by_view[view] = dict(
            **panel(rows, True), by_club={c: panel(rs) for c, rs in clubs.items()}
        )
    return dict(
        scope=metrics.SCOPE,
        events=len(truth),
        supported_clubs=CLUBS,
        unsupported_clubs=sorted({r["club"] for r in truth.values()} - set(CLUBS)),
        comparison="SharedImpact v1 versus each original RGB and settings estimate on common strike reads. "
        "Positive MAE gain favors SharedImpact. Paired 95% intervals use 2000 whole-family resamples. "
        "Coverage includes all strikes. Supported coverage uses only exact club matches.",
        by_view=by_view,
    )


def score(root):
    dest = root / "shared"
    receipt = read(dest / "receipt.json")
    if any(receipt[k] != checksum(root / k) for k in ARTIFACTS):
        raise ValueError("Changed frozen shared inputs or predictions")
    if (
        read(root / "metrics/receipt.json")["predictions.json"]
        != receipt["metrics/predictions.json"]
    ):
        raise ValueError("Upstream predictions have changed")
    result = summarize(
        data.labels(root, "test"),
        read(root / "metrics/predictions.json"),
        read(dest / "predictions.json"),
    )
    write(dest / "scores.json", result)
    print("Shared returns", {v: r["reads"] for v, r in result["by_view"].items()})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("action", choices=("train", "predict", "score"))
    args = parser.parse_args()
    {"train": train, "predict": predict, "score": score}[args.action](args.root)


if __name__ == "__main__":
    main()
