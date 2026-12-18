"""Estimate portrait range views from reviewed landmarks for visual comparison.

World metres follow Dimple (+X downrange, +Y right, +Z up). The origin lies
on the mat below the resting ball. Pixel centres start at (0, 0) at top left.
Use `python -m vision.matched_camera landmarks.json cameras.json` with a map
of study keys to the keyword arguments of fit(). Keep landmarks private.
"""

import argparse
import json
from pathlib import Path

import numpy as np

from .swing_stage import BALL_RADIUS


def basis(yaw, pitch, roll):
    """Rows are camera right, up, forward. All angles are radians."""
    c, s = np.cos(yaw), np.sin(yaw)
    h, k = np.cos(pitch), np.sin(pitch)
    right = np.array([-s, c, 0.0])
    up = np.array([-k * c, -k * s, h])
    forward = np.array([h * c, h * s, k])
    u, v = np.cos(roll), np.sin(roll)
    return np.array([u * right + v * up, u * up - v * right, forward])


def rays(uv, size, focal):
    """Return unnormalized camera rays whose forward component is one."""
    uv = np.asarray(uv, dtype=float)
    if (
        uv.shape[-1:] != (2,)
        or not np.isfinite(uv).all()
        or not np.isfinite(focal)
        or focal <= 0
    ):
        raise ValueError("Expected finite pixels and a positive focal length")
    xy = (uv - (np.array(size) - 1) / 2) * [1, -1] / focal
    return np.concatenate([xy, np.ones_like(xy[..., :1])], axis=-1)


def camera(size, ball, angles, focal, depth):
    """Choose translation so the world ball centre projects onto the user mark."""
    matrix = basis(*angles)
    if not np.isfinite(matrix).all() or not np.isfinite(depth) or depth <= 0:
        raise ValueError("Expected finite orientation and positive ball depth")
    eye = np.array([0.0, 0.0, BALL_RADIUS]) - depth * rays(ball, size, focal) @ matrix
    return dict(
        width=size[0],
        height=size[1],
        eye=eye.tolist(),
        matrix=matrix.tolist(),
        focal=float(focal),
    )


def project(c, xyz):
    """Project one point or a batch to pixels, retaining off-frame coordinates."""
    view = (np.asarray(xyz) - c["eye"]) @ np.asarray(c["matrix"]).T
    if not np.isfinite(view).all() or np.any(view[..., 2] <= 0):
        raise ValueError("Expected finite points in front of camera")
    center = (np.array([c["width"], c["height"]]) - 1) / 2
    return center + c["focal"] * view[..., :2] * [1, -1] / view[..., 2:]


def ground(c, uv):
    """Intersect pixel rays with the plane under the stationary ball."""
    r = rays(uv, (c["width"], c["height"]), c["focal"]) @ np.asarray(c["matrix"])
    if np.any(r[..., 2] >= 0) or c["eye"][2] <= 0:
        raise ValueError("Ray does not hit ground in front of camera")
    return c["eye"] - r * (c["eye"][2] / r[..., 2:])


def apparent_diameter(size, ball, focal, depth):
    """Approximate the equivalent diameter of the projected sphere in pixels."""
    # Off axis the sphere appears elliptical. Its apparent area includes an
    # extra magnification factor along the radial direction.
    return (
        2
        * BALL_RADIUS
        * focal
        / depth
        * np.sqrt(np.linalg.norm(rays(ball, size, focal)))
    )


def _finite(values, shape):
    array = np.asarray(values, float)
    return array.shape == shape and np.isfinite(array).all()


def fit(size, ball, diameter, marks, edges, focal_prior=720):
    """Fit one 960-high upright study camera using weighted pixel residuals.

    size is [width, height], ball is [u,v] and diameter is in pixels. Supply
    [world_xyz, pixel_uv, sigma_px] for each pose landmark. Sigma can be a
    scalar or a pair for marks with different horizontal and vertical weights.
    Supply [axis, start_uv, end_uv, sigma_px] for each straight mat edge, where
    axis 0 runs downrange and 1 across. Sigma scales and regularization weights
    express fitting preferences. They are not sensor uncertainty estimates.
    """
    from scipy.optimize import least_squares

    if (
        not _finite(size, (2,))
        or tuple(size) not in ((540, 960), (720, 960))
        or not _finite(ball, (2,))
        or np.any(np.asarray(ball) < 0)
        or np.any(np.asarray(ball) >= size)
        or not 0 < diameter < 64
        or not 500 <= focal_prior <= 1080
    ):
        raise ValueError("Expected portrait study raster and valid ball and lens")
    marks, edges = list(marks), list(edges)
    if not marks or not edges:
        raise ValueError("Require both pose and mat landmarks")
    for xyz, uv, sigma in marks:
        if (
            not _finite(xyz, (3,))
            or not _finite(uv, (2,))
            or not (_finite(sigma, ()) or _finite(sigma, (2,)))
            or np.any(np.asarray(sigma) <= 0)
        ):
            raise ValueError("Invalid pose landmark")
    for axis, a, b, sigma in edges:
        if (
            axis not in (0, 1)
            or not _finite(a, (2,))
            or not _finite(b, (2,))
            or np.array_equal(a, b)
            or not _finite(sigma, ())
            or sigma <= 0
        ):
            raise ValueError("Invalid mat edge")

    def candidate(v):
        return camera(size, ball, v[:3], v[3], v[4])

    def residual(v):
        c = candidate(v)
        f, z = v[3:]
        r = [(f - focal_prior) / 115, v[0] / 0.40, v[1] / 0.32, v[2] / 0.065]
        for xyz, uv, sigma in marks:
            r.extend((project(c, xyz) - uv) / sigma)
        r.append((apparent_diameter(size, ball, f, z) - diameter) / 0.45)
        for axis, a, b, sigma in edges:
            # Use a homogeneous vanishing direction so parallel image edges
            # are valid even if their shared vanishing point is at infinity.
            vanishing = np.asarray(c["matrix"])[:, axis]
            direction = (
                f * vanishing[:2] * [1, -1]
                + ((np.array(size) - 1) / 2 - a) * vanishing[2]
            )
            normal = np.array([-direction[1], direction[0]]) / np.linalg.norm(direction)
            r.append(float(normal @ (np.array(b) - a)) / sigma)
        return r

    start_depth = np.clip(focal_prior * 2 * BALL_RADIUS / diameter, 1.66, 5.4)
    opt = least_squares(
        residual,
        [0, 0.09, 0, focal_prior, start_depth],
        bounds=([-0.65, -0.24, -0.22, 500, 1.66], [0.65, 0.4, 0.22, 1080, 5.4]),
    )
    result = candidate(opt.x)
    if not opt.success or result["eye"][2] <= 0:
        raise ValueError("No usable above-ground camera fit")
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("landmarks", type=Path)
    parser.add_argument("cameras", type=Path)
    args = parser.parse_args()
    inputs = json.loads(args.landmarks.read_text())
    if not isinstance(inputs, dict) or not inputs:
        parser.error("Supply a nonempty study map")
    result = {key: fit(**row) for key, row in inputs.items()}
    with args.cameras.open("x") as stream:
        json.dump(result, stream, indent=2, allow_nan=False)
