"""Measure and reproduce a local, display-referred response on sharp RTX frames.

Use a stationary white ball and representative turf at the actual sensor scale.
Measurements include phone processing and encoding. They cannot isolate the
optical PSF or intrinsic read noise. Fit once at address and keep the same
response for all moving frames.
"""

import argparse
import json
import subprocess
from pathlib import Path

import numpy as np


def _rgb(image):
    if (
        not isinstance(image, np.ndarray)
        or image.dtype != np.uint8
        or image.ndim != 3
        or image.shape[-1] != 3
        or min(image.shape[:2]) < 96
    ):
        raise ValueError("Expected an RGB uint8 frame of at least 96 x 96 pixels")
    return image


def _region(image, center_xy):
    x, y = np.asarray(center_xy, dtype=float)
    h, w = image.shape[:2]
    if not (48 <= x <= w - 48 and 48 <= y <= h - 48):
        raise ValueError("Resting center must be at least 48 pixels from the edge")
    cx, cy = round(float(x)), round(float(y))
    r = min(112, cx, cy, w - cx, h - cy)
    return image[cy - r : cy + r, cx - r : cx + r, :].astype(np.float32)


def _luma(rgb):
    return rgb[:, :, 0] * 0.2126 + rgb[:, :, 1] * 0.7152 + rgb[:, :, 2] * 0.0722


def _edge(y):
    """Robust 20–80% width of radial edge transitions around the ball."""
    import cv2

    center = len(y) // 2
    a = np.arange(48) * np.pi / 24
    r = np.arange(0, 32, 0.25)
    xy = center + np.stack([np.cos(a), np.sin(a)])[:, :, None] * r
    rays = cv2.remap(y, *xy.astype(np.float32), cv2.INTER_LINEAR)
    # Measure each spoke against its own local background. Reject tangents
    # obscured by a stand, reflections or excessively weak edge contrast.
    light = np.median(rays[:, :13], axis=1)
    dark = np.median(rays[:, 100:], axis=1)
    contrast = light - dark
    frac = (rays - dark[:, None]) / np.maximum(1, contrast[:, None])

    def crossing(q):
        k = np.argmax(frac < q, axis=1).clip(1)
        row = np.arange(len(k))
        step = frac[row, k - 1] - frac[row, k]
        alpha = np.clip((frac[row, k - 1] - q) / np.maximum(step, 1e-6), 0, 1)
        return (k - 1 + alpha) * 0.25

    hi, mid, lo = [crossing(q) for q in (0.8, 0.5, 0.2)]
    good = (contrast > 14) & (hi >= 2) & (mid >= 4) & (lo <= 24) & (lo > hi)
    if good.sum() < 16:
        raise ValueError(
            "Need a clearly visible, stationary white ball at native scale"
        )
    return float(np.median(mid[good])), float(np.median((lo - hi)[good]))


def _static(crop):
    r = len(crop) // 2
    v, u = np.ogrid[-r:r, -r:r]
    distance2 = u * u + v * v
    luma = _luma(crop)
    radius, width = _edge(luma)
    return dict(
        background_rgb=np.median(crop[distance2 >= 32**2], axis=0).tolist(),
        ball_rgb=np.median(crop[distance2 <= (radius * 0.5) ** 2], axis=0).tolist(),
        radius_px=radius,
        edge_width_px=width,
    )


def _noise(delta):
    """Temporal differences on quiet tiles away from the club and ball."""
    delta = delta - np.median(delta)
    n = len(delta) // 16
    tiles = delta[: n * 16, : n * 16].reshape(n, 16, n, 16).transpose(0, 2, 1, 3)
    side = np.arange(n) * 16 + 7.5 - len(delta) / 2
    outer = tiles[side[:, None] ** 2 + side[None, :] ** 2 > 35**2]
    centered = outer - np.mean(outer, axis=(1, 2), keepdims=True)
    power = np.mean(centered**2, axis=(1, 2))
    quiet = (np.abs(outer.mean(axis=(1, 2))) < 3) & (power <= np.percentile(power, 80))
    if quiet.sum() < 4:
        raise ValueError("Need stable background tiles at address")
    var = power[quiet].mean()
    c = centered[quiet]
    cov = ((c[:, 1:] * c[:, :-1]).mean() + (c[:, :, 1:] * c[:, :, :-1]).mean()) / 2
    return float(np.sqrt(var / 2)), float(np.clip(cov / max(1e-6, var), 0, 1))


