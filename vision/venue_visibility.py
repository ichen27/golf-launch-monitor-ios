"""Paired Behind contrast diagnostic on the two original outdoor RTX passes.

Supply the coupled release, original frame root and a fresh output JSON path.
The known ball position and diameter are used only to measure image evidence.
Nothing in this module is a detector, a training example or a camera benchmark.
"""

import argparse
import json
from pathlib import Path

import numpy as np

from .omni_eval import fingerprint, preflight
from .omni_swing_capture import VIEWS, frame_name, load_scene, ticks
from .physics_review import REFERENCE_PASSES, validate
from .venue_replay import IMPACT, project

SIZE = (540, 960)
TRIALS = 32
WHITE_ELECTRONS = 4096
READ_NOISE = 2.5
FLOOR = 5.0
SEED = 122140
CONDITIONS = ("original", "daylight_noise", "dim_noise")
# Relative irradiances for backdrop and ball. None omits the sphere.
LIGHTS = {
    "day": (1, 1),
    "dim": (0.25, 0.25),
    "half_lit": (0.25, 0.5),
    "lit": (0.25, 1),
    "day_blank": (1, None),
    "dim_blank": (0.25, None),
}
ALBEDO = 0.8
SHUTTER_S = 0.001
BLUR_PX = 0.55


def expose(luma, gain, rng, trials):
    """Illustrative photon and read noise on approximately linearized luma.

    Treat the existing tone-mapped PNG as sRGB. This cannot recover clipped
    sky values or simulate a different light source on the ball.
    """
    return _sensor(_linear(luma), gain, rng, trials)


def _linear(luma):
    code = luma / 255.0
    return np.where(code < 0.04045, code / 12.92, ((code + 0.055) / 1.055) ** 2.4)


def _sensor(light, gain, rng, trials):
    shape = (trials,) + light.shape
    counts = rng.poisson(WHITE_ELECTRONS * gain * light, size=shape)
    noisy = np.clip((counts + rng.normal(0, READ_NOISE, shape)) / WHITE_ELECTRONS, 0, 1)
    out = np.where(noisy < 0.0031308, noisy * 12.92, 1.055 * noisy ** (1 / 2.4) - 0.055)
    return np.rint(255 * out)


def contrast(patches, dx, dy, radius):
    """Signed disc response at one target and the same subpixel control sites."""
    y, x = np.mgrid[-12:13, -12:13]
    d = np.hypot(x - dx, y - dy)
    weights = np.clip(radius + 0.5 - d, 0, 1)
    ring = (d >= radius + 1.5) & (d <= radius + 4.5)
    if not weights.any() or not ring.any():
        raise ValueError("Ball does not fit the diagnostic window")
    centre = (patches * weights).sum(axis=(-2, -1)) / weights.sum()
    return centre - np.median(patches[..., ring], axis=-1)


def measure(patches, dx, dy, radius):
    response = contrast(patches, dx, dy, radius)
    # Alternate same-row background probes for thresholding and false matches.
    fit, check = response[:, 1::2], response[:, 2::2]
    baseline = np.median(fit, axis=1)
    mad = np.median(np.abs(fit - baseline[:, None]), axis=1)
    threshold = np.maximum(FLOOR, 3 * 1.4826 * mad)
    delta = np.abs(response[:, 0] - baseline)
    false = np.abs(check - baseline[:, None]) >= threshold[:, None]
    return dict(
        contrast=float(np.median(delta)),
        threshold=float(np.median(threshold)),
        hit_fraction=float((delta >= threshold).mean()),
        control_hits=int(false.sum()),
        control_trials=int(false.size),
    )


def _strip(image, xy):
    x, y = np.rint(xy).astype(int)
    strip = image[y - 12 : y + 13, x - 72 : x + 73]
    if strip.shape != (25, 145):
        raise ValueError("Diagnostic strip outside frame")
    return strip, xy - [x, y]


def _probes(draws, delta, radius):
    # Keep the same fractional offset, local background and noise realization
    # wherever probes overlap. Only this strip of the frame needs simulation.
    left = np.arange(14, 61, 2)
    offsets = np.r_[0, -left, left]
    patches = np.lib.stride_tricks.sliding_window_view(draws, 25, axis=2)
    return measure(patches[:, :, offsets + 60].swapaxes(1, 2), *delta, radius)


