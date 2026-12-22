"""Measure a Dimple regulation-ball MOV and its original setup sidecar.

Use the portrait FullSwings capture.json for Behind or the corresponding
landscape shot JSON for standard Trail. Lead automatic bursts store grayscale
frames separately. Coordinates stay in the unrotated sensor raster.

python -m vision.recorded_camera behind swing.mov capture.json profile.json
"""

import argparse
import json
import math
import subprocess
from collections import Counter
from fractions import Fraction
from pathlib import Path
from statistics import median

import numpy as np

# The app solves camera pose at 960 x 540, with half-integer image midpoints.
# See Calibration.swift, PortraitGeometry.swift and matched_camera.project.
BALL_RADIUS = 0.021335
COLOR = ("color_space", "color_range", "color_primaries", "color_transfer")
FORMAT = (
    "codec_name",
    "codec_tag_string",
    "pix_fmt",
    "profile",
    "level",
    "has_b_frames",
    "field_order",
    "width",
    "height",
    *COLOR,
)


def _point(p):
    xy = np.array([p["x"], p["y"]], dtype=float)
    if not ((xy >= 0) & (xy < [960, 540])).all():
        raise ValueError("Invalid setup point")
    return xy


def _pose(view, record):
    """Resolve the saved setup in metres. X downrange, Y right, Z up."""
    line = setup = None
    if view == "behind":
        if record["mount"] != "portrait" or record.get("mountChanged"):
            raise ValueError("Need a fixed portrait mount")
        up = record["upRaw"]
        focal = record["focalPixels"]
        height = record["lensCM"] / 100
        tee = record["teeMM"] / 1000
        configured = record.get("configuredReadoutSeconds")
        automatic = record["automatic"]
        ball = _point(automatic["ballRaw"])
        # For an automatic shot, alignment.targetRaw is often synthetic.
        line = automatic["zone"].get("targetLine")
    elif view == "trail":
        setup = record["calibration"]
        if setup.get("k1", 0) or setup.get("foam") is not None:
            raise ValueError("Expected regulation pinhole capture")
        up = setup["up"]
        focal = setup["focal"] * 2
        height = setup["height"]
        tee = setup["tee"]
        configured = setup.get("readout")
        ball = _point(setup["ball"])
    else:
        raise ValueError("Expected behind or trail")
    if record.get("foam") is not None:
        raise ValueError("Invalid regulation camera geometry")
    return _resolve_pose(view, up, focal, height, tee, configured, ball, line, setup)