def _median(rows):
    return {key: np.median([a[key] for a in rows], axis=0).tolist() for key in rows[0]}


def measure(frames, center_xy):
    """Return local RGB, edge spread and temporal noise at one address.

    The iterator contains consecutive unrotated, decoded frames. Give a native
    sensor coordinate in pixels. Convert half-size setup marks before use.
    """
    crops = []
    noise = []
    levels = []
    shape = None
    for frame in frames:
        image = _rgb(frame)
        if shape is not None and shape != image.shape:
            raise ValueError("Changed frame shape")
        shape = image.shape
        crop = _region(image, center_xy)
        if crops:
            noise.append(_noise(_luma(crop) - _luma(crops[-1])))
        crops.append(crop)
        levels.append(float(np.median(_luma(crop))))
    if len(crops) < 3:
        raise ValueError("Supply at least three successive resting frames")
    sigma, corr = np.median(noise, axis=0)
    # Common-mode even/odd exposure modulation can survive indoor capture.
    # Estimate from a short 240 fps burst. Do not equate it to sensor grain.
    flicker = abs(np.median(levels[::2]) - np.median(levels[1::2])) / 2
    return dict(
        **_static(np.median(crops, axis=0)),
        alternating_luma=float(flicker),
        noise_sigma=float(sigma),
        noise_correlation=float(corr),
    )


def _lut(source, target):
    curves = []
    # Piecewise color anchors retain black and white. Bound the correction to
    # avoid fitting a wholly different material by crushing the midtones.
    for c in range(3):
        x = np.array([source["background_rgb"][c], source["ball_rgb"][c]])
        t = np.array([target["background_rgb"][c], target["ball_rgb"][c]])
        if not np.isfinite([x, t]).all() or np.min([x, t]) < 0 or np.max([x, t]) > 255:
            raise ValueError("RGB anchors must lie in 0 to 255")
        if x[1] - x[0] < 8:
            # In a color channel with little contrast, use just the turf anchor.
            x, t = x[:1], t[:1]
        y = x + np.clip(t - x, -64, 64)
        i = (x > 0) & (x < 255)
        knots = np.r_[0, x[i], 255]
        values = np.maximum.accumulate(np.r_[0, y[i], 255])
        curves.append(np.interp(np.arange(256), knots, values))
    return np.rint(np.array(curves).T).astype(np.uint8).reshape(256, 1, 3)


def _detail(rgb, gain):
    """Bound edge enhancement to 12 display levels and leave quiet pixels alone."""
    import cv2

    y = cv2.cvtColor(rgb, cv2.COLOR_RGB2GRAY)
    residual = cv2.subtract(y, cv2.GaussianBlur(y, (0, 0), 1.4), dtype=cv2.CV_16S)
    delta = np.rint(gain * np.clip(residual, -12, 12)).astype(np.int16)
    delta[np.abs(residual) < 3] = 0
    return cv2.add(rgb, cv2.merge([delta] * 3), dtype=cv2.CV_8U)


def fit_response(sharp_rgb, center_xy, target):
    """Fit once using the original sharp, unoccluded render at address."""
    import cv2

    crop = _region(_rgb(sharp_rgb), center_xy)
    source = _static(crop)
    lut = _lut(source, target)
    mapped = cv2.LUT(crop.astype(np.uint8), lut)
    width = _edge(_luma(mapped))[1]
    noise = float(target["noise_sigma"])
    rho = float(target["noise_correlation"])
    expected = float(target["edge_width_px"])
    if not (
        0 <= noise <= 64
        and 0 <= rho <= 1
        and 0 < expected <= 22
        and 0 <= target.get("alternating_luma", 0) <= 32
    ):
        raise ValueError("Invalid measured response")
    # The 20–80 edge distance of a Gaussian step is 1.683 standard deviations.
    # If the rendered edge is too soft, fit a single bounded detail gain.
    blur = min(3.0, np.sqrt(max(0, expected**2 - width**2)) / 1.683)
    gain = 0.0
    if width > expected + 0.15:
        best = abs(width - expected)
        for amount in (0.25, 0.5, 0.75, 1.0):
            estimate = _edge(_luma(_detail(mapped, amount)))[1]
            if abs(estimate - expected) < best:
                best, gain = abs(estimate - expected), amount
    return dict(
        source=source, target=target, blur_sigma_px=float(blur), detail_gain=gain
    )


