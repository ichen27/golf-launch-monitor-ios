"""Train, score later sessions without refitting, or predict from club delivery."""

import argparse
import json
import platform
import subprocess
from datetime import date
from pathlib import Path

import numpy as np
import scipy

from . import data, experiment
from .experiment import STAGES, dump
from .metrics import FIELDS

ROOT = Path(__file__).resolve().parents[2]


def _code():
    paths = [
        ROOT / "flight.py",
        ROOT / "evaluate.py",
        ROOT / "course/range/impact.js",
        ROOT / "course/scale.js",
        ROOT / "course/physics.js",
        ROOT / "vision/impact_dataset.py",
        ROOT / "vision/impact_sources.py",
        ROOT / "vision/face_outline.py",
    ]
    paths.extend(
        p
        for p in Path(__file__).resolve().parent.iterdir()
        if p.suffix in (".py", ".mjs")
    )
    return {str(p.relative_to(ROOT)): data.digest(p) for p in paths}


def _folder(path):
    path = path.resolve()
    if path.is_relative_to(ROOT):
        raise ValueError("Choose a private directory outside this checkout")
    path.mkdir(mode=0o700)
    return path


def _save(bundle, file):
    for stage, model in bundle["models"].items():
        if not model["state"].get("converged", True):
            raise RuntimeError(f"{stage} failed to converge on refit")
    dump(file, bundle)
    return json.loads(file.read_text())


def train(rows, folder, start, info):
    """Freeze a development choice, score later archive dates once, then refit."""
    plan, signature = experiment.partition(rows, folder, start)
    dev = [r for r in rows if plan[r["date"]] >= 0]
    later = [r for r in rows if plan[r["date"]] < 0]
    dump(
        folder / "split.json",
        {
            "folds_sha256": signature,
            "transfer_from": start,
            "dates": plan,
            "development": data.coverage(dev),
            "transfer": data.coverage(later),
        },
    )
    choices = {}
    for stage in STAGES:
        comparison = experiment.compare(stage, dev, plan, air_choice=choices.get("air"))
        choices[stage] = comparison["choice"]
        dump(folder / (stage + ".json"), comparison)
        print(
            f"{stage} selected {choices[stage]} from {len(comparison['scores'])} variants",
            flush=True,
        )
    dump(folder / "choices.json", choices)
    frozen = _save(experiment.fit_bundle(dev, choices), folder / "frozen.json")
    dump(folder / "transfer.json", experiment.score(later, frozen))
    _save(experiment.fit_bundle(rows, choices), folder / "candidate.json")
    if _code() != info["code"]:
        raise RuntimeError("Research source changed during training, discard this run")
    info["outputs"] = {p.name: data.digest(p) for p in folder.iterdir() if p.is_file()}
    dump(folder / "manifest.json", info)


def restore(folder):
    info = json.loads((folder / "manifest.json").read_text())
    for file in ("candidate.json", "folds.json"):
        if data.digest(folder / file) != info["outputs"][file]:
            raise ValueError("Artifact has changed")
    if info["code"] != _code():
        raise ValueError("Use the matching source revision to replay this model")
    return json.loads((folder / "candidate.json").read_text())


def fresh_score(rows, folder, run, info):
    candidate = restore(run)
    keys = json.loads((run / "folds.json").read_text())
    if any(r["key"] in keys for r in rows):
        raise ValueError("Reused training shot")
    report = experiment.score(rows, candidate)
    dump(
        folder / "prospective.json",
        {"model_sha256": data.digest(run / "candidate.json"), "scores": report, **info},
    )


def predict(folder, deliveries):
    """Keep missing or unsupported results explicit in JSON."""
    result = experiment.pipeline(restore(folder), deliveries)
    for rows in zip(*result, strict=True):
        values = {
            name: (float(value) if np.isfinite(value) else None)
            for stage, vec in zip(STAGES, rows, strict=True)
            for name, value in zip(FIELDS[stage], vec, strict=True)
        }
        values["total_yd"] = (
            None
            if values["rollout_yd"] is None
            else values["carry_yd"] + values["rollout_yd"]
        )
        print(json.dumps(values, allow_nan=False))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="cmd", required=True)
    fit = commands.add_parser("train")
    fit.add_argument("--holdout", required=True, type=date.fromisoformat)
    test = commands.add_parser("score")
    replay = commands.add_parser("predict")
    for cmd in (test, replay):
        cmd.add_argument("--run", required=True, type=Path)
    for cmd in (fit, test):
        cmd.add_argument("--out", required=True, type=Path)
        cmd.add_argument(
            "--sources", type=Path, help="Text file of paths, one per line"
        )
        cmd.add_argument(
            "--expect-sha256", help="Optional hash of the raw evidence JSONL"
        )
        cmd.add_argument("paths", nargs="*", type=Path)
    replay.add_argument(
        "deliveries", type=Path, help="JSON array of club, hand and delivery records"
    )
    args = parser.parse_args()
    if args.cmd == "predict":
        return predict(args.run, json.loads(args.deliveries.read_text()))
    paths = args.paths
    if args.sources:
        paths = [
            args.sources.parent / line
            for line in args.sources.read_text().splitlines()
            if line
        ] + paths
    rows, info = data.load(paths)
    if args.expect_sha256 and info["shots_sha256"] != args.expect_sha256:
        raise ValueError("Unexpected inventory")
    info.update(
        code=_code(),
        python=platform.python_version(),
        numpy=np.__version__,
        scipy=scipy.__version__,
        node=subprocess.check_output(["node", "--version"], text=True).strip(),
        coverage=data.coverage(rows),
    )
    folder = _folder(args.out)
    if args.cmd == "score":
        fresh_score(rows, folder, args.run, info)
    else:
        train(rows, folder, args.holdout.isoformat(), info)


if __name__ == "__main__":
    main()
