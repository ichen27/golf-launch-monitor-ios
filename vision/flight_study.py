"""Offline low-light training and pixel-to-3D development replay.

No caller-supplied images are accepted for fitting. A single audited Omniverse
swing stays on the development side, including every view and exposure.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np

from . import flight_observations as detector
from . import flight_velocity as velocity
from .flight_optics import LIGHTS, VIEWS, burst, sensor
from .flight_reference import reference
from .measurement_splits import check
from .omni_eval import RELEASE, preflight

DETECTOR = range(24501000, 24501240)
CORRECTION = range(24502000, 24502240)
# Previous exploratory run used 24503000..24503059. Use new development
# families for the brightness selector. No scored set is used for training.
DEVELOPMENT = range(24505000, 24505060)
ARMS = ("day", "mixed", "auto", "short")
ORIGINAL = 24504000


def write(path, data):
    with path.open("x") as f:
        json.dump(data, f, allow_nan=False, sort_keys=True, indent=2)
        f.write("\n")


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def inventory():
    for group, split, seeds in [
        ("patch", "train", DETECTOR),
        ("velocity", "train", CORRECTION),
        ("sensor", "dev", DEVELOPMENT),
        ("divot", "dev", [ORIGINAL]),
    ]:
        for seed in seeds:
            variants = {
                "patch": ("day", "dim", "dark"),
                "velocity": (list(LIGHTS)[seed % 3],),
                "sensor": tuple(LIGHTS),
                "divot": ("original", "day", "dim", "dark"),
            }[group]
            ident = RELEASE if seed == ORIGINAL else f"optical-{seed}"
            for view in VIEWS:
                for light in variants:
                    yield dict(
                        dataset=group,
                        version="v2",
                        event_id=ident,
                        family_id=ident,
                        seed=seed,
                        split=split,
                        modality="rendered",
                        variant=light,
                        view=view,
                    )


def geometry(binary, requests):
    payload = "".join(json.dumps(x, allow_nan=False) + "\n" for x in requests)
    proc = subprocess.run(
        [str(binary.resolve())], input=payload, text=True, capture_output=True
    )
    if proc.returncode:
        raise RuntimeError(proc.stderr)
    outputs = [json.loads(line) for line in proc.stdout.splitlines()]
    if [o["id"] for o in outputs] != [r["id"] for r in requests]:
        raise ValueError("Missing or reordered solver output")
    return outputs


def run_variant(row, reference_data, models):
    key = row["view"]
    light = row["variant"]
    seed = row["seed"]
    if row["dataset"] == "divot":
        camera, ticks, images, truth = reference_data[key]
        rng = np.random.default_rng([seed, VIEWS.index(key)])
        frames = (
            images
            if light == "original"
            else (sensor(frame, light, rng) for frame in images)
        )
    else:
        camera, ticks, frames, truth = burst(
            seed, key, light, control=row["dataset"] == "sensor" and seed % 5 == 0
        )
    features, selected = detector.candidates(camera, ticks, frames)
    detected = {arm: detector.observe(features, model) for arm, model in models.items()}
    # Conditional application-length comparison. The short arm keeps up to
    # 16 post-event samples. There is no access to later points during scoring.
    routed = detected[selected]
    arms = (
        {"auto": routed}
        if row["split"] == "train"
        else {
            **detected,
            "auto": routed,
            "short": [r for r in routed if r[0] <= 16 / 240],
        }
    )
    items = []
    for arm, observations in arms.items():
        token = f"{row['event_id']}-{key}-{light}-{arm}"
        request = detector.mount(token, camera, observations)
        items.append(
            (
                request,
                dict(
                    row,
                    arm=arm,
                    selected=selected,
                    camera=camera,
                    velocity=truth["velocity"].tolist(),
                    positions=truth["positions"].tolist(),
                    control=truth.get("control", False),
                ),
            )
        )
    return items


def measured(binary, rows, reference_data, models):
    with ThreadPoolExecutor(max_workers=2) as pool:
        tasks = pool.map(lambda r: run_variant(r, reference_data, models), rows)
        examples = [item for items in tasks for item in items]
    requests, labels = zip(*examples)
    outputs = geometry(binary, requests)
    return list(zip(requests, outputs, labels, strict=True))


def train(root, rows, binary):
    from vision.scene_policy import deprecated

    deprecated("flight_study.train")


def _train_archived(root, rows, binary):
    if rows != [r for r in inventory() if r["split"] == "train"]:
        raise ValueError("Unrecognized training inventory")
    seeds = sorted({row["seed"] for row in rows if row["dataset"] == "patch"})
    print("Fitting candidate and diameter models", flush=True)
    return freeze(root, binary, detector.fit(seeds))


def freeze(root, binary, models, *, extra_sources=(), extra_artifacts=()):
    """Fit the bounded residual on its own families, then fingerprint both stages."""
    import joblib

    joblib.dump(models, root / "observations.joblib", compress=3)
    metadata = {arm: model[2] for arm, model in models.items()}
    print("Training cameras", metadata, flush=True)
    inputs = [r for r in inventory() if r["dataset"] == "velocity"]
    outputs = measured(binary, inputs, {}, models)
    correction = velocity.fit((s, o, y["velocity"]) for s, o, y in outputs)
    write(root / "velocity.json", correction)
    print("Velocity training fits", correction["fits"], "of", len(inputs), flush=True)
    write(
        root / "freeze.json",
        dict(
            detectors=metadata,
            bridge=digest(binary),
            artifacts={
                k: digest(root / k)
                for k in (
                    "observations.joblib",
                    "velocity.json",
                    "inventory.jsonl",
                    *extra_artifacts,
                )
            },
            source={
                p.name: digest(p)
                for p in sorted(Path(__file__).parent.glob("*.py"))
                if p.stem
                in {
                    "flight_optics",
                    "flight_observations",
                    "flight_reference",
                    "flight_study",
                    "flight_velocity",
                    *extra_sources,
                }
            },
        ),
    )
    return models, correction


def run(scenes, frames, binary, out):
    import cv2

    cv2.setNumThreads(1)
    out.mkdir(exist_ok=False, parents=True)
    rows = list(inventory())
    audit = check(rows, three_views=True)
    write(out / "split.json", audit)
    with (out / "inventory.jsonl").open("x") as f:
        for row in rows:
            print(json.dumps(row, sort_keys=True), file=f)
    write(out / "release.json", preflight(scenes))
    ref = reference(scenes, frames)
    models, correction = train(out, [r for r in rows if r["split"] == "train"], binary)
    print("Frozen. Running development exposures", flush=True)
    dev = [r for r in rows if r["split"] == "dev"]
    results = measured(binary, dev, ref, models)
    write_predictions(out, results, correction)


def write_predictions(out, results, correction):
    # Record all attempts before joining labels. This is a development study.
    with (out / "predictions.jsonl").open("x") as f:
        for request, output, _ in results:
            corrected = (
                velocity.predict(correction, request, output)
                if request["id"].endswith("-auto")
                else None
            )
            record = dict(
                input=request,
                native=output,
                corrected=corrected.tolist() if corrected is not None else None,
            )
            print(json.dumps(record, allow_nan=False), file=f)
    write(
        out / "predictions.json",
        dict(sha256=digest(out / "predictions.jsonl"), count=len(results)),
    )
    with (out / "labels.jsonl").open("x") as f:
        for request, _, label in results:
            print(json.dumps(dict(label, id=request["id"]), allow_nan=False), file=f)
    print("Saved", len(results), "development predictions", flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("scenes", "frames", "binary", "out"):
        p.add_argument(name, type=Path)
    args = p.parse_args()
    run(**vars(args))
