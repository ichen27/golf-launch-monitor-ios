"""Paired architecture trials on whole dates using the existing hybrid metrics."""

import numpy as np

from vision.hybrid import data
from vision.hybrid import experiment as old
from vision.hybrid import metrics as mt

from . import air, gaussian, ground, impact

BASE = {"impact": "contact_gear", "air": "rbf_ridge", "ground": "conditioned_turf_soft"}
SEEDS = (11, 29, 47)
FAMILIES = {"impact": (impact, gaussian), "air": (air,), "ground": (ground,)}


def variants(stage):
    yield BASE[stage], SEEDS[0]
    for family in FAMILIES[stage]:
        for name in family.NAMES:
            for seed in SEEDS[:1] if name in family.DETERMINISTIC else SEEDS:
                yield name, seed


def module(stage, name):
    if name == BASE[stage]:
        return old.STAGES[stage]
    for family in FAMILIES[stage]:
        if name in family.NAMES:
            return family
    raise ValueError(f"Unknown {stage} architecture {name}")


def fit(stage, name, seed, rows):
    if name == BASE[stage]:
        return old._fit(stage, name, rows)
    pool = old._subset(rows, stage)
    if not pool:
        raise ValueError(f"Missing {stage} training labels")
    if stage == "impact":
        indices = old.impact._read(data.inputs(pool, stage))[0]
    else:
        indices = np.flatnonzero(data.supported(pool, stage))
    train = [pool[i] for i in indices]
    days = np.array([r["date"] for r in train])
    if len(set(days)) < 2:
        raise ValueError(f"Too few supported {stage} training dates")
    state = module(stage, name).fit(
        name, data.inputs(train, stage), data.targets(train, stage), days, seed
    )
    return dict(
        variant=name,
        seed=seed,
        rows=len(train),
        dates=sorted(set(days.tolist())),
        state=state,
    )


def forward(model, stage, inputs, **kwargs):
    return module(stage, model["variant"]).predict(model["state"], inputs, **kwargs)


def predict(model, stage, rows):
    values = np.full((len(rows), len(mt.FIELDS[stage])), np.nan)
    if rows:
        valid = data.supported(rows, stage)
        if valid.any():
            use = [r for r, ok in zip(rows, valid, strict=True) if ok]
            values[valid] = forward(model, stage, data.inputs(use, stage))
    return values


def _paired_days(stage, rows, y, control, predictions):
    """Date means of paired score changes, averaging seed losses before resampling."""
    common = np.isfinite(control).all(1)
    for v in predictions:
        common &= np.isfinite(v).all(1)
    if not common.any():
        return {"common": 0}
    days = np.array([r["date"] for r in rows])
    change = {}
    for day in sorted(set(days[common].tolist())):
        take = common & (days == day)
        subset = [rows[i] for i in np.flatnonzero(take)]

        def cost(v):
            return mt.objective(stage, subset, v[take], y[take])

        change[day] = float(np.mean([cost(v) for v in predictions])) - cost(control)
    delta = np.array(list(change.values()))
    resamples = (
        np.random.default_rng(137).choice(delta, (5000, len(delta))).mean(axis=1)
    )
    return dict(
        common=int(common.sum()),
        by_date=change,
        better=int((delta < -1e-12).sum()),
        mean=float(delta.mean()),
        interval=np.quantile(resamples, [0.025, 0.975]).tolist(),
    )


def summarize(stage, rows, predictions, unfinished):
    y = data.targets(rows, stage)
    control = predictions[BASE[stage], SEEDS[0]]
    scores = {}
    for name in dict.fromkeys(n for n, _ in predictions):
        trials = {s: v for (n, s), v in predictions.items() if n == name}
        stats = {
            s: dict(
                objective=mt.objective(stage, rows, v, y),
                overall=mt.metrics(stage, v, y),
                unfinished=unfinished[name, s],
            )
            for s, v in trials.items()
        }
        values = [s["objective"] for s in stats.values()]
        scores[name] = dict(
            seeds=stats,
            no_reads=max(s["overall"]["no_reads"] for s in stats.values()),
            objective=None if None in values else float(np.mean(values)),
            finished=all(not s["unfinished"] for s in stats.values()),
            paired=_paired_days(stage, rows, y, control, list(trials.values())),
        )
    return scores


def select(scores):
    eligible = [
        (v["no_reads"], v["objective"], n)
        for n, v in scores.items()
        if v["objective"] is not None and v["finished"]
    ]
    if not eligible:
        raise ValueError("No completed model with reads")
    return min(eligible)[2]


def _joint(rows):
    return [
        i
        for i, r in enumerate(rows)
        if data.eligible(r, "impact")
        and data.eligible(r, "ground")
        and np.allclose(
            data.targets([r], "impact")[0], r["normalized"][:5], rtol=0, atol=1e-5
        )
    ]


