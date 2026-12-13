"""Matched native sensor windows. Training, development and evaluation use separate swings."""

import argparse
import copy
import time
from itertools import product
from pathlib import Path

import cv2
import numpy as np

from vision.impact import Delivery
from vision.scene import Camera, Renderer

RATES = (120, 240, 480, 960)
MODES = ("standard", "stripe", "dots")
START = {"train": 310000, "dev": 420000, "test": 530000}
POSES = (
    (0, 0.3, 2.5),
    (30, 0.3, 2.5),
    (45, 0.3, 2.5),
    (60, 0.3, 2.5),
    (45, 0.9, 2.5),
    (45, 0.3, 1.8),
    (45, 0.3, 3.2),
)


def camera(pose, scale, rate):
    angle, height, distance = pose
    a = np.deg2rad(angle)
    return Camera(
        np.array([-distance * np.cos(a), distance * np.sin(a), height]),
        np.array([0.0, 0.0, 0.25]),
        880.0 * scale,
        960 * scale,
        540 * scale,
        -0.035,
        0.52 / rate,
    )


def capture(renderer, cam, swing, t, indoor, seed, shutter, marking, xy, rng):
    corner = np.round(xy).astype(int)
    w, h = renderer.size
    image, _ = renderer.frame(
        cam, swing, t, indoor, seed, shutter, 5, crop=corner, marking=marking
    )
    frame = cv2.cvtColor(image, cv2.COLOR_RGB2GRAY)
    frame = cv2.GaussianBlur(frame, (5, 5), 0.78)
    noise = rng.normal(0, 4 if indoor else 2, frame.shape)
    frame = np.clip(frame + noise, 0, 255).astype("uint8")
    frame = cv2.imdecode(
        cv2.imencode(".jpg", frame, [cv2.IMWRITE_JPEG_QUALITY, 91])[1], 0
    )
    x, y = corner
    frame[:, : max(0, -x)] = 0
    frame[: max(0, -y)] = 0
    frame[:, max(0, cam.width - x) :] = 0
    frame[max(0, cam.height - y) :] = 0
    return frame


def observe(cam, t, point):
    now = t
    for _ in range(5):
        x, y, d = cam.project(point(now))
        now = t + cam.readout * ((y + 0.5) / cam.height - 0.5)
    return np.array([x, y, d, now])


def club_burst(renderer, swing, seed, pose, rate, indoor, shutter, rng):
    cam = camera(pose, 1, rate)
    # Fixed window relative to a marked resting ball. The sampling interval is
    # held near 4 ms at higher rates, including one final pre-contact frame.
    times = (
        -(
            rng.uniform(0.70, 1.15)
            + np.arange(2 if rate == 120 else 4, -1, -1) * max(1, rate // 240)
        )
        / rate
    )
    ball = cam.project(swing.origin)[:2]
    corner = np.round(ball - [230, 94]).astype(int)
    frames = []
    centers = []
    for t in times:
        assert t + 0.5 * (cam.readout + shutter) < 0
        frames.append(
            capture(renderer, cam, swing, t, indoor, seed, shutter, 0, corner, rng)
        )
        centers.append(observe(cam, t, lambda u: swing.head(u)[0])[:2] - corner)
    return dict(
        images=np.array(frames),
        times=times,
        center=np.array(centers),
        origin=corner,
        ball=ball,
        goal=np.array(swing.metrics),
    )


def spin_burst(renderer, swing, seed, pose, rate, indoor, shutter, rng, scale, mode):
    cam = camera(pose, scale, rate)
    frames = []
    tracks = []
    times = []
    first = rng.uniform(0.003, 0.005)
    for j in range(7):
        t = first + j / rate
        if t + 0.5 * (cam.readout + shutter) > 0.057:
            break
        if indoor and swing.pose(t + (cam.readout + shutter) / 2)[0][0] > 2.47:
            break
        u, v, d, now = observe(cam, t, lambda s: swing.pose(s)[0])
        if min(u, v, cam.width - u, cam.height - v) < 0.55 * d:
            break
        # Conditional optical experiment. Simulate imperfect localization and
        # size rather than supplying exact ball geometry or orientation.
        center = np.array([u, v]) + rng.normal(0, 0.5, 2)
        diameter = d * rng.uniform(0.97, 1.03)
        corner = np.round(center - 55.5).astype(int)
        img = capture(renderer, cam, swing, t, indoor, seed, shutter, mode, corner, rng)
        frames.append(img)
        tracks.append([*center, diameter, *(center - corner)])
        times.append(t)
    # The launch fitter would supply the direction. Approximate its uncertainty.
    v = swing.samples[1] - swing.origin
    angles = np.rad2deg([np.arctan2(v[1], v[0]), np.arcsin(v[2] / np.linalg.norm(v))])
    return dict(
        images=np.array(frames),
        times=np.array(times),
        track=np.array(tracks),
        angles=angles + rng.normal(0, 1, 2),
        goal=np.array(swing.spin),
    )


def configs(index, split):
    rng = np.random.default_rng(START[split] + index + 70000)
    if split == "train":
        yield (
            (rng.uniform(0, 65), rng.uniform(0.23, 1.0), rng.uniform(1.75, 3.25)),
            int(rng.choice(RATES)),
            int(rng.choice([2, 4])),
            int(rng.integers(1, 4)),
            rng.choice([0.0002, 0.0008]),
        )
        return
    # Cross the camera formats and markings at one shared pose for each
    # strike, then vary only pose and exposure against a common reference.
    for rate, scale, mode in product(RATES, (2, 4), (1, 2, 3)):
        yield POSES[2], rate, scale, mode, 0.0002
    for pose in POSES:
        for shutter in [0.0002, 0.0008]:
            if pose != POSES[2] or shutter != 0.0002:
                yield pose, 240, 2, 3, shutter


def generate(folder, split, count):
    if not 1 <= count <= 10000:
        raise ValueError("Invalid strike count")
    folder.mkdir(parents=True, exist_ok=False)
    cv2.setNumThreads(1)
    club = Renderer(320, 160, True)
    # A single OpenGL context is shared by both window sizes.

    spin = copy.copy(club)
    spin.size = (112, 112)
    spin.target = club.ctx.simple_framebuffer(spin.size, components=4)
    start = time.time()
    for i in range(count):
        seed = START[split] + i
        indoor = bool(i % 2)
        swing = Delivery(seed)
        done = set()
        for j, (pose, rate, scale, mode, shutter) in enumerate(configs(i, split)):
            meta = dict(seed=seed, indoor=indoor, pose=pose, rate=rate, shutter=shutter)
            key = (pose, rate, shutter)
            if key not in done:
                done.add(key)
                data = club_burst(
                    club,
                    swing,
                    seed,
                    pose,
                    rate,
                    indoor,
                    shutter,
                    np.random.default_rng(seed),
                )
                np.savez(folder / f"club-{i:04}-{j:02}.npz", **meta, **data)
            rng = np.random.default_rng(seed + 1)
            data = spin_burst(
                spin, swing, seed, pose, rate, indoor, shutter, rng, scale, mode
            )
            np.savez(
                folder / f"spin-{i:04}-{j:02}.npz",
                **meta,
                **data,
                scale=scale,
                mode=mode,
            )
        if i % 10 == 0 or i == count - 1:
            print(split, i + 1, round(time.time() - start, 1), flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("split", choices=START)
    p.add_argument("count", type=int)
    a = p.parse_args()
    generate(a.folder, a.split, a.count)
