"""Rendered pose check using the separate MatrixSwing and optics.frag geometry.

Run python -m vision.pose_synthetic with the vision dependencies and OpenGL.
All conditions share the same images and known calibration. The label is the
sampled contact in the renderer face frame. This tests pose only, not spin.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import json

import numpy as np

from vision.club_pose import fit
from vision.club_template import estimate
from vision.contrast import BurstCamera
from vision.scene import Camera, Renderer
from vision.shot_matrix import MatrixSwing, sample

SEED = 87032161
CLUBS = ("7i", "PW", "Driver")


def render(index, renderer):
    import cv2

    from vision.color_scenes import appearance

    seed = SEED + index
    club = CLUBS[index % 3]
    kind = ["full", "heel", "toe", "high-face", "low-face"][(index // 3) % 5]
    repeat = index // 15
    scene = sample(club, kind, seed)
    rng = np.random.default_rng(seed + 297)
    inside = repeat in (1, 2)
    appearance(renderer, "white", "warm" if inside else "day", rng)
    for key, value in dict(
        shaftLength=scene["length"],
        woodScale=1.0,
        usePlate=False,
        putter=False,
        venue=0,
        surfaceKind=0,
        netDistance=0.0,
        clutterMode=0,
    ).items():
        renderer.program[key].value = value
    swing = MatrixSwing(scene)
    azimuth = np.deg2rad(rng.uniform(20, 46))
    distance = rng.uniform(2.15, 2.65)
    eye = np.r_[
        distance
        * np.array([-np.cos(azimuth), (1 if repeat >= 2 else -1) * np.sin(azimuth)]),
        rng.uniform(0.73, 0.95),
    ]
    cam = Camera(
        eye,
        np.array([0.25, 0.0, 0.35]),
        rng.uniform(1310.0, 1410.0),
        1920,
        1080,
        readout=rng.uniform(0.002, 0.00416),
    )
    ball = cam.project(swing.origin)[:2]
    xy = np.clip(
        np.rint(ball).astype(int) - [460, 325],
        0,
        [1920, 1080] - np.array(renderer.size),
    )
    times = np.arange(-4, 5) / 240 + rng.uniform(-0.5, 0.5) / 240
    exposure = rng.uniform(0.00045, 0.0018)
    images = []
    for t in times:
        rgb, _ = renderer.frame(
            cam, swing, t, inside, seed % 100000, exposure, 5, crop=xy
        )
        gray = cv2.cvtColor(rgb, cv2.COLOR_RGB2GRAY)
        gray = cv2.GaussianBlur(gray, (5, 5), 0.95)
        gray = np.clip(
            gray.astype("float32") + rng.normal(0, 3, gray.shape), 0, 255
        ).astype("uint8")
        images.append(gray)
    cfg = dict(
        focal=cam.focal / 2,
        rotation=cam.matrix.T.tolist(),
        height_above_tee=cam.eye[2] - scene["tee"],
        readout=cam.readout,
        club_mph=scene["speed"],
        wood=club == "Driver",
        ball=((ball - 0.5) / 2.0).tolist(),
    )
    return (
        cfg,
        np.array(images),
        times,
        xy,
        np.array(scene["shot"][:3]),
        [scene["side"], scene["height"]],
    )


def predict(index, cfg, images, times, origin, launch):
    """Independent Gaussian perturbations apply only to the noisy prior run."""
    cam = BurstCamera(
        cfg["focal"], np.array(cfg["rotation"]), cfg["height_above_tee"], cfg["readout"]
    )
    out = {}
    for name in ("known", "noisy", "gain", "difference", "difference_noisy"):
        speed = cfg["club_mph"]
        t = times.copy()
        x = launch.copy()
        frames = images
        if name.endswith("noisy"):
            rng = np.random.default_rng(87051199 + index)
            x += rng.normal(size=3) * [1.5, 0.7, 0.5]
            t -= rng.normal() * 0.0005
            speed += rng.normal() * 5
        elif name == "gain":
            # Sensitivity to absolute brightness, not a new sample.
            frames = np.clip(images.astype("float32") * 1.6, 0, 255).astype("uint8")
        pose = fit(
            cam,
            cfg["ball"],
            frames,
            t,
            origin,
            x,
            speed,
            cfg["wood"],
            known_family=True,
            difference=name.startswith("difference"),
        )
        out[name] = pose.parameters[:2] * 1000 if pose is not None else [np.nan, np.nan]
    out["template"] = estimate(images, times, cfg, origin)[:2]
    return out


def summarize(truth, prediction):
    """Score paired reads only. A withheld location does not pass either limit."""
    valid = np.isfinite(prediction).all(axis=1)
    error = np.abs(truth[valid] - prediction[valid])

    def mae(values):
        return np.abs(values).mean(0).round(3).tolist() if len(values) else None

    return dict(
        attempts=len(truth),
        reads=int(valid.sum()),
        mae_mm=mae(error),
        paired_center_mae_mm=mae(truth[valid]),
        within_5mm_both=int((error <= 5).all(1).sum()),
    )


def benchmark():
    import cv2

    cv2.setNumThreads(1)
    renderer = Renderer(860, 520, detailed=True)
    labels = []
    runs = []
    for i in range(60):
        *inputs, label = render(i, renderer)
        runs.append(predict(i, *inputs))
        labels.append(label)
    truth = np.array(labels)
    estimates = {name: np.array([row[name] for row in runs]) for name in runs[0]}
    estimates["center"] = np.zeros_like(truth)
    results = {}
    for key, rows in [("all", slice(None))] + [
        (name, slice(k, None, 3)) for k, name in enumerate(CLUBS)
    ]:
        results[key] = {
            name: summarize(truth[rows], pred[rows]) for name, pred in estimates.items()
        }
    return dict(
        seed=SEED,
        shots=len(truth),
        frame_rate=240,
        units=["heel_to_toe_mm", "height_mm"],
        common_inputs="Renderer calibration, ball position and club family",
        known="Pose with renderer launch, club speed and timing",
        noisy="Independent Gaussian SD 1.5 mph, 0.7 deg elevation, 0.5 deg direction, 5 mph club speed, 0.5 ms timing",
        gain="Known inputs with grayscale multiplied by 1.6 and clipped after rendering",
        difference="Known inputs with motion gradients in place of a bright highlight",
        difference_noisy="Motion gradients with the same noisy inputs",
        template="2D template with renderer club speed and timing",
        center="Always predict the renderer face origin",
        results=results,
    )


if __name__ == "__main__":
    print(json.dumps(benchmark(), indent=2, allow_nan=False))
