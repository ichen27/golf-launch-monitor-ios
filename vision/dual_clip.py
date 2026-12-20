"""Decode a separately calibrated FullSwings take for offline impact inference."""

import json
import math
import re
import subprocess
from pathlib import Path
from types import SimpleNamespace

import numpy as np

from flight import RADIUS
from vision.dual_data import SHAPE, TICKS, crop_at
from vision.engine_video import club_name
from vision.shot_matrix import CLUBS
from vision.whole_calibration import read_metadata, sensor_frames


def _club(name):
    # The loft-specific picker retains names like 'GW 50°'. The matrix
    # identifies four standard lofts by name and the rest by degree value.
    wedge = re.fullmatch(r"(PW|GW|SW|LW) (4[468]|5[02468]|6[024])°", name)
    if wedge:
        loft = int(wedge[2])
        name = {46: "PW", 50: "GW", 56: "SW", 60: "LW"}.get(loft, f"{loft}°")
    # This archived estimator indexes the original shot matrix in
    # dual_features.extract. The newer rendering catalog has more heads.
    key = club_name(name)
    if key not in CLUBS:
        raise ValueError("Club is absent from the legacy impact matrix")
    return key


def window(times, impact):
    if (
        times.ndim != 1
        or len(times) < len(TICKS)
        or not np.isfinite(times).all()
        or not math.isfinite(impact)
        or times[0] != 0
        or np.any(np.diff(times) <= 0)
    ):
        raise ValueError("Missing or invalid capture clock")
    center = int(np.argmin(abs(times - impact)))
    frames = center + TICKS
    if frames[0] < 0 or frames[-1] >= len(times):
        raise ValueError("Impact falls outside the usable movie window")
    t = times[frames]
    if (
        abs(times[center] - impact) > 0.55 / 240
        or np.max(np.abs(np.diff(t) * 240 - 1)) > 0.05
        or np.max(np.abs((t - times[center]) * 240 - TICKS)) > 0.15
    ):
        raise ValueError("Gap or irregular 240 fps sampling near impact")
    return int(frames[0])


def _verify_movie(path, times, portrait):
    # Check the movie clock separately. A sidecar can be stale after editing.
    cmd = [
        "ffprobe",
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream=width,height:stream_side_data=rotation:frame=best_effort_timestamp_time",
        "-of",
        "json",
        str(path),
    ]
    raw = json.loads(subprocess.check_output(cmd, stderr=subprocess.PIPE))
    stream = raw["streams"][0]
    turns = [s["rotation"] for s in stream.get("side_data_list", []) if "rotation" in s]
    if (stream["width"], stream["height"]) != (1920, 1080) or (turns or [0])[
        0
    ] % 360 != (270 if portrait else 0):
        raise ValueError(
            "MOV dimensions or clockwise display transform disagree with the take"
        )
    pts = np.asarray([f["best_effort_timestamp_time"] for f in raw["frames"]], float)
    if pts.shape != times.shape or not np.allclose(
        pts - pts[0], times, atol=0.00002, rtol=0
    ):
        raise ValueError("Movie and capture timestamps do not match")