def compare(stage, rows, plan):
    if any(plan[r["date"]] < 0 for r in rows):
        raise ValueError("Development dates only")
    test = old._subset(rows, stage)
    folds = np.array([plan[r["date"]] for r in test])
    if len(set(folds)) < 3:
        raise ValueError("Need three supported folds")
    pred = {
        key: np.full_like(data.targets(test, stage), np.nan) for key in variants(stage)
    }
    unfinished = {key: [] for key in pred}
    # Diagnostic only. Isolate the impact model with identical downstream physics.
    landing = (
        {key: np.full((len(test), 5), np.nan) for key in pred}
        if stage == "impact"
        else {}
    )
    for f in np.unique(folds):
        train = [r for r in rows if plan[r["date"]] != f]
        valid = [test[i] for i in np.flatnonzero(folds == f)]
        law = old._fit("air", BASE["air"], train)
        if stage == "ground":
            train, valid = old._landings(train, law), old._landings(valid, law)
        for key, v in pred.items():
            name, seed = key
            model = (
                law
                if stage == "air" and name == BASE["air"]
                else fit(stage, name, seed, train)
            )
            if not model["state"].get("converged", True):
                unfinished[key].append(int(f))
            v[folds == f] = predict(model, stage, valid)
            if stage == "impact":
                landing[key][folds == f] = forward(law, "air", v[folds == f])
        print(f"{stage} fold {f} complete", flush=True)
    scores = summarize(stage, test, pred, unfinished)
    choice = select(scores)
    joint = _joint(test) if landing else []
    if joint:
        target = data.targets([test[i] for i in joint], "air")
        for (name, seed), v in landing.items():
            scores[name]["seeds"][seed]["from_club"] = mt.metrics(
                "air", v[joint], target
            )
    return dict(
        choice=choice,
        scores=scores,
        selected=mt.report(
            stage, test, pred[choice, SEEDS[0]], data.targets(test, stage)
        ),
    )


def landing_comparator(scores):
    """Secondary objective for the club-to-landing comparison only."""
    ranks = []
    for name, result in scores.items():
        trials = [item.get("from_club", {}) for item in result["seeds"].values()]
        if result["finished"] and all(s.get("reads") for s in trials):
            ranks.append(
                (
                    max(s["no_reads"] for s in trials),
                    np.mean([s["landing_yd"]["mae"] for s in trials]),
                    name,
                )
            )
    return min(ranks)[2] if ranks else None


def fit_bundle(rows, choices, alternate=None):
    # Keep the same calibration of terminal speed for every isolated surface fit.
    law = old._fit("air", BASE["air"], rows)
    models = {
        stage: fit(
            stage,
            name,
            SEEDS[0],
            old._landings(rows, law) if stage == "ground" else rows,
        )
        for stage, name in choices.items()
    }
    return dict(
        schema="dimple-architecture-v1",
        last_date=max(r["date"] for r in rows),
        models=models,
        alternate_impact=fit("impact", alternate, SEEDS[0], rows)
        if alternate and alternate not in (choices["impact"], BASE["impact"])
        else None,
    )


def pipeline(bundle, deliveries):
    models = bundle["models"]
    launch = forward(models["impact"], "impact", deliveries)
    flight = forward(models["air"], "air", launch, include_speed=True)
    inputs = np.column_stack([launch, flight])
    if (
        bundle.get("schema") == "dimple-architecture-v1"
        and models["ground"]["variant"] == BASE["ground"]
    ):
        roll = ground.smooth_control(models["ground"]["state"], inputs)
    else:
        roll = forward(models["ground"], "ground", inputs)
    return launch, flight[:, :5], roll


def chain(rows, systems):
    joint = [rows[i] for i in _joint(rows)]
    result = {"same_launch": len(joint)}
    if not joint:
        return result
    x = data.inputs(joint, "impact")
    y = data.targets(joint, "air")
    total = y[:, :1] + data.targets(joint, "ground")
    first = None
    for name, model in systems.items():
        _, flight, roll = pipeline(model, x)
        distance = flight[:, :1] + roll
        if first is None:
            first = (flight, distance)
        result[name] = dict(
            air=mt.report("air", joint, flight, y),
            total=mt.report("total", joint, distance, total),
            paired_air=mt.paired("air", first[0], flight, y, joint),
            paired_total=mt.paired("total", first[1], distance, total, joint),
        )
    return result


def evaluate(rows, control, candidate, *, train=None):
    """No reselection. With train, include every seed-11 alternative for diagnostics."""
    if any(
        r["date"] <= max(control["last_date"], candidate["last_date"]) for r in rows
    ):
        raise ValueError("Use sessions after the last fit")
    systems = {"control": control, "selected": candidate}
    result = {}
    for stage in BASE:
        test = old._subset(rows, stage)
        if stage == "ground":
            test = old._landings(test, control["models"]["air"])
        if not test:
            result[stage] = {"n": 0}
            continue
        y = data.targets(test, stage)
        base = control["models"][stage]
        chosen = candidate["models"][stage]
        reference = predict(base, stage, test)
        models = {base["variant"]: base, chosen["variant"]: chosen}
        if stage == "impact" and candidate.get("alternate_impact"):
            extra = candidate["alternate_impact"]
            models[extra["variant"]] = extra
            systems["landing_comparator"] = {
                **candidate,
                "models": {**candidate["models"], stage: extra},
            }
        if train is not None:
            pool = (
                old._landings(train, control["models"]["air"])
                if stage == "ground"
                else train
            )
            for name, seed in variants(stage):
                if name not in models:
                    models[name] = fit(stage, name, seed, pool)
        result[stage] = {}
        for name, m in models.items():
            v = predict(m, stage, test)
            result[stage][name] = dict(
                overall=mt.metrics(stage, v, y),
                paired=mt.paired(stage, reference, v, y, test),
                objective=mt.objective(stage, test, v, y),
                finished=m["state"].get("converged", True),
            )
            if name == chosen["variant"]:
                result[stage][name]["groups"] = mt.report(stage, test, v, y)["groups"]
            if name != base["variant"]:
                systems[name] = {"models": {**control["models"], stage: m}}
    partial = [
        r
        for r in rows
        if r["impact_velocity_candidate"] and not r["impact_full_candidate"]
    ]
    if partial:
        target = data.targets(partial, "impact")[:, :3]
        result["velocity_only"] = {
            key: mt.report(
                "velocity_only",
                partial,
                predict(obj["models"]["impact"], "impact", partial)[:, :3],
                target,
            )
            for key, obj in systems.items()
            if key in ("control", "selected", "landing_comparator")
        }
    result["chain"] = chain(rows, systems)
    return result
