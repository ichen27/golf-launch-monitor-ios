"""Train matched mixtures, replay unlabelled high-speed videos, seal responses."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import io
import pickle
import subprocess
from collections import defaultdict
from concurrent.futures import ThreadPoolExecutor
from itertools import chain, islice
from pathlib import Path

import numpy as np

from .indoor_study import load, save
from .measurement_splits import check, read_rows
from .trail_flight import track
from .trail_target import OFFSETS, examples, locate, train
from .transfer_study import digest


def verify(manifest, training, movies):
    indexed = {r["asset_sha256"]: r for r in manifest}
    events = set()
    for item in movies:
        src = indexed[item["sha256"]]
        if (
            src["event_id"] != item["event_id"]
            or src["modality"] != "phone"
            or src["view"] != "trail"
            or src["event_id"] in events
        ):
            raise ValueError("Mismatched movie")
        events.add(src["event_id"])
    for row in training:
        src = indexed[row["source"]]
        dataset = {
            "real": "range-setup",
            "indoor": "indoor-bay",
            "room": "room-plates",
        }[row["arm"]]
        if (
            src["event_id"] in events
            or src["view"] != row["view"]
            or src["dataset"] != dataset
            or src["split"] != "train"
            or src["event_id"] != row["event_id"]
            or (src["modality"] == "rendered" and row["source"] != row["sha256"])
        ):
            raise ValueError("Invalid training asset")
    if len({m["stem"] for m in movies}) != len(movies):
        raise ValueError("Duplicate movie stem")


def fit(root):
    from vision.scene_policy import deprecated

    deprecated("trail_study.fit")


def _fit_archived(root):
    base = root / "base"
    aug = root / "aug"
    inventory = list(read_rows([base / "inventory.jsonl", aug / "inventory.jsonl"]))
    stats = check(inventory, holdout_session=True, require_hashes=True)
    training = load(base / "train.json") + load(aug / "train.json")
    # Only training rows and split metadata are used. There are no score keys.
    verify(inventory, training, load(base / "movies.json"))
    packs = defaultdict(list)
    for row in training:
        file = Path(row["path"])
        if digest(file) != row["sha256"]:
            raise ValueError("Changed training frame")
        packs[row["arm"]].append(
            examples(np.load(file, allow_pickle=False), row["view"], row["center"])
        )
    counts = {
        k: dict(
            frames=len(p),
            positive=sum(int(y.sum()) for _, y in p),
            candidates=sum(len(y) for _, y in p),
        )
        for k, p in packs.items()
    }
    print(counts, flush=True)
    models = train(packs)
    return models, dict(split=stats, counts=counts)


def stream(path):
    cmd = [
        "ffmpeg",
        "-nostdin",
        "-loglevel",
        "error",
        "-threads",
        "2",
        "-noautorotate",
        "-i",
        str(path),
        "-an",
        "-filter_threads",
        "1",
        "-vf",
        f"trim=start_frame={OFFSETS[0]},scale=960:540:flags=area",
        "-fps_mode",
        "passthrough",
        "-threads",
        "1",
        "-pix_fmt",
        "rgb24",
        "-f",
        "rawvideo",
        "pipe:1",
    ]
    with subprocess.Popen(cmd, stdout=subprocess.PIPE) as proc:
        while data := proc.stdout.read(540 * 960 * 3):
            yield np.frombuffer(data, np.uint8).reshape(540, 960, 3)
        if proc.wait():
            raise RuntimeError("Decode failed")


def on_movie(item, models, expected=None, *, refine=False, combined=False):
    path = Path(item["path"])
    if digest(path) != item["sha256"]:
        raise ValueError("Movie changed")
    frames = stream(path)
    offsets = (60, 88, 116) if refine else OFFSETS
    anchor = offsets[0]
    start = list(islice(frames, offsets[-1] - anchor + 1))
    if len(start) != offsets[-1] - anchor + 1:
        raise ValueError("Insufficient address frames")
    blob = io.BytesIO()
    np.save(blob, start[0])
    if expected and hashlib.sha256(blob.getvalue()).hexdigest() != expected:
        raise ValueError("Different address raster")
    points = locate(
        [start[i - anchor] for i in offsets], models, refine=refine, combined=combined
    )
    observed = chain([start[-1]], frames) if refine else chain(start, frames)
    if refine:
        anchor = offsets[-1]
    options = {"slow": True} if combined else {}
    paths = track(
        observed, {k: v["point"] if v else None for k, v in points.items()}, **options
    )
    for p in paths.values():
        if p["frame"] is not None:
            p["frame"] += anchor
            for sample in p["path"]:
                sample[0] += anchor
    return dict(points=points, motion=paths)


def run(root, workers, refine=False, combined=False):
    refine = refine or combined
    import cv2

    cv2.setNumThreads(1)
    out = root / "replay"
    out.mkdir()
    files = [
        "RUN.md",
        "base/train.json",
        "base/movies.json",
        "base/frame-hashes.json",
        "base/inventory.jsonl",
        "aug/inventory.jsonl",
        "aug/train.json",
        "room/bank.json",
    ]
    inputs = {f: digest(root / f) for f in files}
    source = {
        p.name: digest(p)
        for p in Path(__file__).parent.glob("*.py")
        if p.stem
        in (
            "transfer_detector",
            "indoor_target",
            "indoor_flight",
            "trail_target",
            "trail_flight",
            "trail_study",
            "trail_room",
        )
    }
    models, report = fit(root)
    with (out / "trees.pkl").open("xb") as f:
        pickle.dump(models, f)
    save(
        out / "fit.json",
        dict(
            inputs=inputs,
            source=source,
            trees=digest(out / "trees.pkl"),
            refine=refine,
            combined=combined,
            **report,
        ),
    )
    movies = load(root / "base/movies.json")
    anchors = load(root / "base/frame-hashes.json")

    def task(item):
        name = item["stem"]
        result = on_movie(
            item, models, anchors.get(name), refine=refine, combined=combined
        )
        save(out / (name + ".json"), result)
        return name, result

    with ThreadPoolExecutor(max_workers=workers) as pool:
        predictions = {}
        for key, pred in pool.map(task, movies):
            predictions[key] = pred
            if len(predictions) % 10 == 0:
                print("Replayed", len(predictions), flush=True)
    if any(digest(root / key) != sha for key, sha in inputs.items()):
        raise ValueError("Changed study inputs")
    save(out / "predictions.json", predictions)
    save(
        out / "lock.json",
        {
            file: digest(out / file)
            for file in ("fit.json", "predictions.json", "trees.pkl")
        },
    )
    print("Locked", len(predictions), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--workers", type=int, choices=(1, 2), default=2)
    parser.add_argument(
        "--refine",
        action="store_true",
        help="Development-only cover check and shorter setup window",
    )
    parser.add_argument(
        "--combined",
        action="store_true",
        help="Use additive cover evidence and include low-speed orange trajectories",
    )
    run(**vars(parser.parse_args()))
