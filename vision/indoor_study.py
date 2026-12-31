"""Train equal-budget indoor-bay ablations, then freeze blind locations."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import pickle
from collections import defaultdict
from pathlib import Path

import numpy as np

from .indoor_target import ARMS, VIEWS, examples, fit, predict
from .measurement_splits import check, read_rows
from .transfer_study import digest

INPUTS = (
    "RUN.md",
    "phone.jsonl",
    "train-phone.json",
    "blind-phone.json",
    "movies.json",
    "bays/inventory.jsonl",
    "bays/train.json",
    "bays/blind.json",
)


def load(path):
    return json.loads(path.read_text())


def save(path, value):
    with path.open("x") as fp:
        json.dump(value, fp, indent=1, allow_nan=False)


def paired(rows):
    pairs = defaultdict(dict)
    for r in rows:
        variant = r["arm"]
        if variant not in ARMS:
            raise ValueError("Unknown training source")
        xy = r["center"]
        if xy is not None and (np.shape(xy) != (2,) or not np.isfinite(xy).all()):
            raise ValueError("Invalid target")
        if variant == "real":
            continue
        group = pairs[(r["event_id"], r["view"])]
        if variant in group:
            raise ValueError("Repeated variant")
        group[variant] = xy
    if not pairs or any(
        set(p) != set(ARMS[1:]) or p["simple"] != p["indoor"] for p in pairs.values()
    ):
        raise ValueError("Missing or mismatched training pair")


def path_for(root, row):
    stem = row["stem"]
    if not stem or Path(stem).name != stem:
        raise ValueError("Invalid stem")
    synthetic = row.get("arm") in ARMS[1:] or row.get("panel", "").startswith("sim_")
    folder = (root / "bays" if synthetic else root) / "frames"
    path = folder / (stem + ".npy")
    if path.resolve().parent != folder.resolve():
        raise ValueError("Frame outside study")
    return path


def image(root, r):
    return np.load(path_for(root, r), allow_pickle=False)


def audit(root, training, blind):
    manifest = list(read_rows([root / "phone.jsonl", root / "bays/inventory.jsonl"]))
    report = check(manifest, holdout_session=True, require_hashes=True)
    sources = {
        (
            r["event_id"],
            r["view"],
            r.get("variant") if r["modality"] == "rendered" else None,
        ): r
        for r in manifest
    }
    if len(sources) != len(manifest):
        raise ValueError("Ambiguous source")
    paired(training)
    hashes = {}
    used = set()
    train_hashes = set()
    for split, rows in (("train", training), ("dev", blind)):
        fields = {"stem", "event_id", "view"} | (
            {"arm", "center"} if split == "train" else {"panel"}
        )
        for r in rows:
            if set(r) != fields or r["stem"] in hashes or r["view"] not in VIEWS:
                raise ValueError("Unexpected field, duplicate or invalid view")
            variant = r.get(
                "arm", "indoor" if r.get("panel", "").startswith("sim_") else "real"
            )
            key = (r["event_id"], r["view"], None if variant == "real" else variant)
            source = sources[key]
            used.add(key)
            sha = digest(path_for(root, r))
            if source["split"] != split or (
                variant != "real" and sha != source["asset_sha256"]
            ):
                raise ValueError("Unmatched source or split")
            if split == "train":
                train_hashes.add(sha)
            elif sha in train_hashes:
                raise ValueError("Repeated frame across splits")
            hashes[r["stem"]] = dict(frame=sha, source=source["asset_sha256"])
    if used != set(sources):
        raise ValueError("Inventory and frame coverage differ")
    return dict(
        split=report, inputs={f: digest(root / f) for f in INPUTS}, frames=hashes
    )


def run(root):
    import cv2

    cv2.setNumThreads(1)
    train = load(root / "train-phone.json") + load(root / "bays/train.json")
    blind = load(root / "blind-phone.json") + load(root / "bays/blind.json")
    report = audit(root, train, blind)
    out = root / "fits"
    out.mkdir(exist_ok=False)
    save(out / "inputs.json", report)
    packs = defaultdict(list)
    for row in train:
        packs[row["arm"]].append(examples(image(root, row), row["view"], row["center"]))
    for arm, rows in packs.items():
        print(
            arm,
            len(rows),
            sum(len(y) for _, y in rows),
            sum(int(y.sum()) for _, y in rows),
            flush=True,
        )
    trained = fit(packs)
    for name, trees in trained.items():
        with (out / (name + ".pkl")).open("xb") as fp:
            pickle.dump(trees, fp)
    results = {r["stem"]: predict(image(root, r), r["view"], trained) for r in blind}
    save(out / "points.json", results)
    save(out / "freeze.json", {p.name: digest(p) for p in sorted(out.iterdir())})
    print("Frozen", len(results), "locations per arm", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    run(parser.parse_args().root)
