"""Grounded artificial turf and camera response for the matched range study.

Fit on frames 4–18 of the four development pairs. Report on frames 19–33 of
the same shots, after encoding. The profiles contain summary values only.
The 240 Hz files reuse those profiles as hypotheses without a high-speed
phone reference. Existing shutter integration is preserved.
"""

import argparse
import json
from pathlib import Path

import numpy as np
from scipy.ndimage import gaussian_filter, map_coordinates

from .matched_camera import rays
from .matched_measure import WEIGHTS, appearance, center, decode
from .matched_venue import PADS
from .omni_phone import _codec

CRF = 14
FIT = slice(4, 19)
CHECK = slice(19, 34)


def _texture(camera, style, seed, bounds):
    """Back-project the pixel centres and sample a seeded field in mat metres."""
    if style not in PADS:
        raise ValueError("Unknown practice bay")
    if bounds is None:
        a, b, left, right, _ = PADS[style]
        # Station Y points left. Camera world Y points right.
        bounds = (a, b, -right, -left)
    lo, hi, near, far = bounds
    eye = np.asarray(camera["eye"], float)
    matrix = np.asarray(camera["matrix"], float)
    if (
        not np.isfinite(bounds).all()
        or lo >= hi
        or near >= far
        or eye.shape != (3,)
        or not np.isfinite(eye).all()
        or eye[2] <= 0
        or matrix.shape != (3, 3)
        or not np.allclose(matrix @ matrix.T, np.eye(3), atol=1e-5)
    ):
        raise ValueError("Expected a bounded mat and an above-ground camera")
    w, h = camera["width"], camera["height"]
    v, u = np.indices((h, w))
    offset = (np.asarray((w, h)) - 1) / 2
    principal = np.asarray(camera.get("principal", offset), float)
    if principal.shape != (2,) or not np.isfinite(principal).all():
        raise ValueError("Invalid principal point")
    uv = np.stack((u, v), axis=-1) + (offset - principal)
    directions = rays(uv, (w, h), camera["focal"]) @ matrix
    t = -eye[2] / np.minimum(directions[..., 2], -1e-6)
    x, y = (eye[:2] + directions[..., :2] * t[..., None]).transpose(2, 0, 1)
    distance = np.minimum(np.minimum(x - lo, hi - x), np.minimum(y - near, far - y))
    ok = (directions[..., 2] < -1e-6) & (distance > 0)
    if not ok.any():
        return None
    yy, xx = np.nonzero(ok)
    rect = (slice(yy.min(), yy.max() + 1), slice(xx.min(), xx.max() + 1))
    x, y = x[ok], y[ok]
    rng = np.random.default_rng(seed)

    def sample(dx, dy):
        tile = rng.standard_normal((512, 512), dtype=np.float32)
        return map_coordinates(tile, [x / dx, y / dy], order=1, mode="grid-wrap")

    # Yarn bunches, longer seams and broad irregular wear, anchored to the mat.
    fibres = sample(0.004, 0.003)
    clumps = sample(0.016, 0.008)
    wear = sample(0.066, 0.043)
    undulation = np.sin(2 * np.pi * (y / 0.022 + 0.055 * wear))
    variation = 1.35 * fibres + 0.54 * clumps + 0.25 * wear + 0.12 * undulation
    amount = np.zeros((h, w), np.float32)
    amount[ok] = np.minimum(distance[ok] / 0.012, 1.0)
    plane = np.zeros_like(amount)
    plane[ok] = np.clip(variation, -3.25, 3.25)
    return rect, plane[rect], amount[rect]


