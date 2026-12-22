"""Derive development-only Dimple camera profiles from reviewed MOV markers.

python -m vision.continuous_camera markers.json private/movies fresh-output [--exclude ID ...]

Supply a list of {id, view, file, marker, x, y, club, teeMM} rows. Coordinates are
unrotated 960 x 540 resting centres, marker is in movie seconds and file is a
relative MOV path next to capture.json. Only movie headers are read. The first
sample at the marker is assigned to the post-contact side for clock alignment.
That convention does not identify physical contact. Use --exclude to remove
visually confirmed raised tees or other invalid labels, even where a single
saved setup for a long take says teeMM=0. Exclude Driver as a precaution.
"""

import argparse
import json
import subprocess
from pathlib import Path

import numpy as np

from .app_shutter import plan, projected
from .recorded_camera import BALL_RADIUS, _point, _pose, _resolve_pose

VIEWS = {"behind": "trailArm", "trail": "rear", "lead": "lead"}
BEFORE, AFTER = 128, 48


def headers(movie, seconds):
    """Read a short interval including the prior keyframe. Preserve source PTS."""
    fields = "stream=codec_type,codec_name,width,height,has_b_frames,time_base"
    return json.loads(
        subprocess.check_output(
            [
                "ffprobe",
                "-v",
                "error",
                "-read_intervals",
                f"{max(0, seconds - 1)}%+3",
                "-show_entries",
                fields + ":stream_side_data=rotation:packet=pts",
                "-of",
                "json",
                str(movie),
            ]
        )
    )


def profile(row, record, probe):
    view = row["view"]
    portrait = view == "behind"
    c = record["capture"]
    (stream,) = probe["streams"]
    rotation = next(
        (x["rotation"] for x in stream.get("side_data_list", []) if "rotation" in x), 0
    )
    if (
        record["viewpoint"] != VIEWS[view]
        or record["mount"] != ("portrait" if portrait else "landscape")
        or record.get("interrupted")
        or c.get("demo")
        or record.get("foam") is not None
        or record["teeMM"] != 0
        or row["teeMM"] != 0
        or (c["width"], c["height"], c["fps"]) != (1920, 1080, 240)
        or not 0 < c["iso"] < np.inf
        or (stream["codec_type"], stream["codec_name"], stream["has_b_frames"])
        != ("video", "h264", 0)
        or (stream["width"], stream["height"], stream["time_base"])
        != (1920, 1080, "1/60000")
        or rotation != (-90 if portrait else 0)
    ):
        raise ValueError(
            "Expected an unteed regulation 1080p 240 Hz recording with matching view"
        )
    ball = _point(row)
    if portrait:
        pose = _pose(view, record)
        if not np.allclose(pose["setup_px"], 2 * ball + 0.5, rtol=0, atol=1e-5):
            raise ValueError("Behind marker disagrees with saved lock")
    else:
        pose = _resolve_pose(
            view,
            record["upRaw"],
            record["focalPixels"],
            record["lensCM"] / 100,
            0,
            record.get("configuredReadoutSeconds"),
            ball,
            record["continuous"]["zone"].get("targetLine"),
        )
    pts = np.array([p["pts"] for p in probe["packets"]])
    if (
        pts.dtype.kind not in "iu"
        or pts.size < BEFORE + AFTER
        or np.any(np.diff(pts) <= 0)
    ):
        raise ValueError("Incomplete or disordered timestamps")
    distances = np.abs(pts - row["marker"] * 60000)
    k = int(np.argmin(distances))
    if not distances[k] <= 1 or k < BEFORE or k + AFTER > len(pts):
        raise ValueError("Need a matching PTS and a complete camera window")
    ticks = pts[k - BEFORE : k + AFTER]
    # A 240 Hz setting alone does not establish that this MOV ran at 240 Hz.
    if not 0.0039 <= np.median(np.diff(ticks)) / 60000 <= 0.0046:
        raise ValueError("Expected a 240 Hz packet cadence")
    moved = (
        record.get("mountChanged", False)
        or record.get("continuous", {}).get("lastProgressBeforeMountChange") is not None
    )
    up = record["upRaw"]
    eligible = (
        (45 <= -pose["pitch_deg"] <= 75 and abs(pose["roll_deg"]) <= 1.5)
        if view == "lead"
        else (up[0] < -0.7 and abs(up[1]) < 0.35 if portrait else up[1] > 0.7)
    )
    result = dict(
        camera=pose["camera"],
        pts=(ticks - ticks[0]).tolist(),
        timescale=60000,
        exposure_s=c["exposure"],
        iso=c["iso"],
        rotation_deg=rotation,
        readout_s=None,
        last_rest=BEFORE - 1,
        development_only=True,
        mount_changed=moved,
        initial_angle_in_range=bool(eligible),
        source_view=view,
        clock_source="original_mov_pts",
        heading_source=pose["heading_source"],
        pose_verified=False,
    )
    clock = plan(result, BEFORE, AFTER)
    ball_m = [0, 0, BALL_RADIUS]
    if not np.allclose(
        projected(result["camera"], ball_m, ball_m), pose["setup_px"], rtol=0, atol=1e-5
    ):
        raise ValueError("Inconsistent camera projection")
    summary = dict(
        setup_px=pose["setup_px"],
        initial_pitch_deg=pose["pitch_deg"],
        sensor_roll_deg=pose["roll_deg"],
        initial_yaw_deg=pose["yaw_deg"],
        height_cm=record["lensCM"],
        mount_changed=moved,
        initial_angle_in_range=bool(eligible),
        marker_s=row["marker"],
        gaps=int(np.count_nonzero(np.diff(ticks) > 375)),
        frames=len(clock),
        subframes=sum(len(r["ticks"]) for r in clock),
    )
    return result, summary


