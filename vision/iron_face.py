"""Refine Trail strike offsets from the visible outline of a moving iron.

The face is occluded. Millimetres refer to the generic head in club_pose and
remain inferred. No spin estimate or monitor observation enters this fit.
"""

import numpy as np

from vision.club_pose import project, setup


def _profiles(images, background, pixels, normals):
    """Subpixel outward profile of moving contrast and directional gradient."""
    import cv2

    distances = np.arange(-14, 15)
    coords = pixels[:, :, None] + normals[:, :, None] * distances[None, None, :, None]
    values = []
    for frame, xy in zip(images, coords, strict=True):
        diff = frame.astype(np.float32) - background
        values.append(
            cv2.remap(
                cv2.GaussianBlur(diff, (7, 7), 1.25),
                xy.astype(np.float32),
                None,
                cv2.INTER_LINEAR,
            )
        )
    v = np.array(values)
    offsets = distances[4:-4]
    # A moving edge has both a local gradient and more contrast on the inside.
    gradient = np.abs(v[:, :, 6:-2] - v[:, :, 2:-6])
    step = np.abs(v[:, :, :-8]) - np.abs(v[:, :, 8:])
    score = np.maximum(0, gradient + 0.4 * step - 10)
    peak = score.max(axis=-1)
    mass = score**2 * np.exp(-0.5 * (offsets / 6) ** 2)
    target = (mass @ offsets) / np.maximum(mass.sum(axis=-1), 1e-8)
    w = np.clip((peak - 3) / 24, 0, 1)
    h, width = background.shape
    valid = ((coords > 1) & (coords < [width - 2, h - 2])).all(axis=(-2, -1))
    return target, w * valid


def _solve(t, jacobian, residual, w):
    """Allow independent image drift before and after contact."""
    j = jacobian
    design = np.concatenate(
        [
            j,
            j * np.minimum(t[:, None, None], 0) / 0.01,
            j * np.maximum(t[:, None, None], 0) / 0.01,
        ],
        axis=2,
    ).reshape(-1, 6)
    z = np.zeros(6)
    # Correlated observations along each edge count together. Six and five
    # millimetre scales regularize the correction to the original estimate.
    for _ in range(5):
        delta = residual.ravel() - design @ z
        robust = w.ravel() / np.maximum(1, np.abs(delta) / 3)
        precision = design.T @ (design * robust[:, None]) / 9
        system = precision + np.diag(
            1 / np.array([6.0, 5.0, 13.0, 13.0, 13.0, 13.0]) ** 2
        )
        z = np.linalg.solve(system, design.T @ (robust * residual.ravel()) / 9)
    return z[:2], np.sqrt(np.diag(np.linalg.inv(system))[:2])


def refine(camera, ball, images, times, origin, launch, delivery):
    """Use a calibrated full-resolution grayscale burst from read_burst.

    launch is phone [mph, elevation, direction]. delivery uses Arc fields
    (mph, degrees and toe/high-positive mm). Return None on weak evidence.
    """
    t = np.asarray(times, float)
    frames = np.asarray(images)
    if (
        frames.ndim != 3
        or frames.dtype != np.uint8
        or t.shape != (len(frames),)
        or not np.isfinite(t).all()
        or np.any(np.diff(t) <= 0)
    ):
        raise ValueError("Need aligned, ordered grayscale frames")
    ball, origin, launch = map(
        lambda v: np.asarray(v, dtype=float), (ball, origin, launch)
    )
    if (
        ball.shape != (2,)
        or origin.shape != (2,)
        or not np.isfinite([*ball, *origin]).all()
        or np.any(origin < 0)
        or np.any(origin + frames.shape[:0:-1] > [1920, 1080])
        or np.any(ball * 2 + 0.5 - origin < 0)
        or np.any(ball * 2 + 0.5 - origin >= frames.shape[:0:-1])
        or camera.k1 != 0
    ):
        raise ValueError("Expected undistorted sensor crop with resting ball")
    if launch.shape != (3,) or not np.isfinite(launch).all() or launch[0] <= 0:
        raise ValueError("Need a valid phone launch")
    if delivery["club"] != "7 Iron":
        raise ValueError("Expected seven iron")
    values = np.asarray(
        [
            delivery[k]
            for k in (
                "side",
                "height",
                "face",
                "dynamicLoft",
                "clubSpeed",
                "attack",
                "path",
            )
        ],
        float,
    )
    if not np.isfinite(values).all() or values[4] <= 0:
        raise ValueError("Invalid delivery")
    use = (np.abs(t) >= 0.0015) & (np.abs(t) <= 0.013)
    if (t[use] < 0).sum() < 2 or (t[use] > 0).sum() < 2:
        return None
    bg = np.median(frames, axis=0).astype(np.float32)
    t = t[use]
    ctx = setup(camera, ball, launch, values[4], False)
    q = ctx.prior.copy()
    q[:8] = [values[0] / 1000, values[1] / 1000, *values[2:4], 0.0, *values[4:]]

    def xy(q):
        return project(camera, ctx, t, q) - origin

    pixels = xy(q)
    # The generic head has an upper lip, sole, toe and heel. Exclude
    # rounded corners and the toe-side specular tip of the moving band.
    groups = [
        (np.arange(2, 15), [0, -1]),
        (np.arange(21, 32), [0, 1]),
        (np.arange(36, 44), [1, 0]),
        (np.arange(46, 51), [-1, 0]),
    ]
    idx = np.concatenate([i for i, _ in groups])
    tangent = pixels[:, idx + 1] - pixels[:, idx - 1]
    normals = tangent[:, :, [1, 0]] * [-1, 1]
    normals /= np.maximum(np.linalg.norm(normals, axis=-1, keepdims=True), 1e-8)
    expected = np.vstack([np.tile(n, (len(i), 1)) for i, n in groups])
    normals *= np.sign((normals * expected).sum(axis=-1, keepdims=True))
    residual, w = _profiles(frames[use], bg, pixels[:, idx], normals)
    # One projected derivative per mm. A change in the ball-to-head offset
    # moves the head in the opposite direction to the contact point.
    jac = np.stack(
        [
            ((xy(q + step) - pixels)[:, idx] * normals).sum(axis=-1)
            for step in np.eye(len(q))[:2] * 0.001
        ],
        axis=-1,
    )
    support = []
    start = 0
    for i, _ in groups:
        chunk = w[:, start : start + len(i)]
        support.append(chunk.mean(axis=1))
        chunk /= len(i)
        start += len(i)
    horizontal = np.maximum(*support[2:]) > 0.16
    vertical = np.maximum(*support[:2]) > 0.16
    seen = vertical & horizontal
    if (seen & (t < 0)).sum() < 2 or (seen & (t > 0)).sum() < 2:
        return None
    delta, uncertainty = _solve(t, jac, residual, w * seen[:, None])
    side, height = values[:2] + delta
    if abs(side) > 32 or abs(height) > 17 or np.hypot(side / 32, height / 17) > 1.04:
        return None
    return dict(
        side=float(side),
        height=float(height),
        frames=int(seen.sum()),
        side_scale_mm=float(uncertainty[0]),
        height_scale_mm=float(uncertainty[1]),
    )
