"""Measure a moving highlight's orientation in a calibrated, rear-oblique burst.

This is a projected head cue. It cannot establish a 3D clubface pose or
distinguish a specular highlight from a rotating edge in a single frame.
"""

import argparse
import json
from dataclasses import asdict, dataclass
from functools import lru_cache

import numpy as np

from flight import RADIUS
from vision.contrast import BurstCamera


@dataclass(frozen=True)
class Edge:
    seconds: float
    x: float
    y: float
    angle: float
    score: float


def _arc(camera, ball, seconds, speed, wood):
    """Weak swing prior for crop placement, in full sensor pixels."""
    ray = camera.ray(ball)
    if ray @ camera.rotation[2] >= -0.005:
        raise ValueError("Ball must be below the horizon")
    center = ray * (-(camera.height_above_tee - RADIUS) / (ray @ camera.rotation[2]))
    # Reproject the arc to account for the moving head crossing sensor rows.
    dt = seconds
    for _ in range(3):
        u = dt * speed * 0.44704 * np.where(dt < 0, 1, 0.73)
        pos = np.column_stack(
            (
                u - (0.062 if wood else 0.032),
                -0.22 * u**2 - 0.03 * u,
                0.34 * u**2 + (0.02 if wood else -0.035) * u,
            )
        )
        xyz = pos @ camera.rotation + center
        if (xyz[:, 2] <= 0.1).any():
            raise ValueError("Predicted head leaves the camera view")
        pixels = (xyz[:, :2] / xyz[:, 2:] * [1, -1]) * camera.focal + [479.5, 269.5]
        dt = seconds + camera.readout * ((pixels[:, 1] + 0.5) / 540 - 0.5)
    return 2 * pixels + 0.5, 2 * camera.focal / xyz[:, 2], dt


@lru_cache(maxsize=1)
def _kernels():
    # Project onto the hypothesized line and its perpendicular. 2 mm per pixel.
    y, x = np.mgrid[-18:19, -18:19]
    kernels = []
    for a in range(-60, 46, 3):
        co, si = np.cos(np.radians(a)), np.sin(np.radians(a))
        u, v = x * co + y * si, y * co - x * si
        # Fractional endpoints reduce angle bias on the pixel grid.
        window = np.clip(15.5 - np.abs(u), 0, 1)
        fg = np.exp(-0.5 * (v / 2) ** 2) * window
        bg = np.exp(-0.5 * ((np.abs(v) - 7) / 2) ** 2) * window
        kernels.append((a, (fg / fg.sum() - bg / bg.sum()).astype("float32")))
    return kernels


def _edge(image, background, xy, scale):
    import cv2

    # Resampling to a common metric patch keeps the filter width comparable.
    step = scale / 500
    M = np.c_[np.eye(2) * step, xy - 60 * step]

    def patch(a):
        return cv2.warpAffine(
            a,
            M,
            (121, 121),
            flags=cv2.INTER_LINEAR | cv2.WARP_INVERSE_MAP,
            borderMode=cv2.BORDER_REPLICATE,
        ).astype("float32")

    g = patch(image)
    bright = np.clip(np.minimum(g - patch(background) - 6, g - 180), 0, 75)
    bright = cv2.GaussianBlur(bright, (5, 5), 0.8)
    y, x = np.mgrid[-40:41, -40:41]
    prior = np.exp(-0.5 * ((x / 32) ** 2 + ((y + 4) / 24) ** 2)).astype("float32")
    best = 0
    result = None
    peaks = []
    for angle, kernel in _kernels():
        score = cv2.filter2D(bright, -1, kernel)[20:101, 20:101] * prior
        _, peak, _, (cx, cy) = cv2.minMaxLoc(score)
        peaks.append(peak)
        if peak > best:
            best = peak
            result = (*(xy + (np.array([cx, cy]) - 40) * step), angle, peak)
    if result is None:
        return None
    x, y, a, peak = result
    k = np.argmax(peaks)
    if 0 < k < len(peaks) - 1:
        left, mid, right = peaks[k - 1 : k + 2]
        a += 1.5 * (right - left) / max(1e-6, 2 * mid - left - right)
    return x, y, float(a), peak


def track(images, background, seconds, camera, ball, speed, wood=False, origin=(0, 0)):
    """Track a bright ridge. Supply undistorted 1080p gray frames or crops.

    Pass frame times in seconds relative to impact at mid-readout, ball
    coordinates at 960×540, club speed in mph and crop origin at 1920×1080.
    """
    times = np.asarray(seconds, dtype=float)
    ball = np.asarray(ball, dtype=float)
    origin = np.asarray(origin, dtype=float)
    if (
        times.shape != (len(images),)
        or not np.isfinite(times).all()
        or np.any(np.diff(times) <= 0)
        or background.ndim != 2
        or any(im.shape != background.shape for im in images)
        or not 0 < speed <= 160
        or not isinstance(wood, (bool, np.bool_))
        or camera.k1 != 0
        or ball.shape != (2,)
        or origin.shape != (2,)
        or not np.isfinite([*ball, *origin]).all()
        or background.dtype != np.uint8
        or any(im.dtype != np.uint8 for im in images)
    ):
        raise ValueError("Expected ordered grayscale frames and a calibrated swing")
    ix = np.flatnonzero(abs(times) < 0.021)
    if len(ix) == 0:
        return []
    centers, scales, ts = _arc(camera, ball, times[ix], speed, wood)
    output = []
    for j, xy, scale, t in zip(ix, centers, scales, ts):
        if abs(t) < 0.001 or abs(t) > 0.018:
            continue
        loc = xy - origin
        if np.any(loc < 0.1 * scale) or np.any(
            loc + 0.1 * scale >= background.shape[::-1]
        ):
            continue
        raw = _edge(images[j], background, loc, scale)
        if raw is not None:
            x, y, angle, score = raw
            output.append(Edge(t, x + origin[0], y + origin[1], angle, score))
    return output


