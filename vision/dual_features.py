"""Measure contact and launch features in a short, user-localized impact window."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import json
from pathlib import Path

import numpy as np
from scipy.optimize import least_squares

from flight import RADIUS
from vision.dual_data import SHAPE, TICKS
from vision.shot_matrix import CLUBS


def read_window(path):
    import cv2

    frames = cv2.imread(str(path.with_suffix(".jpg")), cv2.IMREAD_GRAYSCALE)
    if frames is None or frames.shape != (len(TICKS) * SHAPE[0], SHAPE[1]):
        raise ValueError("Incomplete camera burst")
    return json.loads(path.read_text()), frames.reshape(len(TICKS), *SHAPE)


def candidate_path(rows, address, size):
    """Prefer a run moving away from the resting ball. Keep short side-on tracks."""
    rest = []
    for frame in rows[:5]:
        useful = [
            p[:3] for p in frame if np.linalg.norm(address - p[:2]) < 5 and p[3] > 0.18
        ]
        if useful:
            rest.append(useful[0])
    center = np.median(rest, axis=0)[:2] if rest else address
    paths = []
    still = 0
    for i, frame in enumerate(rows):
        if i < 5:
            continue
        if i >= len(rows) - 4 and any(
            p[3] > 0.32 and np.linalg.norm(center - p[:2]) < 2.5 for p in frame
        ):
            still += 1
        extra = []
        for x, y, d, p, *_ in frame:
            delta = np.array([x, y]) - center
            r = np.linalg.norm(delta)
            if not (
                0.4 * size < d < 1.53 * size
                and p >= 0.18
                and r > max(3, size * 0.52)
                and delta[1] < 0.35 * r
            ):
                continue
            history, weight = [], 0
            for chain, score in paths:
                j, u, v, _, _ = chain[-1]
                gap = i - j
                prev = np.array([u, v]) - center
                leg = np.linalg.norm(prev)
                if gap > 3 or leg >= r - 0.4 or r - leg > 130 * gap or score <= weight:
                    continue
                if (
                    delta @ prev < 0
                    or abs(prev[0] * delta[1] - prev[1] * delta[0]) / r > 4.25
                ):
                    continue
                if len(chain) > 1:
                    k, a, b, *_ = chain[-2]
                    error = np.linalg.norm(
                        np.array([x - u, y - v]) / gap
                        - np.array([u - a, v - b]) / (j - k)
                    )
                    if error > max(6, (r - leg) * 0.38):
                        continue
                history, weight = chain, score
            extra.append(([*history, (i, x, y, d, p)], weight + p + 0.25))
        paths.extend(extra)
    best = max(paths, key=lambda row: row[1], default=([], 0))[0]
    if still >= 3 or len(best) < 2 or best[0][0] > 9:
        return None
    return np.array(best)


def launch(meta, path):
    # Perspective fit with an explicit scan direction and depth from apparent size.
    vertical = meta["mode"] == "portrait"
    screen = np.array([540, 960] if vertical else [960, 540])
    focal = meta["focal"]
    m = np.asarray(meta["matrix"])
    ball = np.array([0, 0, RADIUS + (0.035 if meta["club"] == "Driver" else 0)])
    start = m @ (ball - np.array(meta["eye"]))
    uv = path[:, 1:3] + np.array(meta["offset"]) + 0.5
    row = 0.5 - uv[:, 0] / screen[0] if vertical else uv[:, 1] / screen[1] - 0.5
    times = path[:, 0] + 240 * meta["scan"] * row
    offset = (uv - screen / 2) * [1, -1]
    initial = start[:2] * focal / start[2]
    travel = np.linalg.norm(offset - initial, axis=1)
    rate = (travel[-1] - travel[0]) / (times[-1] - times[0])
    frame = np.clip(times[0] - travel[0] / max(rate, 1.0), 4.6, 7.4)
    last = max(times[-1] - frame, 0.45) / 240
    speed = (offset[-1] - initial) / focal * start[2] / last
    vel = m.T @ np.r_[speed, 0]
    guess = np.clip(
        [vel[0] if vertical else max(10, vel[0] * 2.5), 0, vel[2], frame],
        [2, -30, -6, 4.5],
        [95, 30, 60, 7.5],
    )

    def residual(p):
        dt = (times[:, None] - p[3]) / 240
        v = p[:3]
        # Short-flight drag expansion over at most 42 ms.
        pos = (dt * (1 - 0.003 * np.linalg.norm(v) * dt)) * v
        pos[:, 2] -= 4.903325 * dt[:, 0] ** 2
        view = start + pos @ m.T
        proj = focal * view[:, :2] / view[:, 2:]
        diam = 2 * RADIUS * focal / view[:, 2]
        return np.r_[(proj - offset).ravel(), (diam - path[:, 3]) * 0.88, p[1] * 0.045]

    fit = least_squares(
        residual,
        guess,
        bounds=([0.01, -40, -9, 4.4], [110, 40, 70, 7.6]),
        max_nfev=17,
        loss="soft_l1",
        f_scale=0.65,
    )
    x, y, z, when = fit.x
    return np.array(
        [
            np.linalg.norm(fit.x[:3]) / 0.44704,
            np.degrees(np.arctan2(z, np.hypot(x, y))),
            np.degrees(np.arctan2(y, x)),
            when,
            np.mean(np.abs(fit.fun)),
            len(path),
            rate,
            *(offset[-1] - initial) / last,
            travel[-1],
            np.mean(path[:, 4]),
            path[0, 3],
            path[-1, 3],
        ]
    )


def club_pixels(frames, address, diameter):
    """Motion silhouette near the ground, including its slope, spread and centroid."""
    import cv2

    x, y = address
    top = max(0, int(y - 5 * diameter))
    base = min(SHAPE[0], int(y + 2.8 * diameter))
    roi = frames[:, top:base]
    background = np.median(roi[[0, 1, -2, -1]], axis=0).astype(np.uint8)
    result = []
    for image in roi[2:10]:
        change = cv2.absdiff(image, background)
        bw = cv2.threshold(change, 27, 255, cv2.THRESH_BINARY)[1]
        bw = cv2.morphologyEx(bw, cv2.MORPH_OPEN, np.ones((3, 3), np.uint8))
        # Remove the stationary address patch without assuming a club trajectory.
        cv2.circle(
            bw,
            (int(round(x)), int(round(y - top))),
            max(2, round(0.55 * diameter)),
            0,
            -1,
        )
        count, labels, stats, _ = cv2.connectedComponentsWithStats(bw)
        if count <= 1:
            result.extend([0.0] * 10)
            continue
        k = 1 + stats[1:, 4].argmax()
        yy, xx = np.nonzero(labels == k)
        edge = int(yy.max())
        keep = yy > edge - 1.45 * diameter
        a = (xx[keep] - x) / diameter
        b = (yy[keep] + top - y) / diameter
        result.extend(
            [
                a.mean(),
                b.mean(),
                a.std(),
                b.std(),
                np.mean((a - a.mean()) * (b - b.mean())),
                a.min(),
                a.max(),
                b.max(),
                len(a) / diameter**2,
                image[yy, xx].mean() / 255.0,
            ]
        )
    return np.array(result)


def extract(meta, frames, reader):
    if frames.shape != (len(TICKS), *SHAPE) or frames.dtype != np.uint8:
        raise ValueError("Expected an upright grayscale window")
    if meta["mode"] not in ("portrait", "horizontal"):
        raise ValueError("Unknown recording setup")
    if meta.get("station", "rear") != (
        "trailArm" if meta["mode"] == "portrait" else "rear"
    ):
        raise ValueError("Wrong camera station")
    candidates = reader(frames)
    if len(candidates) != len(frames):
        raise ValueError("Detector did not return every frame")
    club = CLUBS[meta["club"]]
    address = np.asarray(meta["address"])
    diameter = meta["focal"] * 2 * RADIUS / np.linalg.norm(meta["eye"])
    path = candidate_path(candidates, address, diameter)
    if path is None:
        return None
    geometry = launch(meta, path)
    head = club_pixels(frames, address, diameter)
    return np.r_[
        geometry,
        club.loft,
        club.length,
        club.mass,
        meta["scan"],
        meta["exposure"],
        diameter,
        head,
    ]


def extract_folder(source, destination, weights, device="cpu"):
    import time

    import cv2

    from vision.dual_ball import BallReader

    cv2.setNumThreads(1)
    reader = BallReader(weights, device)
    destination.mkdir(parents=True, exist_ok=True)
    files = sorted(Path(source).glob("*.json"))
    if not files:
        raise ValueError("No inputs")
    for n in range(0, len(files), 8):
        batch = files[n : n + 8]
        start = time.monotonic()
        inputs = [read_window(file) for file in batch]
        guesses = reader.batch([frames for _, frames in inputs])
        results = []
        for (meta, frames), guess in zip(inputs, guesses, strict=True):
            results.append(extract(meta, frames, lambda _, rows=guess: rows))
        elapsed = (time.monotonic() - start) / len(batch)
        for file, features in zip(batch, results, strict=True):
            out = destination / file.name
            out.write_text(
                json.dumps(
                    dict(
                        seconds=elapsed,
                        features=None if features is None else features.tolist(),
                    ),
                    allow_nan=False,
                )
            )
        if n % 200 == 0:
            print(source, n, len(files), round(elapsed, 4), flush=True)


if __name__ == "__main__":
    import argparse

    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("source", type=Path)
    p.add_argument("destination", type=Path)
    p.add_argument("weights", type=Path)
    p.add_argument("--device", default="cpu")
    a = p.parse_args()
    extract_folder(a.source, a.destination, a.weights, a.device)
