"""Train a compact, portable observation model on unmarked RTX and optical images.

Both the synthetic extractor and the deployment path run FlightDetector.swift.
No camera labels or reviewed phone frames are accepted by the trainer. Keep
the resulting model private and bundle FlightDetector.json in the signed app.
"""

import argparse
import json
import struct
import subprocess
from contextlib import contextmanager
from pathlib import Path

import numpy as np

from . import expansion_fit, flight_optics, flight_study, omni_eval
from .flight_optics import REST, TICKS, VIEWS, project
from .flight_study import digest, write

SCHEMA = "dimple-flight-detector-1"
FEATURES = 22


@contextmanager
def bridge(binary, weights=None):
    """Send one bounded, unmarked luma burst at a time, withholding supervision."""
    command = [str(binary.resolve())]
    if weights is not None:
        command.append(str(weights.resolve()))
    with subprocess.Popen(
        command, stdin=subprocess.PIPE, stdout=subprocess.PIPE
    ) as proc:

        def measure(frames, times, rest=None, readout=0):
            n, h, w = frames.shape
            if (
                frames.dtype != np.uint8
                or (h, w) not in ((540, 960), (80, 80))
                or n != len(times)
                or not 2 <= n <= 64
            ):
                raise ValueError("Expected sensor luma or a paired training patch")
            header = json.dumps(
                dict(width=w, height=h, times=list(times), rest=rest, readout=readout),
                allow_nan=False,
            ).encode()
            proc.stdin.write(struct.pack("<I", len(header)) + header)
            proc.stdin.write(np.ascontiguousarray(frames).data)
            proc.stdin.flush()
            response = proc.stdout.readline()
            if not response:
                raise RuntimeError("Incomplete native extraction")
            return json.loads(response)

        try:
            yield measure
            proc.stdin.write(struct.pack("<I", 0))
            proc.stdin.close()
            if proc.wait() != 0:
                raise RuntimeError("Native extraction failed")
        finally:
            if proc.poll() is None:
                proc.kill()


def examples(candidates, target, rng):
    """Retain every matched disk and a bounded sample of real background components."""
    positives, negatives = [], []
    for x, y, d, *features in candidates:
        if len(features) != FEATURES or not d > 0:
            raise ValueError("Unexpected native feature layout")
        if target is not None:
            tx, ty, td = target
            if np.hypot(tx - x, ty - y) <= min(3, 0.31 * td) and 0.38 < td / d < 2.6:
                positives.append((features, [tx - x, ty - y, td / d]))
                continue
        negatives.append((features, None))
    if len(negatives) > 8:
        negatives = [negatives[i] for i in rng.choice(len(negatives), 8, replace=False)]
    return positives + negatives


def patches(measure):
    rng = np.random.default_rng(132)
    for seed in flight_study.DETECTOR:
        for i, view in enumerate(VIEWS):
            for j in (3, 5, 7, 9, 12, 16, 21, 26):
                light = ("day", "dim", "dark", "day")[(seed + j + i) % 4]
                pair = flight_optics.local_pair(seed, view, j, light)
                if pair is not None:
                    base, moving, target = pair
                    (candidates,) = measure(np.stack((base, moving)), [-0.008, 0.004])
                    yield from examples(candidates, target, rng)


def manifest(folder, sha):
    raw = expansion_fit._bytes(folder / "complete.json", sha)
    m = json.loads(raw)
    if (
        m["schema"] != "dimple-rtx-expansion-v1"
        or m["probe"] is not False
        or m["renderer"] != "PathTracing"
        or m["clock_hz"] != 240
        or m["scene"]
        != dict(
            release=omni_eval.RELEASE, rig=omni_eval.RIG_ID, components=omni_eval.PINNED
        )
        or not 0 < m["exposure_s"] <= 1 / 240
        or not m["clips"]
    ):
        raise ValueError("Expected verified RTX training exposures")
    for c in m["clips"]:
        expansion_fit._validate(c)
    return m


def rendered(measure, root, clip, exposure):
    frames = expansion_fit._frames(root, clip)
    camera = clip["camera"]
    targets = project(camera, np.asarray(clip["centers_m"]))
    rest = project(camera, REST)
    rng = np.random.default_rng(int(clip["sha256"][:8], 16))
    proposals = measure(frames, (TICKS / 240).tolist())
    contact = clip["first_contact_tick"]
    for tick, center, candidates in zip(TICKS[1:], targets[1:], proposals, strict=True):
        if tick <= 0 or contact is not None and tick + 120 * exposure >= contact:
            continue
        if np.linalg.norm(center[:2] - rest[:2]) < 0.45 * rest[2]:
            continue
        target = (
            center
            if np.all(center[:2] >= 0) and np.all(center[:2] < [960, 540])
            else None
        )
        yield from examples(candidates, target, rng)


