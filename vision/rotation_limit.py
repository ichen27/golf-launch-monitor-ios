"""Idealized strike recovery from changes in clubhead rotation at impact.

Run python -m vision.rotation_limit. This uses synthetic free-head impulses,
exact launch velocity and known face geometry and inertia. No pixels are read.
The edge observations use the instantaneous orthographic angle derivative.
They ignore finite rotation over the exposure, visibility, shaft and turf forces.
"""

import json

import numpy as np

from vision.impact import MASS, direction, offset_strike
from vision.scene import FPS

MOMENTS = np.array([0.0003, 0.0003, 0.00045])  # World axes, kg m²
HALF_RANGE_MM = np.array([18.0, 12.0])  # Uniform lateral and vertical offsets
VIEW = direction(40, -20)  # Camera looking obliquely downrange


def angle_row(edge, view):
    """Map angular velocity to the angle rate of a projected unit edge.

    For unit viewing direction k, projected edge p and angular velocity w,
    d(angle)/dt = k · (p × (w × edge)) / |p|². A single edge gives one scalar.
    """
    component = view @ edge
    if 1 - component**2 < 1e-8:
        raise ValueError("Edge parallel to view has no projected angle")
    return (view - component * edge) / (1 - component**2)


def _case(rng, offset_mm):
    path = rng.uniform(-6, 6)
    velocity = direction(path, rng.uniform(-3, 6)) * rng.uniform(35, 50)
    face = path + rng.uniform(-5, 5)
    normal = direction(face, rng.uniform(9, 17))
    right = direction(face + 90, 0)
    edges = np.array([right, np.cross(normal, right)])
    center = 0.04 * normal
    arm = center + offset_mm @ edges * 0.001
    ball, _, _, change = offset_strike(velocity, normal, 0.203, MOMENTS, arm, 0.8, 0.22)

    # I Δω = J × arm, where J is the impulse delivered to the ball.
    # Subtract the predicted center response, leaving two unknown offsets.
    impulse = MASS * ball
    residual = change - np.cross(impulse, center) / MOMENTS
    design = (np.cross(impulse, edges * 0.001) / MOMENTS).T
    rows = np.array([angle_row(edge, VIEW) for edge in edges])
    return design, residual, rows


def _estimate(design, observed, sigma):
    """Minimum standardized norm at zero noise. Ridge uses known prior scales."""
    scale = HALF_RANGE_MM / np.sqrt(3)
    penalty = np.broadcast_to(sigma * np.eye(2), (len(design), 2, 2))
    matrix = np.concatenate([design * scale, penalty], axis=1)
    target = np.pad(observed, ((0, 0), (0, 2)))
    return (np.linalg.pinv(matrix) @ target[..., None])[..., 0] * scale


def benchmark(count=3000, seed=8204):
    rng = np.random.default_rng(seed)
    truth = rng.uniform(-HALF_RANGE_MM, HALF_RANGE_MM, size=(count, 2))
    design, change, rows = map(np.stack, zip(*(_case(rng, xy) for xy in truth)))

    def scores(prediction):
        error = np.abs(prediction - truth)
        return dict(
            mae_mm=error.mean(axis=0).round(3).tolist(),
            within_5mm_both=int((error <= 5).all(axis=1).sum()),
        )

    results = {}
    for name, projection in [
        ("face_width_edge", rows[:, :1]),
        ("face_width_and_height_edges", rows),
        ("full_3d", np.eye(3)),
    ]:
        matrix = projection @ design
        observed = (projection @ change[..., None])[..., 0]
        noise = rng.standard_normal(observed.shape)
        results[name] = {}
        for degrees in (0, 0.5, 2):
            # Difference of two adjacent-frame rates, one per side of impact.
            # Four independent per-frame errors give SD = 2 * fps * angle SD.
            sigma = 2 * FPS * np.deg2rad(degrees)
            estimate = _estimate(matrix, observed + sigma * noise, sigma)
            results[name][str(degrees)] = scores(estimate)
    return dict(
        model="Synthetic free driver, instantaneous projected rates, known face, inertia and launch",
        attempts_per_setting=count,
        seed=seed,
        fps=FPS,
        view_azimuth_elevation_deg=[40, -20],
        uniform_offset_height_half_range_mm=HALF_RANGE_MM.tolist(),
        center_guess=scores(np.zeros_like(truth)),
        by_frame_angle_sd_deg=results,
    )


if __name__ == "__main__":
    print(json.dumps(benchmark(), indent=2, allow_nan=False))