def _resolve_pose(view, up, focal, height, tee, configured, ball, line, setup=None):
    """Use ordered mat marks or a standard Trail calibration in the raw raster."""
    if (
        not np.isfinite([focal, height, tee]).all()
        or focal <= 0
        or not 0 <= tee <= 0.102
        or not tee + BALL_RADIUS < height <= (2.5 if view == "lead" else 2)
    ):
        raise ValueError("Invalid regulation camera geometry")
    n = np.asarray(up, dtype=float)
    if n.shape != (3,) or not 0.99 < np.linalg.norm(n) < 1.01:
        raise ValueError("Invalid gravity vector")
    n = n / np.linalg.norm(n)

    def floor(point, elevation=0):
        x, y = point
        ray = np.array([(x - 479.5) * 2 / focal, (269.5 - y) * 2 / focal, 1])
        if ray @ n >= -0.005:
            raise ValueError("Marker at or above horizon")
        return ray * ((elevation - height) / (ray @ n)) - n * elevation

    origin = floor(ball, tee + BALL_RADIUS)
    if setup is None:
        if line:
            direction = floor(_point(line["farRaw"])) - floor(_point(line["nearRaw"]))
            heading = "marked_floor_line"
        elif view != "behind":
            raise ValueError("A continuous side view needs ordered floor marks")
        else:
            direction = np.array([0, 0, 1]) - n[2] * n
            heading = "assumed_optical_heading"
    else:
        first = setup.get("matStart")
        direction = floor(_point(setup["target"])) - (
            floor(_point(first)) if first else origin
        )
        heading = "saved_target"
        if setup.get("screenEdge"):
            direction = np.cross(direction, n)
            heading = "saved_screen_edge"
    # Lead can sit ahead of the ball, with downrange crossing the sensor.
    if np.linalg.norm(direction) < 1e-6 or (view != "lead" and direction @ origin <= 0):
        raise ValueError("Invalid target heading")
    forward = direction / np.linalg.norm(direction)
    matrix = np.column_stack([forward, np.cross(n, forward), n])
    eye = -origin @ matrix
    yaw, pitch, roll = np.degrees(
        [
            np.arctan2(matrix[2, 1], matrix[2, 0]),
            np.arcsin(np.clip(matrix[2, 2], -1, 1)),
            np.arctan2(matrix[0, 2], matrix[1, 2]),
        ]
    )
    return dict(
        camera=dict(
            width=1920,
            height=1080,
            focal=focal,
            eye=eye.tolist(),
            matrix=matrix.tolist(),
        ),
        heading_source=heading,
        yaw_deg=float(yaw),
        pitch_deg=float(pitch),
        roll_deg=float(roll),
        focal_px=focal,
        horizontal_fov_deg=math.degrees(2 * math.atan(960 / focal)),
        tee_m=tee,
        setup_px=(2 * ball + 0.5).tolist(),
        configured_readout_s=configured,
        # A configured value of zero is also the app default. No frame-level
        # rolling-shutter measurement can be inferred from the MOV timeline.
        readout_s=None,
    )


def measure(view, record, probe, expected_times=None):
    """Check decoded metadata against Dimple. Keep the integer packet clock."""
    if view not in ("behind", "trail"):
        raise ValueError("Use the Lead burst for impact geometry")
    timing = video_clock(view, record, probe, expected_times)
    pose = _pose(view, record)
    readout = pose["configured_readout_s"]
    if readout is not None and not abs(readout) <= 1 / timing["fps"]:
        raise ValueError("Invalid configured sensor readout")
    return dict(**timing, **pose)


def video_clock(view, record, probe, expected_times=None):
    """Check the encoded packet clock independently of camera pose."""
    if len(probe["streams"]) != 1:
        raise ValueError("Expected exactly one silent video stream")
    s = probe["streams"][0]
    c = record["capture"]
    rotation = next(
        (x["rotation"] for x in s.get("side_data_list", []) if "rotation" in x), 0
    )
    fps = c["fps"]
    if (
        view not in ("behind", "trail", "lead")
        or s["codec_type"] != "video"
        or s["codec_name"] != "h264"
        or s["has_b_frames"] != 0
        or (s["width"], s["height"]) != (1920, 1080)
        or (s["width"], s["height"]) != (c["width"], c["height"])
        or rotation != (-90 if view == "behind" else 0)
        or c.get("demo")
        or not math.isfinite(fps)
        or fps not in (120, 240)
        or not 0 < c["exposure"] <= 1 / fps
        or not 0 < c["iso"] < math.inf
    ):
        raise ValueError("MOV or setup does not match Dimple capture")
    base = Fraction(s["time_base"])
    if base.numerator != 1:
        raise ValueError("Expected ticks per second")
    scale = base.denominator
    packets = probe["packets"]
    pts = [int(x["pts"]) for x in packets]
    if len(pts) < 2 or len(pts) != int(s["nb_frames"]):
        raise ValueError("Incomplete MOV timestamps")
    intervals = np.diff(pts)
    if np.any(intervals <= 0):
        raise ValueError("Repeated or unordered MOV timestamps")
    gaps = np.flatnonzero(intervals > scale * 1.5 / fps)
    reference = record.get("clock", {}).get("seconds")
    for clock in (reference, expected_times):
        if clock is None:
            continue
        t = np.asarray(clock, dtype=float)
        if t.shape != (len(pts),) or not np.allclose(
            t - t[0], (np.asarray(pts) - pts[0]) / scale, rtol=0, atol=1.1e-6
        ):
            raise ValueError("Timestamp mismatch between recording and clip clock")
    keys = [i for i, packet in enumerate(packets) if "K" in packet["flags"]]
    bit_rate = int(s["bit_rate"])
    if not keys or keys[0] != 0 or bit_rate <= 0:
        raise ValueError("Missing initial keyframe or bitrate")
    return dict(
        view=view,
        **{key: s.get(key) for key in FORMAT},
        rotation_deg=rotation,
        fps=fps,
        timescale=scale,
        pts=pts,
        keyframes=keys,
        gap_after=gaps.tolist(),
        measured_fps=(len(pts) - 1) * scale / (pts[-1] - pts[0]),
        verified_clock=reference is not None or expected_times is not None,
        app_target_bit_rate=fps * 300000,
        bit_rate=bit_rate,
        exposure_s=c["exposure"],
        iso=c["iso"],
    )


