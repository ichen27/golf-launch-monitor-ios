"""Build a controlled exposure comparison from a single 240 Hz iron delivery."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import numpy as np

from .omni_exposure import schedule
from .omni_phone import PhoneCamera, PhoneProfile, _codec

# Azimuth, altitude, sun, dome and colour temperature. Relative RTX intensities.
LIGHTS = {
    "sun": [292, 56, 1300, 640, 5550],
    "morning": [221, 22, 1650, 470, 4050],
    "overcast": [260, 58, 0, 1120, 6900],
    "backlit": [93, 29, 1950, 540, 4780],
    "shade": [115, 66, 110, 710, 7200],
}
# Exposure and total top-to-bottom readout in units of the observed exposure.
MODES = {"baseline": (1, 0), "short": (0.5, 0), "long": (2, 0), "rolling": (1, 1)}
FPS = 240
FRAMES = 25
SAMPLES = 8


def plan_for(prescription):
    """Copy only the camera values needed by the synthetic renderer."""
    c = prescription["camera"]
    p = prescription["phone"]
    basis = np.asarray(c["matrix"])
    eye = np.asarray(c["eye"])
    exposure = float(p["exposure_s"])
    if (
        (c["width"], c["height"], p["fps"]) != (960, 540, FPS)
        or eye.shape != (3,)
        or not np.isfinite(eye).all()
        or eye[2] <= 0
        or basis.shape != (3, 3)
        or not np.allclose(basis @ basis.T, np.eye(3), atol=1e-6)
        or np.linalg.det(basis) < 0
        or not 0 < c["focal"] < 1e5
        or not np.isclose(c["focal"], p["focal_px"])
        or not 0 < 2 * exposure <= 1 / FPS
    ):
        raise ValueError(
            "Expected a landscape 240 Hz camera and a half-resolution pinhole"
        )
    camera = {k: c[k] for k in ("width", "height", "eye", "matrix", "focal")}
    offsets, _ = schedule(c["height"], 2 * exposure, 0, SAMPLES)
    return dict(
        camera=camera,
        fps=FPS,
        frames=FRAMES,
        impact_index=FRAMES // 2,
        offsets_s=offsets.tolist(),
        lights=LIGHTS,
        shutter={
            name: dict(exposure_s=e * exposure, readout_s=r * exposure)
            for name, (e, r) in MODES.items()
        },
    )


def row_weights(offsets, height, exposure, readout):
    """Exact overlap of each finite shutter interval with shared render bins."""
    offsets = np.asarray(offsets, float)
    if (
        offsets.shape != (SAMPLES,)
        or exposure <= 0
        or height < 1
        or not np.isfinite([exposure, readout]).all()
    ):
        raise ValueError("Invalid timing")
    step = offsets[1] - offsets[0]
    if not step > 0 or not np.allclose(
        offsets, (np.arange(SAMPLES) - 3.5) * step, atol=1e-12, rtol=0
    ):
        raise ValueError("Expected centered uniform times")
    center = readout * ((np.arange(height) + 0.5) / height - 0.5)
    start = np.maximum(offsets - step / 2, center[:, None] - exposure / 2)
    end = np.minimum(offsets + step / 2, center[:, None] + exposure / 2)
    weights = np.maximum(end - start, 0) / exposure
    if not np.allclose(weights.sum(axis=1), 1, rtol=0, atol=1e-9):
        raise ValueError("Shutter exceeds available render interval")
    return weights


def verify_capture(plan, capture, light):
    """Reject incomplete captures, probes, wrong cameras and shuffled times."""
    from .range_capture import requests

    if (
        capture.get("plan") != plan
        or capture.get("probe") is not False
        or (capture.get("width"), capture.get("height"))
        not in ((960, 540), (1920, 1080))
        or capture.get("renderer") != "PathTracing"
    ):
        raise ValueError("Expected a matching full RTX capture")
    expected = requests(plan, capture["shot"])
    found = [
        (r["sample"], r["key"])
        for r in capture["records"]
        if r["light"] == light and not r["overview"]
    ]
    if found != expected:
        raise ValueError(f"Missing or mismatched shutter samples for {light}")


def check_ball(rgb, camera, shot, key):
    """Check a well-separated orange ball in the sharp image against its pose."""
    from .range_labels import project
    from .swing_stage import ball_position

    origin = np.array(shot["ball_m"], float)
    origin[1] = 0
    point = (ball_position(shot, key) - origin)[[0, 2, 1]]
    expected, _ = project(camera, point)
    x, y = np.rint(expected).astype(int)
    crop = rgb[y - 12 : y + 13, x - 12 : x + 13].astype(np.int16)
    if crop.shape != (25, 25, 3):
        raise ValueError("Expected an in-frame ball checkpoint")
    yy, xx = np.where(crop[:, :, 0] - crop[:, :, 1:].max(2) > 50)
    if len(xx) < 15:
        raise ValueError(f"No orange ball near the projected position at key {key}")
    center = [x - 12 + np.mean(xx), y - 12 + np.mean(yy)]
    error = float(np.linalg.norm(center - expected))
    if error > 2:
        raise ValueError(f"Ball and pose differ by {error:.2f} pixels at key {key}")
    return error


def acquire(plan, source, dest, light):
    """Reuse the same eight sharp times for four counterfactual camera exposures."""
    from PIL import Image

    c = plan["camera"]
    expected = plan_for(
        {
            "camera": c,
            "phone": {
                "exposure_s": plan["shutter"]["baseline"]["exposure_s"],
                "focal_px": c["focal"],
                "fps": FPS,
            },
        }
    )
    if plan != expected or light not in plan["lights"]:
        raise ValueError("Plan and acquisition disagree")
    capture = json.loads((source / "complete.json").read_text())
    verify_capture(plan, capture, light)
    seed = 7620 + list(LIGHTS).index(light)
    views = {}
    for mode, shutter in plan["shutter"].items():
        profile = PhoneProfile(
            width=960,
            height=540,
            focal_px=c["focal"],
            fps=FPS,
            samples=SAMPLES,
            **shutter,
            rgb_gain=(1, 1, 1),
            blur_sigma_px=0.38,
            k1=0,
            shot_sigma=0.008,
            read_sigma=0.001,
        )
        phone = PhoneCamera(profile, seed=seed)
        weights = row_weights(
            plan["offsets_s"], c["height"], profile.exposure_s, profile.readout_s
        )
        phone.weights = weights.T.astype(np.float32)[:, :, None, None]
        views[mode] = phone, []
    for i in range(FRAMES):
        images = []
        for j in range(SAMPLES):
            with Image.open(source / light / f"{i:02d}-{j}.png") as f:
                images.append(np.asarray(f.convert("RGB")))
        # Test actual pixels before and after contact. A plausible manifest
        # does not reveal a previous transform arriving one update late.
        if i in (0, plan["impact_index"] + 5):
            for j, rgb in enumerate(images):
                key = (
                    capture["shot"]["impact"]
                    + i
                    - plan["impact_index"]
                    + plan["fps"] * plan["offsets_s"][j]
                )
                check_ball(rgb, c, capture["shot"], key)
        for phone, frames in views.values():
            frames.append(phone.frame(images))
    for mode, (phone, frames) in views.items():
        out = dest / f"{light}-{mode}"
        out.mkdir(parents=True, exist_ok=False)
        rgb = np.array(frames)
        decoded = _codec(rgb, FPS, 16, mp4=out / "clip.mp4")
        if (
            decoded.shape != rgb.shape
            or len({im.tobytes() for im in decoded}) != FRAMES
        ):
            raise ValueError("Unexpected frame count or duplicate decoded frames")
        print(out.name, np.mean(decoded).round(1), flush=True)


def main():
    a = argparse.ArgumentParser(description=__doc__)
    a.add_argument("source", type=Path)
    a.add_argument("output", type=Path)
    a.add_argument(
        "--frames",
        type=Path,
        help="RTX capture root. Omit to create a plan from a camera prescription.",
    )
    a.add_argument("--light", choices=list(LIGHTS))
    args = a.parse_args()
    source = json.loads(args.source.read_text())
    if args.frames is None:
        with args.output.open("x") as f:
            json.dump(plan_for(source), f, indent=2, allow_nan=False)
    else:
        for name in [args.light] if args.light else LIGHTS:
            acquire(source, args.frames, args.output, name)


if __name__ == "__main__":
    main()
