"""Compare decoded RGB clips at Dimple's 960×540 analysis raster.

Camera settings and image statistics come from separate sources. No chart,
edge sweep or raw sensor data is assumed. See docs/OMNI-LENS.md.
"""

import argparse
import json
import subprocess
from pathlib import Path

import numpy as np

from .omni_phone import PhoneProfile

HEIGHT, WIDTH, FRAMES = 540, 960, 16


def matched_profile(**overrides):
    """Use the observed rear-camera mode with unknown corrections disabled."""
    parameters = dict(
        width=WIDTH,
        height=HEIGHT,
        focal_px=677.2726912522646,
        exposure_s=0.000999,
        iso=3432,
        fps=240,
        observation_count=14,
        readout_s=0.0,
        k1=0.0,
        blur_sigma_px=0.0,
        rgb_gain=(1.0, 1.0, 1.0),
    )
    if overrides.keys() & {
        "width",
        "height",
        "focal_px",
        "exposure_s",
        "iso",
        "fps",
        "observation_count",
    }:
        raise ValueError("Use PhoneProfile for a different recording mode")
    return PhoneProfile(**(parameters | overrides))


def native_capture(plan):
    """Request the full phone raster for the same physical field of view.

    Reuse the normalized camera transform, poses and exposure times. Only
    matched plans can be promoted. Original pixel labels remain at 960x540.
    """
    cam = plan["camera"]
    p = plan["phone"]
    if (
        (cam["width"], cam["height"]) != (WIDTH, HEIGHT)
        or p["width"] != WIDTH
        or p["height"] != HEIGHT
        or cam["focal"] != p["focal_px"]
    ):
        raise ValueError("Expected matching half-resolution cameras")
    if p["blur_sigma_px"] != 0 or p["k1"] != 0:
        raise ValueError("Use a matched profile without assumed blur or distortion")
    lens = dict(plan["scene"]["camera"], focal=cam["focal"] * 2)
    return dict(
        plan,
        scene=dict(plan["scene"], camera=lens),
        camera=dict(cam, width=2 * WIDTH, height=2 * HEIGHT, focal=cam["focal"] * 2),
        phone=dict(p, width=2 * WIDTH, height=2 * HEIGHT, focal_px=p["focal_px"] * 2),
    )


def _edge_widths(image):
    """Pool strong isolated transitions over horizontal and vertical transects."""
    profiles = []
    for raster in (image, image.T):
        lines = raster[::4]
        # Center each 14-pixel profile on a local maximum of the first difference.
        slopes = np.abs(np.diff(lines, axis=1))
        mid = slopes[:, 6:-6]
        rows, starts = np.nonzero(
            (mid >= 8) & (mid > slopes[:, 5:-7]) & (mid >= slopes[:, 7:-5])
        )
        profiles.append(lines[rows[:, None], starts[:, None] + np.arange(14)])
    profiles = np.concatenate(profiles)
    left, right = profiles[:, :3], profiles[:, -3:]
    a, b = left.mean(axis=1), right.mean(axis=1)
    valid = (
        (np.abs(a - b) >= 40)
        & (np.ptp(left, axis=1) <= 8)
        & (np.ptp(right, axis=1) <= 8)
    )
    normalized = (profiles[valid] - a[valid, None]) / (b - a)[valid, None]
    # Require one dominant crossing without strong texture or ringing.
    keep = (
        (np.diff(normalized, axis=1).min(axis=1) >= -0.10)
        & (normalized[:, 6] <= 0.5)
        & (normalized[:, 7] >= 0.5)
        & (normalized[:, 0] < 0.1)
        & (normalized[:, -1] > 0.9)
    )
    normalized = normalized[keep]

    def crossing(level):
        after = np.argmax(normalized >= level, axis=1)
        rows = np.arange(len(after))
        lower = normalized[rows, after - 1]
        upper = normalized[rows, after]
        return after - 1 + (level - lower) / (upper - lower)

    return crossing(0.9) - crossing(0.1)


def _flat_variation(y):
    """RMS temporal difference / sqrt(2) on low-texture 16×16 tiles."""
    tiles = y[:, :528].reshape(FRAMES, 33, 16, 60, 16)
    means = tiles.mean(axis=(2, 4))
    eligible = (
        (tiles.std(axis=(2, 4)).max(axis=0) <= 4)
        & (means.min(axis=0) >= 16)
        & (means.max(axis=0) <= 235)
        & (np.ptp(means, axis=0) <= 6)
    )
    diffs = np.diff(tiles, axis=0)
    return np.sqrt((diffs * diffs).mean(axis=(0, 2, 4)) * 0.5)[eligible]


