"""Train a selective optical ranker on new marker renders of the spin pilot."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
from pathlib import Path

import numpy as np
from scipy.ndimage import gaussian_filter
from scipy.spatial.transform import Rotation
from sklearn.linear_model import LogisticRegression

from flight import RADIUS
from vision.dual_data import crop_at, identifiers, setup
from vision.impact import direction
from vision.portrait_optical import VERSION, candidates, predict


def layout(rng):
    # Perturb the aperiodic cap layout from vision.markers. Each burst
    # starts from its own random sphere orientation and ink-dot pattern.
    index = np.arange(rng.integers(21, 35))
    z = 1 - 2 * (index + 0.5) / len(index)
    r, phi = np.sqrt(1 - z * z), 2.39996323 * index
    vectors = np.column_stack((r * np.cos(phi), r * np.sin(phi), z))
    vectors += rng.normal(0, 0.11, vectors.shape)
    vectors /= np.linalg.norm(vectors, axis=1, keepdims=True)
    diameter = rng.uniform(6, 9, len(index))
    return Rotation.random(random_state=rng).apply(vectors), np.sqrt(
        1 - (diameter / (2000 * RADIUS)) ** 2
    )


def route(event):
    path = np.array(event["path"], float)
    config = event["config"]["settings"]
    path[:, 3] += path[:, 1:3] @ [config["grade"], config["crossGrade"]] / 100
    path[:, 3] += RADIUS + (0.035 if event["club"] == "Driver" else 0)
    return path


def render(event, kind="marked", *, overlay=None):
    """Render only the moving disk and its immediate background, on CPU."""
    if kind not in ("marked", "plain", "static", "scrambled"):
        raise ValueError("Unknown texture condition")
    seed = hashlib.sha256(f"{VERSION}/{event['family']}/{kind}".encode()).digest()
    rng = np.random.default_rng(int.from_bytes(seed[:8], "little"))
    scan = rng.uniform(0, 0.00415)
    cam = setup("portrait", rng, scan)
    path = route(event)
    offset = crop_at(cam, cam.project(path[0, 1:4])[:2])
    launch = event["launch"]
    pitch, yaw = launch["loft"], launch["direction"]
    fwd = direction(yaw, pitch)
    right = direction(yaw + 90, 0)
    tilt = np.deg2rad(launch["axis"])
    axis = -np.cos(tilt) * right + np.sin(tilt) * np.cross(fwd, right)
    omega = launch["spin"] * np.pi / 30
    dots, cutoff = layout(rng)
    # One motion sample at each of five instants. Pixel centers are
    # back-projected to the near sphere intersection at each scan time.
    frames = np.zeros((16, 192, 464), dtype=np.uint8)
    exposure = rng.uniform(0.00028, 0.0026 if rng.random() < 0.5 else 0.0012)
    ticks = np.arange(6, 16)
    times = (ticks - 6 + rng.uniform(-1, 1)) / 240

    def position(t):
        return np.stack([np.interp(t, path[:, 0], p) for p in path[:, 1:4].T], -1)

    if overlay is not None:
        # Recreate the untouched dual_data camera clock and add an ink
        # attenuation mask to existing pixels for a separate detector check.
        frames, meta = overlay
        source = np.random.default_rng(int(identifiers(event, False)[:15], 16))
        scan = source.uniform(0, 0.00415)
        cam = setup("portrait", source, scan)
        indoor = bool(source.integers(2))
        exposure = source.uniform(0.00028, 0.0026 if indoor else 0.0012)
        times = (ticks - 6 + source.uniform(-1, 1)) / 240
        offset = np.asarray(meta["offset"])
        if (
            kind != "marked"
            or meta["station"] != "trailArm"
            or not np.allclose(
                [scan, exposure, *cam.eye],
                [meta["scan"], meta["exposure"], *meta["eye"]],
            )
        ):
            raise ValueError("Optical overlay requires matching portrait inputs")
    mid = times.copy()
    for _ in range(5):
        xy = cam.project(position(mid))
        mid = times + scan * (0.5 - (xy[:, 0] + 0.5) / cam.width)
    xy[:, :2] -= offset
    use = (
        (mid > 0.0015)
        & (xy[:, 0] >= 12)
        & (xy[:, 0] < 452)
        & (xy[:, 1] >= 12)
        & (xy[:, 1] < 180)
    )
    xy, ticks, times = xy[use], ticks[use], times[use]
    n = len(xy)
    estimated = np.array([launch["speed"], pitch, yaw]) + rng.normal(0, [2, 1, 0.8])
    if n == 0 or (n < 5 and overlay is None):
        return frames, [], estimated, scan
    corner = np.floor(xy[:, :2]).astype(int) - 10
    px = corner[:, 0, None, None] + np.arange(21)[None, None, :] + offset[0]
    py = corner[:, 1, None, None] + np.arange(21)[None, :, None] + offset[1]
    rays = (
        np.stack(
            np.broadcast_arrays(
                (px + 0.5 - cam.width / 2) / cam.focal,
                (cam.height / 2 - py - 0.5) / cam.focal,
                1.0,
            ),
            -1,
        )
        @ cam.matrix
    )
    rays /= np.linalg.norm(rays, axis=-1, keepdims=True)
    shutter = times[:, None, None] + scan * (0.5 - (px + 0.5) / cam.width)
    shutter = shutter + np.linspace(-0.4, 0.4, 5)[None, :, None] * exposure
    center = position(shutter)[:, :, None, :, :] - cam.eye
    rays = rays[:, None]
    along = np.sum(center * rays, axis=-1)
    closest = rays * along[..., None] - center
    residual = RADIUS**2 - np.sum(closest**2, axis=-1)
    visible = residual > 0
    surface = (closest - rays * np.sqrt(np.maximum(0, residual))[..., None])[
        visible
    ] / RADIUS
    light = np.array([-0.4, 0.1, 0.9]) + rng.normal(0, 0.16, 3)
    light /= np.linalg.norm(light)
    brightness = rng.uniform(162, 245) * (0.84 + 0.20 * (surface @ light))
    if kind != "plain":
        t = np.broadcast_to(shutter[:, :, None, :], visible.shape)[visible]
        angle = -omega * t if kind == "marked" else np.zeros_like(t)
        if kind == "scrambled":
            angle = np.broadcast_to(
                rng.uniform(0, 2 * np.pi, (n, 1, 1, 1)), visible.shape
            )[visible]
        rotated = Rotation.from_rotvec(angle[:, None] * axis).apply(surface)
        ink = np.any(rotated @ dots.T > cutoff, axis=-1)
        brightness[ink] *= rng.uniform(0.06, 0.25)
    if overlay is not None:
        mask = np.zeros(visible.shape)
        mask[visible] = 0.86 * ink
        mask = gaussian_filter(mask.mean(axis=1), (0, 0.5, 0.5))
        for i, (x, y), patch in zip(ticks, corner, mask, strict=True):
            region = frames[i, y : y + 21, x : x + 21]
            region[:] = np.rint(region * (1 - patch))
        return frames, [], None, scan
    image = np.full(visible.shape, rng.uniform(12, 185))
    image[visible] = brightness
    image = gaussian_filter(
        image.mean(axis=1), (0, rng.uniform(0.38, 0.72), rng.uniform(0.38, 0.72))
    )
    image += rng.normal(0, rng.uniform(1, 6), image.shape)
    for i, (x, y), patch in zip(ticks, corner, image, strict=True):
        frames[i, y : y + 21, x : x + 21] = patch.clip(0, 255).astype(np.uint8)
    # Synthesize detector and launch errors. These are neither true centers
    # at inference nor a claim about performance of the app's detector.
    xy += rng.normal(0, [0.22, 0.28, 0.38], xy.shape)
    track = np.column_stack((ticks, xy, rng.uniform(0.2, 1, n)))
    return frames, track, estimated, scan


def split(path, name, seen):
    with (path / f"{name}.jsonl").open() as source:
        for line in source:
            row = json.loads(line)
            if row["split"] != name or row["family"] in seen:
                raise ValueError("Wrong split or repeated swing")
            seen.add(row["family"])
            yield row


def goal(event):
    return np.array([event["launch"]["spin"], event["launch"]["axis"]])


def fit(pilot, seen):
    from vision.scene_policy import deprecated

    deprecated("portrait_optical_train.fit")


def _fit_archived(pilot, seen):
    rows, targets = [], []
    count = 0
    for i, event in enumerate(split(pilot, "train", seen)):
        kind = ["plain", "static", "scrambled"][i % 3] if i % 5 == 0 else "marked"
        result = candidates(*render(event, kind))
        count += 1
        if result is not None:
            coords, features = result
            rows.extend(features)
            targets.extend(
                (kind == "marked")
                & np.all(abs(coords - goal(event)) <= [300, 5], axis=1)
            )
        if count % 500 == 0:
            print("Train", count, len(rows), sum(targets), flush=True)
    rows = np.asarray(rows)
    mean, scale = rows.mean(axis=0), rows.std(axis=0).clip(1e-6)
    reg = LogisticRegression(C=0.2, max_iter=500).fit((rows - mean) / scale, targets)
    w = reg.coef_[0] / scale
    return dict(
        version=VERSION,
        weights=w.tolist(),
        bias=float(reg.intercept_[0] - mean @ w),
        threshold=0.0,
        trainingBursts=count,
        hypotheses=len(rows),
        positives=int(sum(targets)),
    )


def evaluate(events, model, kind):
    rows = []
    for event in events:
        prediction = predict(candidates(*render(event, kind)), model)
        rows.append(
            None
            if prediction is None
            else [prediction[2], *abs(goal(event) - prediction[:2])]
        )
    return rows


def metrics(rows, threshold, marked):
    errors = [r[1:] for r in rows if r and r[0] >= threshold]
    stats = dict(attempts=len(rows), reads=len(errors))
    if marked:
        stats.update(
            within=sum(int(r <= 300 and a <= 5) for r, a in errors),
            mae=np.mean(errors, axis=0).tolist() if errors else None,
        )
    return stats


def detector_check(events, model, portrait, split_name):
    """Run marked and unmodified controls through the frozen pixel tracker."""
    from vision.dual_ball import BallReader
    from vision.dual_features import candidate_path, launch, read_window

    reader = BallReader(portrait / "models" / "ball")
    rows = {"markedOverlay": [], "original": [], "whiff": []}
    tracked = {key: 0 for key in rows}
    for i, event in enumerate(events):
        pairs = []
        for miss in [False, True] if i % 10 == 0 else [False]:
            key = identifiers(event, miss)
            path = portrait / "inputs" / split_name / (key + ".json")
            meta, frames = read_window(path)
            if miss:
                pairs.append(("whiff", meta, frames))
            else:
                marked = render(event, overlay=(frames.copy(), meta))[0]
                pairs.extend(
                    [("markedOverlay", meta, marked), ("original", meta, frames)]
                )
        outputs = reader.batch([frames for _, _, frames in pairs])
        for (kind, meta, frames), hits in zip(pairs, outputs, strict=True):
            d = meta["focal"] * 2 * RADIUS / np.linalg.norm(meta["eye"])
            track = candidate_path(hits, np.asarray(meta["address"]), d)
            estimate = None
            if track is not None:
                tracked[kind] += 1
                initial = launch(meta, track)[:3]
                estimate = predict(
                    candidates(frames, track, initial, meta["scan"]), model
                )
            rows[kind].append(
                None
                if estimate is None
                else [estimate[2], *abs(goal(event) - estimate[:2])]
            )
    return {
        k: dict(
            **metrics(v, model["threshold"], k == "markedOverlay"), tracked=tracked[k]
        )
        for k, v in rows.items()
    }


def dump(path, data):
    with path.open("x") as f:
        json.dump(data, f, allow_nan=False, indent=2)
        f.write("\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pilot", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument(
        "--portrait",
        type=Path,
        help="Original dual_data portrait folder for detector checks",
    )
    args = parser.parse_args()
    seen = set()
    args.out.mkdir(parents=True, exist_ok=False)
    model = fit(args.pilot, seen)
    dev = list(split(args.pilot, "dev", seen))
    rows = {
        kind: evaluate(dev, model, kind)
        for kind in ("marked", "plain", "static", "scrambled")
    }
    dump(args.out / "dev.json", rows)
    # Keep the first 0.1 step at or above 0.5 with no development control
    # reads. Keep the model and threshold frozen before opening test events.
    model["threshold"] = next(
        t
        for t in [0.5, 0.6, 0.7, 0.8, 0.9, 1.0]
        if all(
            metrics(v, t, False)["reads"] == 0 for k, v in rows.items() if k != "marked"
        )
    )
    dump(args.out / "Optical.json", model)
    report = {
        "dev": {
            k: metrics(v, model["threshold"], k == "marked") for k, v in rows.items()
        }
    }
    print("Development", model["threshold"], report["dev"], flush=True)
    test = list(split(args.pilot, "test", seen))
    rows = {
        kind: evaluate(test, model, kind)
        for kind in ("marked", "plain", "static", "scrambled")
    }
    dump(args.out / "test.json", rows)
    report["test"] = {
        k: metrics(v, model["threshold"], k == "marked") for k, v in rows.items()
    }
    print("Test", report["test"], flush=True)
    if args.portrait:
        report["detectorTest"] = detector_check(test, model, args.portrait, "test")
        print("With detector", report["detectorTest"], flush=True)
    dump(args.out / "report.json", report)


if __name__ == "__main__":
    main()
