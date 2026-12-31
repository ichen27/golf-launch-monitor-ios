"""Compare complete response models with one immutable map of dates across stages."""

import json
from pathlib import Path

import numpy as np

from . import air, data, ground, impact
from .metrics import FIELDS, metrics, objective, paired, report

STAGES = {"impact": impact, "air": air, "ground": ground}


def dump(path, value):
    # Exports are data only. No pickled objects or executable model checkpoints.
    path = Path(path)
    with path.open("x", encoding="utf-8") as out:
        json.dump(
            value,
            out,
            default=lambda a: a.tolist(),
            sort_keys=True,
            allow_nan=False,
            indent=2,
        )
        out.write("\n")


def partition(rows, folder, holdout):
    plan = data.folds(rows, holdout)
    mapping = {r["key"]: [r["date"], plan[r["date"]]] for r in rows}
    target = folder / "folds.json"
    dump(target, mapping)
    return plan, data.digest(target)


def _subset(rows, stage, partial=False):
    return [r for r in rows if data.eligible(r, stage, partial=partial)]


def _fit(stage, name, rows):
    partial = name.endswith("+velocity")
    train = _subset(rows, stage, partial)
    if not train:
        raise ValueError(f"No {stage} training rows")
    if stage == "impact":
        valid = impact._read(data.inputs(train, stage))[0]
        train = [train[i] for i in valid]
    else:
        train = [
            r for r, ok in zip(train, data.supported(train, stage), strict=True) if ok
        ]
    days = np.array([r["date"] for r in train])
    if len(set(days)) < 2:
        raise ValueError(f"{stage} needs more supported training dates")
    state = STAGES[stage].fit(
        name.split("+")[0], data.inputs(train, stage), data.targets(train, stage), days
    )
    return {
        "variant": name,
        "rows": len(train),
        "dates": sorted(set(days.tolist())),
        "state": state,
    }


def predict(model, stage, rows):
    values = np.full((len(rows), len(FIELDS[stage])), np.nan)
    if rows:
        valid = data.supported(rows, stage)
        if valid.any():
            x = data.inputs([r for r, ok in zip(rows, valid, strict=True) if ok], stage)
            values[valid] = STAGES[stage].predict(model["state"], x)
    return values


def _variants(stage):
    names = STAGES[stage].NAMES
    if stage == "impact":
        return [
            *names,
            *(n + "+velocity" for n in names if n not in ("physics", "unfit")),
        ]
    return names


def _landings(rows, air_model):
    """Only supplied launch enters the frozen air law. Ground never sees totals."""
    rows = _subset(rows, "ground")
    if not rows:
        return []
    v = air.predict(air_model["state"], data.inputs(rows, "air"), include_speed=True)[
        :, -1
    ]
    return [dict(r, landing_speed_mps=s) for r, s in zip(rows, v, strict=True)]


def compare(stage, rows, plan, *, air_choice=None):
    """Only development rows are accepted. Partial labels never enter validation."""
    fold = np.array([plan[r["date"]] for r in rows])
    if (fold < 0).any():
        raise ValueError("Remove transfer dates before model selection")
    test = _subset(rows, stage)
    if len({r["date"] for r in test}) < 3:
        raise ValueError(f"Need three or more {stage} development dates")
    y = data.targets(test, stage)
    folds = np.array([plan[r["date"]] for r in test])
    pred = {key: np.full_like(y, np.nan) for key in _variants(stage)}
    unfinished = {name: [] for name in pred}
    for f in np.unique(folds):
        train = [r for r, k in zip(rows, fold, strict=True) if k != f]
        valid = [r for r, k in zip(test, folds, strict=True) if k == f]
        if stage == "ground":
            # Calibrate on this fold only, then freeze for every surface comparison.
            law = _fit("air", air_choice, train)
            train = _landings(train, law)
            valid = _landings(valid, law)
        for name in pred:
            fitted = _fit(stage, name, train)
            if not fitted["state"].get("converged", True):
                unfinished[name].append(int(f))
            pred[name][folds == f] = predict(fitted, stage, valid)
    base = STAGES[stage].NAMES[0]
    scores = {}
    eligible = []
    for name, v in pred.items():
        obj = objective(stage, test, v, y)
        scores[name] = {
            "objective": obj,
            "unfinished_folds": unfinished[name],
            "overall": metrics(stage, v, y),
            "paired": paired(stage, pred[base], v, y, test),
        }
        if (
            obj is not None
            and not unfinished[name]
            and name != base
            and (stage != "impact" or name.startswith("contact_"))
        ):
            eligible.append((scores[name]["overall"]["no_reads"], obj, name))
    if not eligible:
        raise ValueError(f"No supported hybrids for {stage}")
    winner = min(eligible)[-1]
    if stage == "impact":
        scores[winner]["paired_unfit"] = paired(
            stage, pred["unfit"], pred[winner], y, test
        )
    return {
        "choice": winner,
        "scores": scores,
        "selected": report(stage, test, pred[winner], y),
    }


