"""Build a private 7-iron motion library. One attempt, two views, one body.

No source images, shot outcomes or participant identifiers go to the renderer.
The motion tracks and their index stay outside the checkout.
"""

import argparse
import csv
import hashlib
import json
import re
from collections import Counter
from pathlib import Path

import numpy as np
from scipy.ndimage import gaussian_filter1d

from vision.omni_reference import STREAM, measure


def hand_landmarks(seconds, heights):
    """Estimate timing from a Y-up, pelvis-relative hand midpoint in metres.

    Require a rise and fall. Use a time grid instead of sample-index smoothing.
    The midpoint of each excursion is relative to its own endpoint. A moving
    start biases the rise so this is a windowed proxy, not a takeaway detector.
    """
    t = np.asarray(seconds, dtype=float).ravel()
    y = np.asarray(heights, dtype=float)
    if (
        len(t) < 3
        or t.shape != y.shape
        or not np.isfinite(t).all()
        or not np.isfinite(y).all()
        or np.any(np.diff(t) < 0)
    ):
        raise ValueError("invalid_clock_or_height")
    tied = np.diff(t) == 0
    keep = ~(np.r_[False, tied] | np.r_[tied, False])
    t, y = t[keep], y[keep]
    if len(t) < 3 or t[0] > -1 or t[-1] < 0:
        raise ValueError("short_window")
    sl = slice(t.searchsorted(-1, side="right") - 1, t.searchsorted(0) + 1)
    if np.diff(t[sl]).max() > 0.050001:
        raise ValueError("clock_gap")
    grid = np.linspace(-1, 0, 241)
    curve = gaussian_filter1d(np.interp(grid, t, y), 3.6, mode="nearest")
    peak = int(np.argmax(curve))
    if (
        peak == 0
        or peak == len(grid) - 1
        or curve[peak] - max(curve[0], curve[-1]) < 0.15
    ):
        raise ValueError("incomplete_arc")
    rise, fall = (curve[peak] + curve[[0, -1]]) / 2
    a = int(np.flatnonzero(curve[:peak] < rise)[-1])
    b = peak + int(np.flatnonzero(curve[peak + 1 :] < fall)[0])

    def crossing(i, level):
        return grid[i] + (level - curve[i]) / (curve[i + 1] - curve[i]) * (
            grid[i + 1] - grid[i]
        )

    return np.array([crossing(a, rise), grid[peak], crossing(b, fall)]), curve


def describe(t, p):
    screen = measure(t, (p * 100).reshape(len(t), 63), 0)
    info = {k: v for k, v in screen.items() if k not in ("metrics", "rejected")}
    if "rejected" in screen:
        return dict(info, status=screen["rejected"]), {}
    info.update(screen["metrics"])
    h = p[:, [16, 20]].mean(axis=1) - p[:, 0]
    try:
        marks, curve = hand_landmarks(t, h[:, 1])
    except ValueError as exc:
        return dict(info, status=str(exc)), {}
    info.update(
        zip(("rise_half_s", "apex_s", "fall_half_s"), marks.round(6), strict=True)
    )
    info["tempo_band"] = (
        "quick" if marks[1] > -0.30 else "medium" if marks[1] > -0.40 else "extended"
    )
    return dict(info, status="arc"), dict(hand_y_m=curve, landmarks_s=marks)


def _verified(root, row, field):
    path = (root / row[field + "_file"]).resolve()
    if not path.is_relative_to(root):
        raise ValueError("File outside source directory")
    with path.open("rb") as f:
        digest = hashlib.file_digest(f, "sha256").hexdigest()
    if digest != row[field + "_sha256"]:
        raise ValueError(f"Hash mismatch for {field}")
    return path


def _clock(file, field, index, reference):
    with file.open(encoding="utf-8-sig", newline="") as f:
        rows = list(csv.DictReader(f))
    seconds = np.array([float(x[field]) for x in rows]) - float(reference)
    if (
        not 0 <= index < len(rows)
        or abs(seconds[index]) > 0.001
        or not np.isfinite(seconds).all()
        or np.any(np.diff(seconds) <= 0)
        or any(int(x["frame_index_in_swing"]) != i for i, x in enumerate(rows))
    ):
        raise ValueError("Inconsistent source annotation")
    return seconds


def _read(root, row):
    import h5py

    file = _verified(root, row, "imc")
    with h5py.File(file, "r") as f:
        g = f[STREAM]
        t = g["time_s"][:].ravel() - float(row["front_impact_unix_s"])
        p = g["data"][:].astype(float).reshape(-1, 21, 3) / 100
    if len(t) != len(p) or not np.isfinite(p).all():
        raise ValueError("Bad body samples")
    info, extra = describe(t, p)
    arrays = dict(time_s=t, joints_m=p.astype("f"), **extra)
    for view, field in (
        ("front", "timestamp_color_unix_s"),
        ("fpv", "timestamp_unix_s"),
    ):
        clock = _clock(
            _verified(root, row, view + "_timestamps"),
            field,
            int(row[view + "_impact_source"]),
            row[view + "_impact_unix_s"],
        )
        arrays[view + "_s"] = clock
        if "landmarks_s" in extra:
            apex = extra["landmarks_s"][1]
            if clock.min() <= apex <= clock.max():
                info[view + "_apex_frame"] = int(np.argmin(abs(clock - apex)))
    return info, arrays


def write_table(path, records):
    fields = list(dict.fromkeys(k for r in records for k in r))
    with path.open("w", newline="") as f:
        writer = csv.DictWriter(f, fields, lineterminator="\n")
        writer.writeheader()
        writer.writerows(records)


def build(manifest, output):
    """Require unique, source-licensed attempts. Never split the two views."""
    manifest = Path(manifest).resolve()
    output = Path(output)
    with manifest.open(encoding="utf-8-sig", newline="") as src:
        rows = list(csv.DictReader(src))
    if not rows:
        raise ValueError("Empty manifest")
    for key in ("shot", "imc_sha256", "front_sha256", "ball_sha256"):
        if len({r[key] for r in rows}) != len(rows):
            raise ValueError(f"Duplicate {key}")
    records = []
    for row in rows:
        shot = row["shot"]
        if (
            row["license"] != "CC0-1.0"
            or row["club"] != "7-iron"
            or not row["group_id"]
            or row["group_id"] != row["golfer"]
            or not re.fullmatch(r"[A-Za-z0-9_-]+", shot)
        ):
            raise ValueError("Invalid source, club, shot or group")
        info, arrays = _read(manifest.parent, row)
        # Do not upgrade a problematic record because its local window was usable.
        clean = (
            row["clock_or_track_flags"] == "none"
            and info["status"] == "arc"
            and not info.get("dropped_rows")
        )
        key = Path("tracks") / (shot + ".npz")
        (output / key.parent).mkdir(parents=True, exist_ok=True)
        np.savez_compressed(output / key, **arrays)
        records.append(
            dict(
                shot=shot,
                group_id=row["group_id"],
                club=row["club"],
                track=str(key),
                source_sha256=row["imc_sha256"],
                clock_or_track_flags=row["clock_or_track_flags"],
                usage="development" if clean else "review_only",
                **info,
            )
        )
    write_table(output / "swings.csv", records)
    summary = dict(
        attempts=len(records),
        groups=len({r["group_id"] for r in records}),
        usage=Counter(r["usage"] for r in records),
        status=Counter(r["status"] for r in records),
        development_bands=Counter(
            r["tempo_band"] for r in records if r["usage"] == "development"
        ),
    )
    (output / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    return summary


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    print(build(args.manifest, args.output))
