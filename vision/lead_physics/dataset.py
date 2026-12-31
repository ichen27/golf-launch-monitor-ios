"""Isolated Lead capture format. Review only, never a detector or spin receipt."""

import hashlib
import json
import re
from collections import Counter
from pathlib import Path

import numpy as np

from .camera import (
    FOCAL,
    FPS,
    HEIGHT,
    HORIZONTAL_FOV,
    TICKS,
    WIDTH,
    in_frame,
    project,
    target,
    validate_times,
)

SCHEMA = "dimple-lead-physics-review-v1"
SPLITS = ("train", "dev", "test")
SHAPE = (len(TICKS), HEIGHT, WIDTH)


def _identifier(name):
    if not isinstance(name, str) or not re.fullmatch(
        r"[a-zA-Z0-9][a-zA-Z0-9._-]*", name
    ):
        raise ValueError("Expected a single safe clip or source motion ID")
    return name


def _split(motion_id, split):
    _identifier(motion_id)
    bag = re.fullmatch(r"s[0-9]+_([0-3])", motion_id)
    if split not in SPLITS or (
        bag and split != ("train", "train", "dev", "test")[int(bag[1])]
    ):
        raise ValueError("Unexpected source motion split")


def _digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def _luma(array):
    if array.dtype != np.uint8 or array.shape != SHAPE:
        raise ValueError("Expected 37 full-range uint8 960 × 540 luma frames")
    return array


def _clock_metadata(cam):
    expected = {
        "view": "lead",
        "landscape": True,
        "lens": "ultraWide",
        "sensor_size": [1920, 1080],
        "clock_hz": FPS,
        "width": WIDTH,
        "height": HEIGHT,
        "cx": 479.5,
        "cy": 269.5,
        "focal": FOCAL,
        "horizontal_fov_deg": HORIZONTAL_FOV,
        "world_axes": ["forward_m", "right_m", "up_m"],
    }
    if any(cam.get(k) != v for k, v in expected.items()):
        raise ValueError("Wrong Lead camera calibration or capture mode")
    eye = np.asarray(cam["eye"], float)
    axes = np.asarray(cam["matrix"], float)
    if (
        eye.shape != (3,)
        or not np.isfinite(eye).all()
        or not (eye > 0).all()
        or axes.shape != (3, 3)
        or not np.allclose(axes @ axes.T, np.eye(3), atol=1e-6)
        or np.linalg.det(axes) < 0
        or axes[2, 2] >= 0
        or axes[0, 0] <= 0
    ):
        raise ValueError("Invalid Lead mount")


def _check(cam, frames):
    """Cross-check projection, row timing, phase and masks against 3D poses."""
    _clock_metadata(cam)
    if tuple(f["tick"] for f in frames) != TICKS:
        raise ValueError("Expected consecutive Lead ticks")
    first = frames[0]
    times = np.array([f["time_s"] for f in frames], float)
    validate_times(
        times, first["readout_s"], first["exposure_s"], first["first_contact_s"]
    )
    for field in ("readout_s", "exposure_s", "hit", "first_contact_s"):
        if any(f[field] != first[field] for f in frames):
            raise ValueError("Inconsistent shot or clock")
    for name, n in (("ball", 3), ("club", 2)):
        coordinates = project(cam, [f[name + "_m"] for f in frames])[:, :n]
        pixels = np.asarray([f[name + "_px"] for f in frames], float)
        row = np.clip((coordinates[:, 1] + 0.5) / HEIGHT, 0, 1)
        mids = [f[name + "_row_s"] for f in frames]
        if (
            pixels.shape != (len(TICKS), n)
            or not np.allclose(pixels, coordinates, atol=1e-5, rtol=0)
            or not np.allclose(
                mids, times + first["readout_s"] * (row - 0.5), atol=1e-9, rtol=0
            )
        ):
            raise ValueError("Inconsistent projection or row clock")
        for f in frames:
            inside = in_frame(f[name + "_px"])
            visible = f[name + "_visible"]
            if (
                f[name + "_in_frame"] is not inside
                or (visible is not None and type(visible) is not bool)
                or (not inside and visible is not False)
                or f[name + "_target"] is not target(f, name)
            ):
                raise ValueError("Inconsistent target or visibility")


def write_clip(
    root,
    clip_id,
    motion_id,
    split,
    luma,
    frames,
    cam,
    *,
    renderer="unspecified",
    diagnostic=False,
):
    """One source motion keeps its split across camera, weather and venue variants."""
    directory = Path(root) / _identifier(clip_id)
    _split(motion_id, split)
    image = _luma(np.asarray(luma))
    _check(cam, frames)
    targets = json.dumps(dict(camera=cam, frames=frames), allow_nan=False)
    directory.mkdir(parents=True, exist_ok=False)
    pixels_path = directory / "pixels.npz"
    np.savez_compressed(pixels_path, frames=image)
    label_path = directory / "targets.json"
    label_path.write_text(targets)
    manifest = dict(
        schema=SCHEMA,
        review_only=True,
        clip_id=clip_id,
        motion_id=motion_id,
        split=split,
        renderer=renderer,
        diagnostic=bool(diagnostic or "-Home-" in clip_id),
        clock_hz=FPS,
        impact_s=0.0 if frames[0]["hit"] else None,
        impact_tick=-frames[-TICKS[0]]["time_s"] * FPS if frames[0]["hit"] else None,
        pixels_sha256=_digest(pixels_path),
        targets_sha256=_digest(label_path),
    )
    path = directory / "manifest.json"
    path.write_text(json.dumps(manifest, allow_nan=False))
    return path