def fit_bundle(rows, choices):
    models = {k: _fit(k, choices[k], rows) for k in ("impact", "air")}
    models["ground"] = _fit("ground", choices["ground"], _landings(rows, models["air"]))
    return {
        "schema": "dimple-hybrid-v1",
        "last_date": max(r["date"] for r in rows),
        "models": models,
    }


def controls():
    return {
        "models": {
            stage: {"state": m.fit(m.NAMES[0], None, None, None)}
            for stage, m in STAGES.items()
        }
    }


def pipeline(bundle, deliveries):
    """Club-only inference. No reference launch, flight or total required."""
    models = bundle["models"]
    launch = impact.predict(models["impact"]["state"], deliveries)
    flight = air.predict(models["air"]["state"], launch, include_speed=True)
    roll = ground.predict(models["ground"]["state"], np.column_stack([launch, flight]))
    return launch, flight[:, :5], roll


def score_chain(rows, systems):
    # Normalization can change even the launch. Compare only matching launch frames.
    pool = [
        r for r in rows if data.eligible(r, "impact") and data.eligible(r, "ground")
    ]
    joint = [
        r
        for r in pool
        if np.allclose(
            data.targets([r], "impact")[0], r["normalized"][:5], rtol=0, atol=1e-5
        )
    ]
    result = {"joint": len(pool), "same_launch": len(joint)}
    if not joint:
        return result
    x = data.inputs(joint, "impact")
    y = data.targets(joint, "air")
    t = y[:, :1] + data.targets(joint, "ground")
    # Hold downstream settings fixed to isolate the impact change.
    results = {}
    for name, model in systems.items():
        _, flight, roll = pipeline(model, x)
        results[name] = (flight, flight[:, :1] + roll)
    first = next(iter(results.values()))
    for name, (f, v) in results.items():
        result[name] = {
            "air": report("air", joint, f, y),
            "total": report("total", joint, v, t),
            "paired_air": paired("air", first[0], f, y, joint),
            "paired_total": paired("total", first[1], v, t, joint),
        }
    return result


def score(rows, bundle):
    base = controls()
    if any(r["date"] <= bundle["last_date"] for r in rows):
        raise ValueError("Only later dates may be scored against this frozen fit")
    summary = {}
    for stage in STAGES:
        test = _subset(rows, stage)
        if stage == "ground":
            test = _landings(test, bundle["models"]["air"])
        if not test:
            summary[stage] = {"n": 0}
            continue
        y = data.targets(test, stage)
        v = predict(bundle["models"][stage], stage, test)
        b = predict(base["models"][stage], stage, test)
        summary[stage] = {
            "control": report(stage, test, b, y),
            "selected": report(stage, test, v, y),
            "paired": paired(stage, b, v, y, test),
        }
        if stage == "impact":
            dry = predict({"state": {"name": "unfit"}}, stage, test)
            summary[stage]["paired_unfit"] = paired(stage, dry, v, y, test)
    partial = [
        r
        for r in rows
        if r["impact_velocity_candidate"] and not r["impact_full_candidate"]
    ]
    if partial:
        y = data.targets(partial, "impact")[:, :3]
        v = predict(bundle["models"]["impact"], "impact", partial)[:, :3]
        b = predict(base["models"]["impact"], "impact", partial)[:, :3]
        summary["velocity_only"] = {
            "selected": report("velocity_only", partial, v, y),
            "paired": paired("velocity_only", b, v, y, partial),
        }
    fixed = {"models": {**base["models"], "impact": bundle["models"]["impact"]}}
    fixed_air = {"models": {**bundle["models"], "impact": base["models"]["impact"]}}
    summary["chain"] = score_chain(
        rows,
        {
            "control": base,
            "impact_only": fixed,
            "downstream_only": fixed_air,
            "hybrid": bundle,
        },
    )
    return summary