def export(tree, classifier):
    node = tree.tree_
    raw = node.value[:, 0, :] if classifier else node.value[:, :, 0]
    values = raw[:, 1] / raw.sum(axis=1) if classifier else raw.copy()
    leaf = node.children_left == -1
    values[~leaf] = 0
    return dict(
        feature=np.where(leaf, -1, node.feature).tolist(),
        threshold=np.where(leaf, 0, node.threshold).tolist(),
        left=node.children_left.tolist(),
        right=node.children_right.tolist(),
        value=values.round(8).ravel().tolist(),
    )


def fit(rows, weights=None):
    from sklearn.ensemble import ExtraTreesClassifier, ExtraTreesRegressor

    X = np.asarray([f for f, _ in rows])
    y = np.asarray([label is not None for _, label in rows])
    truth = np.asarray([label for _, label in rows if label is not None])
    if min(y.sum(), (~y).sum()) < 100 or X.shape != (len(rows), FEATURES):
        raise ValueError("Need both moving disks and background proposals")
    args = dict(
        n_estimators=28, min_samples_leaf=4, max_depth=11, n_jobs=1, random_state=412
    )
    detector = ExtraTreesClassifier(**args).fit(X, y, sample_weight=weights)
    positive = None if weights is None else weights[y]
    refinement = ExtraTreesRegressor(**args).fit(X[y], truth, sample_weight=positive)
    return dict(
        schema=SCHEMA,
        detector=[export(m, True) for m in detector.estimators_],
        refinement=[export(m, False) for m in refinement.estimators_],
    )


def component_weights(initial, count, fractions):
    """Split the influence equally between the baseline and the new bursts."""
    parts = np.asarray(fractions, dtype=np.float64)
    if (
        initial < 1
        or count < 1
        or parts.shape != (count,)
        or not np.isfinite(parts).all()
        or np.min(parts) <= 0
        or not np.isfinite(parts.sum())
    ):
        raise ValueError("Invalid burst weights")
    return np.concatenate([np.ones(initial), (parts / parts.sum()) * initial])


def train(binary, batches, out, *, supplement=(), augmentation=(), fractions=None):
    import cv2

    cv2.setNumThreads(1)
    out.mkdir(parents=True)
    rows, receipts, seen = [], [], set()
    with bridge(binary) as measure:
        for folder, sha in batches:
            folder = Path(folder).resolve()
            m = manifest(folder, sha)
            for clip in m["clips"]:
                if clip["sha256"] in seen:
                    raise ValueError("Duplicate training burst")
                seen.add(clip["sha256"])
                pairs = list(rendered(measure, folder, clip, m["exposure_s"]))
                receipts.append(
                    dict(
                        file=clip["file"],
                        sha256=clip["sha256"],
                        samples=len(pairs),
                        disks=sum(y is not None for _, y in pairs),
                    )
                )
                rows.extend(pairs)
            print("RTX clips", len(receipts), "samples", len(rows), flush=True)
        if not receipts or not sum(c["disks"] for c in receipts):
            raise ValueError("Missing RTX supervision")
        rows.extend(patches(measure))
    weights = None
    if fractions is not None:
        if len(augmentation):
            raise ValueError("Balanced training requires an unmodified baseline")
        weights = component_weights(len(rows), len(supplement), fractions)
    rows.extend(supplement)
    rows.extend(augmentation)
    print("training rows", len(rows), flush=True)
    model = fit(rows, weights)
    file = out / "FlightDetector.json"
    file.write_text(json.dumps(model, separators=(",", ":"), allow_nan=False))
    write(
        out / "flight-detector-receipt.json",
        dict(
            schema=SCHEMA,
            detector=digest(file),
            bridge=digest(binary),
            trainer=digest(Path(__file__)),
            manifests=[sha for _, sha in batches],
            clips=receipts,
            sweep_components=len(supplement),
            **({"weighting": "equal-bursts-half-total"} if weights is not None else {}),
            components=len(rows),
            **({"augmentation_components": len(augmentation)} if augmentation else {}),
            matched=sum(y is not None for _, y in rows),
            optical_seeds=[flight_study.DETECTOR.start, flight_study.DETECTOR.stop],
        ),
    )
    print(digest(file), file.stat().st_size, flush=True)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("binary", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument(
        "--render",
        nargs=2,
        action="append",
        required=True,
        metavar=("DIRECTORY", "SHA256"),
    )
    args = ap.parse_args()
    train(args.binary, args.render, args.out)


if __name__ == "__main__":
    main()
