"""Train contact spin on extra engine shots with errors learned from portrait video."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path
from shutil import copytree

import numpy as np
from scipy.spatial import cKDTree
from sklearn.model_selection import KFold

from vision.dual_data import DELIVERY, LAUNCH
from vision.dual_model import (
    SEED,
    fit_head,
    load,
    preliminary,
    save,
    sha,
    spin_guess,
    spin_input,
    tree_fit,
)
from vision.dual_study import dump, examples
from vision.engine_video import club_name
from vision.shot_matrix import CLUBS


def check_events(folder, split):
    count = {"train": 100000, "test": 1000}[split]
    record = json.loads((folder / "manifest.json").read_text())[split]
    path = folder / (split + ".jsonl")
    if record != {"count": count, "sha256": sha(path)}:
        raise ValueError("Event lock mismatch")
    seen = set()
    with path.open() as records:
        for i, line in enumerate(records):
            r = json.loads(line)
            if (
                r["version"] != "trail-arm-v2"
                or r["index"] != i
                or r["split"] != split
                or r["family"] in seen
                or r["family"] != r["id"]
            ):
                raise ValueError("Wrong event partition or duplicate family")
            seen.add(r["family"])
            yield r
    if len(seen) != count:
        raise ValueError("Incomplete event partition")


def render(folder, output, *, zone=False):
    import cv2

    from vision.dual_data import SHAPE, render_window
    from vision.scene import Renderer

    cv2.setNumThreads(1)
    inputs, answers = (output / k / "test" for k in ("inputs", "answers"))
    for d in (inputs, answers):
        d.mkdir(parents=True)
    # Keep the renderer's random stream and the family pairing unchanged.
    offsets = (
        np.random.default_rng(39178291).uniform(0.16, 0.27, 1000) if zone else None
    )
    renderer = Renderer(SHAPE[1], SHAPE[0], True)
    try:
        for r in check_events(folder, "test"):
            for miss in [False, True] if r["index"] % 10 == 0 else [False]:
                lateral = offsets[r["index"]] if zone else None
                key, meta, image, truth = render_window(
                    renderer, r, "portrait", miss, lateral=lateral
                )
                (inputs / (key + ".jpg")).write_bytes(image.tobytes())
                dump(inputs / (key + ".json"), meta)
                dump(answers / (key + ".json"), truth)
            if r["index"] % 100 == 0:
                print(r["index"], flush=True)
    finally:
        renderer.ctx.release()


def simulation(folder):
    rows = []
    for r in check_events(folder, "train"):
        launch = [r["launch"][k] for k in LAUNCH]
        delivery = [r["delivery"][k] for k in DELIVERY]
        rows.append(
            [*launch[:3], *delivery, *launch[3:], CLUBS[club_name(r["club"])].loft]
        )
    data = np.array(rows)
    if not np.isfinite(data).all():
        raise ValueError("Non-finite training data")
    return data


def camera_noise(x, y, cross, events):
    """Transfer joint camera errors from similar out-of-fold training strikes.

    Condition on club loft and nearby launch/contact. Only synthetic training
    tuples have privileged delivery. Inference sees predicted quantities only.
    """
    scale = np.array([10, 5, 3, 9, 5, 4, 3, 4, 10, 6, 2])
    source = np.column_stack([y[:, :10], x[:, 13]])
    target = np.column_stack([events[:, :10], events[:, 12]])
    index = cKDTree(source / scale)
    _, choices = index.query(target / scale, k=4)
    rng = np.random.default_rng(SEED)
    rows = choices[np.arange(len(events)), rng.integers(4, size=len(events))]
    return events[:, :10] + (cross - y[:, :10])[rows]


def loss(estimate, reference):
    error = estimate - reference[:, 10:12]
    error[:, 1] = (error[:, 1] + 180) % 360 - 180
    return np.abs(error).mean(axis=0)


def fit(folder, events, destination):
    from vision.scene_policy import deprecated

    deprecated("portrait_training.fit")


def _fit_archived(folder, events, destination):
    models, blend, flight = load(folder / "models", "portrait")
    x, y = examples(folder, "train")
    dev, reference = examples(folder, "dev")
    cross = np.empty((len(x), 10))
    for train, val in KFold(3, shuffle=True, random_state=SEED).split(x):
        cross[val] = preliminary(fit_head(x[train], y[train]), x[val])
    cross[:, :3] = x[:, :3] + blend * (cross[:, :3] - x[:, :3])
    sim = simulation(events)
    pred = camera_noise(x, y, cross, sim)
    # spin_input only needs the selected club loft from the camera metadata.
    metadata = np.zeros((len(sim), 14))
    metadata[:, 13] = sim[:, 12]
    samples = np.vstack([spin_input(cross, x, True), spin_input(pred, metadata, True)])
    labels = np.vstack([y[:, 10:12], sim[:, 10:12]])
    angle = np.radians(labels[:, 1])
    targets = (labels[:, 0], np.column_stack([np.sin(angle), np.cos(angle)]))
    estimate = preliminary(models, dev)
    estimate[:, :3] = dev[:, :3] + blend * (estimate[:, :3] - dev[:, :3])
    dev_features = spin_input(estimate, dev, True)
    baseline = loss(spin_guess(models, "contact", dev_features), reference)
    candidate = {}
    for i, name in enumerate(("contactRate", "contactAxis")):
        candidate[name] = tree_fit(samples, targets[i], SEED + 11 + i, leaf=32)
    mae = loss(spin_guess(candidate, "contact", dev_features), reference)
    selected = [name for i, name in enumerate(candidate) if mae[i] < baseline[i]]
    destination.mkdir(parents=True)
    copytree(folder / "models" / "ball", destination / "ball")
    for name in selected:
        models[name] = candidate[name]
    save(destination, models, blend, "portrait", flight)
    info = dict(
        camera=len(x),
        simulated=len(sim),
        development=len(dev),
        videoOnly=baseline.tolist(),
        augmented=mae.tolist(),
        selected=selected,
    )
    dump(destination / "training.json", info)
    print(info)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    cmd = p.add_subparsers(dest="action", required=True)
    for name in ("fit", "render"):
        a = cmd.add_parser(name)
        a.add_argument("events", type=Path)
        a.add_argument("output", type=Path)
        if name == "fit":
            a.add_argument("portrait", type=Path)
        else:
            a.add_argument(
                "--zone", action="store_true", help="Use the 16–27 cm offset panel"
            )
    args = p.parse_args()
    if args.action == "render":
        render(args.events, args.output, zone=args.zone)
    else:
        fit(args.portrait, args.events, args.output)