def paired(image, xy, radius, rng):
    strip, delta = _strip(image, xy)
    results = {}
    for condition, gain in zip(CONDITIONS, [None, 1.0, 0.25]):
        draws = strip[None] if gain is None else expose(strip, gain, rng, TRIALS)
        results[condition] = _probes(draws, delta, radius)
    return results


def sphere_coverage(path, radii):
    """Integrate coverage and reflected light across each pixel and exposure."""
    # Each offset is relative to the nearest pixel at mid-exposure.
    if np.any(np.abs(path) + radii[:, None] > 8.5) or radii.min() <= 0:
        raise ValueError("Unexpected projected ball footprint")
    axis = np.arange(17 * 16) / 16 + 0.5 / 16 - 8.5
    coverage = np.zeros((17, 17))
    radiance = np.zeros_like(coverage)
    for (x, y), r in zip(path, radii, strict=True):
        u = (axis[None, :] - x) / r
        v = (axis[:, None] - y) / r
        rr = u * u + v * v
        z = np.sqrt(np.maximum(0, 1 - rr))
        # Uniform fill and a diffuse light coming from the upper left.
        lambert = np.clip(-0.36 * u - 0.48 * v + 0.8 * z, 0, 1)
        mask = rr <= 1
        reflected = ALBEDO * (0.5 + 0.5 * lambert) * mask
        coverage += mask.reshape(17, 16, 17, 16).mean(axis=(1, 3))
        radiance += reflected.reshape(17, 16, 17, 16).mean(axis=(1, 3))
    return coverage / len(path), radiance / len(path)


def controlled(image, xy, radii, rng):
    """Simulate local sensor readings on a common unmarked pre-strike plate."""
    import cv2

    mid = len(xy) // 2
    strip, delta = _strip(image, xy[mid])
    background = _linear(strip)
    coverage, radiance = sphere_coverage(xy - np.rint(xy[mid]), radii)
    results = {}
    for name, (scene_light, ball_light) in LIGHTS.items():
        linear = background * scene_light
        if ball_light is not None:
            # Occlusion removes the covered background before adding light.
            centre = linear[4:21, 64:81]
            centre[:] = centre * (1 - coverage) + radiance * ball_light
        blurred = cv2.GaussianBlur(linear, (5, 5), BLUR_PX)
        draws = _sensor(blurred, 1, rng, TRIALS)
        results[name] = _probes(draws, delta, radii[mid])
    return results


def club_overlap(stage, meshes, xy, radius):
    """Flag the moving shaft and head when they could mimic a tiny ball."""
    import cv2

    for mesh in meshes:
        transform = np.asarray(mesh.ComputeLocalToWorldTransform(0))
        points = np.asarray(mesh.GetPointsAttr().Get())
        world = points @ transform[:3, :3] + transform[3, :3]
        uv = project(stage, "Behind", world, SIZE)[0]
        hull = cv2.convexHull(np.float32(uv))
        if cv2.pointPolygonTest(hull, tuple(xy), True) >= -radius - 1:
            return True
    return False


def summarize(rows, condition):
    """Keep every time sample in the denominator, including club crossings."""
    hits = np.array(
        [not r["club_overlap"] and r[condition]["hit_fraction"] > 0.5 for r in rows]
    )
    late = np.array([r["ms"] >= 500 for r in rows])
    prefix = int(np.cumprod(hits).sum())
    return dict(
        hits=int(hits.sum()),
        frames=len(rows),
        continuous_from_launch_ms=rows[prefix - 1]["ms"] if prefix else 0,
        late_hits=int(hits[late].sum()),
        late_frames=int(late.sum()),
        control_hits=sum(r[condition]["control_hits"] for r in rows),
        control_trials=sum(r[condition]["control_trials"] for r in rows),
    )