def _manifest(root, clip_id):
    directory = Path(root) / _identifier(clip_id)
    if directory.is_symlink() or any(p.is_symlink() for p in directory.iterdir()):
        raise ValueError("Unexpected link inside a Lead capture")
    record = json.loads((directory / "manifest.json").read_text())
    if (
        record.get("schema") != SCHEMA
        or record.get("review_only") is not True
        or record.get("split") not in SPLITS
        or record.get("clip_id") != clip_id
        or record.get("clock_hz") != FPS
        or type(record.get("diagnostic")) is not bool
        or ("-Home-" in clip_id and not record["diagnostic"])
    ):
        raise ValueError("Expected a Lead physics review capture")
    _split(record["motion_id"], record["split"])
    return directory, record


def pixels(root, clip_id):
    """The observation path reads no target file and returns no metadata."""
    directory, record = _manifest(root, clip_id)
    path = directory / "pixels.npz"
    if _digest(path) != record["pixels_sha256"]:
        raise ValueError("Stale or substituted Lead pixels")
    with np.load(path, allow_pickle=False) as data:
        if data.files != ["frames"]:
            raise ValueError("The inference archive must contain pixels alone")
        return _luma(data["frames"])


def _frames(directory, record):
    path = directory / "targets.json"
    if _digest(path) != record["targets_sha256"]:
        raise ValueError("Stale or substituted Lead targets")
    data = json.loads(path.read_text())
    frames = data["frames"]
    _check(data["camera"], frames)
    hit = frames[0]["hit"]
    if record["impact_s"] != (0.0 if hit else None) or record["impact_tick"] != (
        -frames[-TICKS[0]]["time_s"] * FPS if hit else None
    ):
        raise ValueError("Inconsistent contact tick")
    return frames


def review_targets(root, clip_id):
    """The four arrays use the native temporal target order. Exclude test labels."""
    directory, record = _manifest(root, clip_id)
    if record["diagnostic"]:
        raise ValueError("The obstruction diagnostic is outside the target adapter")
    if record["split"] == "test":
        raise ValueError("Held-out labels are unavailable to the review adapter")
    frames = _frames(directory, record)
    return tuple(
        np.asarray([f[key] for f in frames])
        for key in ("ball_px", "club_px", "ball_target", "club_target")
    )


def audit(root):
    """Fail closed on incomplete captures, edits and cross-split reuse."""
    counts = Counter()
    sources = {}
    hashes = set()
    diagnostic = None
    coverage = {name: Counter() for name in SPLITS}
    for directory in sorted(Path(root).iterdir()):
        if not directory.is_dir() or not (directory / "manifest.json").is_file():
            raise ValueError("Expected a dedicated corpus of complete Lead clips")
        clip_id = directory.name
        _, record = _manifest(root, clip_id)
        if diagnostic is not None and record["diagnostic"] != diagnostic:
            raise ValueError("Keep obstruction diagnostics in a separate folder")
        diagnostic = record["diagnostic"]
        split = record["split"]
        motion = record["motion_id"]
        if sources.setdefault(motion, split) != split:
            raise ValueError("The same source motion crossed splits")
        image = pixels(root, clip_id)
        fingerprint = hashlib.sha256(np.ascontiguousarray(image)).hexdigest()
        if fingerprint in hashes:
            raise ValueError("Repeated pixel sequence")
        hashes.add(fingerprint)
        frames = _frames(directory, record)
        counts[split] += 1
        stats = coverage[split]
        stats["strikes"] += int(frames[0]["hit"])
        for name in ("ball", "club"):
            stats[name + "_targets"] += sum(f[name + "_target"] for f in frames)
            stats[name + "_unknown"] += sum(
                f[name + "_visible"] is None for f in frames
            )
    if not sources:
        raise ValueError("Empty Lead corpus")
    return dict(
        schema=SCHEMA,
        review_only=True,
        diagnostic=diagnostic,
        clips=sum(counts.values()),
        motions=len(sources),
        splits={s: counts[s] for s in SPLITS},
        coverage={s: dict(coverage[s]) for s in SPLITS},
    )


def review_score(root, clip_id, *, ball_px, club_px):
    """Diagnostic landmark and motion errors. NaN coordinate pairs are misses."""
    directory, record = _manifest(root, clip_id)
    if record["split"] == "test":
        raise ValueError("Test clips require a separately frozen evaluation")
    frames = _frames(directory, record)
    report = {}
    for name, track in (("ball", ball_px), ("club", club_px)):
        observed = np.asarray(track, dtype=float)
        if (
            observed.shape != (len(TICKS), 2)
            or np.isinf(observed).any()
            or np.any(np.isnan(observed[:, 0]) != np.isnan(observed[:, 1]))
        ):
            raise ValueError("Expected one pixel pair or missing pair per frame")
        truth = np.asarray([f[name + "_px"][:2] for f in frames])
        usable = np.asarray([f[name + "_target"] for f in frames])
        read = usable & np.isfinite(observed).all(axis=1)
        error = observed - truth
        position = np.linalg.norm(error[read], axis=1)
        # An empty or missed image splits a track. Never bridge gaps for velocity.
        pair = read[:-1] & read[1:]
        dt = np.diff([f[name + "_row_s"] for f in frames])[pair]
        velocity = np.linalg.norm(np.diff(error, axis=0)[pair], axis=1) / dt
        report[name] = dict(
            targets=int(usable.sum()),
            reads=int(read.sum()),
            misses=int((usable & ~read).sum()),
            mean_error_px=float(position.mean()) if position.size else None,
            p90_error_px=float(np.percentile(position, 90)) if position.size else None,
            pairs=int(pair.sum()),
            mean_velocity_error_px_s=float(velocity.mean()) if velocity.size else None,
        )
    return report
