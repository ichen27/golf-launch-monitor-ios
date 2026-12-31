"""Pack labelled components from a checked, unmarked renderer batch.

Portable worker, independent of the app and the measurement or training data.
Run with Python, NumPy and OpenCV. Include omni_eval.py and shared_rig.py
beside this worker. Training can transfer the small feature table and capture
receipts instead of every frame. Retain
separate raw batches for exact sensor replay. All labels are computed after
proposal generation. No track or launch estimate is used as a training label.
"""

import argparse
import hashlib
import io
import json
from pathlib import Path

import numpy as np

if __package__:
    from . import omni_eval
else:
    import omni_eval

WIDTH, HEIGHT = 960, 540
SCHEMA = "dimple-flight-rows-1"
TICKS = np.arange(-2, 25)


def blur(image):
    """Integer separable [1,2,1] blur matching FlightDetector.Background."""
    values = image.ravel().astype(np.int16)
    tmp = np.zeros_like(values)
    tmp[1:-1] = values[:-2] + 2 * values[1:-1] + values[2:]
    tmp = tmp.reshape(image.shape)
    out = np.zeros_like(tmp)
    out[1:-1] = (tmp[:-2] + 2 * tmp[1:-1] + tmp[2:] + 8) >> 4
    return out


def proposals(base, image):
    """Mirror the Swift multi-level masks, component geometry and feature order."""
    import cv2

    delta = image - base
    if np.count_nonzero((delta >= 9) | (delta <= -11)) >= image.size // 2:
        return []
    result = []
    for mask, active in (
        (1, delta >= 9),
        (2, delta >= 28),
        (4, delta >= 60),
        (8, delta <= -11),
        (16, (delta >= 9) & (image >= 201)),
    ):
        active[:, [0, -1]] = False
        if not active.any():
            continue
        _, labels, stats, _ = cv2.connectedComponentsWithStats(
            active.view(np.uint8), connectivity=8
        )
        _, _, width, height, area = stats.T
        small, large = np.minimum(width, height), np.maximum(width, height)
        ids = np.flatnonzero(
            (area >= 7)
            & (area <= 3800)
            & (small >= 3)
            & (large <= 88)
            & (large < 4 * small)
        )
        for idx in ids:
            if idx == 0:
                continue
            x0, y0, w, h, n = map(int, stats[idx])
            v, u = np.nonzero(labels[y0 : y0 + h, x0 : x0 + w] == idx)
            u += x0
            v += y0
            values = image[v, u].astype(np.float64)
            change = abs(delta[v, u]).astype(np.float64)
            weights = values if mask == 16 else change
            total = weights.sum()
            x = (u @ weights) / total
            y = (v @ weights) / total
            xx = ((u * u) @ weights) / total - x * x
            yy = ((v * v) @ weights) / total - y * y
            xy = ((u * v) @ weights) / total - x * y
            trace = xx + yy
            spread = np.hypot(xx - yy, 2 * xy)
            minor = 4 * np.sqrt(max(0, (trace - spread) / 2))
            diameter = np.sqrt(4 * n / np.pi)
            mean = values.mean()
            bright = values.max()
            sigma = np.sqrt(max(0, (values @ values) / n - mean * mean))
            cx, cy = int(x + 0.5), int(y + 0.5)
            middle = float(image[cy, cx])
            r = max(2, int(0.85 * diameter + 0.5))
            edge = [
                float(image[b, a])
                for a, b in ((cx - r, cy), (cx + r, cy), (cx, cy - r), (cx, cy + r))
                if 0 <= a < image.shape[1] and 0 <= b < image.shape[0]
            ]
            contrast = middle - sum(edge) / max(1, len(edge))
            attrs = [
                w,
                h,
                diameter,
                n / (w * h),
                spread / max(1e-5, trace),
                (x - x0) / (w - 1),
                (y - y0) / (h - 1),
                change.max(),
                np.sqrt((change @ change) / n),
                mean,
                sigma,
                bright,
                middle,
                contrast,
                minor,
                minor / diameter,
                np.sqrt(max(0, trace)) / diameter,
                mask,
                xx,
                yy,
                xy,
                bright - mean,
            ]
            result.append((v[0], u[0], mask, [x, y, diameter, *attrs]))
    return [row for _, _, _, row in sorted(result)]


def project(camera, xyz):
    basis = np.asarray(camera["matrix"])
    rays = (xyz - camera["eye"]) @ basis.T
    scale = camera["focal"] / np.maximum(1e-6, rays[:, 2])
    points = [479.5, 269.5] + rays[:, :2] * [1, -1] * scale[:, None]
    return np.column_stack((points, 0.04267 * scale))


def sensor_targets(camera, xyz, readout):
    """Interpolate the known trajectory at each projected centre row.

    The source contains centre-of-sensor positions. Solve the row time fixed
    point in world space before projecting. The last tick uses the final
    free-flight derivative for less than half a tick of extrapolation.
    """
    if not np.isfinite(readout) or abs(readout) > 1 / 240:
        raise ValueError("Invalid row timing")
    targets = project(camera, xyz)
    if readout:
        slope = np.diff(xyz, axis=0)
        backward = np.vstack((slope[:1], slope))
        forward = np.vstack((slope, slope[-1:]))
        for _ in range(5):
            y = np.clip(targets[:, 1], 0, HEIGHT - 1)
            offset = 240 * readout * ((y[:, None] + 0.5) / HEIGHT - 0.5)
            targets = project(
                camera, xyz + offset * np.where(offset >= 0, forward, backward)
            )
    return targets


