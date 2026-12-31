"""Compare complete response models with one immutable map of dates across stages."""

import json
from pathlib import Path

import numpy as np

from . import air, data, ground, impact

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


def _landings(rows, air_model):
    """Only supplied launch enters the frozen air law. Ground never sees totals."""
    rows = _subset(rows, "ground")
    if not rows:
        return []
    v = air.predict(air_model["state"], data.inputs(rows, "air"), include_speed=True)[
        :, -1
    ]
    return [dict(r, landing_speed_mps=s) for r, s in zip(rows, v, strict=True)]


def controls():
    return {
        "models": {
            stage: {"state": m.fit(m.NAMES[0], None, None, None)}
            for stage, m in STAGES.items()
        }
    }
