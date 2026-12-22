"""Matched native sensor windows. Training, development and evaluation use separate swings."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import copy
import json
import time
from itertools import product
from pathlib import Path

import cv2
import numpy as np

from vision.curriculum import VIDEO, require_count, scenario, verify_row
from vision.scene import Camera, Renderer
from vision.scene_coverage import configure
from vision.shot_matrix import MatrixSwing

RATES = (120, 240, 480, 960)
MODES = ("standard", "stripe", "dots")
START = {s: VIDEO["motion-" + s] for s in ("train", "dev", "test")}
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
    net = getattr(swing, "net", None)
    cutoff = (
        (net or (5.1 if indoor else float("inf")))
        if net is not None
        else (2.5 if indoor else float("inf"))
    )
    for j in range(7):
        t = first + j / rate
        if t + 0.5 * (cam.readout + shutter) > 0.057:
            break
        if (
            swing.pose(t + (cam.readout + shutter) / 2)[0][0]
            + getattr(swing, "radius", 0.03)
            >= cutoff
        ):
            break
        u, v, d, now = observe(cam, t, lambda s: swing.pose(s)[0])
        d *= getattr(swing, "radius", 0.021335) / 0.021335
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


def configurations(i, split, matched):
    options = list(configs(i, split))
    for j, config in enumerate(options):
        if matched or j == i % len(options):
            yield j, config


def checked_bursts(folder, prefix, *, training):
    """Account for every source swing and camera, even on an optical no-read."""
    with (folder / "coverage.json").open() as file:
        manifest = json.load(file)
    split = manifest["split"]
    count = manifest["count"]
    require_count(count, images=True)
    if split not in (("train",) if training else ("dev", "test")):
        raise ValueError("Motion split mismatch")
    if prefix not in ("club", "spin") or count > 10000:
        raise ValueError("Invalid motion manifest")
    paths = []
    for i in range(count):
        seed = START[split] + i
        done = set()
        row = scenario("motion-" + split, seed)
        goal = (
            [row["speed"] * row["loss"], row["path"], row["attack"]]
            if prefix == "club"
            else row["shot"][3:]
        )
        for j, (pose, rate, scale, mode, shutter) in configurations(
            i, split, manifest["matched"]
        ):
            key = (pose, rate, shutter)
            if prefix == "club" and key in done:
                continue
            done.add(key)
            path = folder / f"{prefix}-{i:04}-{j:02}.npz"
            if not path.is_file():
                raise ValueError(f"Incomplete motion split: missing {path.name}")
            with np.load(path, allow_pickle=False) as z:
                verify_row(json.loads(str(z["scenario"])), "motion-" + split, seed)
                if (
                    int(z["seed"]) != seed
                    or not np.allclose(z["goal"], goal)
                    or not np.allclose(z["pose"], pose)
                    or int(z["rate"]) != rate
                    or float(z["shutter"]) != shutter
                    or bool(z["indoor"]) != row["inside"]
                    or len(z["images"]) != len(z["times"])
                    or not len(z["times"])
                    or (
                        prefix == "spin"
                        and (int(z["scale"]) != scale or int(z["mode"]) != mode)
                    )
                ):
                    raise ValueError(f"Incorrect camera or target for {path.name}")
            paths.append(path)
    if set(paths) != set(folder.glob(prefix + "-*.npz")):
        raise ValueError("Unexpected motion files")
    return paths


def generate(folder, split, count, *, matched=False):
    require_count(count, images=True)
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
        row = scenario("motion-" + split, seed)
        configure(club, row, np.random.default_rng(seed + 300))
        indoor = row["inside"]
        swing = MatrixSwing(row)
        done = set()
        for j, (pose, rate, scale, mode, shutter) in configurations(i, split, matched):
            meta = dict(
                seed=seed,
                indoor=indoor,
                pose=pose,
                rate=rate,
                shutter=shutter,
                scenario=json.dumps(row),
            )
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

    (folder / "coverage.json").write_text(
        json.dumps(dict(split=split, count=count, matched=matched))
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("split", choices=START)
    p.add_argument("count", type=int)
    p.add_argument(
        "--matched",
        action="store_true",
        help="Cross every evaluation strike with every camera setting",
    )
    a = p.parse_args()
    generate(a.folder, a.split, a.count, matched=a.matched)
