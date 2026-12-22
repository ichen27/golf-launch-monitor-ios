"""Freeze both camera variants before opening paired synthetic test scores."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import numpy as np

from vision.dual_data import FORMATS, METRICS, identifiers
from vision.dual_features import extract, extract_folder
from vision.dual_model import estimate, load, save, train
from vision.spin_evidence import pilot


def dump(path, value):
    with path.open("x") as f:
        json.dump(value, f, allow_nan=False)


def keyed(folder):
    return {p.stem: json.loads(p.read_text()) for p in sorted(folder.glob("*.json"))}


def verify_rows(pilot_root, folder, splits):
    pilot(pilot_root, splits)
    for split in splits:
        expected = {}
        with (pilot_root / (split + ".jsonl")).open() as f:
            for i, line in enumerate(f):
                event = json.loads(line)
                for miss in [True, False] if i % 10 == 0 else [False]:
                    expected[identifiers(event, miss)] = (event["family"], miss)
        answers = keyed(folder / "answers" / split)
        if {k: (v["family"], v["miss"]) for k, v in answers.items()} != expected:
            raise ValueError(f"Wrong answer set for {split}")
        if {p.stem for p in (folder / "inputs" / split).glob("*.json")} != set(
            expected
        ):
            raise ValueError("Missing or extra inputs")


def examples(folder, split):
    features = keyed(folder / "features" / split)
    answers = keyed(folder / "answers" / split)
    if not features or features.keys() != answers.keys():
        raise ValueError("Feature extraction incomplete")
    keys = [
        k
        for k, r in features.items()
        if r["features"] is not None and not answers[k]["miss"]
    ]
    x = np.array([features[k]["features"] for k in keys])
    y = np.array([answers[k]["values"] for k in keys])
    return x, y


def fit(folder, source, flight_path):
    from vision.scene_policy import deprecated

    deprecated("dual_study.fit")


def _fit_archived(folder, source, flight_path):
    verify_rows(source, folder, ("train", "dev"))
    x, y = examples(folder, "train")
    dev, reference = examples(folder, "dev")
    models, blend = train(x, y, dev, reference)
    save(
        folder / "models",
        models,
        blend,
        folder.name,
        json.loads(flight_path.read_text()),
    )
    print(folder.name, len(x), len(dev), blend, flush=True)


def predict_folder(folder, split):
    models = load(folder / "models", folder.name)
    features = keyed(folder / "features" / split)
    if not features:
        raise ValueError("Missing features")
    result = {k: None for k in features}
    keys = [k for k, v in features.items() if v["features"] is not None]
    if keys:
        x = np.array([features[k]["features"] for k in keys])
        main, base, tuned = estimate(x, *models)
        for k, row, launch, cal, raw in zip(keys, main, base, tuned, x, strict=True):
            if np.isfinite(row).all() and np.isfinite(cal).all():
                result[k] = dict(
                    values=row.tolist(),
                    launchSpin=launch.tolist(),
                    calibrated=cal.tolist(),
                    geometry=raw[:3].tolist(),
                )
    dump(folder / (split + "-predictions.json"), result)


def errors(a, b):
    delta = np.asarray(a) - np.asarray(b)
    delta[..., 11] = (delta[..., 11] + 180) % 360 - 180
    return np.abs(delta)


def passes(e):
    return np.all(e[..., :3] <= [3.0, 1.5, 1.5], axis=-1)


def summarize(pred, truth):
    if not truth or pred.keys() != truth.keys():
        raise ValueError("Score every attempted shot and control")
    hits = [k for k, v in truth.items() if not v["miss"]]
    ids = [k for k in hits if pred[k] is not None]
    result = dict(
        attempts=len(hits),
        reads=len(ids),
        noReads=len(hits) - len(ids),
        whiffs=len(truth) - len(hits),
        falseLaunches=sum(truth[k]["miss"] and pred[k] is not None for k in truth),
        passed=0,
    )
    if not ids:
        return result
    y = np.array([truth[k]["values"] for k in ids])
    p = np.array([pred[k]["values"] for k in ids])
    e = errors(p, y)
    spin = np.array([pred[k]["launchSpin"] for k in ids])
    diff = spin - y[:, 10:12]
    diff[:, 1] = (diff[:, 1] + 180) % 360 - 180
    cal = np.array([pred[k]["calibrated"] for k in ids])
    raw = np.array([pred[k]["geometry"] for k in ids])
    return dict(
        **{**result, "passed": int(passes(e).sum())},
        mae=dict(zip(METRICS, e.mean(0).tolist(), strict=True)),
        p90=dict(zip(METRICS, np.percentile(e, 90, axis=0).tolist(), strict=True)),
        spinFromLaunch=np.abs(diff).mean(0).tolist(),
        calibratedLanding=np.abs(cal - y[:, 12:14]).mean(0).tolist(),
        rawLaunch=np.abs(raw - y[:, :3]).mean(0).tolist(),
        centerStrike=np.abs(y[:, 8:10]).mean(0).tolist(),
        faceFromLaunch=np.abs(y[:, [4, 6]] - p[:, [1, 2]]).mean(0).tolist(),
    )


def paired(p, h, truth):
    a, b = p, h
    if a.keys() != b.keys() or a.keys() != truth.keys():
        raise ValueError("Different attempts")
    strikes = [k for k in truth if not truth[k]["miss"]]
    both = [k for k in strikes if a[k] is not None and b[k] is not None]

    def passed(pred):
        return np.array(
            [
                pred[k] is not None
                and passes(errors(pred[k]["values"], truth[k]["values"]))
                for k in strikes
            ]
        )

    x, y = passed(a), passed(b)
    diff = x.astype(float) - y
    draws = np.random.default_rng(193).choice(diff, size=(5000, len(diff))).mean(axis=1)
    short = {k: truth[k] for k in both}
    return dict(
        common=len(both),
        portraitOnlyPass=int(sum(x & ~y)),
        horizontalOnlyPass=int(sum(y & ~x)),
        portraitMinusHorizontal=float(diff.mean()),
        interval=np.percentile(draws, [2.5, 97.5]).tolist(),
        shared={
            mode: summarize({k: pred[k] for k in both}, short)["mae"]
            for mode, pred in zip(FORMATS, [a, b], strict=True)
        }
        if both
        else {},
    )


def score(root, split, source):
    report = {}
    first = None
    results = []
    for name in FORMATS:
        folder = root / name
        verify_rows(
            source,
            folder,
            ("train", "dev", "test") if split == "test" else ("train", "dev"),
        )
        truth = keyed(folder / "answers" / split)
        pred = json.loads((folder / (split + "-predictions.json")).read_text())
        if first is None:
            first = truth
        if any(
            truth[k]["values"] != first[k]["values"]
            or truth[k]["indoor"] != first[k]["indoor"]
            for k in truth
        ):
            raise ValueError("Unpaired conditions")
        report[name] = summarize(pred, truth)
        panels = {}
        inputs = keyed(folder / "inputs" / split)
        for key in ("club", "indoor", "shape"):
            rows = inputs if key == "club" else truth
            panels[key] = {}
            for group in sorted({v[key] for v in rows.values()}):
                sub = {k: v for k, v in truth.items() if rows[k][key] == group}
                panels[key][str(group)] = summarize({k: pred[k] for k in sub}, sub)
        report[name]["panels"] = panels
        ms = [v["seconds"] * 1000 for v in keyed(folder / "features" / split).values()]
        report[name]["batchMsPerWindow"] = np.percentile(ms, [50, 95]).tolist()
        results.append(pred)
    report["paired"] = paired(*results, first)
    dump(root / (split + "-report.json"), report)
    print(
        json.dumps(
            {
                k: {a: b for a, b in r.items() if a != "panels"}
                for k, r in report.items()
            },
            indent=2,
        )
    )


def take(root, folder, calibration, impact):
    from vision.dual_ball import BallReader
    from vision.dual_clip import read_take

    meta, frames = read_take(folder, calibration, impact)
    mode = meta["mode"]
    bundle = root / mode / "models"
    models = load(bundle, mode)
    x = extract(meta, frames, BallReader(bundle / "ball"))
    result = dict(mode=mode, club=meta["club"], experimental=True, prediction=None)
    if x is not None:
        row, _, cal = estimate(x[None, :], *models)
        if np.isfinite(row).all() and np.isfinite(cal).all():
            result.update(
                prediction=dict(zip(METRICS, row[0].tolist(), strict=True)),
                calibratedLanding=cal[0].tolist(),
            )
    return result


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    commands = p.add_subparsers(dest="command", required=True)
    f = commands.add_parser("fit")
    f.add_argument("mode", choices=FORMATS)
    f.add_argument("pilot", type=Path)
    f.add_argument("flight", type=Path)
    run = commands.add_parser("run")
    run.add_argument("mode", choices=FORMATS)
    run.add_argument("split", choices=["dev", "test"])
    run.add_argument("--device", default="cpu")
    compare = commands.add_parser("score")
    compare.add_argument("split", choices=["dev", "test"])
    compare.add_argument("pilot", type=Path)
    clip = commands.add_parser("take")
    clip.add_argument("folder", type=Path)
    clip.add_argument("calibration", type=Path)
    clip.add_argument("impact", type=float)
    a = p.parse_args()
    if a.command == "fit":
        fit(a.root / a.mode, a.pilot, a.flight)
    elif a.command == "run":
        folder = a.root / a.mode
        for name in FORMATS:
            load(a.root / name / "models", name)
        if a.split == "test":
            extract_folder(
                folder / "inputs" / a.split,
                folder / "features" / a.split,
                folder / "models/ball",
                a.device,
            )
        predict_folder(folder, a.split)
    elif a.command == "take":
        print(
            json.dumps(
                take(a.root, a.folder, a.calibration, a.impact),
                indent=2,
                allow_nan=False,
            )
        )
    else:
        score(a.root, a.split, a.pilot)


if __name__ == "__main__":
    main()
