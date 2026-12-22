"""Matched indoor views of the same plain, dimpled ball strikes. No phone recordings."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import subprocess
from pathlib import Path

import numpy as np

from vision.impact import direction, offset_strike
from vision.paired_contact import launch_values
from vision.scene import FPS, Camera, rotation, unit
from vision.shot_matrix import CLUBS, MatrixSwing

# Horizontal radius in metres, angle from behind, height above mat in metres.
VIEWS = {
    "range": (1.86, 18, 0.89),
    "raised": (1.86, 25, 1.10),
    "wide": (1.86, 45, 0.89),
    "middle": (1.86, 25, 0.89),
    "guide": (2.5, 45, 0.9),
    # Follow-up after the first five views. Keep eye and light fixed for
    # the paired shutter control. Only the integration interval changes.
    "narrow": (1.86, 12, 0.89),
    "far": (2.5, 18, 0.9),
    "far25": (2.5, 25, 0.9),
    "shutter": (1.86, 18, 0.89),
}
LEAD = 35
PLAIN = 6  # Dimple shader without ink, lines or optical dots.


class Impact(MatrixSwing):
    """Add a short, damped rotation from the off-center impulse to the swing arc."""

    def __init__(self, spec, twist):
        super().__init__(spec)
        self.twist = twist

    def head(self, t):
        center, r = super().head(t)
        if t > 0 and np.linalg.norm(self.twist) > 0:
            elapsed = -0.008 * np.expm1(-t / 0.008)
            r = rotation(unit(self.twist), np.linalg.norm(self.twist) * elapsed) @ r
        return center, r


def trial(i):
    seed = 14261000 + i
    rng = np.random.default_rng(seed)
    wood = i % 2 == 0
    club = "Driver" if wood else "7i"
    miss = i % 26 >= 24
    speed = rng.uniform(82, 110) if wood else rng.uniform(63, 90)
    attack = rng.uniform(-2, 5) if wood else rng.uniform(-7, -1)
    path = rng.uniform(-6, 6)
    loft = rng.uniform(10, 18) if wood else rng.uniform(20, 32)
    face = path + rng.uniform(-5, 5)
    side = rng.uniform(-18, 18)
    height = rng.uniform(-10, 10) if wood else rng.uniform(-6, 5)
    normal = direction(face, loft)
    toe = direction(face + 90, 0)
    vertical = np.cross(normal, toe)
    arm = (
        (0.04 if wood else 0.008) * normal
        + side * 0.001 * toe
        + (height * 0.001 - (0 if wood else 0.013)) * vertical
    )
    moments = [0.0003, 0.0003, 0.00045] if wood else [0.00025, 0.00009, 0.00024]
    v, w, _, twist = offset_strike(
        direction(path, attack) * speed * 0.44704,
        normal,
        CLUBS[club].mass,
        moments,
        arm,
        rng.uniform(0.72, 0.82),
        rng.uniform(0.14, 0.28),
    )
    shot = launch_values(v[None], w[None])[0].tolist()
    spec = dict(
        seed=seed,
        club=club,
        miss=miss,
        shot=shot,
        speed=speed,
        loft=loft,
        face=face,
        path=path,
        attack=attack,
        side=side,
        height=height,
        loss=1.0,
        length=CLUBS[club].length,
        tee=0.04 if wood else 0.002,
        wind=0.0,
        foam=False,
        grams=45.93,
    )
    return Impact(spec, twist if not miss else np.zeros(3)), spec


def setup(view, swing, rng):
    # A custom placement must not change the published panel or shutter control.
    distance, azimuth, height = VIEWS[view] if isinstance(view, str) else view
    a = np.deg2rad(azimuth)
    eye = np.array([-distance * np.cos(a), distance * np.sin(a), height])
    aim = np.array([0.72 * np.sin(a), 0, 0.37])
    focal = rng.uniform(665, 690)
    readout = rng.uniform(0.003, 0.00415)
    cam = Camera(eye, aim, focal, readout=readout)

    def pixel(xyz):
        x, y, _ = cam.project(xyz)
        return dict(x=x, y=y)

    c = dict(
        up=cam.matrix[:, 2].tolist(),
        focal=focal,
        height=height,
        tee=swing.origin[2] - swing.radius,
        k1=0.0,
        readout=readout,
        ball=pixel(swing.origin),
        target=pixel([1.7, 0, 0]),
    )
    return Camera(eye, aim, 2 * focal, 1920, 1080, readout=readout), c


def render(renderer, folder, i, view):
    import cv2

    from vision.color_scenes import appearance

    swing, spec = trial(i)
    seed = spec["seed"]
    rng = np.random.default_rng(seed + 900)
    cam, c = setup(view, swing, rng)
    phase = rng.random()
    dim = (i // 2) % 2 == 1
    long_exposure = dim != (view == "shutter")
    exposure = (
        rng.uniform(0.002, 0.0038) if long_exposure else rng.uniform(0.00025, 0.001)
    )
    appearance(renderer, "white", "dim" if dim else "day", rng)
    renderer.program["shaftLength"].value = spec["length"]
    renderer.program["clutterMode"].value = int((i // 4) % 3)
    cv2.setRNGSeed(seed)
    folder.mkdir(parents=True, exist_ok=False)
    (folder / "setup.json").write_text(
        json.dumps(dict(calibration=c, club="Driver" if not swing.club else "7 iron"))
    )
    command = [
        "ffmpeg",
        "-nostdin",
        "-loglevel",
        "error",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-s",
        "1920x1080",
        "-r",
        "240",
        "-i",
        "-",
        "-vf",
        "tpad=stop=30:stop_mode=clone,format=yuv420p",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-threads",
        "3",
        "-crf",
        "22",
        str(folder / "swing.mp4"),
    ]
    grain = np.empty((1080, 1920), np.uint8)
    with subprocess.Popen(command, stdin=subprocess.PIPE) as process:
        for k in range(-LEAD, 23):
            frame, _ = renderer.frame(
                cam,
                swing,
                (k + phase) / FPS,
                True,
                seed,
                exposure,
                7 if long_exposure else 4,
                marking=PLAIN,
            )
            cv2.GaussianBlur(frame, (5, 5), 1.0, dst=frame)
            cv2.randn(grain, 128, 6 if dim else 3)
            cv2.addWeighted(
                frame, 1, cv2.cvtColor(grain, cv2.COLOR_GRAY2RGB), 1, -128, dst=frame
            )
            process.stdin.write(frame)
        process.stdin.close()
        if process.wait():
            raise RuntimeError("Movie encoding failed")
    return dict(**spec, dim=dim, exposure=exposure, impact=(LEAD - phase) / FPS)


def main():
    import cv2

    from vision.scene import Renderer

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--start", type=int, default=0)
    parser.add_argument("--stop", type=int, default=52)
    parser.add_argument("--views", nargs="+", choices=VIEWS, default=list(VIEWS))
    args = parser.parse_args()
    cv2.setNumThreads(2)
    renderer = Renderer(1920, 1080, detailed=True)
    for i in range(args.start, args.stop):
        for view in args.views:
            name = f"{i:04d}-{view}"
            truth = render(renderer, args.root / "clips" / name, i, view)
            key = args.root / "answers" / (name + ".json")
            key.parent.mkdir(exist_ok=True)
            key.write_text(json.dumps(truth))
            print(name, flush=True)


if __name__ == "__main__":
    main()