def run(scenes, frames):
    from PIL import Image
    from pxr import Usd, UsdGeom

    receipt = preflight(scenes)
    frames = frames.resolve()
    result = dict(
        release=receipt["release"],
        camera="Behind",
        fps=30,
        independent_swings=1,
        measure="Contrast at known projected centre and radius. No detector or tracking inference.",
        exposure="Approximate linearization of tone-mapped luma. Dim is 0.25 times the light everywhere.",
        limitations="No new rendering, changing sky, auto-exposure or phone measurements. Noise trials repeat the same image.",
        criterion="Over half of trials exceed max(5 luma codes, 3 robust sigmas). Club overlaps count as misses. Prefix stops at first miss.",
        seed=SEED,
        trials=TRIALS,
        white_electrons=WHITE_ELECTRONS,
        read_noise_electrons=READ_NOISE,
        venues={},
        controlled_light=dict(
            purpose="Separate synthetic comparison only. Neither RTX observations nor training data.",
            model="White diffuse sphere on tick 4 background. Five shutter samples and 16 x 16 subpixel samples. Brightness varies independently for ball and scene.",
            assumptions="Fixed light on the ball throughout flight. No shadows cast onto the backdrop. Blank controls omit the ball. Same club exclusions and contrast criteria.",
            albedo=ALBEDO,
            shutter_seconds=SHUTTER_S,
            blur_sigma_px=BLUR_PX,
            scene_and_ball_irradiance=LIGHTS,
            venues={},
        ),
    )
    for venue, group in (("Fairway", "divot"), ("Range", "mats")):
        directory = frames / group
        if fingerprint(frames, directory.rglob("*.png")) != REFERENCE_PASSES[group]:
            raise ValueError(f"Expected original unmarked {group} frames")
        detail = group == "divot"
        validate(
            directory,
            receipt["rig"],
            [venue] if detail else ["Home", "Bay", "Range"],
            [*VIEWS, "Detail"] if detail else VIEWS,
            ticks(detail=detail),
        )
        stage = Usd.Stage.CreateInMemory()
        _, pose = load_scene(stage, scenes, venue)
        club = stage.GetPrimAtPath("/World/PlayerIron/Club")
        meshes = [UsdGeom.Mesh(m) for m in Usd.PrimRange(club) if m.IsA(UsdGeom.Mesh)]
        ball = stage.GetPrimAtPath("/World/ShotBall")
        with Image.open(directory / (venue + "-Behind") / frame_name(4)) as img:
            background = np.asarray(img.convert("L"))
        # Read the authored trajectory before pose() overrides the live stage.
        pos = ball.GetAttribute("xformOp:translate")
        times = [t for t in ticks() if t > IMPACT]
        offsets = 240 * SHUTTER_S * np.linspace(-0.4, 0.4, 5)
        paths = {t: np.array([pos.Get(float(t + dt)) for dt in offsets]) for t in times}
        rows = []
        simulations = []
        for t in times:
            pose(t)
            uv, radii, inside = project(stage, "Behind", paths[t], SIZE)
            # Keep the original per-frame projection independent of the
            # synthetic shutter and verify that the two paths agree.
            point, size, _ = project(stage, "Behind", np.asarray(pos.Get())[None], SIZE)
            xy, radius = point[0], size[0]
            if not np.allclose(xy, uv[2], rtol=0, atol=1e-6):
                raise ValueError("Live ball pose differs from shutter centre")
            if not inside.all() or ball.GetAttribute("visibility").Get() == "invisible":
                raise ValueError("Unexpected missing outdoor projection")
            with Image.open(directory / (venue + "-Behind") / frame_name(t)) as img:
                image = np.asarray(img.convert("L"))
            meta = dict(
                tick=t,
                ms=round((t - IMPACT) * 1000 / 240, 1),
                diameter_px=float(radius * 2),
                club_overlap=club_overlap(stage, meshes, xy, radius),
            )
            rows.append(
                dict(
                    **meta,
                    **paired(image, xy, radius, np.random.default_rng([SEED, t])),
                )
            )
            simulations.append(
                dict(
                    **meta,
                    **controlled(
                        background, uv, radii, np.random.default_rng([SEED, t, 1])
                    ),
                )
            )
        result["controlled_light"]["venues"][venue] = dict(
            summary={name: summarize(simulations, name) for name in LIGHTS},
            frames=simulations,
        )
        result["venues"][venue] = dict(
            summary={name: summarize(rows, name) for name in CONDITIONS},
            frames=rows,
        )
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("scenes", "frames", "output"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    report = run(args.scenes, args.frames)
    with args.output.open("x") as f:
        json.dump(report, f, indent=2, allow_nan=False)
        f.write("\n")
