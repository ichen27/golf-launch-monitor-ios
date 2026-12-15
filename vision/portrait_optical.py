"""Selective rotation reads from half-resolution trail-arm ball images."""

import numpy as np
from scipy.fft import irfft, rfft
from scipy.ndimage import maximum_filter

from vision.impact import direction

# The same latitude-band search as vision.spin, with the vertical crop and
# -x scan clock. Keep the eight strongest independent peaks.
TILTS = np.arange(-45, 46, 3)
RPM = np.arange(600, 10001, 100)
N = 72
VERSION = "portrait-optical-1"


def normals(launch):
    forward = direction(launch[2], launch[1])
    right = direction(launch[2] + 90, 0)
    tilt = np.deg2rad(TILTS[:, None])
    axes = -np.cos(tilt) * right + np.sin(tilt) * np.cross(forward, right)
    lat = np.arange(-4, 5)[None, :, None, None] * 0.215
    lon = np.arange(N)[None, None, :, None] * 2 * np.pi / N
    across = np.cross(axes, forward)[:, None, None, :]
    return lat * axes[:, None, None, :] + np.sqrt(1 - lat**2) * (
        forward * np.cos(lon) + across * np.sin(lon)
    )


def view(x, y):
    # Nominal address at row 146, portrait crop right-aligned. The camera
    # pitch is -3 degrees, with 677 px focal length at half resolution.
    pitch = np.deg2rad(-3)
    front = np.array([np.cos(pitch), 0, np.sin(pitch)])
    up = np.array([-np.sin(pitch), 0, np.cos(pitch)])
    ray = 677.27 * front + (x - 193.5) * np.array([0, 1, 0]) + (340 - y) * up
    ray /= np.linalg.norm(ray)
    ex = np.cross([0, 0, 1], ray)
    ex /= np.linalg.norm(ex)
    return np.asarray([ex, np.cross(ex, ray), -ray])


def texture(frame, x, y, d, sphere):
    cx, cy = int(x) - 10, int(y) - 10
    patch = frame[cy : cy + 21, cx : cx + 21].astype(float)
    # Keep small, dark details. Broad gradients, bright highlights and the
    # silhouette carry very little information about rotational velocity.
    detail = np.maximum(
        (patch[1:-1, :-2] + patch[1:-1, 2:] + patch[:-2, 1:-1] + patch[2:, 1:-1]) / 4
        - patch[1:-1, 1:-1],
        0,
    )
    u, v, z = np.moveaxis(sphere @ view(x, y).T, -1, 0)
    u, v = u * (d / 2) + x - cx - 1, v * (d / 2) + y - cy - 1
    i, j = u.astype(int), v.astype(int)
    du, dv = u - i, v - j
    t = (1 - dv) * (detail[j, i] * (1 - du) + detail[j, i + 1] * du) + dv * (
        detail[j + 1, i] * (1 - du) + detail[j + 1, i + 1] * du
    )
    w = np.clip((z - 0.4) * 6, 0, 1)
    return (t - (t * w).sum() / w.sum()) * w


def candidates(frames, track, launch, scan):
    """Return [rpm, axis] hypotheses with optical evidence, or no read."""
    rows = np.asarray(track, float)
    if (
        frames.shape != (16, 192, 464)
        or frames.dtype != np.uint8
        or rows.ndim != 2
        or rows.shape[1] != 5
        or not np.isfinite(rows).all()
        or len(launch) != 3
        or not np.isfinite(launch).all()
        or launch[0] <= 0
        or abs(launch[1]) > 90
        or abs(launch[2]) > 180
        or not 0 <= scan <= 1 / 240
    ):
        return None
    k, x, y, d, p = rows.T
    if (
        np.any(np.diff(k) <= 0)
        or np.any(k != np.floor(k))
        or np.any(k < 0)
        or np.any(k >= 16)
    ):
        return None
    selected = rows[
        (k >= 6)
        & (p >= 0.18)
        & (p <= 1)
        & (x >= 11)
        & (x < 453)
        & (y >= 11)
        & (y < 181)
        & (d >= 6)
        & (d <= 14)
    ][:7]
    n = len(selected)
    if (
        n < 5
        or np.any(np.diff(selected[:, 0]) > 2)
        or selected[0, 2] - selected[-1, 2] < 8
    ):
        return None
    sphere = normals(launch)
    maps = np.asarray(
        [texture(frames[int(i)], u, v, size, sphere) for i, u, v, size, _ in selected]
    )
    power = np.sqrt(np.mean(maps**2))
    if power < 1.2:
        return None
    times = selected[:, 0] / 240 - selected[:, 1] * scan / 540
    freq = rfft(maps / power, axis=-1)
    bands = np.zeros((6, len(TILTS), len(RPM)))
    stationary = np.zeros(6)
    for lag in range(1, n):
        spec = (freq[:-lag].conj() * freq[lag:]).sum(axis=2)
        corr = irfft(spec, axis=-1) / (N * 9)
        stationary[lag - 1] = corr[:, :, 0].mean()
        shifts = (times[lag:] - times[:-lag])[:, None] * RPM * N / 60
        left = np.floor(shifts).astype(int)
        part = shifts - left
        a = np.arange(len(left))[:, None, None]
        b = np.arange(len(TILTS))[None, :, None]
        c = left[:, None, :]
        bands[lag - 1] = (
            corr[a, b, c % N] * (1 - part[:, None, :])
            + corr[a, b, (c + 1) % N] * part[:, None, :]
        ).sum(0) / (n - 1)
    total = bands.sum(axis=0)
    peaks = np.flatnonzero(total == maximum_filter(total, size=(3, 5)))
    peaks = peaks[np.argsort(-total.flat[peaks])[:8]]
    row, col = np.unravel_index(peaks, total.shape)
    signal = total[row, col]
    second = signal[1] if len(signal) > 1 else 0
    stats = np.stack(
        [
            signal,
            signal - signal[0],
            signal - second,
            (signal - total.mean()) / (total.std() + 0.001),
            np.full(len(row), np.log(power)),
            np.full(len(row), n),
            np.full(len(row), np.mean(selected[:, 3])),
            (col == 0).astype(float),
            (abs(TILTS[row]) == 45).astype(float),
            (signal - total[:, col].mean(0)) / (total.std() + 0.001),
            (signal - total[row].mean(1)) / (total.std() + 0.001),
            (signal - total[np.maximum(row - 3, 0), col]) / (total.std() + 0.001),
            (signal - total[np.minimum(row + 3, len(TILTS) - 1), col])
            / (total.std() + 0.001),
            np.full(len(row), stationary[0]),
            np.full(len(row), stationary.mean()),
        ],
        axis=1,
    )
    return np.column_stack([RPM[col], TILTS[row]]), np.column_stack(
        [stats, bands[:, row, col].T, np.sort(bands[:, row, col].T)]
    )


def predict(result, model):
    if result is None:
        return None
    coords, features = result
    scores = features @ model["weights"] + model["bias"]
    index = scores.argmax()
    quality = 1 / (1 + np.exp(-np.clip(scores[index], -50, 50)))
    if quality < model["threshold"]:
        return None
    return [*coords[index].tolist(), float(quality)]
