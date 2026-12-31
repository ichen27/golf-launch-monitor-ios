"""Replay each proposed head on the same club deliveries as the frozen control."""

import argparse
import platform
from pathlib import Path

import numpy as np
import scipy

from vision.architecture import __main__ as archive
from vision.architecture.study import BASE, _joint
from vision.hybrid import __main__ as prior
from vision.hybrid import air, data, experiment, impact, metrics
from vision.hybrid.experiment import dump

from . import model

CONTROL = BASE["impact"]


def _code():
    return archive.code() | {
        str(p.relative_to(prior.ROOT)): data.digest(p)
        for p in Path(__file__).resolve().parent.glob("*.py")
    }


def _fit(key, train):
    # All complete training rows are available to the shared residual model.
    x = data.inputs(train, "impact")
    y = data.targets(train, "impact")
    return {v: model.fit(key, v, x, y) for v in model.VARIANTS}


def _delta(control, trial, y, rows):
    """A negative delta means the trial landed closer on a common read."""
    ok = np.isfinite(control).all(1) & np.isfinite(trial).all(1)
    days = np.array([r["date"] for r in rows])[ok]
    delta = metrics.misses(trial[ok], y[ok]) - metrics.misses(control[ok], y[ok])

    def counts(d):
        return dict(
            n=len(d),
            wins=int((d < 0).sum()),
            losses=int((d > 0).sum()),
            ties=int((d == 0).sum()),
            mean_yd=float(d.mean()) if len(d) else None,
        )

    return dict(
        **counts(delta), dates={d: counts(delta[days == d]) for d in np.unique(days)}
    )


def _report(stage, rows, predictions):
    y = data.targets(rows, stage)
    control = predictions[CONTROL]
    result = {}
    for name, pred in predictions.items():
        result[name] = dict(
            **metrics.report(stage, rows, pred, y),
            objective=metrics.objective(stage, rows, pred, y),
            paired=metrics.paired(stage, control, pred, y, rows),
        )
        if stage == "air":
            result[name]["landing_delta"] = _delta(control, pred, y, rows)
    return result


def _head(rows, club):
    selected = [r for r in rows if r["club"] == club]
    return dict(club=club, attempts=len(selected), coverage=data.coverage(selected))


def development(rows, plan):
    if any(plan[r["date"]] < 0 for r in rows):
        raise ValueError("Remove transfer dates before fitting")
    test = experiment._subset(rows, "impact")
    folds = np.array([plan[r["date"]] for r in test])
    if len(np.unique(folds)) < 3:
        raise ValueError("Need at least three development folds")
    y = data.targets(test, "impact")
    baseline = np.full_like(y, np.nan)
    for fold in np.unique(folds):
        train = [test[i] for i in np.flatnonzero(folds != fold)]
        valid = [test[i] for i in np.flatnonzero(folds == fold)]
        control = experiment._fit("impact", CONTROL, train)
        baseline[folds == fold] = experiment.predict(control, "impact", valid)
    result = dict(
        coverage=data.coverage(rows),
        control=metrics.metrics("impact", baseline, y),
        objective=metrics.objective("impact", test, baseline, y),
        heads={},
    )
    for key, head in model.PROFILES.items():
        result["heads"][key] = summary = _head(rows, head.club)
        selected = np.array([r["club"] == head.club for r in test])
        subset = [test[i] for i in np.flatnonzero(selected)]
        if not subset:
            continue
        pred = {CONTROL: baseline[selected]}
        pred.update({v: np.full_like(pred[CONTROL], np.nan) for v in model.VARIANTS})
        for fold in np.unique(folds[selected]):
            train = [test[i] for i in np.flatnonzero(folds != fold)]
            valid = [test[i] for i in np.flatnonzero(selected & (folds == fold))]
            x = data.inputs(valid, "impact")
            for v, state in _fit(key, train).items():
                pred[v][folds[selected] == fold] = model.predict(state, x)
        summary["impact"] = _report("impact", subset, pred)
    return result


def transfer(rows, states, control, law):
    """Counterfactuals only. A driver row appears once in each driver scenario."""
    result = dict(coverage=data.coverage(rows), heads={})
    test = experiment._subset(rows, "impact")
    for key, head in model.PROFILES.items():
        result["heads"][key] = summary = _head(rows, head.club)
        subset = [r for r in test if r["club"] == head.club]
        joint = _joint(subset)
        summary["same_launch"] = len(joint)
        if not subset:
            continue
        x = data.inputs(subset, "impact")
        predictions = {
            CONTROL: impact.predict(control, x),
            "swap": model.swap(key, control, x),
        }
        predictions.update(
            {v: model.predict(state, x) for v, state in states[key].items()}
        )
        summary["impact"] = _report("impact", subset, predictions)
        if joint:
            flights = {k: air.predict(law, p[joint]) for k, p in predictions.items()}
            summary["air"] = _report("air", [subset[i] for i in joint], flights)
    return result


def run(reference, paths, output):
    rows, info = data.load(
        paths.parent / p for p in paths.read_text().splitlines() if p
    )
    out = prior._folder(output)
    start = archive.read(reference / "split.json")["transfer_from"]
    plan, signature = experiment.partition(rows, out, start)
    info.update(
        reference_sha256=archive.check_reference(reference, info, signature),
        code=_code(),
        python=platform.python_version(),
        numpy=np.__version__,
        scipy=scipy.__version__,
        transfer_from=start,
    )
    dev = [r for r in rows if plan[r["date"]] >= 0]
    later = [r for r in rows if plan[r["date"]] < 0]
    recorded = archive.read(reference / "manifest.json")["outputs"]
    if (
        not {"frozen.json", "split.json", "choices.json", "impact.json"}
        <= recorded.keys()
    ):
        raise ValueError("Missing reference file signatures")
    frozen = archive.read(reference / "frozen.json")
    baseline = frozen["models"]
    if frozen["last_date"] != max(r["date"] for r in dev) or any(
        baseline[k]["variant"] != BASE[k]
        or any(plan[d] < 0 for d in baseline[k]["dates"])
        for k in ("impact", "air")
    ):
        raise ValueError("Mismatch in frozen controls or training dates")
    scores = development(dev, plan)
    old = archive.read(reference / "impact.json")["scores"][CONTROL]
    if scores["control"]["no_reads"] != old["overall"]["no_reads"] or not np.isclose(
        scores["objective"], old["objective"], atol=1e-8, rtol=1e-7
    ):
        raise ValueError("Development control did not reproduce")
    dump(out / "development.json", scores)
    train = experiment._subset(dev, "impact")
    dump(out / "frozen.json", {key: _fit(key, train) for key in model.PROFILES})
    replay = transfer(
        later,
        archive.read(out / "frozen.json"),
        baseline["impact"]["state"],
        baseline["air"]["state"],
    )
    dump(out / "transfer.json", replay)
    if info["code"] != _code():
        raise RuntimeError("Research code changed during comparison")
    info["outputs"] = {p.name: data.digest(p) for p in out.iterdir() if p.is_file()}
    dump(out / "manifest.json", info)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path, help="Original hybrid run")
    parser.add_argument("paths", type=Path, help="Source list in original order")
    parser.add_argument("output", type=Path, help="New private directory")
    args = parser.parse_args()
    run(args.reference, args.paths, args.output)
