"""Freeze an all-history *generation* model separately from held-out scoring."""

import argparse
import json
from collections import Counter
from datetime import date
from pathlib import Path

import numpy as np

from vision.clubheads import model, response
from vision.hybrid import data, experiment, impact

from . import trajectory

SCHEMA = "dimple-lead-fit-v1"


def fit(rows, through, choices):
    cutoff = date.fromisoformat(through)
    if set(choices) != set(model.PROFILES):
        raise ValueError("Provide exactly one response per measured head")
    history = [r for r in rows if date.fromisoformat(r["date"]) <= cutoff]
    if not history or max(r["date"] for r in history) != through:
        raise ValueError("Use the last included recording date as the cutoff")
    subset = experiment._subset(history, "impact")
    x, y = data.inputs(subset, "impact"), data.targets(subset, "impact")
    valid = impact._read(x)[0]
    selected = [x[i] for i in valid]
    fitted = {
        k: response.fit(k, selected, y[valid], variant=v) for k, v in choices.items()
    }
    # Keep the generic control for other clubs and the partial-target experiment
    # separate. A velocity-only measurement is never a zero-spin observation.
    control = experiment._fit("impact", "contact_gear", history)
    partial = experiment._fit("impact", "contact_gear+velocity", history)
    return dict(
        schema=SCHEMA,
        through=through,
        generation_only=True,
        coverage=data.coverage(history),
        supported_by_club=Counter(p["club"] for p in selected),
        choices=choices,
        heads=fitted,
        control=control,
        partial=partial,
        flight=trajectory.fit(history, through=through),
    )


def launch(bundle, key, delivery, *, mode="response"):
    if key not in model.PROFILES or mode not in ("control", "speed", "response"):
        raise ValueError("Unknown measured head or impact mode")
    received = dict(club=model.PROFILES[key].club, hand="Right", delivery=delivery)
    if mode == "control":
        pred = impact.predict(bundle["control"]["state"], [received])
    elif mode == "speed":
        pred = model.predict(bundle["heads"][key]["base"], [received])
    else:
        pred = response.predict(bundle["heads"][key], [received])
    a = np.asarray(pred[0])
    if not np.isfinite(a).all() or a[0] <= 0 or a[3] < 0:
        raise ValueError("No launch for this delivery")
    return a.tolist()


def restore(folder):
    folder = Path(folder)
    receipt = json.loads((folder / "receipt.json").read_text())
    if (
        receipt["schema"] != SCHEMA
        or data.digest(folder / "fit.json") != receipt["fit_sha256"]
    ):
        raise ValueError("Unexpected or changed model bundle")
    state = json.loads((folder / "fit.json").read_text())
    if state.get("schema") != SCHEMA or state.get("generation_only") is not True:
        raise ValueError("Expected a generation model")
    return state, receipt["fit_sha256"]


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("paths", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument(
        "--through", required=True, help="Last included recording date, YYYY-MM-DD"
    )
    p.add_argument("--choices", type=Path, help="Development-only response choices")
    args = p.parse_args()
    files = [
        args.paths.parent / line for line in args.paths.read_text().splitlines() if line
    ]
    if len({data.digest(f) for f in files}) != len(files):
        raise ValueError("Repeated source content")
    rows, sources = data.load(files)
    choices = (
        json.loads(args.choices.read_text())
        if args.choices
        else dict.fromkeys(model.PROFILES, "combined")
    )
    state = fit(rows, args.through, choices)
    args.output.mkdir(mode=0o700, parents=True, exist_ok=False)
    experiment.dump(args.output / "fit.json", state)
    report = dict(
        schema=SCHEMA,
        fit_sha256=data.digest(args.output / "fit.json"),
        through=args.through,
        choices=choices,
        **sources,
        included=state["coverage"]["attempts"],
        excluded_after_cutoff=len(rows) - state["coverage"]["attempts"],
        complete=state["control"]["rows"],
        velocity_including_partial=state["partial"]["rows"],
        air=state["flight"]["air"]["rows"],
        ground=state["flight"]["ground"]["rows"],
        supported_by_club=state["supported_by_club"],
    )
    experiment.dump(args.output / "receipt.json", report)
    print(json.dumps(report))


if __name__ == "__main__":
    main()
