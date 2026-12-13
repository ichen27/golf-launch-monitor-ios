"""Estimate signed row scan time from a bidirectional high-contrast edge sweep."""

import argparse
import json

import numpy as np


def estimate(frames, fps):
    # A rigid vertical edge at velocity v has apparent shear v * readout.
    # Opposite directions separate rolling shutter from a fixed camera tilt.
    observations = []
    for i, gray in enumerate(frames):
        h, w = gray.shape
        ys = np.linspace(0.15 * h, 0.85 * h, 35).astype(int)
        rows = gray[ys].astype(float)
        contrast = rows[:, -10:].mean(1) - rows[:, :10].mean(1)
        if np.min(contrast) < 100:
            continue
        xs = 1 - ((rows - rows[:, :10].mean(1)[:, None]) / contrast[:, None])
        centers = xs.sum(1)
        y = (ys + 0.5) / h - 0.5
        slope, mid = np.polyfit(y, centers, 1)
        if np.std(centers - mid - y * slope) < 1.5 and 0.2 * w < mid < 0.8 * w:
            observations.append((i, mid, slope))
    data = []
    for (a, x, _), (b, _, s), (c, z, _) in zip(
        observations, observations[1:], observations[2:]
    ):
        if c - a == 2 and abs(z - x) >= 6:
            data.append(((z - x) * fps / 2, s))
    if not np.isfinite(fps) or fps <= 0 or len(data) < 16:
        raise ValueError("Insufficient moving edge samples")
    v, shear = np.array(data).T
    if min(sum(v > 0), sum(v < 0)) < 8:
        raise ValueError("Move the edge in both directions")
    duration, tilt = np.polyfit(v, shear, 1)
    residual = shear - tilt - v * duration
    uncertainty = np.sqrt(
        (residual @ residual) / (len(data) - 2) / np.sum((v - v.mean()) ** 2)
    )
    if abs(duration) > 1 / fps or uncertainty > 0.00015 or np.std(residual) > 1.5:
        raise ValueError("Unstable fit. Repeat under brighter light with a rigid edge")
    return dict(
        samples=len(data),
        readout_ms=round(float(duration) * 1000, 3),
        residual_px=round(float(np.std(residual)), 3),
    )


def frames(video):
    import cv2

    while True:
        ok, frame = video.read()
        if not ok:
            break
        yield cv2.cvtColor(frame, cv2.COLOR_BGR2GRAY)


if __name__ == "__main__":
    import cv2

    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("movie")
    args = p.parse_args()
    stream = cv2.VideoCapture(args.movie)
    rate = stream.get(cv2.CAP_PROP_FPS)
    if min(abs(rate - 120), abs(rate - 240)) > 1:
        p.error("Use the original 120 or 240 fps video")
    try:
        print(json.dumps(estimate(frames(stream), rate)))
    finally:
        stream.release()