def measure_rgb(rgb):
    """Measure a 16-frame, 960×540, top-down RGB uint8 window."""
    rgb = np.asarray(rgb)
    if rgb.dtype != np.uint8 or rgb.shape != (FRAMES, HEIGHT, WIDTH, 3):
        raise ValueError("Expected 16×540×960×3 RGB uint8")
    y = np.einsum("...c,c->...", rgb, np.array([0.2126, 0.7152, 0.0722], np.float32))
    quantiles = np.percentile(y[0], [5, 50, 95])
    edges = _edge_widths(y[0])
    flat = _flat_variation(y)
    return dict(
        luma_median=float(quantiles[1]),
        luma_p95_minus_p05=float(quantiles[2] - quantiles[0]),
        edge_width_p50_px=float(np.median(edges)) if len(edges) >= 32 else None,
        flat_temporal_p50=float(np.median(flat)) if len(flat) >= 32 else None,
        edge_count=len(edges),
        flat_tile_count=len(flat),
    )


def _decode(path):
    """Decode the first 16 frames at the half-resolution analysis raster."""
    cmd = [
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
        "-map",
        "0:v:0",
        "-frames:v",
        str(FRAMES),
        "-an",
        "-vf",
        "scale=960:540:flags=area",
        "-fps_mode",
        "passthrough",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "pipe:1",
    ]
    data = subprocess.run(cmd, capture_output=True, check=True, timeout=30).stdout
    return np.frombuffer(data, dtype=np.uint8).reshape(FRAMES, HEIGHT, WIDTH, 3)


# Across clips, each entry is (minimum, median, maximum). These describe
# one development setup. No threshold here determines whether a render passes.
REFERENCE = {
    "luma_median": (104.111, 108.300, 117.323),
    "luma_p95_minus_p05": (194.256, 196.084, 198.662),
    "edge_width_p50_px": (2.298, 2.515, 2.686),
    "flat_temporal_p50": (0.315, 0.356, 0.811),
}


def compare(decoded_rgb):
    """Return signed candidate-minus-reference differences, with missing coverage."""
    measured = measure_rgb(decoded_rgb)
    delta = {
        key: None if measured[key] is None else measured[key] - values[1]
        for key, values in REFERENCE.items()
    }
    return dict(
        measured=measured,
        delta_from_median=delta,
        reference_clips=14,
        reference_min_median_max=REFERENCE.copy(),
    )


def development_summary(root):
    """Recheck the recording-mode aggregate without returning paths or identifiers."""
    rows = []
    for case in sorted(Path(root).rglob("case.json")):
        if json.loads(case.read_text()).get("split") not in (
            "dev",
            "private development",
        ):
            continue
        record = json.loads(case.with_name("shot.json").read_text())
        cap = record["capture"]
        if (
            cap.get("camera") != "Back Camera"
            or cap.get("demo")
            or (cap["width"], cap["height"], cap["fps"], cap["iso"], cap["exposure"])
            != (1920, 1080, 240, 3432, 0.000999)
            or not np.isclose(
                record["calibration"]["focal"], matched_profile().focal_px
            )
        ):
            continue
        rows.append(measure_rgb(_decode(case.with_name("swing.mov"))))
    if not rows:
        raise ValueError("No matching development clips")
    stats = {}
    for key in rows[0]:
        values = [r[key] for r in rows if r[key] is not None]
        stats[key] = dict(
            count=len(values),
            min_median_max=np.percentile(values, [0, 50, 100]).tolist()
            if values
            else None,
        )
    return dict(clips=len(rows), metrics=stats)


def main():
    parser = argparse.ArgumentParser(
        description="Compare phone-raster image statistics."
    )
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument(
        "--decoded", type=Path, help="Decoded RGB .npy from vision.omni_phone"
    )
    group.add_argument("--development", type=Path, help="Development-only capture root")
    args = parser.parse_args()
    if args.decoded:
        report = compare(np.load(args.decoded, allow_pickle=False))
    else:
        report = development_summary(args.development)
    print(json.dumps(report, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
