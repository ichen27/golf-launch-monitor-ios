"""Whole-date comparison with fixed launch masks and the original air control."""

import argparse
import platform
from pathlib import Path

import numpy as np
import scipy

from vision.architecture import __main__ as archive
from vision.architecture.study import BASE, _joint
from vision.hybrid import __main__ as prior
from vision.hybrid import air, data, experiment, impact
from vision.hybrid.experiment import dump

from . import model, response, study

_NAMES = (study.CONTROL, "speed", *response.VARIANTS)


def _fits(key, rows):
    train = experiment._subset(rows, "impact")
    x = data.inputs(train, "impact")
    y = data.targets(train, "impact")
    return {
        "base": model.fit(key, "speed", x, y),
        "spin": response._local(x, y),
        "maps": {
            name: response._calibrate(key, x, y, name)
            for name in ("combined", "squared", "load")
        },
    }


def state_for(fitted, variant):
    """Expand the shared fitted blocks into a standalone response state."""
    if variant not in response.VARIANTS:
        raise ValueError("Unknown response variant")
    family = "load" if variant == "residual_load" else variant
    state = dict(
        variant=variant,
        base=fitted["base"],
        parameters=fitted["maps"].get(family, fitted["maps"]["combined"]),
    )
    if variant.startswith("residual"):
        state["spin"] = fitted["spin"]
    return state


def _compare(fitted, test, law, control):
    x = data.inputs(test, "impact")
    pred = {
        study.CONTROL: impact.predict(control, x),
        "speed": model.predict(fitted["base"], x),
    }
    for name in response.VARIANTS:
        pred[name] = response.predict(state_for(fitted, name), x)
    joint = _joint(test)
    flights = {}
    if joint:
        # One vectorized call with identical coefficients across all candidates.
        values = air.predict(law, np.vstack([pred[v][joint] for v in _NAMES]))
        flights = dict(zip(_NAMES, np.split(values, len(_NAMES)), strict=True))
    return pred, flights


def _report(rows, key, splits):
    club = model.PROFILES[key].club
    summary = study._head(rows, club)
    test = [r for r in experiment._subset(rows, "impact") if r["club"] == club]
    joint = _joint(test)
    summary["same_launch"] = len(joint)
    if not test:
        return summary
    pred = {k: np.full((len(test), 5), np.nan) for k in _NAMES}
    flights = {k: np.full((len(joint), 5), np.nan) for k in _NAMES}
    seen = np.zeros(len(test), int)
    for dates, fitted, law, control in splits:
        mask = np.array([r["date"] in dates for r in test])
        if not mask.any():
            continue
        seen += mask
        fold = [test[i] for i in np.flatnonzero(mask)]
        trial, airborne = _compare(fitted, fold, law, control)
        for name, values in trial.items():
            pred[name][mask] = values
        for name, values in airborne.items():
            flights[name][mask[joint]] = values
    if not (seen == 1).all():
        raise ValueError("Each shot must be evaluated exactly once")
    summary["impact"] = study._report("impact", test, pred)
    if joint:
        summary["air"] = study._report("air", [test[i] for i in joint], flights)
    return summary


def development(rows, plan):
    if any(plan[r["date"]] < 0 for r in rows):
        raise ValueError("Remove transfer dates before fitting")
    dates = sorted(set(r["date"] for r in experiment._subset(rows, "impact")))
    folds = sorted(set(plan[d] for d in dates))
    if len(folds) < 3:
        raise ValueError("Need at least three development folds")
    cache = {}
    for fold in folds:
        valid = [r for r in rows if plan[r["date"]] == fold]
        heads = {h.club for h in model.PROFILES.values()}
        if not _joint([r for r in valid if r["club"] in heads]):
            continue
        train = [r for r in rows if plan[r["date"]] != fold]
        cache[fold] = experiment._fit("air", BASE["air"], train)["state"]
    result = {"coverage": data.coverage(rows), "heads": {}}
    for key, head in model.PROFILES.items():

        def splits(club):
            for fold in folds:
                valid = {d for d in dates if plan[d] == fold}
                if not any(
                    r["date"] in valid
                    and r["club"] == club
                    and data.eligible(r, "impact")
                    for r in rows
                ):
                    continue
                train = [r for r in rows if plan[r["date"]] != fold]
                fitted = _fits(key, train)
                yield valid, fitted, cache.get(fold), fitted["base"]["control"]

        result["heads"][key] = _report(rows, key, splits(head.club))
    return result


def select(summary):
    """Select by coverage, then speed retention, impact, axis and first landing."""
    if "air" not in summary:
        raise ValueError("No paired first landings")
    ceiling = summary["impact"]["speed"]["overall"]["speed_mph"]["mae"] + 0.10
    scores = {}
    for name in response.VARIANTS:
        launch = summary["impact"][name]
        i = launch["overall"]
        f = summary["air"][name]["overall"]
        if not i["reads"] or not f["reads"]:
            continue
        loss = (
            launch["objective"]
            + i["axis_deg"]["mae"] / 4
            + i["speed_mph"]["mae"] / 3
            + f["landing_yd"]["mae"] / 10
        ) / 4
        scores[name] = (
            i["no_reads"] + f["no_reads"],
            int(i["speed_mph"]["mae"] > ceiling),
            loss,
        )
    if not scores:
        raise ValueError("No scored candidates")
    return min(scores, key=scores.get), scores


def run(reference, paths, output):
    rows, info = data.load(
        paths.parent / line for line in paths.read_text().splitlines() if line
    )
    out = prior._folder(output)
    start = archive.read(reference / "split.json")["transfer_from"]
    plan, signature = experiment.partition(rows, out, start)
    info.update(
        reference_sha256=archive.check_reference(reference, info, signature),
        code=study._code(),
        python=platform.python_version(),
        numpy=np.__version__,
        scipy=scipy.__version__,
        transfer_from=start,
    )
    dev = [r for r in rows if plan[r["date"]] >= 0]
    later = [r for r in rows if plan[r["date"]] < 0]
    frozen = archive.read(reference / "frozen.json")
    baseline = frozen["models"]
    if frozen["last_date"] != max(r["date"] for r in dev) or any(
        baseline[k]["variant"] != BASE[k]
        or any(plan[d] < 0 for d in baseline[k]["dates"])
        for k in ("impact", "air")
    ):
        raise ValueError("Mismatched control or date")
    scores = development(dev, plan)
    choices = {}
    for key, summary in scores["heads"].items():
        choices[key], summary["ranking"] = select(summary)
    dump(out / "development.json", scores)
    dump(out / "choices.json", choices)
    dump(out / "frozen.json", {key: _fits(key, dev) for key in choices})
    fitted = archive.read(out / "frozen.json")
    days = {r["date"] for r in later}
    replay = {}
    for key, trial in fitted.items():
        split = days, trial, baseline["air"]["state"], baseline["impact"]["state"]
        replay[key] = _report(later, key, [split])
    dump(out / "transfer.json", dict(coverage=data.coverage(later), heads=replay))
    if info["code"] != study._code():
        raise RuntimeError("Source changed during comparison")
    info["outputs"] = {p.name: data.digest(p) for p in out.iterdir() if p.is_file()}
    dump(out / "manifest.json", info)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path)
    parser.add_argument("paths", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    run(args.reference, args.paths, args.output)