def _sensor(frames, texture, profile, seed):
    import cv2

    rgb = np.asarray(profile["mat_rgb"], np.float32)
    shift = np.asarray(profile["adjust_rgb"], np.float32)
    amp, noise, sigma = (float(profile[k]) for k in ("contrast", "noise", "sigma"))
    if (
        rgb.shape != (3,)
        or shift.shape != (3,)
        or not np.isfinite([*rgb, *shift]).all()
        or np.min(rgb) < 0
        or np.max(rgb) > 255
        or not (0 <= amp <= 32 and 0 <= noise <= 6 and 0.1 <= sigma <= 1.4)
        or np.max(np.abs(shift)) > 20
    ):
        raise ValueError("Invalid response profile")
    rng = np.random.default_rng(seed)
    out = np.empty_like(frames)
    for i, frame in enumerate(frames):
        image = frame.astype(np.float32)
        if texture is not None:
            rect, field, alpha = texture
            roi = image[rect]
            # Avoid adding mat texture to the ball, equipment and golfer.
            # A smooth chromaticity and luminance gate approximates occlusion.
            scale = (roi.sum(axis=-1) + 1) / (rgb.sum() + 1)
            diff = np.max(np.abs(roi - scale[..., None] * rgb), axis=-1)
            mask = (
                alpha
                * np.clip((26 - diff) / 15, 0, 1)
                * np.clip((0.42 - np.abs(scale - 1)) / 0.20, 0, 1)
            )
            reflectance = field * amp / max(float(rgb @ WEIGHTS), 50)
            roi += mask[..., None] * (reflectance[..., None] * roi + shift)
        # Small symmetric optical footprint. No resampling of coordinates.
        image = cv2.GaussianBlur(image, (5, 5), sigma)
        if noise:
            # Signal-dependent shot component and a floor for the read noise.
            luma = cv2.cvtColor(image, cv2.COLOR_RGB2GRAY)
            factor = np.sqrt(0.24 + np.maximum(luma, 0) / 140)
            image += (
                rng.standard_normal(luma.shape, dtype=np.float32) * factor * noise
            )[..., None]
        np.clip(image, 0, 255, out=image)
        out[i] = np.rint(image).astype(np.uint8)
    return out


def finish(frames, camera, style, profile, seed=0, bounds=None):
    """Finish synthetic N×H×W RGB8, retaining dimensions and exposure timing.

    Supply a profile from the development report. For another camera use the
    camera's intrinsic and extrinsic fields in matched_camera format and the
    surface extent (minimum X, maximum X, minimum Y, maximum Y) in metres.
    Camera may also provide principal=[cx,cy] in crop pixels. For a different
    synthetic mat set mat_rgb in a copy of the profile to its base RGB level.
    """
    frames = np.asarray(frames)
    if (
        frames.ndim != 4
        or not frames.size
        or frames.dtype != np.uint8
        or frames.shape[1:] != (camera["height"], camera["width"], 3)
    ):
        raise ValueError("Need camera-aligned RGB8 frames")
    return _sensor(frames, _texture(camera, style, seed, bounds), profile, seed + 1)


def _patch(frames, xy):
    x, y = np.rint(xy).astype(int)
    if (
        min(x, y, frames.shape[2] - x - 1, frames.shape[1] - y - 1) < 42
        or len(frames) < 2
    ):
        raise ValueError("Expected an interior ball and at least two frames")
    return frames[:, y - 42 : y + 43, x - 42 : x + 43]


def _features(frames, xy):
    """Spatial residual and temporal step in the same ring as the baseline."""
    patch = _patch(frames, xy)
    luma = patch @ WEIGHTS
    y, x = np.mgrid[-42:43, -42:43]
    ring = (x * x + y * y >= 18**2) & (x * x + y * y <= 36**2)
    high = luma - gaussian_filter(luma, (0, 1.4, 1.4))
    changes = np.abs(np.diff(luma, axis=0)[:, ring]).mean(axis=1)
    return dict(
        # The lower decile minimizes contamination from passing shafts and
        # moving shadows. Report the untrimmed change alongside this estimate.
        quiet=float(np.quantile(changes, 0.10)),
        spatial=float(np.median(np.abs(high[:, ring]))),
        temporal=float(changes.mean()),
        rgb=np.median(patch[:, ring], axis=(0, 1)).tolist(),
    )