def training_rows(clip, frames, exposure):
    xyz = np.asarray(clip["centers_m"], float)
    cam = clip["camera"]
    if (
        xyz.shape != (27, 3)
        or not np.isfinite(xyz).all()
        or (cam["width"], cam["height"]) != (WIDTH, HEIGHT)
        or not 0 < exposure <= 1 / 240
        or not np.allclose(xyz[:2], xyz[0], atol=1e-5)
        or (clip.get("stationary", False) and not np.allclose(xyz, xyz[0], atol=1e-5))
    ):
        raise ValueError("Invalid launch coordinates, clock or sensor")
    readout = clip.get("readout_s", 0)
    targets = sensor_targets(cam, xyz, readout)
    rest = targets[0]
    contact = clip["first_contact_tick"]
    if contact is not None and not 0 < contact < 240:
        raise ValueError("Invalid contact time")
    base = blur(frames[0])
    rng = np.random.default_rng(int(clip["sha256"][:8], 16))
    for tick, target, frame in zip(TICKS[1:], targets[1:], frames[1:], strict=True):
        # Skip any exposure touching launch or the screen. Include the clean
        # pre-departure sample and stationary bursts as negative examples.
        if tick == 0 or (
            contact is not None
            and tick + max(120 * (exposure + abs(readout)), 1 if readout else 0)
            >= contact
        ):
            continue
        stationary = clip.get("stationary", False) or tick < 0
        if not stationary and np.linalg.norm(target[:2] - rest[:2]) < 0.45 * rest[2]:
            continue
        moving = not stationary and 0 <= target[0] < WIDTH and 0 <= target[1] < HEIGHT
        positives, negatives = [], []
        for x, y, d, *features in proposals(base, blur(frame)):
            dx, dy = target[:2] - [x, y]
            if (
                moving
                and np.hypot(dx, dy) <= min(3, 0.31 * target[2])
                and 0.38 < target[2] / d < 2.6
            ):
                positives.append([tick, *features, dx, dy, target[2] / d])
            else:
                negatives.append([tick, *features, 0, 0, 0])
        yield from positives
        count = 4 if stationary else 3
        if len(negatives) > count:
            negatives = [
                negatives[i] for i in rng.choice(len(negatives), count, replace=False)
            ]
        yield from negatives


def pack(manifest, output):
    import cv2

    cv2.setNumThreads(1)
    raw = manifest.read_bytes()
    data = json.loads(raw)
    omni_eval.require_receipt(data.get("scene"))
    plans = {
        "dimple-rtx-sweep-v1": omni_eval.SWEEP_PLAN,
        "dimple-rtx-expansion-v1": omni_eval.EXPANSION_PLAN,
    }
    if (
        data.get("schema") not in plans
        or data.get("expansion_sha256") != plans[data["schema"]]
        or data["probe"] is not False
        or data["renderer"] != "PathTracing"
        or data["clock_hz"] != 240
        or not data["clips"]
    ):
        raise ValueError("Expected native training renders")
    rows = []
    offsets = [0]
    for c in data["clips"]:
        path = manifest.parent / c["file"]
        if path.name != c["file"] or path.suffix != ".npz" or path.is_symlink():
            raise ValueError("Expected native capture next to manifest")
        payload = path.read_bytes()
        if hashlib.sha256(payload).hexdigest() != c["sha256"]:
            raise ValueError("Capture digest changed")
        with np.load(io.BytesIO(payload), allow_pickle=False) as archive:
            if archive.files != ["frames"]:
                raise ValueError("Unexpected capture content")
            frames = archive["frames"]
        if (
            frames.shape != (27, HEIGHT, WIDTH)
            or frames.dtype != np.uint8
            or any(np.array_equal(a, b) for a, b in zip(frames, frames[1:]))
        ):
            raise ValueError("Invalid native capture")
        exposure = c.get("exposure_s", data.get("exposure_s"))
        rows.extend(training_rows(c, frames, exposure))
        offsets.append(len(rows))
    values = np.asarray(rows, dtype=np.float32).reshape((-1, 26))
    if not np.isfinite(values).all():
        raise ValueError("Unexpected observation features")
    with output.open("xb") as stream:
        np.savez_compressed(
            stream,
            schema=SCHEMA,
            manifest=hashlib.sha256(raw).hexdigest(),
            offsets=np.asarray(offsets, np.int32),
            rows=values,
        )
    print(
        len(data["clips"]),
        "clips",
        len(rows),
        "samples",
        output.stat().st_size,
        "bytes",
        flush=True,
    )


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("manifest", type=Path)
    ap.add_argument("output", type=Path)
    args = ap.parse_args()
    pack(args.manifest, args.output)
