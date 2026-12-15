"""Estimate setup geometry from a level screen edge and a stationary white ball.

All pixel arguments and returned coordinates use the 960 × 540 analysis grid.
Use an unobstructed view from a fixed phone. Neither routine uses flight data.
"""

from dataclasses import replace

import numpy as np
from scipy.ndimage import gaussian_filter, map_coordinates
from scipy.optimize import least_squares

from flight import RADIUS
from vision.contrast import BurstCamera


def _pixel(p):
    point = np.asarray(p, dtype=float)
    if point.shape != (2,) or not np.isfinite(point).all():
        raise ValueError("Expected a finite pixel pair")
    return point


def align_screen(camera: BurstCamera, frame, left, right) -> BurstCamera:
    """Fit the lower hem of a bright screen above darker flooring.

    Pick two widely separated points on the physical edge, within about 8 px.
    Its normal must coincide with the intended line of play. A sloped curtain
    or the boundary of the projected picture can give a different heading.
    """
    import cv2

    if frame.dtype != np.uint8 or frame.shape not in ((1080, 1920, 3), (540, 960, 3)):
        raise ValueError("Expected a 1x or 2x BGR frame")
    x0, y0 = _pixel(left)
    x1, y1 = _pixel(right)
    if not (
        0 <= x0 < x1 < 960
        and x1 - x0 >= 100
        and 11 <= min(y0, y1)
        and max(y0, y1) <= 526
    ):
        raise ValueError("Select a wide edge inside the frame, left to right")
    if frame.shape[0] == 1080:
        frame = cv2.resize(frame, (960, 540))
    gray = cv2.cvtColor(frame, cv2.COLOR_BGR2GRAY)
    image = gaussian_filter(gray.astype(float), 0.65)
    x = np.arange(round(x0), round(x1))
    y = np.rint(np.linspace(y0, y1, len(x))).astype(int)
    offsets = np.arange(-11, 14)
    samples = image[y[:, None] + offsets, x[:, None]]
    # Anchor each column to the local floor brightness. The brightest step
    # is often a projected graphic a few pixels above the physical seam.
    threshold = samples[:, -5:].mean(axis=1) + 5
    first = np.argmax(samples < threshold[:, None], axis=1)
    good = (first > 0) & (first < len(offsets) - 1)
    if good.mean() < 0.6:
        raise ValueError("Insufficient screen edge contrast")
    rows = y + offsets[first]
    fit = least_squares(
        lambda p: p[0] + p[1] * (x[good] - x0) - rows[good],
        (y0, 0),
        loss="soft_l1",
        f_scale=0.75,
    )
    if not fit.success or np.median(np.abs(fit.fun)) > 1.5:
        raise ValueError("Screen edge is not straight enough")
    intercept, slope = fit.x
    rotation = camera.transverse((x0, intercept), (x1, intercept + slope * (x1 - x0)))
    return replace(camera, rotation=rotation)


def _contour(image, origin, radius, upper):
    # Local coordinates are full-resolution pixels. A visible tee or shadow
    # can create a spurious lower boundary, so allow a second upper-arc fit.
    angles = np.deg2rad(np.arange(165, 375, 2) if upper else np.arange(0, 360, 2))
    directions = np.column_stack([np.cos(angles), np.sin(angles)])
    guess = np.array([*(origin + ([1, 4] if upper else [0, 2])), radius])
    for span in (6, 3, 2):
        samples = guess[2] + np.arange(-span, span + 0.01, 0.1)
        points = guess[:2] + directions[:, None, :] * samples[None, :, None]
        intensities = map_coordinates(
            image, [points[:, :, 1], points[:, :, 0]], order=3
        )
        gradient = -np.gradient(intensities, 0.1, axis=1)
        idx = gradient.argmax(axis=1)
        keep = (idx > 0) & (idx < len(samples) - 1) & (gradient.max(axis=1) > 12)
        if keep.mean() < 0.6:
            raise ValueError("Insufficient ball outline")
        edge = points[np.arange(len(idx)), idx][keep]
        fit = least_squares(
            lambda p: np.linalg.norm(edge - p[:2], axis=1) - p[2],
            guess,
            loss="soft_l1",
            f_scale=0.4,
        )
        guess = fit.x
        if (
            not fit.success
            or np.linalg.norm(guess[:2] - origin) > 8
            or abs(guess[2] - radius) > 6
        ):
            raise ValueError("Ball outline inconsistent with marker")
    return edge, guess


def _sphere(camera, image, corner, radius, upper):
    origin = np.array(image.shape) // 2
    edge, guess = _contour(image, origin, radius, upper)

    def unit_ray(p):
        v = camera.ray((p + corner - 0.5) / 2)
        return v / np.linalg.norm(v)

    rays = np.stack([unit_ray(p) for p in edge])
    # The cone of tangent rays has sin(half-angle) = radius / distance.
    # Fit that quantity in full-resolution focal units, accounting for k1.
    focal = 2 * camera.focal

    def residual(p):
        return np.linalg.norm(np.cross(rays, unit_ray(p[:2])), axis=1) * focal - p[2]

    fit = least_squares(residual, guess, loss="soft_l1", f_scale=0.4)
    if not fit.success or np.sqrt(np.mean(fit.fun**2)) > 0.75:
        raise ValueError("Ball edge does not fit a sphere")
    center = fit.x[:2]
    sine = fit.x[2] / focal
    if not 0 < sine < 1 or np.linalg.norm(center - origin) > 8:
        raise ValueError("Unreliable ball geometry")
    height = RADIUS * (1 - (unit_ray(center) @ camera.rotation[2]) / sine)
    return replace(camera, height_above_tee=height), (center + corner - 0.5) / 2


def ball_height(camera: BurstCamera, frames, center, *, radius_px=7.0):
    """Return a camera with inferred height above the tee and refined center.

    Supply a sequence of full-resolution BGR frames of a regulation ball at
    rest. Start within about 3 analysis pixels of the true radius and center.
    This measures lens height minus tee height. It cannot separate the two.
    """
    if not 4 <= radius_px <= 20:
        raise ValueError("Unsupported apparent radius")
    half = max(40, int(np.ceil(2 * radius_px)) + 16)
    x, y = np.rint(_pixel(center) * 2 + 0.5).astype(int)
    if not (half <= x < 1920 - half and half <= y < 1080 - half):
        raise ValueError("Ball is too close to the image border")
    patches = []
    for frame in frames:
        if frame.shape != (1080, 1920, 3) or frame.dtype != np.uint8:
            raise ValueError("Expected 1920 × 1080 BGR frames")
        patches.append(
            frame[y - half : y + half + 1, x - half : x + half + 1, 0].copy()
        )
    if not patches:
        raise ValueError("Missing pre-impact frames")
    image = gaussian_filter(np.mean(patches, axis=0), 0.75)
    corner = np.array([x - half, y - half])
    try:
        return _sphere(camera, image, corner, 2 * radius_px, False)
    except ValueError:
        return _sphere(camera, image, corner, 2 * radius_px, True)
