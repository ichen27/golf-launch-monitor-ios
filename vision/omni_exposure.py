"""Approximate Dimple's shutter from a sequence of sharp, top-down RTX images."""

import numpy as np


def schedule(height, exposure, readout, samples):
    """Return subframe offsets in seconds and each sensor row's exposure weights.

    Positive readout starts at the top. Each uniform time bin uses a single
    render at its midpoint. Weight it by its overlap with the row's shutter
    interval, so we can reuse each full-frame render across rows.
    """
    for value in (height, samples):
        if (
            isinstance(value, bool)
            or not isinstance(value, (int, np.integer))
            or value < 1
        ):
            raise ValueError("Height and sample count must be positive integers")
    span = abs(readout) + exposure
    if exposure <= 0 or not np.isfinite(span):
        raise ValueError("Expected finite timing and a positive exposure")
    if span / samples > exposure * (1 + 1e-12):
        raise ValueError("Increase samples so one time bin fits within the exposure")

    edges = np.linspace(-span / 2, span / 2, samples + 1)
    seconds = (edges[1:] + edges[:-1]) / 2
    center = readout * ((np.arange(height)[:, None] + 0.5) / height - 0.5)
    start = np.maximum(center - exposure / 2, edges[:-1])
    end = np.minimum(center + exposure / 2, edges[1:])
    weights = np.maximum(end - start, 0) / exposure
    return seconds, weights


def integrate(images, weights):
    """Combine sharp uint8 RGB images using the square/sqrt transfer in optics.frag."""
    weights = np.asarray(weights, dtype=np.float32)
    if (
        weights.ndim != 2
        or not weights.size
        or not np.isfinite(weights).all()
        or np.any(weights < 0)
        or not np.allclose(weights.sum(axis=1), 1, rtol=1e-6)
    ):
        raise ValueError("Expected nonnegative weights summing to one per row")

    total = None
    for image, rows in zip(images, weights.T, strict=True):
        image = np.asarray(image)
        if (
            image.dtype != np.uint8
            or image.ndim != 3
            or image.shape[0] != len(rows)
            or image.shape[1] == 0
            or image.shape[2] != 3
        ):
            raise ValueError("Expected a uint8 RGB image with one row per sensor row")
        if total is None:
            total = np.zeros(image.shape, dtype=np.float32)
        elif total.shape != image.shape:
            raise ValueError("All subframes must have the same dimensions")
        light = np.square(image, dtype=np.float32)
        light *= rows[:, None, None]
        total += light
    return np.rint(np.sqrt(total, out=total), out=total).astype(np.uint8)