def extract(view, movie, record, expected_times=None):
    """Read packet headers only. Camera values describe the saved snapshot."""
    return measure(view, record, probe_movie(movie), expected_times)


def probe_movie(movie):
    """Read packet headers only, leaving image data on the original device."""
    fields = ",".join((*FORMAT, "codec_type", "time_base", "bit_rate", "nb_frames"))
    entries = f"stream={fields}:stream_side_data=rotation:packet=pts,flags"
    data = subprocess.check_output(
        [
            "ffprobe",
            "-v",
            "error",
            "-show_entries",
            entries,
            "-of",
            "json",
            str(Path(movie).resolve()),
        ]
    )
    return json.loads(data)


def summarize(clips):
    """Summarize measurements without averaging pose, clocks or color metadata."""
    if not clips:
        raise ValueError("Need at least one recorded clip")
    constants = (
        "view",
        "fps",
        "timescale",
        "rotation_deg",
        "app_target_bit_rate",
        *FORMAT,
    )
    result = {k: clips[0][k] for k in constants}
    if any(c[k] != result[k] for k in constants for c in clips):
        raise ValueError("Split by view and format before pooling")
    result.update(
        clips=len(clips),
        frames=sum(len(c["pts"]) for c in clips),
        clock_checks=sum(c["verified_clock"] for c in clips),
        clips_with_gaps=sum(bool(c["gap_after"]) for c in clips),
        gaps=sum(len(c["gap_after"]) for c in clips),
        interval_ticks=dict(Counter(int(i) for c in clips for i in np.diff(c["pts"]))),
        gop_frames=dict(
            Counter(int(i) for c in clips for i in np.diff(c["keyframes"]))
        ),
        exposure_iso_counts=[
            dict(exposure_s=t, iso=i, clips=n)
            for (t, i), n in sorted(
                Counter((c["exposure_s"], c["iso"]) for c in clips).items()
            )
        ],
        configured_readouts=[
            dict(seconds=seconds, clips=n)
            for seconds, n in Counter(c["configured_readout_s"] for c in clips).items()
        ],
        readout_s=None,
    )
    result["ranges"] = {}
    for k in (
        "exposure_s",
        "iso",
        "bit_rate",
        "horizontal_fov_deg",
        "focal_px",
        "measured_fps",
    ):
        values = [c[k] for c in clips]
        result[k] = median(values)
        result["ranges"][k] = [min(values), max(values)]
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("view", choices=["behind", "trail"])
    parser.add_argument("movie", type=Path)
    parser.add_argument("sidecar", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    profile = extract(args.view, args.movie, json.loads(args.sidecar.read_text()))
    contents = json.dumps(profile, indent=2, allow_nan=False)
    with args.output.open("x") as output:
        output.write(contents + "\n")
