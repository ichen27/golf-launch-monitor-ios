"""Recover Dimple's camera pose and audit an existing private development clip."""

import argparse
import json
import subprocess
from dataclasses import asdict
from pathlib import Path

import numpy as np

from .engine_video import Sensor
from .omni_phone import PhoneProfile


def prescription(shot):
    """Build a 960×540 renderer camera from Dimple landscape setup metadata."""
    cap, cal = shot["capture"], shot["calibration"]
    if (
        cap.get("demo")
        or cap["camera"] != "Back Camera"
        or (cap["width"], cap["height"], cap["fps"]) != (1920, 1080, 240)
    ):
        raise ValueError("Expected a rear-camera 1080p240 landscape recording")
    if cal["k1"] or cal["readout"]:
        raise ValueError("This comparison requires uncorrected setup coordinates")
    sensor = Sensor(cal)
    camera = dict(
        eye=sensor.eye.tolist(),
        matrix=sensor.matrix.tolist(),
        width=960,
        height=540,
        focal=cal["focal"],
    )
    phone = PhoneProfile(
        width=960,
        height=540,
        focal_px=cal["focal"],
        fps=cap["fps"],
        exposure_s=cap["exposure"],
        iso=cap["iso"],
        observation_count=1,
        readout_s=0,
        k1=0,
        blur_sigma_px=0,
        rgb_gain=(1.0, 1.0, 1.0),
    )
    return dict(
        camera=camera,
        phone=asdict(phone),
        horizontal_fov_deg=float(np.degrees(2 * np.arctan(480 / cal["focal"]))),
        principal_point_assumed_px=[479.5, 269.5],
        measured_distortion=None,
        measured_readout_s=None,
    )


def floor_points(camera, xy):
    """Back-project ideal pixels onto z=0, in metres, with ball origin and +x aim."""
    xy = np.asarray(xy, float)
    if xy.shape[-1:] != (2,) or not np.isfinite(xy).all():
        raise ValueError("Expected finite pixel pairs")
    eye = np.asarray(camera["eye"])
    rays = np.concatenate(
        [(xy - [479.5, 269.5]) * [1, -1], np.full_like(xy[..., :1], camera["focal"])],
        axis=-1,
    )
    world = rays @ np.asarray(camera["matrix"])
    if np.any(world[..., 2] >= 0):
        raise ValueError("A floor ray must point down")
    return eye - world * eye[2] / world[..., 2:]


def timeline(analysis, pts):
    """Compare presentation times, then anchor the contact window to app timing."""
    pts = np.asarray(pts, float)
    times = np.asarray(analysis["times"], float)
    if (
        pts.ndim != 1
        or len(pts) < 16
        or not np.isfinite(pts).all()
        or not np.all(np.diff(pts) > 0)
        or pts.shape != times.shape
        or not np.allclose(pts, times, atol=1 / 60000, rtol=0)
    ):
        raise ValueError("Frame timestamps disagree with the recorded analysis")
    impact = analysis["launch"]["impactSeconds"]
    if not np.isfinite(impact):
        raise ValueError("Missing impact time")
    anchor = int(np.argmin(abs(pts - impact)))
    if anchor < 6 or anchor + 9 >= len(pts):
        raise ValueError("Insufficient contact window")
    window = pts[anchor - 6 : anchor + 10]
    return dict(
        frame_count=len(pts),
        app_impact_s=impact,
        anchor_frame=anchor,
        anchor_pts_s=pts[anchor],
        first_frame=anchor - 6,
        last_frame=anchor + 9,
        times_from_impact_s=(window - impact).tolist(),
        median_interval_s=float(np.median(np.diff(pts))),
        max_interval_s=float(np.max(np.diff(pts))),
    )


def orange_check(rgb, center):
    """Check setup against the pre-impact ball at several chroma thresholds."""
    x, y = np.rint(center).astype(int)
    if not (16 <= x < 944 and 16 <= y < 524):
        raise ValueError("Ball too close to edge")
    tile = rgb[:, y - 16 : y + 17, x - 16 : x + 17].astype(np.int16)
    score = tile[..., 0] - np.maximum(tile[..., 1], tile[..., 2])
    checks = []
    for threshold in (30, 50, 70):
        observations = []
        for mask in score > threshold:
            rows, cols = np.where(mask)
            if 60 <= len(rows) <= 320:
                observations.append(
                    [
                        cols.mean() + x - 16,
                        rows.mean() + y - 16,
                        2 * np.sqrt(len(rows) / np.pi),
                    ]
                )
        if observations:
            u, v, d = np.median(observations, axis=0)
            checks.append(
                dict(
                    chroma_threshold=threshold,
                    frames=len(observations),
                    center_px=[u, v],
                    area_diameter_px=d,
                    offset_px=float(np.linalg.norm(np.array([u, v]) - center)),
                )
            )
    return checks


