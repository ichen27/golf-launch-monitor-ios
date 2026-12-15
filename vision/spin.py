"""Score rotation hypotheses by reprojecting measured texture around trial axes."""

import cv2
import numpy as np
from scipy.fft import irfft, rfft

from vision.impact import direction
from vision.motion_data import camera

TILTS = np.arange(-45, 46, 3)
RPM = np.arange(600, 10001, 100)
N = 72
LAGS = 6


def sphere(angles):
    # Latitude rows rotate as circular shifts when a candidate axis is right.
    forward = direction(*angles)
    right = direction(angles[0] + 90, 0)
    up = np.cross(forward, right)
    tilt = np.deg2rad(TILTS[:, None])
    axes = -np.cos(tilt) * right + np.sin(tilt) * up
    lat = np.linspace(-0.86, 0.86, 9)[None, :, None, None]
    lon = np.arange(N)[None, None, :, None] * 2 * np.pi / N
    across = np.cross(axes, forward)[:, None, None, :]
    return (
        lat * axes[:, None, None, :]
        + np.sqrt(1 - lat**2) * (forward * np.cos(lon) + across * np.sin(lon))
    ).astype("f")


def unwrap(frames, track, cam, angles):
    normals = sphere(angles)
    maps = []
    for frame, (x, y, d, u, v) in zip(frames, track):
        # Local image tangent frame accounts for the changing viewing direction.
        p = np.array(
            [
                (x + 0.5 - cam.width / 2) / cam.focal,
                (cam.height / 2 - y - 0.5) / cam.focal,
                1.0,
            ]
        )
        w = cam.matrix.T @ p
        w /= np.linalg.norm(w)
        ex = np.cross([0, 0, 1], w)
        ex /= np.linalg.norm(ex)
        ey = np.cross(w, ex)
        xyz = normals @ np.array([ex, -ey, -w], dtype="f").T
        coords = xyz[:, :, :, :2].copy() * np.float32(d / 2)
        coords += np.array([u, v], dtype="f")
        # Remove broad lighting gradients and exclude the silhouette.
        gray = frame.astype("f")
        detail = cv2.GaussianBlur(gray, (0, 0), max(0.8, d * 0.06)) - gray
        values = cv2.remap(
            detail, coords.reshape(-1, N, 2), None, cv2.INTER_LINEAR
        ).reshape(xyz.shape[:-1])
        values *= np.clip((xyz[..., 2] - 0.39) * 4, 0, 1)
        maps.append(values)
    return np.array(maps)


def _offset(left, center, right):
    curvature = 2 * float(center) - float(left) - float(right)
    if not np.isfinite(curvature) or curvature <= 1e-9:
        return 0.0
    return np.clip(0.5 * (float(right) - float(left)) / curvature, -0.5, 0.5)


def evidence(images, times, track, angles, pose, rate, scale, *, refine=False):
    """Return peaks and evidence for each. No speed, club or marking label."""
    if not 4 <= len(images) <= LAGS + 1:
        return None
    if (
        track.shape != (len(images), 5)
        or not np.isfinite(track).all()
        or not np.isfinite(times).all()
        or not np.isfinite(angles).all()
        or len(images) != len(times)
        or len(track) != len(times)
        or np.any(np.diff(times) <= 0)
        or np.any(track[:, 2] < 8)
    ):
        return None
    cam = camera(pose, scale, rate)
    times = times + cam.readout * ((track[:, 1] + 0.5) / cam.height - 0.5)
    if np.any(np.diff(times) <= 0):
        return None
    maps = unwrap(images, track, cam, angles)
    power = np.sqrt(np.mean(maps**2))
    if power < 0.05:
        return None
    freq = rfft(maps / power, axis=-1)
    scores = np.zeros((LAGS, len(TILTS), len(RPM)), dtype="f")
    for lag in range(1, len(images)):
        spec = (freq[:-lag].conj() * freq[lag:]).sum(axis=2)
        corr = irfft(spec, axis=-1) / (N * maps.shape[2])
        shifts = (times[lag:] - times[:-lag])[:, None] * RPM * N / 60
        left = np.floor(shifts).astype(int)
        part = shifts - left
        a = np.arange(len(left))[:, None, None]
        b = np.arange(len(TILTS))[None, :, None]
        c = left[:, None, :]
        vals = (
            corr[a, b, c % N] * (1 - part[:, None, :])
            + corr[a, b, (c + 1) % N] * part[:, None, :]
        )
        scores[lag - 1] = vals.sum(0) / (len(images) - 1)
    total = scores.sum(axis=0)
    # Include independent local maxima, including possible temporal aliases.
    peaks = total == cv2.dilate(total, np.ones((3, 5), np.uint8))
    indices = np.flatnonzero(peaks)
    indices = indices[np.argsort(-total.ravel()[indices])[:16]]
    row, col = np.unravel_index(indices, total.shape)
    coords = np.stack([RPM[col], TILTS[row]], axis=1)
    if refine:
        # Preserve grid scores, ranks and training labels. Only interpolate
        # the reported coordinates of an existing discrete maximum.
        coords = coords.astype(float)
        for p, r, c in zip(coords, row, col, strict=True):
            if 0 < c < len(RPM) - 1:
                p[0] += 100 * _offset(*total[r, c - 1 : c + 2])
            if 0 < r < len(TILTS) - 1:
                p[1] += 3 * _offset(*total[r - 1 : r + 2, c])
    signal = total[row, col]
    second = signal[1] if len(signal) > 1 else 0
    hints = np.stack(
        [
            signal,
            signal - signal[0],
            signal - second,
            signal / (total.std() + 0.001),
            np.full(len(row), np.log(power)),
            np.full(len(row), len(images)),
            np.full(len(row), rate / 240),
            np.full(len(row), np.median(track[:, 2])),
        ],
        axis=1,
    )
    return coords, np.column_stack([hints, scores[:, row, col].T])


def extract(path):
    with np.load(path) as data:
        return evidence(
            *(
                data[key]
                for key in (
                    "images",
                    "times",
                    "track",
                    "angles",
                    "pose",
                    "rate",
                    "scale",
                )
            )
        )
