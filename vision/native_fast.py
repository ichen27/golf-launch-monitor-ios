"""Optional experiment for early, high-speed side-view observations.

Reuses an audited RTX checkpoint's exact training subset, plus procedural
training patches. The output is a separate native detector candidate. Run the
unchanged native_detector_eval with --sensor 60 on both candidates using the
same native binaries. This module never opens recordings or scores.
"""

import argparse
import json
from pathlib import Path

import numpy as np

from . import flight_optics as optics
from . import flight_study, omni_eval, sweep_rtx
from . import native_detector as native
from . import native_detector_sweep as sweep
from .flight_study import digest, write

# Seconds. Include short exposures as well as frames with one or more
# diameters of motion. Alternate views in proportion to image-plane travel.
SHUTTERS = (0.0005, 0.0008, 0.001, 0.0012, 0.0014, 0.0017, 0.002, 0.0028)


def trajectory(seed, variant):
    """Project a fast re-launch of a training direction at a nearer or nominal mount."""
    if seed not in flight_study.DETECTOR or variant not in range(len(SHUTTERS)):
        raise ValueError("Only optical training families and declared exposures")
    view = "trail" if (seed + variant) % 4 == 0 else "lead"
    camera, _, velocity = optics.sample(seed, view)
    rng = np.random.default_rng([seed, variant, 583])
    # Move along the same ray to the address, keeping it in the original
    # sensor position. The nearer mounts enlarge the disk and motion blur.
    eye = np.asarray(camera["eye"])
    camera["eye"] = optics.REST + rng.uniform(0.65, 1.04) * (eye - optics.REST)
    direction = velocity / np.linalg.norm(velocity)
    speed = rng.uniform(50, 81)
    normal = [0, 0, 1] - direction[2] * direction
    normal /= np.linalg.norm(normal)
    acceleration = speed**2 * (
        rng.uniform(0.0006, 0.0027) * normal - rng.uniform(0.003, 0.006) * direction
    ) - [0, 0, 9.80665]
    # Equal-weight midpoint samples of a single clear post-departure shutter.
    count = 5 if variant % 2 else 11
    t = rng.uniform(0.003, 0.015)
    dt = SHUTTERS[variant] * (np.arange(count) - count // 2) / count
    seconds = (t + dt)[:, None]
    xyz = optics.REST + speed * seconds * direction + 0.5 * seconds**2 * acceleration
    return view, optics.project(camera, xyz)


def local_pair(seed, variant):
    """Draw the moving image or a no-ball distractor and label only the shutter center."""
    import cv2

    view, samples = trajectory(seed, variant)
    if np.any(samples[:, :2] < 0) or np.any(samples[:, :2] >= [960, 540]):
        return None
    rng = np.random.default_rng([seed, variant, 184])
    # Keep the complete projected disk away from the artificial crop edge.
    lower = 3 - np.min(samples[:, :2] - samples[:, 2:] / 2, axis=0)
    upper = 76 - np.max(samples[:, :2] + samples[:, 2:] / 2, axis=0)
    if np.any(upper < lower):
        return None
    samples[:, :2] += rng.uniform(lower, upper)
    base = optics.background(rng, (80, 80))
    current = base.copy()
    for _ in range(2):
        optics.clutter(current, rng, rng.uniform(1, 79, 2), 1.0)
    target = None
    if rng.random() > 0.20:
        optics.paint(current, samples, rng.uniform(180, 255))
        target = samples[len(samples) // 2]
    blur = rng.uniform(0.36, 1.10)
    light = ("day", "dim", "dark", "day")[(seed + 2 * variant) % 4]
    base, frame = (
        optics.sensor(cv2.GaussianBlur(image, (5, 5), blur), light, rng)
        for image in (base, current)
    )
    return view, base, frame, target


def augmentation(binary):
    import cv2

    cv2.setNumThreads(1)
    rng = np.random.default_rng(611)
    rows = []
    counts = {view: dict(patches=0, empty=0, matched=0) for view in ("lead", "trail")}
    with native.bridge(binary) as measure:
        for seed in flight_study.DETECTOR:
            for variant in range(len(SHUTTERS)):
                pair = local_pair(seed, variant)
                if pair is None:
                    continue
                view, base, frame, target = pair
                (candidates,) = measure(np.stack((base, frame)), [-0.008, 0.004])
                examples = native.examples(candidates, target, rng)
                rows.extend(examples)
                counts[view]["patches"] += 1
                counts[view]["empty"] += target is None
                counts[view]["matched"] += sum(y is not None for _, y in examples)
    if any(not all(stats.values()) for stats in counts.values()):
        raise ValueError("Incomplete fast blur augmentation")
    return rows, counts


def sources(base, package, data, checkpoint):
    """Ignore newly appended groups so the control and candidate share the same clips."""
    base, package, data = base.resolve(), package.resolve(), data.resolve()
    config = json.loads((checkpoint / "sweep.json").read_bytes())
    provenance = json.loads((checkpoint / "flight-detector-receipt.json").read_bytes())
    original = []
    for line in (base / "manifest-digests.txt").read_text().splitlines():
        status, venue, sha = line.split()
        if status != "DONE" or venue not in omni_eval.VENUES:
            raise ValueError("Unexpected base inputs")
        original.append((base / "batch" / venue, sha))
    if (
        len(original) != 4
        or len({p for p, _ in original}) != 4
        or [sha for _, sha in original] != provenance["manifests"]
        or provenance["detector"] != digest(checkpoint / "FlightDetector.json")
        or provenance["optical_seeds"]
        != [flight_study.DETECTOR.start, flight_study.DETECTOR.stop]
    ):
        raise ValueError("Base training inputs changed")
    checked = sweep_rtx.checked(package)
    current = sweep.batches(data)
    receipts = config["receipts"]
    if (
        not receipts
        or checked[1] != config["plan"]
        or any(current.get(k) != v for k, v in receipts.items())
    ):
        raise ValueError("Checkpoint differs from the delivered RTX batches")

    def groups():
        for folder, receipt in sorted(receipts.items()):
            clips = sweep.manifest(data, folder, receipt, checked, package / "Variants")
            yield from sweep.packed(data, folder, receipt, clips)

    training, _ = sweep.sample(groups())
    if (
        len(training) != config["selected"]
        or int((training[:, -1] > 0).sum()) != config["selected_disks"]
        or len(training) != provenance["sweep_components"]
    ):
        raise ValueError("Inconsistent RTX training sample")
    return original, [(r[1:-3], r[-3:] if r[-1] else None) for r in training]


def train(binary, base, package, data, checkpoint, output):
    original, supplement = sources(base, package, data, checkpoint)
    extra, counts = augmentation(binary)
    print("Fast training patches", counts, flush=True)
    native.train(binary, original, output, supplement=supplement, augmentation=extra)
    write(
        output / "fast.json",
        dict(
            trainer=digest(Path(__file__)),
            checkpoint=digest(checkpoint / "sweep.json"),
            control=digest(checkpoint / "FlightDetector.json"),
            candidate=digest(output / "FlightDetector.json"),
            exposure_s=list(SHUTTERS),
            views=counts,
            components=len(extra),
        ),
    )


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    for key in ("binary", "base", "package", "data", "checkpoint", "output"):
        ap.add_argument(key, type=Path)
    args = ap.parse_args()
    train(**vars(args))
