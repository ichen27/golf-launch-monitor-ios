"""Score a later date against fixed head scenarios before including it in a refit."""

import argparse
from pathlib import Path

import numpy as np

from vision.architecture.study import _joint
from vision.clubheads import model, response, study
from vision.hybrid import air, data, experiment, impact

from . import fit


def score(state, rows):
    if not rows or any(r["date"] <= state["through"] for r in rows):
        raise ValueError("Only supply new dates after the frozen training cutoff")
    results = {}
    for key, profile in model.PROFILES.items():
        report = study._head(rows, profile.club)
        results[key] = report
        group = [
            r for r in rows if r["club"] == profile.club and data.eligible(r, "impact")
        ]
        if not group:
            continue
        x = data.inputs(group, "impact")
        branch = state["heads"][key]
        pred = {
            study.CONTROL: impact.predict(state["control"]["state"], x),
            "speed": model.predict(branch["base"], x),
            "response": response.predict(branch, x),
        }
        report["impact"] = study._report("impact", group, pred)
        joint = _joint(group)
        report["same_launch"] = len(joint)
        if not joint:
            continue
        flights = {}
        for name, output in pred.items():
            launch = output[joint]
            ok = np.isfinite(launch).all(1)
            track = np.full_like(launch, np.nan)
            if ok.any():
                track[ok] = air.predict(state["flight"]["air"]["state"], launch[ok])
            flights[name] = track
        report["air"] = study._report("air", [group[i] for i in joint], flights)
    return dict(
        heads=results,
        coverage=data.coverage(rows),
        choices=state["choices"],
        through=state["through"],
        dates=sorted({r["date"] for r in rows}),
    )


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("fit", type=Path)
    p.add_argument("new_paths", type=Path)
    p.add_argument("output", type=Path)
    args = p.parse_args()
    state, digest = fit.restore(args.fit)
    paths = [
        args.new_paths.parent / line
        for line in args.new_paths.read_text().splitlines()
        if line
    ]
    rows, info = data.load(paths)
    if len(set(info["sources_sha256"])) != len(paths):
        raise ValueError("Repeated source content")
    experiment.dump(args.output, dict(**score(state, rows), **info, fit_sha256=digest))


if __name__ == "__main__":
    main()
