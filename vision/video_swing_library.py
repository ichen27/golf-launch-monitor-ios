"""Fit separate, anonymous humanoid clips to indexed monocular golf recordings."""

import argparse
import csv
from pathlib import Path

import numpy as np
from scipy.interpolate import interp1d
from scipy.ndimage import gaussian_filter1d, median_filter

from vision.video_swing_pose import digest, frames, records
from vision.video_swing_rig import _foot_pitch, _trunk_frames, export_clip


def unit(x):
    return x / np.maximum(np.linalg.norm(x, axis=-1, keepdims=True), 1e-8)


def fit(observed, keys, length):
    """Orient toward +Z and solve a common stance and paired wrist target."""
    a = np.asarray(observed, dtype=float)
    keys = np.asarray(keys)
    if (
        a.shape != (len(keys), 33, 7)
        or len(keys) < 3
        or keys[0] != 0
        or keys[-1] != length - 1
        or np.any(np.diff(keys) <= 0)
    ):
        raise ValueError("Expected ordered observations covering the clip")
    valid = np.isfinite(a).all((1, 2))
    if valid.sum() < 3:
        raise ValueError("Insufficient observed body poses")
    # Preserve source time including missed detections. Mark any unsupported
    # intervals so a held endpoint cannot masquerade as an observation.
    x = keys[valid]
    p = a[valid, :, :3]
    p -= p[:, 23:25].mean(1, keepdims=True)
    torso = np.linalg.norm(p[:, 11:13].mean(1), axis=1)
    if np.median(torso) < 0.1:
        raise ValueError("Degenerate torso")
    p *= np.clip(0.505 / np.median(torso), 0.82, 1.23)
    # Suppress individual bad estimates before interpolating to native frames.
    med = median_filter(p, size=(3, 1, 1), mode="nearest")
    p = np.where(np.linalg.norm(p - med, axis=-1, keepdims=True) > 0.14, med, p)
    sigma = max(0.85, float(np.median(np.diff(keys))) * 0.77)
    interp = interp1d(x, p, axis=0, bounds_error=False, fill_value=(p[0], p[-1]))
    p = gaussian_filter1d(interp(np.arange(length)), sigma, axis=0, mode="nearest")
    early = slice(0, max(3, round(length * 0.09)))
    # A common facing convention across camera angles. This is a stance
    # estimate rather than camera calibration. Never mirror a lefty.
    line = np.median(p[early, 27] - p[early, 28], axis=0)
    line[1] = 0
    hips = np.median(p[early, 23] - p[early, 24], axis=0)
    hips[1] = 0
    if np.linalg.norm(line) < 0.12 or line @ hips <= 0:
        line = hips
    if np.linalg.norm(line) < 1e-5:
        raise ValueError("No horizontal stance")
    left = unit(line)
    up = np.array([0.0, 1.0, 0.0])
    p = p @ np.stack([left, up, np.cross(left, up)]).T
    feet = p[:, 27:29].copy()
    # Suppress drift from the follow camera. Estimate translation from the
    # ankles, pivot the heels, and reduce height to remain in leg reach.
    center = feet.mean(1)
    delta = gaussian_filter1d(
        np.median(center[early], axis=0) - center, 2 * sigma, axis=0
    )
    root = np.clip(delta, [-0.19, -0.09, -0.14], [0.19, 0.07, 0.14])
    root[:, 1] += 0.88
    half = np.clip(np.linalg.norm(line) * 0.5, 0.13, 0.29)
    anchors = np.zeros_like(feet)
    anchors[:, :, 0] = [half, -half]
    # Assume flat ground. Neutralize pitch bias at setup. A toe-down
    # rotation pivots the reference sole about its front edge, so pitch
    # and ankle height must be solved together. Keep one foot planted.
    toe = p[:, 31:33] - p[:, 29:31]
    span = np.linalg.norm(toe[:, :, [0, 2]], axis=2)
    pitch = np.arctan2(-toe[:, :, 1], span)
    pitch -= np.median(pitch[early], axis=0)
    pitch = np.clip(pitch - 0.09, 0, 1.12)
    pitch -= pitch.min(axis=1, keepdims=True)
    pitch = gaussian_filter1d(pitch, 1.45 * sigma, axis=0, mode="nearest")
    p[:, 31:33, 1] = p[:, 29:31, 1] - np.maximum(span, 1e-6) * np.tan(pitch)
    pitch = _foot_pitch(p[:, 31:33] - p[:, 29:31])
    anchors[:, :, 1] = 0.070 * np.cos(pitch) + 0.198 * np.sin(pitch)
    target = feet + root[:, None, :]
    anchors[:, :, [0, 2]] += (
        np.clip(target[:, :, [0, 2]] - anchors[:, :, [0, 2]], -0.09, 0.09) * 0.3
    )
    _, _, pelvis, chest = _trunk_frames(p)
    hips = np.array([0.098, -0.098])[None, :, None] * pelvis[:, None, :, 0]
    horizontal = hips + root[:, None, :] - anchors
    reach = np.sqrt(np.maximum(0.2, 0.86**2 - (horizontal[:, :, [0, 2]] ** 2).sum(2)))
    root[:, 1] = np.minimum(
        root[:, 1], (anchors[:, :, 1] + reach - hips[:, :, 1]).min(1)
    )
    p += root[:, None, :]
    for i in (0, 1):
        p[:, [27 + i, 29 + i, 31 + i]] += (anchors[:, i] - p[:, 27 + i])[:, None, :]
    # Monocular wrist depths often disagree when hands overlap. Retain
    # the observed hand path and infer a constant anatomical wrist span.
    old = p[:, 15:17].copy()
    sep = old[:, 0] - old[:, 1]
    axis = gaussian_filter1d(sep, 1.4 * sigma, axis=0)
    axis = unit(
        np.where(np.linalg.norm(axis, axis=1)[:, None] > 0.01, axis, [0.1, 0.1, 0])
    )
    pair = (
        old.mean(1)[:, None, :]
        + np.array([0.0525, -0.0525])[None, :, None] * axis[:, None, :]
    )
    # The front of the torso can be hidden from a single camera.
    # Keep a paired grip in front of the reference shirt when the wrists
    # pass close to its centreline. Fade outside the chest and lower trunk.
    local = (pair - root[:, None, :]) @ chest
    x, y, z = local.transpose(2, 0, 1)
    side = np.clip((0.28 - abs(x)) / 0.113, 0, 1)
    vertical = np.clip((y + 0.16) / 0.115, 0, 1) * np.clip((0.705 - y) / 0.106, 0, 1)
    weight = side * vertical
    weight = weight**2 * (3 - 2 * weight)
    push = (np.clip(0.175 - z, 0, 0.40) * weight).max(axis=1)
    envelope = gaussian_filter1d(push, 0.82 * sigma, mode="nearest")
    push = np.maximum(envelope, push - 0.018)
    push = gaussian_filter1d(push, 0.4, mode="nearest")
    pair += push[:, None, None] * chest[:, None, :, 2]
    for i in (0, 1):
        p[:, [15 + i, 17 + i, 19 + i, 21 + i]] += (pair[:, i] - old[:, i])[:, None, :]
    gaps = np.diff(np.r_[-1, np.flatnonzero(valid), len(keys)]) - 1
    return p, dict(
        max_clearance_shift_m=round(float(push.max()), 4),
        sample_count=len(keys),
        observed=int(valid.sum()),
        coverage=round(float(valid.mean()), 4),
        longest_missed_run=int(gaps.max()),
        hand_visibility=round(float(a[valid, 15:17, 5].mean()), 4),
        foot_visibility=round(float(a[valid, 27:29, 5].mean()), 4),
        wrist_span_raw_m=round(float(np.median(np.linalg.norm(sep, axis=1))), 4),
        hand_rise_m=round(float(np.ptp((pair.mean(1) - root)[:, 1])), 4),
    )


