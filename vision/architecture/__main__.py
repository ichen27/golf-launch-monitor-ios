"""Compare architecture families, replay frozen weights or score new dates."""

import argparse
import json
import platform
from datetime import date
from pathlib import Path

import numpy as np
import scipy
import sklearn

from vision.hybrid import __main__ as prior
from vision.hybrid import data, experiment
from vision.hybrid.experiment import dump
from vision.hybrid.metrics import FIELDS

from . import study


def code():
    paths = Path(__file__).resolve().parent.glob("*.py")
    return prior._code() | {
        str(p.relative_to(prior.ROOT)): data.digest(p) for p in paths
    }


def read(file):
    return json.loads(file.read_text())


def check_reference(folder, info, signature):
    prior.restore(folder)
    manifest = read(folder / "manifest.json")
    for file, checksum in manifest["outputs"].items():
        if data.digest(folder / file) != checksum:
            raise ValueError(f"Changed reference file {file}")
    if (
        any(manifest[k] != info[k] for k in ("shots_sha256", "sources_sha256"))
        or signature != manifest["outputs"]["folds.json"]
        or read(folder / "choices.json") != study.BASE
    ):
        raise ValueError("Reference inventory, date split or control mismatch")
    return data.digest(folder / "manifest.json")


def train(rows, out, start, info, reference=None):
    plan, signature = experiment.partition(rows, out, start)
    if reference:
        info["reference_sha256"] = check_reference(reference, info, signature)
    dev = [r for r in rows if plan[r["date"]] >= 0]
    later = [r for r in rows if plan[r["date"]] < 0]
    dump(
        out / "split.json",
        dict(
            folds_sha256=signature,
            transfer_from=start,
            dates=plan,
            development=data.coverage(dev),
            transfer=data.coverage(later),
            controls=study.BASE,
            seeds=study.SEEDS,
        ),
    )
    choices = {}
    for stage, baseline in study.BASE.items():
        trial = study.compare(stage, dev, plan)
        if reference:
            old = read(reference / f"{stage}.json")["scores"][baseline]
            new = trial["scores"][baseline]
            if (
                not np.isclose(new["objective"], old["objective"], atol=1e-8, rtol=1e-7)
                or new["no_reads"] != old["overall"]["no_reads"]
            ):
                raise ValueError(f"Control did not reproduce for {stage}")
        choices[stage] = trial["choice"]
        dump(out / f"{stage}.json", trial)
        print(
            stage,
            choices[stage],
            {name: s["objective"] for name, s in trial["scores"].items()},
            flush=True,
        )
    alternate = study.landing_comparator(read(out / "impact.json")["scores"])
    dump(out / "choices.json", dict(stages=choices, landing_impact=alternate))
    frozen = prior._save(study.fit_bundle(dev, choices, alternate), out / "frozen.json")
    control = (
        read(reference / "frozen.json")
        if reference
        else experiment.fit_bundle(dev, study.BASE)
    )
    dump(out / "transfer.json", study.evaluate(later, control, frozen, train=dev))
    prior._save(study.fit_bundle(rows, choices, alternate), out / "candidate.json")
    prior._save(
        read(reference / "candidate.json")
        if reference
        else experiment.fit_bundle(rows, study.BASE),
        out / "control.json",
    )
    if info["code"] != code():
        raise RuntimeError("Research source changed during training")
    info["outputs"] = {p.name: data.digest(p) for p in out.iterdir() if p.is_file()}
    dump(out / "manifest.json", info)


def restore(run):
    info = read(run / "manifest.json")
    if info["code"] != code():
        raise ValueError("Use the matching source revision")
    for file in ("candidate.json", "control.json", "folds.json"):
        if info["outputs"][file] != data.digest(run / file):
            raise ValueError(f"Changed {file}")
    return read(run / "control.json"), read(run / "candidate.json")


def score(rows, run):
    control, candidate = restore(run)
    keys = read(run / "folds.json")
    if any(r["key"] in keys for r in rows):
        raise ValueError("Reused training shot")
    return study.evaluate(rows, control, candidate)


def predict(run, deliveries):
    _, candidate = restore(run)
    for vecs in zip(*study.pipeline(candidate, deliveries), strict=True):
        result = {
            field: float(x) if np.isfinite(x) else None
            for stage, v in zip(study.BASE, vecs, strict=True)
            for field, x in zip(FIELDS[stage], v, strict=True)
        }
        roll = result["rollout_yd"]
        result["total_yd"] = None if roll is None else result["carry_yd"] + roll
        print(json.dumps(result, allow_nan=False))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="cmd", required=True)
    fit = commands.add_parser("train")
    fit.add_argument("--holdout", type=date.fromisoformat, required=True)
    fit.add_argument(
        "--reference",
        type=Path,
        help="Original hybrid run for identical-archive checks",
    )
    test = commands.add_parser("score")
    replay = commands.add_parser("predict")
    for cmd in (test, replay):
        cmd.add_argument("--run", type=Path, required=True)
    replay.add_argument("deliveries", type=Path)
    for cmd in (fit, test):
        cmd.add_argument("--out", type=Path, required=True)
        cmd.add_argument(
            "--sources", type=Path, help="Ordered list of input paths, one per line"
        )
        cmd.add_argument("paths", type=Path, nargs="*")
    args = parser.parse_args()
    if args.cmd == "predict":
        return predict(args.run, read(args.deliveries))
    paths = args.paths
    if args.sources:
        paths = [
            args.sources.parent / line
            for line in args.sources.read_text().splitlines()
            if line
        ] + paths
    rows, info = data.load(paths)
    info.update(
        code=code(),
        python=platform.python_version(),
        numpy=np.__version__,
        scipy=scipy.__version__,
        sklearn=sklearn.__version__,
        coverage=data.coverage(rows),
    )
    out = prior._folder(args.out)
    if args.cmd == "score":
        dump(
            out / "prospective.json",
            dict(
                **info,
                run_sha256=data.digest(args.run / "manifest.json"),
                scores=score(rows, args.run),
            ),
        )
    else:
        train(rows, out, args.holdout.isoformat(), info, args.reference)


if __name__ == "__main__":
    main()