def inputs(d, cal):
    c = d["capture"]
    portrait = d["mount"] == "portrait"
    width, height = (540, 960) if portrait else (960, 540)
    viewpoint = "trailArm" if portrait else "rear"
    focal = cal["focalPixels"] / 2
    if (
        d["mount"] not in ("portrait", "landscape")
        or cal["mount"] != d["mount"]
        or d.get("viewpoint", "rear") != viewpoint
        or cal["displaySize"] != [width * 2, height * 2]
        or (c["width"], c["height"], c["fps"]) != (1920, 1080, 240)
        or cal["fps"] != 240
        or cal["camera"] != c["camera"]
        or c.get("demo")
        or not 0.00028 <= c["exposure"] <= 0.0026
        or not 655 <= focal <= 700
        or not math.isclose(d["focalPixels"], 2 * focal, rel_tol=0.005)
    ):
        raise ValueError(
            "Expected the calibrated camera, mount and 1080p240 capture format"
        )
    scan = cal["timing"]
    if (
        scan["scanAxis"] != ("-x" if portrait else "+y")
        or not 0 <= scan["scanSeconds"] <= 1 / 240
        or not 0 <= scan["splitDifferenceUs"] <= 100
    ):
        raise ValueError("Unverified or out-of-range sensor timing")
    geom = cal["alignment"]
    eye = np.asarray(geom["eyeMeters"], float)
    m = np.asarray(geom["rotation"], float)
    if (
        eye.shape != (3,)
        or m.shape != (3, 3)
        or not np.isfinite(eye).all()
        or not np.allclose(m @ m.T, np.eye(3), atol=1.0e-6)
        or np.linalg.det(m) < 0
        or not 0 <= geom["fitRmsPx"] <= 3
        or not 0 <= geom["checkRmsPx"] <= 4
        or not abs(geom["checkLineDeg"]) <= 1
    ):
        raise ValueError("Missing or invalid camera alignment")
    # Rotate the ground plane back by the measured optical heading. The
    # portrait lens is on the hands line, not aimed at the ball. The small
    # yaw jitter in dual_data.setup rotates the eye and optical axis together.
    heading = math.atan2(m[2, 1], m[2, 0])
    forward = np.array([math.cos(heading), math.sin(heading)])
    back = -eye[:2] @ forward
    across = eye[:2] @ [-forward[1], forward[0]]
    distance, lateral, z, pitch, yaw = (
        (2.50, -0.48, 0.90, -3, 0) if portrait else (1.86, 0, 0.89, -16, -18)
    )
    up = np.asarray(d["upRaw"], float)
    if up.shape != (3,) or not np.isfinite(up).all():
        raise ValueError("Missing camera gravity vector")
    if portrait:
        up = np.array([up[1], -up[0], up[2]])
    if (
        abs(math.degrees(heading) - yaw) > 3
        or abs(back - distance) > 0.15
        or abs(across - lateral) > 0.08
        or abs(eye[2] - z) > 0.08
        or abs(m[2, 2] - math.sin(math.radians(pitch))) > 0.035
        or abs(m[0, 2]) > 0.055
        or np.linalg.norm(up - m[:, 2]) > 0.06
    ):
        raise ValueError("Camera outside the supported trail-arm or rear station")
    club = _club(d["club"])
    tee = 35 if club == "Driver" else 0
    if d.get("teeMM", tee) != tee:
        raise ValueError(
            "This impact model supports a 35 mm driver tee or 0 mm for other clubs"
        )
    ball = m @ (np.array([0.0, 0.0, RADIUS + tee / 1000]) - eye)
    if ball[2] <= 0:
        raise ValueError("Ball projects behind the lens")
    address = (
        np.array([width - 1, height - 1]) * 0.5
        + focal * np.array([1, -1]) * ball[:2] / ball[2]
    )
    if d.get("alignment"):
        mark = d["alignment"]["ballRaw"]
        xy = np.array(
            [539 - mark["y"], mark["x"]] if portrait else [mark["x"], mark["y"]]
        )
        if not np.linalg.norm(xy - address) <= 10:
            raise ValueError("Resting ball mark has moved from the calibrated spot")
    offset = crop_at(SimpleNamespace(width=width, height=height), address)
    address -= offset
    if (address < 12).any() or (address >= np.array(SHAPE[::-1]) - 12).any():
        raise ValueError("Ball too close to frame boundary")
    return dict(
        mode="portrait" if portrait else "horizontal",
        station=viewpoint,
        club=club,
        eye=eye.tolist(),
        matrix=m.tolist(),
        focal=focal,
        offset=offset.tolist(),
        address=address.tolist(),
        scan=scan["scanSeconds"],
        exposure=c["exposure"],
    )


def read_take(folder, calibration, impact_seconds):
    """Read one take without launch, spin, club motion or shot outcome labels."""
    import cv2

    try:
        folder = Path(folder)
        d = read_metadata(folder)
        cal = (
            calibration
            if isinstance(calibration, dict)
            else json.loads(Path(calibration).read_text())
        )
        meta = inputs(d, cal)
        times = np.asarray(d["clock"]["seconds"], float)
        first = window(times, impact_seconds)
        portrait = meta["mode"] == "portrait"
        _verify_movie(folder / "swing.mov", times, portrait)
        x, y = meta["offset"]
        h, w = SHAPE
        out = []
        for bgr in sensor_frames(folder, d, first, len(TICKS)):
            frame = cv2.resize(bgr, (960, 540), interpolation=cv2.INTER_AREA)
            if portrait:
                frame = cv2.rotate(frame, cv2.ROTATE_90_CLOCKWISE)
            out.append(cv2.cvtColor(frame[y : y + h, x : x + w], cv2.COLOR_BGR2GRAY))
        return meta, np.stack(out)
    except (
        KeyError,
        IndexError,
        TypeError,
        OverflowError,
        OSError,
        subprocess.CalledProcessError,
        cv2.error,
    ) as exc:
        raise ValueError("Unreadable movie, probe, sidecar or calibration") from exc
