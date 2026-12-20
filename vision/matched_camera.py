"""Project world positions into the camera frame for temporal crop authoring."""

import numpy as np


def project(c, xyz):
    """Project one point or a batch to pixels, retaining off-frame coordinates."""
    view = (np.asarray(xyz) - c["eye"]) @ np.asarray(c["matrix"]).T
    if not np.isfinite(view).all() or np.any(view[..., 2] <= 0):
        raise ValueError("Expected finite points in front of camera")
    center = (np.array([c["width"], c["height"]]) - 1) / 2
    return center + c["focal"] * view[..., :2] * [1, -1] / view[..., 2:]