def clip(row, observations, destination):
    mapped = row.get("frame_map")
    key = row["id"]
    with np.load(observations / (key + ".npz"), allow_pickle=False) as d:
        if not np.array_equal(d["crop"], row["crop"]):
            raise ValueError(f"Wrong crop for {key}")
        ids = d["frame"]
        if not np.array_equal(ids, frames(row)) or d["fps"] != row["fps"]:
            raise ValueError(f"Wrong source clock for {key}")
        if "estimator" in d and d["estimator"] != row["estimator"]:
            raise ValueError(f"Wrong estimator for {key}")
        if "source_sha" in d and d["source_sha"] != digest(row["path"]):
            raise ValueError(f"Changed source for {key}")
        raw = d["obs"]
    if mapped:
        if not np.array_equal(mapped, ids):
            raise ValueError("Expected ordered frame map")
        keys = np.arange(len(ids))
        length = len(ids)
        fps = 12.0
    else:
        keys = ids - row["start"]
        length = row["end"] - row["start"] + 1
        fps = row["fps"]
    points, stats = fit(raw, keys, length)
    meta = export_clip(points, fps, destination / "motions" / key)
    flags = []
    if mapped:
        flags.append("reconstructed_sequence")
    if row["top"] < 0 or row["impact"] < 0:
        flags.append("partial_or_rehearsal")
    if stats["coverage"] < 0.95 or stats["longest_missed_run"] > 2:
        flags.append("tracking_gaps")
    if stats["hand_visibility"] < 0.5 or stats["foot_visibility"] < 0.5:
        flags.append("occluded")
    if stats["max_clearance_shift_m"] > 0.25:
        flags.append("large_depth_correction")
    if stats["hand_rise_m"] < 0.38:
        flags.append("low_excursion")
    if meta["wrist_rmse_m"] > 0.08:
        flags.append("arm_fit")
    if meta["max_joint_step_deg"] > 100:
        flags.append("rotation_jump")

    def event(i):
        if i < 0:
            return ""
        return mapped.index(i) if mapped else i - row["start"]

    return dict(
        id=key,
        golfer=row["golfer"],
        club=row["club"],
        view=row["view"].strip().capitalize(),
        handedness=row["handedness"],
        manual_review=row["review"],
        speed=row["speed"],
        timing="ordered_poses" if mapped else "encoded_playback",
        top_key=event(row["top"]),
        impact_key=event(row["impact"]),
        flags="|".join(flags) or "none",
        clearance="private_review",
        source_family=row["source"],
        replay_group=row["replay_group"],
        estimator=row["estimator"],
        source_file=Path(row["path"]).name,
        source_start=row["start"],
        source_end=row["end"],
        notes=row["notes"],
        **stats,
        **meta,
    )


