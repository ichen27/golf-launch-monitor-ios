"""Replay a private hybrid experiment with alternative equipment assumptions."""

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


def _fit(train, control=None):
    x = data.inputs(train, "impact")
    y = data.targets(train, "impact")
    if control is None:
        control = experiment._fit("impact", CONTROL, train)["state"]
    return {CONTROL: control} | {name: model.fit(name, x, y) for name in model.VARIANTS}


def _predict(states, rows):
    x = data.inputs(rows, "impact")
    return {
        name: (impact if name == CONTROL else model).predict(state, x)
        for name, state in states.items()
    }


def _report(stage, rows, predictions):
    y = data.targets(rows, stage)
    return {
        name: dict(
            **metrics.report(stage, rows, v, y),
            objective=metrics.objective(stage, rows, v, y),
            paired=metrics.paired(stage, predictions[CONTROL], v, y, rows),
        )
        for name, v in predictions.items()
    }


def development(rows, plan):
    """Keep all complete labels in the denominator, including unsupported hands."""
    if any(plan[r["date"]] < 0 for r in rows):
        raise ValueError("Remove transfer dates before fitting")
    test = experiment._subset(rows, "impact")
    folds = np.array([plan[r["date"]] for r in test])
    if len(np.unique(folds)) < 3:
        raise ValueError("Need at least three development folds")
    predictions = {
        name: np.full((len(test), 5), np.nan) for name in (CONTROL, *model.VARIANTS)
    }
    for fold in np.unique(folds):
        train = [test[i] for i in np.flatnonzero(folds != fold)]
        valid = [test[i] for i in np.flatnonzero(folds == fold)]
        for name, v in _predict(_fit(train), valid).items():
            predictions[name][folds == fold] = v
    return dict(
        coverage=data.coverage(rows), impact=_report("impact", test, predictions)
    )


def transfer(rows, states, law):
    """Run each predicted launch through the identical development-only air model."""
    test = experiment._subset(rows, "impact")
    if not test:
        raise ValueError("No complete impact examples on transfer dates")
    predictions = _predict(states, test)
    joint = _joint(test)
    result = dict(
        coverage=data.coverage(rows),
        impact=_report("impact", test, predictions),
        same_launch=len(joint),
    )
    if joint:
        flights = {k: air.predict(law, v[joint]) for k, v in predictions.items()}
        result["air"] = _report("air", [test[i] for i in joint], flights)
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
    new = scores["impact"][CONTROL]
    old = archive.read(reference / "impact.json")["scores"][CONTROL]
    if new["overall"]["no_reads"] != old["overall"]["no_reads"] or not np.isclose(
        new["objective"], old["objective"], atol=1e-8, rtol=1e-7
    ):
        raise ValueError("Development control did not reproduce")
    dump(out / "development.json", scores)
    states = _fit(experiment._subset(dev, "impact"), baseline["impact"]["state"])
    dump(out / "frozen.json", states)
    replay = transfer(
        later, archive.read(out / "frozen.json"), baseline["air"]["state"]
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
