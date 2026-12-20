"""Compare stationary ball appearance and local mat brightness in decoded video."""

import json
import subprocess
from pathlib import Path

import numpy as np
from scipy import ndimage

from .matched_camera import project
from .matched_capture import STYLES, WINDOWS
from .swing_stage import BALL_RADIUS

WEIGHTS = np.asarray([0.2126, 0.7152, 0.0722])


def decode(path, camera, fps):
    """Validate the clock as well as the number and size of the decoded frames."""
    low, high = WINDOWS[fps]
    count = high - low + 1
    w, h = camera["width"], camera["height"]
    info = json.loads(
        subprocess.check_output(
            [
                "ffprobe",
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height:frame=pts_time",
                "-of",
                "json",
                str(path),
            ]
        )
    )
    (stream,) = info["streams"]
    pts = np.array([float(t["pts_time"]) for t in info["frames"]])
    if (
        (stream["width"], stream["height"]) != (w, h)
        or len(pts) != count
        or not np.allclose(pts, np.arange(count) / fps, atol=2e-6, rtol=0)
    ):
        raise ValueError(f"Unexpected raster or time grid in {path.name}")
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
            str(path),
            "-an",
            "-fps_mode",
            "passthrough",
            "-threads",
            "1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "pipe:1",
        ]
    )
    return np.frombuffer(data, np.uint8).reshape(count, h, w, 3)


def center(camera):
    return project(camera, [0.0, 0.0, BALL_RADIUS])


def signal(pixels, yellow):
    if yellow:
        return np.min(pixels[..., :2], axis=-1) - 0.7 * pixels[..., 2]
    return np.min(pixels, axis=-1)


def appearance(frames, expected, yellow):
    """Measure the connected patch above half its local contrast near the ball."""
    x, y = np.rint(expected).astype(int)
    frames = np.asarray(frames)
    r = 40
    if (
        frames.ndim != 4
        or frames.shape[-1] != 3
        or frames.dtype != np.uint8
        or len(frames) < 1
        or min(x, y, frames.shape[2] - x - 1, frames.shape[1] - y - 1) < r
    ):
        raise ValueError("Need an interior setup point and RGB frames")
    patch = frames[:, y - r : y + r + 1, x - r : x + r + 1].astype(np.float32)
    rows, cols = np.mgrid[-r : r + 1, -r : r + 1]
    dist = rows * rows + cols * cols
    ring = (dist >= 18**2) & (dist <= 36**2)
    base = np.median(patch, axis=0)
    mat = np.median(base[ring], axis=0)
    levels = signal(base, yellow)
    background = float(np.median(levels[ring]))
    peak = float(np.percentile(levels[dist <= 5**2], 80))
    if peak < background + 22:
        raise ValueError("Insufficient ball contrast at the projected position")
    threshold = (background + peak) / 2

    def find(field):
        labels, _ = ndimage.label((field >= threshold) & (dist <= 18**2))
        ids = np.unique(labels[dist <= 4**2])
        candidates = []
        for n in ids[ids > 0]:
            mask = labels == n
            a = int(mask.sum())
            if not 26 <= a <= 450 or np.max(dist[mask]) >= 16**2:
                continue
            u, v = cols[mask].mean(), rows[mask].mean()
            if np.hypot(u, v) > 6:
                continue
            candidates.append((x + u, y + v, 2 * np.sqrt(a / np.pi)))
        return candidates[0] if len(candidates) == 1 else None

    results = [find(field) for field in signal(patch, yellow)]
    measured = [p for p in results if p is not None]
    if len(measured) < len(frames) / 2:
        raise ValueError("Insufficient stationary ball coverage")
    u, v, diameter = np.median(measured, axis=0)
    return dict(
        u=float(u),
        v=float(v),
        diameter_px=float(diameter),
        luma=float(mat @ WEIGHTS),
        mat_rgb=mat.tolist(),
        coverage=len(measured),
        observations=len(frames),
        contrast_threshold=threshold,
    )


def foot_error(camera, marks):
    """RMS pixel distance for the two ankles and two toe bases at setup."""
    if len(marks) != 4:
        raise ValueError("Expected four foot landmarks")
    residuals = np.asarray([project(camera, xyz) - uv for xyz, uv, _ in marks])
    if residuals.shape != (4, 2) or not np.isfinite(residuals).all():
        raise ValueError("Invalid foot coordinates")
    return float(np.sqrt(np.mean(np.sum(residuals**2, axis=1))))


def measure(root, style, camera, feet=None):
    if style not in STYLES:
        raise ValueError("Unknown style")
    out = Path(root) / style
    meta = json.loads((out / "reference.json").read_text())
    marks = {}
    expected = center(camera)
    for key, f in [("phone", "Phone"), ("render", "Render")]:
        frames = decode(out / (f + ".mp4"), camera, 30)
        marks[key] = appearance(frames[4:34], expected, style in ("overcast", "olive"))
        del frames
    p, q = marks["phone"], marks["render"]
    result = dict(
        style=style,
        reference=meta["reference"],
        marker_s=meta["marker_s"],
        method="Median of successful pre-strike observations in frames 4 to 33. Local half-contrast diameter. The centre was fitted to this recording.",
        offset_px=float(np.hypot(p["u"] - q["u"], p["v"] - q["v"])),
        diameter_delta_px=q["diameter_px"] - p["diameter_px"],
        mat_luma_delta=q["luma"] - p["luma"],
        **marks,
    )
    if feet is not None:
        result["foot_rmse_px"] = foot_error(camera, feet)
    (out / "metrics.json").write_text(json.dumps(result, indent=2, allow_nan=False))
    return result
