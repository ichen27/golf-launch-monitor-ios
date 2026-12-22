"""Train the three fixed detector arms and write blind, per-seed predictions."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import pickle
from collections import defaultdict
from pathlib import Path

import numpy as np

from .measurement_splits import check, read_rows
from .transfer_detector import SEEDS, detect, examples, learn

ARMS = ("phone", "raw", "finished")


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def frame(folder, row):
    stem = row["stem"]
    if (
        not stem
        or Path(stem).name != stem
        or row["view"] not in ("behind", "trail", "lead")
    ):
        raise ValueError("Invalid frame descriptor")
    img = np.load(folder / (stem + ".npy"), allow_pickle=False)
    start = img.shape[0] // 2 if row["view"] == "behind" else 0
    return img[start:], start


def paired_check(rows):
    seen = set()
    pairs = defaultdict(dict)
    for row in rows:
        stem = row["stem"]
        if stem in seen:
            raise ValueError("Repeated training example")
        seen.add(stem)
        if row["center"] is not None and (
            len(row["center"]) != 2 or not np.isfinite(row["center"]).all()
        ):
            raise ValueError("Invalid training centre")
        group = row["domain"]
        if group == "phone":
            if row["mode"] != "real":
                raise ValueError("Expected phone input")
            continue
        if group not in ("paired", "omni") or row["mode"] not in ARMS[1:]:
            raise ValueError("Unknown source")
        if not stem.endswith("_" + row["mode"]):
            raise ValueError("Missing variant suffix")
        key = stem.removesuffix("_" + row["mode"])
        pairs[key][row["mode"]] = [group, row["view"], row["group"], row["center"]]
    if not pairs or any(
        set(r) != set(ARMS[1:]) or r["raw"] != r["finished"] for r in pairs.values()
    ):
        raise ValueError("Mismatched synthetic training pairs")
    return seen


def train(folder, rows, out):
    from vision.scene_policy import deprecated

    deprecated("transfer_study.train")


def _train_archived(folder, rows, out):
    packs = defaultdict(list)
    for row in rows:
        img, dy = frame(folder, row)
        center = row["center"]
        if center is not None:
            center = [center[0], center[1] - dy]
        packs[(row["domain"], row["mode"])].append(examples(img, center))
    models = {}
    for key, records in packs.items():
        print(
            *key,
            len(records),
            "frames",
            sum(int(y.sum()) for _, y in records),
            "positives",
            flush=True,
        )
    for name in ARMS:
        mix = [(1.0 if name == "phone" else 0.5, packs[("phone", "real")])]
        if name != "phone":
            mix.extend([(0.4, packs[("paired", name)]), (0.1, packs[("omni", name)])])
        for seed in SEEDS:
            model = learn(mix, seed)
            label = f"{name}-{seed}"
            models[label] = model
            with (out / (label + ".pkl")).open("xb") as fp:
                pickle.dump(model, fp)
    return models


def infer(folder, rows, models):
    outputs = {}
    for row in rows:
        if (
            set(row) != {"stem", "domain", "group", "mode", "view"}
            or row["stem"] in outputs
        ):
            raise ValueError("Blind roster contains labels or duplicates")
        img, dy = frame(folder, row)
        preds = detect(img, models)
        for pred in preds.values():
            if pred is not None:
                pred["point"][1] += dy
        for arm in ARMS:
            votes = [preds[f"{arm}-{seed}"] for seed in SEEDS]
            # Median confidence among the three individual winners.
            preds[arm] = sorted(votes, key=lambda p: -1 if p is None else p["score"])[1]
        outputs[row["stem"]] = preds
    return outputs


def run(folder, output, inventory, alternate=None):
    import cv2

    cv2.setNumThreads(1)
    report = check(read_rows([inventory]), holdout_session=True, require_hashes=True)
    training = json.loads((folder / "train.json").read_text())
    replay = json.loads((folder / "blind.json").read_text())
    seen = paired_check(training)
    if seen.intersection(row["stem"] for row in replay):
        raise ValueError("Overlapping frame IDs")
    files = {}
    if len({r["stem"] for r in replay}) != len(replay) or not replay:
        raise ValueError("Expected unique evaluation frames")
    for row in training + replay:
        path = folder / (row["stem"] + ".npy")
        if path.resolve().parent != folder.resolve():
            raise ValueError("Frame outside dataset")
        files[row["stem"]] = digest(path)
    if {files[k] for k in seen}.intersection(files[r["stem"]] for r in replay):
        raise ValueError("Repeated frame across splits")
    output.mkdir(exist_ok=False, parents=True)
    manifest = {
        "inventory": report,
        "frames": files,
        "training": digest(folder / "train.json"),
        "roster": digest(folder / "blind.json"),
    }
    (output / "inputs.json").write_text(json.dumps(manifest, indent=1))
    models = train(folder, training, output)
    preds = infer(folder, replay, models)
    (output / "blind-predictions.json").write_text(json.dumps(preds, allow_nan=False))
    if alternate is not None:
        second = json.loads((alternate / "sensitivity-roster.json").read_text())
        expected = {
            r["stem"]
            for r in replay
            if r["view"] == "trail" and r["domain"] == "replay"
        }
        if (
            not expected
            or expected != {r["stem"] for r in second}
            or any(r["view"] != "trail" for r in second)
        ):
            raise ValueError("Expected the same Trail clips at the second frame")
        used = {files[k] for k in seen}
        for key in expected:
            path = alternate / (key + ".npy")
            if path.resolve().parent != alternate.resolve() or digest(path) in used:
                raise ValueError("Invalid alternate input")
        predictions = infer(alternate, second, models)
        with (alternate / "sensitivity.json").open("x") as f:
            json.dump(predictions, f, allow_nan=False)
    lock = {p.name: digest(p) for p in sorted(output.iterdir())}
    (output / "freeze.json").write_text(json.dumps(lock, indent=2))
    print("Frozen", len(models), "fits and", len(preds), "frames", flush=True)


if __name__ == "__main__":
    a = argparse.ArgumentParser(description=__doc__)
    for field in ("folder", "output", "inventory"):
        a.add_argument(field, type=Path)
    a.add_argument(
        "--alternate", type=Path, help="Folder with alternate Trail frames and roster"
    )
    args = a.parse_args()
    run(**vars(args))