def roster(results):
    """Pick a first review clip per golfer. Keep linked sources together."""
    groups = {}
    sources = {}
    for row in results:
        name = row["golfer"]
        groups.setdefault(name, []).append(row)
        source = row["source_family"]
        if source:
            sources.setdefault(source, set()).add(name)
    # Two golfers can occur together in several different comparison films.
    # Use the connected components, including each person's solo clips.
    component = {name: {name} for name in groups}
    for members in sources.values():
        combined = set().union(*(component[name] for name in members))
        for name in combined:
            component[name] = combined

    def rank(row):
        return (
            row["flags"] != "none" or bool(row["manual_review"]),
            row["flags"] != "none",
            row["impact_key"] == "" or row["top_key"] == "",
            "rotation_jump" in row["flags"],
            row["timing"] != "encoded_playback",
            row["speed"] != "Real-time",
            not row["id"].startswith("H"),
            -row["coverage"],
            -row["hand_visibility"],
            row["id"],
        )

    choices = []
    for name, rows in sorted(groups.items()):
        pick = min(rows, key=rank)
        for row in rows:
            row["split_group"] = min(component[name])
            row["first_review"] = row is pick
        choices.append(
            dict(
                golfer=name,
                first_clip=pick["id"],
                clips=len(rows),
                flags=pick["flags"],
                manual_review=pick["manual_review"],
                view=pick["view"],
                club=pick["club"],
                speed=pick["speed"],
                split_group=pick["split_group"],
                clearance=pick["clearance"],
            )
        )
    return choices


def build(source, labels, observations, destination):
    entries = []
    for kind, name in (
        ("golfdb", "golfdb.csv"),
        ("hd", "hd.csv"),
        ("comparison", "comparisons.csv"),
    ):
        entries.extend(records(source, kind, labels / name))
    if len({r["id"] for r in entries}) != len(entries):
        raise ValueError("Duplicate clip ID")
    destination.mkdir(exist_ok=True, parents=True)
    results = []
    for r in entries:
        results.append(clip(r, observations, destination))
    choices = roster(results)
    for name, rows in (("index.csv", results), ("roster.csv", choices)):
        with (destination / name).open("w", newline="") as f:
            writer = csv.DictWriter(f, rows[0].keys())
            writer.writeheader()
            writer.writerows(rows)
    return len(results)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("source", "labels", "observations", "destination"):
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    print(build(args.source, args.labels, args.observations, args.destination))