@dataclass(frozen=True)
class Rotation:
    before_deg: float
    before_deg_ms: float
    after_deg: float
    after_deg_ms: float

    @property
    def change(self):
        """Difference in apparent rates, clockwise degrees per millisecond."""
        return self.after_deg_ms - self.before_deg_ms

    @property
    def excess(self):
        """At +8 ms, how far is the head from the extended incoming line?"""
        return (self.after_deg - self.before_deg) + 8 * self.change


def rotation(edges):
    """Fit each side of impact separately. Return None for weak or unstable tracks."""
    edges = list(edges)
    if any(not np.isfinite([e.seconds, e.angle, e.score]).all() for e in edges) or any(
        a.seconds >= b.seconds for a, b in zip(edges, edges[1:])
    ):
        raise ValueError(
            "Need distinct ordered observations with finite angles and scores"
        )
    fits = []
    for side in (-1, 1):
        good = [
            e
            for e in edges
            if e.score >= 6
            and abs(e.angle) < 45
            and 2.75 <= side * e.seconds * 1000 <= 16.5
        ]
        t = np.array([e.seconds * 1000 for e in good])
        if len(t) < 2 or np.ptp(t) < 3.4 or np.min(abs(t)) > 9:
            return None
        angle = np.array([e.angle for e in good])
        a = np.column_stack([np.ones(len(t)), t])
        q = np.linalg.lstsq(a, angle, rcond=None)[0]
        if abs(q[1]) > 2.5 or np.sqrt(np.mean((a @ q - angle) ** 2)) > 3:
            return None
        fits.extend(q.tolist())
    return Rotation(*fits)


def read_burst(movie, config):
    """Read an original clip sequentially to preserve the presentation time mapping."""
    import cv2

    camera = BurstCamera(
        config["focal"],
        np.array(config["rotation"]),
        config["height_above_tee"],
        config["readout"],
        config.get("k1", 0.0),
    )
    if camera.k1 != 0:
        raise ValueError("Club rotation requires undistorted frames")
    times = np.array(config["times"], dtype=float) - config["impact_seconds"]
    ball = np.array(config["ball"], dtype=float)
    if (
        times.ndim != 1
        or len(times) < 2
        or not np.isfinite(times).all()
        or np.any(np.diff(times) <= 0)
        or not 230 <= 1 / np.median(np.diff(times)) <= 250
        or ball.shape != (2,)
        or np.any(ball < 0)
        or np.any(ball >= [960, 540])
        or not np.isfinite(ball).all()
    ):
        raise ValueError(
            "Need original 240 fps timestamps and a resting ball in the frame"
        )
    indices = np.flatnonzero((times > -0.024) & (times < 0.030))
    if len(indices) < 4:
        return None
    x, y = np.clip(np.rint(2 * ball + 0.5).astype(int) - [470, 330], 0, [980, 550])
    images = []
    cap = cv2.VideoCapture(str(movie))
    try:
        if not cap.isOpened() or (cap.get(3), cap.get(4), cap.get(7)) != (
            1920,
            1080,
            len(times),
        ):
            raise ValueError("Expected one timestamp per 1920 by 1080 frame")
        for j in range(indices[-1] + 1):
            if not cap.grab():
                raise ValueError("Incomplete recording")
            if j < indices[0]:
                continue
            ok, frame = cap.retrieve()
            if not ok:
                raise ValueError("Unreadable frame")
            images.append(
                cv2.cvtColor(frame[y : y + 530, x : x + 940], cv2.COLOR_BGR2GRAY)
            )
    finally:
        cap.release()
    return camera, ball, np.asarray(images), times[indices], (x, y)


def replay(movie, config):
    burst = read_burst(movie, config)
    if burst is None:
        return [], None
    camera, ball, images, times, origin = burst
    background = np.median(images, axis=0).astype(np.uint8)
    edges = track(
        images,
        background,
        times,
        camera,
        ball,
        config["club_mph"],
        config.get("wood", False),
        origin,
    )
    return edges, rotation(edges)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("movie")
    parser.add_argument("setup")
    args = parser.parse_args()
    with open(args.setup, encoding="utf-8") as f:
        edges, fit = replay(args.movie, json.load(f))
    print(
        json.dumps(
            dict(
                observations=[asdict(e) for e in edges],
                projected=None
                if fit is None
                else dict(
                    **asdict(fit), change_deg_ms=fit.change, excess_deg=fit.excess
                ),
            ),
            allow_nan=False,
            indent=2,
        )
    )