def apply_response(rgb, profile, *, seed, frame):
    """Apply a fixed response, correlated grain and optional exposure flicker.

    Pass a 240 Hz sensor tick as frame, including skipped ticks. Use a single
    nonnegative seed per sequence so the nominal flicker phase is stable.
    """
    import cv2

    if (
        any(
            isinstance(x, bool) or not isinstance(x, (int, np.integer))
            for x in (frame, seed)
        )
        or seed < 0
    ):
        raise ValueError("Use an integer sensor tick and a nonnegative integer seed")
    seed, frame = int(seed), int(frame)
    target = profile["target"]
    blur = float(profile["blur_sigma_px"])
    gain = float(profile.get("detail_gain", 0))
    sigma = float(target["noise_sigma"])
    rho = float(target["noise_correlation"])
    flicker = float(target.get("alternating_luma", 0))
    if not (
        0 <= blur <= 3
        and 0 <= gain <= 1
        and 0 <= sigma <= 64
        and 0 <= rho <= 1
        and 0 <= flicker <= 32
    ):
        raise ValueError("Invalid response profile")
    lut = _lut(profile["source"], target)
    if flicker >= 0.5:
        offset = round(flicker) * (-1 if (seed + frame) % 2 else 1)
        lut = np.clip(lut.astype(np.int16) + offset, 0, 255).astype(np.uint8)
    out = cv2.LUT(_rgb(rgb), lut)
    if blur > 0.15:
        out = cv2.GaussianBlur(out, (0, 0), blur)
    elif gain > 0:
        out = _detail(out, gain)
    if sigma < 0.08:
        return out
    rng = np.random.default_rng([seed, frame] if frame >= 0 else [seed, -frame, 1])
    delta = rng.standard_normal(out.shape[:2], dtype=np.float32)
    if rho > 0.05:
        # Gaussian-filtered white noise has lag-one correlation exp(-1/(4s²)).
        scale = min(2.0, 0.5 / np.sqrt(-np.log(min(rho, 0.999))))
        delta = cv2.GaussianBlur(delta, (0, 0), scale)
        delta /= max(delta.std(), 1e-5)
    delta *= sigma
    return cv2.add(out, cv2.merge((delta, delta, delta)), dtype=cv2.CV_8U)


def _decode(item):
    """Decode eight full-scale 256px address crops from a 1080p movie."""
    x, y = item["center_xy"]
    left, top = 2 * round((x - 128) / 2), 2 * round((y - 128) / 2)
    if not (0 <= left <= 1920 - 256 and 0 <= top <= 1080 - 256):
        raise ValueError("Capture needs a 256 px address region")
    start = float(item["start_s"])
    if not np.isfinite(start) or start < 0:
        raise ValueError("Invalid pre-contact frame time")
    movie = str(item["movie"])
    dims = (
        subprocess.check_output(
            [
                "ffprobe",
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height",
                "-of",
                "csv=p=0",
                movie,
            ]
        )
        .strip()
        .splitlines()
    )
    if not dims or dims[0].rstrip(b",") != b"1920,1080":
        raise ValueError("Expected a native 1920 × 1080 movie")
    cmd = [
        "ffmpeg",
        "-nostdin",
        "-v",
        "error",
        "-xerror",
        "-threads",
        "1",
        "-filter_threads",
        "1",
        "-ss",
        str(start),
        "-noautorotate",
        "-i",
        movie,
        "-map",
        "0:v:0",
        "-vf",
        f"crop=256:256:{left}:{top}",
        "-frames:v",
        "8",
        "-fps_mode",
        "passthrough",
        "-threads",
        "1",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "pipe:1",
    ]
    pixels = np.frombuffer(subprocess.check_output(cmd), dtype=np.uint8)
    if pixels.size != 8 * 256 * 256 * 3:
        raise ValueError("Incomplete calibration window")
    return measure(pixels.reshape(8, 256, 256, 3), (x - left, y - top))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "manifest",
        type=Path,
        help="Private JSON array of development rows with movie, center_xy (native) and start_s",
    )
    parser.add_argument(
        "output", type=Path, help="Portable aggregate target for one camera and venue"
    )
    args = parser.parse_args()
    rows = json.loads(args.manifest.read_text())
    if (
        not isinstance(rows, list)
        or not rows
        or len({r["movie"] for r in rows}) != len(rows)
    ):
        raise ValueError("Supply distinct development movies from one setup")
    target = _median([_decode(r) for r in rows])
    with args.output.open("x") as f:
        json.dump(target, f, allow_nan=False, indent=2)
        f.write("\n")


if __name__ == "__main__":
    main()