def edge_check(gray, segment, focal):
    """Measure quadratic bow and radial sensitivity of a manually selected edge."""
    start, end = np.asarray(segment, float)
    length = np.linalg.norm(end - start)
    if length < 80:
        raise ValueError("Choose a longer straight segment")
    normal = np.array([start[1] - end[1], end[0] - start[0]]) / length
    t = np.linspace(-1, 1, int(length) + 1)
    points = start + (end - start) * (t[:, None] + 1) * 0.5
    distance = np.arange(-4, 4.01, 0.25)
    xy = points[:, None, :] + distance[None, :, None] * normal
    if np.any(xy < 0) or np.any(xy >= [gray.shape[1] - 1, gray.shape[0] - 1]):
        raise ValueError("Edge crosses frame boundary")
    x, y = np.moveaxis(xy, -1, 0)
    i, j = x.astype(int), y.astype(int)
    a, b = x - i, y - j
    values = ((1 - a) * gray[j, i] + a * gray[j, i + 1]) * (1 - b) + (
        (1 - a) * gray[j + 1, i] + a * gray[j + 1, i + 1]
    ) * b
    change = values[:, -1] - values[:, 0]
    sign = np.sign(np.median(change))
    slopes = np.maximum(sign * np.diff(values, axis=1), 0)
    valid = (sign * change > 45) & (slopes.sum(axis=1) < 1.3 * np.abs(change))
    if valid.sum() < 0.5 * len(t):
        return None
    shift = (slopes[valid] @ ((distance[1:] + distance[:-1]) * 0.5)) / slopes[
        valid
    ].sum(axis=1)
    model = np.polyfit(t[valid], shift, 2)
    error = shift - np.polyval(model, t[valid])
    delta = points[valid] - [479.5, 269.5]
    sensitivity = (delta @ normal) * np.sum((delta / focal) ** 2, axis=1)
    return dict(
        length_px=float(length),
        accepted=int(valid.sum()),
        bow_px=-model[0],
        residual_rms_px=float(np.sqrt(np.mean(error**2))),
        bow_per_unit_k1_px=-np.polyfit(t[valid], sensitivity, 2)[0],
    )


def inspect_device(folder, landmarks):
    """Read one authorized development bundle. Keep all outputs private."""
    folder = Path(folder)
    case = json.loads((folder / "case.json").read_text())
    if case.get("split") not in ("dev", "private development"):
        raise ValueError("Development-only input required")
    if case.get("verified_club") != "7i" or case.get("classification") != "strike":
        raise ValueError("Expected a verified 7-iron strike")
    shot = json.loads((folder / "shot.json").read_text())
    result = prescription(shot)
    movie = folder / "swing.mov"
    output = subprocess.check_output(
        [
            "ffprobe",
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,time_base:frame=pts",
            "-of",
            "json",
            str(movie),
        ],
        timeout=45,
    )
    probe = json.loads(output)
    (stream,) = probe["streams"]
    if (stream["width"], stream["height"]) != (1920, 1080):
        raise ValueError("Recorded dimensions do not match")
    n, d = map(int, stream["time_base"].split("/"))
    pts = np.array([item["pts"] for item in probe["frames"]]) * n / d
    timing = timeline(shot["analysis"], pts)
    result["timing"] = timing
    first = timing["anchor_frame"] - 4
    data = subprocess.check_output(
        [
            "ffmpeg",
            "-nostdin",
            "-v",
            "error",
            "-threads",
            "1",
            "-filter_threads",
            "1",
            "-i",
            str(movie),
            "-map",
            "0:v:0",
            "-vf",
            f"select='between(n,{first},{first + 3})',scale=960:540:flags=area",
            "-frames:v",
            "4",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "pipe:1",
        ],
        timeout=45,
    )
    rgb = np.frombuffer(data, np.uint8).reshape(4, 540, 960, 3)
    cal = shot["calibration"]
    center = [cal["ball"][key] for key in ("x", "y")]
    result["setup_ball_px"] = center
    if cal.get("foam"):
        diameter = cal["foam"]["diameterMM"] / 1000
        camera = result["camera"]
        delta = np.array([0.0, 0.0, cal["tee"] + diameter / 2]) - camera["eye"]
        depth = float(np.array(camera["matrix"])[2] @ delta)
        result["setup_predicted_diameter_px"] = cal["focal"] * diameter / depth
    result["orange_ball_checks"] = orange_check(rgb, center)
    result["manual_landmarks_px"] = landmarks
    result["floor_m"] = {
        key: floor_points(result["camera"], value).tolist()
        for key, value in landmarks.get("floor", {}).items()
    }
    gray = np.mean(rgb, axis=0) @ [0.2126, 0.7152, 0.0722]
    result["edge_checks"] = {
        key: edge_check(gray, segment, cal["focal"])
        for key, segment in landmarks.get("edges", {}).items()
    }
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--landmarks", type=Path)
    args = parser.parse_args()
    controls = json.loads(args.landmarks.read_text()) if args.landmarks else {}
    print(json.dumps(inspect_device(args.folder, controls), indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