def fit(phone, render, camera, style, seed):
    """Calibrate only on the designated initial window of the development pair."""
    xy = center(camera)
    target = _features(phone[FIT], xy)
    source = _features(render[FIT], xy)
    # Probe the actual codec on a local 128px sensor window. The camera centre
    # is unchanged by the crop. No reference pixels enter the generator.
    x, y = np.rint(xy).astype(int)
    if min(x, y, camera["width"] - x, camera["height"] - y) < 64:
        raise ValueError("Need 64px calibration margin")
    crop = (slice(y - 64, y + 64), slice(x - 64, x + 64))
    texture = _texture(camera, style, seed, None)
    if texture is None:
        raise ValueError("No practice mat in calibration view")
    rect, field, alpha = texture
    masks = []
    for channel in field, alpha:
        plane = np.zeros((camera["height"], camera["width"]), np.float32)
        plane[rect] = channel
        masks.append(plane[crop])
    chip = render[(FIT, *crop)]
    surface = ((slice(None), slice(None)), *masks)
    diff = target["spatial"] ** 2 - source["spatial"] ** 2
    profile = dict(
        mat_rgb=source["rgb"],
        adjust_rgb=np.clip(np.subtract(target["rgb"], source["rgb"]), -14, 14).tolist(),
        contrast=min(28, 2.6 * np.sqrt(max(diff, 0))),
        noise=min(2, 0.6 + target["quiet"]),
        sigma=0.54 if diff < 0 else 0.40,
    )
    best = None
    for _ in range(8):
        trial = _sensor(chip, surface, profile, seed + 1)
        stats = _features(_codec(trial, 30, CRF), [64, 64])
        ds = target["spatial"] - stats["spatial"]
        dt = target["quiet"] - stats["quiet"]
        objective = abs(ds) + 0.65 * abs(dt)
        if best is None or objective < best[0]:
            best = objective, profile.copy()
        profile["contrast"] = float(np.clip(profile["contrast"] + 2.0 * ds, 0, 28))
        profile["noise"] = float(np.clip(profile["noise"] + 0.7 * dt, 0.25, 4))
        if profile["contrast"] == 0:
            profile["sigma"] = float(np.clip(profile["sigma"] - 0.24 * ds, 0.33, 0.72))
    response = best[1]
    # Local encoding underestimates visible noise in a larger inter-frame
    # stream. Limit extra noise to one code value at working exposure. This
    # also bounds how much motion can leak into the estimated sensor floor.
    response["noise"] = min(1.0, response["noise"])
    return response


def run(study, out):
    import cv2

    cv2.setNumThreads(1)
    cameras = json.loads((study / "cameras.json").read_text())
    out.mkdir(parents=True, exist_ok=False)
    report = {}
    for index, style in enumerate(PADS):
        camera = cameras[style]
        src = study / style
        dest = out / style
        dest.mkdir()
        seed = 71230 + index
        phone = decode(src / "Phone.mp4", camera, 30)
        render = decode(src / "Render.mp4", camera, 30)
        profile = fit(phone, render, camera, style, seed)
        record = dict(
            profile=profile,
            seed=seed,
            crf=CRF,
            fit_frames=[4, 18],
            check_frames=[19, 33],
        )
        for name, clip in [("phone", phone), ("render", render)]:
            record[name] = _features(clip[CHECK], center(camera))
        del clip, phone
        for fps, filename in [(30, "Finished.mp4"), (240, "Fast.mp4")]:
            frames = render if fps == 30 else decode(src / "Fast.mp4", camera, 240)
            clean = finish(frames, camera, style, profile, seed)
            del frames
            _codec(clean, fps, CRF, mp4=dest / filename)
            del clean
            final = decode(dest / filename, camera, fps)
            if fps == 30:
                record["finished"] = _features(final[CHECK], center(camera))
                yellow = style in ("olive", "overcast")
                a, b = [
                    appearance(f[CHECK], center(camera), yellow)
                    for f in (render, final)
                ]
                record["geometry"] = dict(
                    before=a,
                    after=b,
                    shift_px=float(np.hypot(a["u"] - b["u"], a["v"] - b["v"])),
                )
                del render
            del final
        print(style, json.dumps(record), flush=True)
        report[style] = record
        (dest / "report.json").write_text(json.dumps(record, indent=2, allow_nan=False))
    (out / "report.json").write_text(json.dumps(report, indent=2, allow_nan=False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("study", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    run(args.study, args.output)