def derive(rows, root, exclude=()):
    root = root.resolve()
    excluded = set(exclude)
    identifiers = {r["id"] for r in rows}
    if any(r["view"] not in VIEWS for r in rows):
        raise ValueError("Unknown camera position")
    if len(identifiers) != len(rows) or not excluded <= identifiers:
        raise ValueError("Duplicate markers or unknown exclusions")
    profiles = {}
    summary = dict(
        scope="Development framing only. Initial tilt, entered height, aim and exposure may differ at the event. No independent pose truth.",
        selection="Closest non-Driver unteed marker to each view's median rest pixel. Markers can share a mount. Different recordings supply each view.",
        timing="Actual packet intervals. Align the synthetic strike just before the reviewed marker. Run each view separately. Readout unknown.",
        views={},
    )
    for view in VIEWS:
        group = [r for r in rows if r["view"] == view]
        candidates = [
            r
            for r in group
            if r["id"] not in excluded
            and r["club"].strip().lower() != "driver"
            and r["teeMM"] == 0
        ]
        if not candidates:
            raise ValueError(f"Missing unteed {view} marker")
        center = np.median([_point(r) for r in candidates], axis=0)
        row = min(candidates, key=lambda r: np.linalg.norm(_point(r) - center))
        movie = (root / row["file"]).resolve()
        if not movie.is_relative_to(root) or movie.suffix.lower() != ".mov":
            raise ValueError("Expected a local MOV inside the study")
        sidecar = movie.with_name("capture.json")
        if not sidecar.resolve().is_relative_to(root):
            raise ValueError("Expected a local sidecar inside the study")
        record = json.loads(sidecar.read_text())
        profiles[view], detail = profile(row, record, headers(movie, row["marker"]))
        summary["views"][view] = dict(
            detail,
            markers=len(group),
            available=len(candidates),
            excluded_by_review=sum(r["id"] in excluded for r in group),
            movies=len({r["file"] for r in group}),
        )
    return profiles, summary


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("markers", "root", "output"):
        p.add_argument(name, type=Path)
    p.add_argument("--exclude", type=int, nargs="+", default=[])
    args = p.parse_args()
    profiles, summary = derive(
        json.loads(args.markers.read_text()), args.root, args.exclude
    )
    args.output.mkdir(parents=True, exist_ok=False)
    for filename, data in [("profiles.json", profiles), ("summary.json", summary)]:
        (args.output / filename).write_text(
            json.dumps(data, allow_nan=False, indent=2) + "\n"
        )


if __name__ == "__main__":
    main()
