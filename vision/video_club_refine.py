"""Refine visible club spans and smooth a rigid paired-hand animation."""

import numpy as np
from scipy.spatial.transform import Rotation


def smooth_samples(samples, fixed, strength):
    """Minimise squared temporal curvature with exact equality constraints."""
    samples = np.asarray(samples, float)
    fixed = np.asarray(fixed, bool)
    if fixed.shape != (len(samples),) or not np.isfinite(strength) or strength < 0:
        raise ValueError("Expected one pin flag per key and nonnegative strength")
    curvature = np.diff(np.eye(len(samples)), n=2, axis=0)
    cost = np.eye(len(samples)) + strength * (curvature.T @ curvature)
    # Replace the constrained rows instead of adding very large weights.
    cost[fixed] = np.eye(len(samples))[fixed]
    return np.linalg.solve(cost, samples)


def smooth_twist(frames, fixed, strength):
    """Filter only unwrapped grip roll relative to a parallel-transported frame."""
    delta = frames[:-1].swapaxes(1, 2) @ frames[1:]
    q = Rotation.from_matrix(delta).as_quat()
    if np.any(np.linalg.norm(q[:, 2:], axis=1) < 1.0e-8):
        raise ValueError("Antipodal shaft axes cannot determine grip rotation")
    twist = (2 * np.arctan2(q[:, 2], q[:, 3]) + np.pi) % (2 * np.pi) - np.pi
    phase = np.r_[0.0, np.cumsum(twist)]
    residual = smooth_samples(phase, fixed, strength) - phase
    return frames @ Rotation.from_euler("Z", residual).as_matrix()


def fit_spans(axes, view, rays, length, hit, start):
    """Use visible club spans when multiple endpoints constrain the delivery.

    Projected lengths constrain only the absolute depth. Keep the branch of
    the previous solution, and bridge a single missing key across markedly
    opposed rays on the sphere instead of averaging their screen angles.
    """
    marks = [r for r in rays if r.get("source") == "manual" and "head_x" in r]
    # Sparse observations cannot support this two-sided interpolation pass.
    if (
        len(marks) < 6
        or not any(r["key"] < hit for r in marks)
        or not any(r["key"] > hit for r in marks)
    ):
        return axes
    eye = np.asarray(view["toward"])
    shaft = -axes[:, :, 2]
    across = shaft @ eye
    pin = np.zeros(len(axes), dtype=bool)
    update = np.zeros_like(shaft)
    measured = np.zeros(len(axes), dtype=bool)
    if length <= 0.075 or not np.isfinite(view["scale"]) or view["scale"] <= 0:
        raise ValueError("Invalid projected span scale")
    for r in marks:
        i = r["key"]
        pin[i] = True
        if i <= start or i == hit:
            continue
        # Approximate grip centre to head distance using a 75 mm inset
        # from the nominal shaft length. The head centre is off the shaft.
        pixel = np.hypot(r["head_x"] - r["hand_x"], r["head_y"] - r["hand_y"])
        span = np.clip(pixel / (view["scale"] * (length - 0.075)), 0.05, 0.997)
        direction = r["dx"] * np.array(view["right"]) - r["dy"] * np.array(view["up"])
        target = span * direction + np.copysign(np.sqrt(1 - span**2), across[i]) * eye
        update[i] = target - shaft[i]
        measured[i] = True
    ids = np.flatnonzero(measured)
    if not len(ids):
        return axes
    keys = np.arange(len(axes))
    dist = np.abs(keys[:, None] - ids).min(1)
    interpolated = np.stack(
        [np.interp(keys, ids, col[ids]) for col in update.T], axis=1
    )
    # Taper a manual span correction near gaps. A partial correction
    # preserves the depth solver's preference for head and body clearance.
    d = shaft + 0.77 * np.exp(-0.5 * (dist / 1.6) ** 2)[:, None] * interpolated
    d[keys <= start] = shaft[keys <= start]
    d[hit] = shaft[hit]
    norm = np.linalg.norm(d, axis=1)
    if np.any(norm < 1e-8) or not np.isfinite(norm).all():
        raise ValueError("Indeterminate shaft direction")
    d /= norm[:, None]
    for j in range(1, len(axes) - 1):
        if j <= start or j == hit or pin[j] or not pin[j - 1] or not pin[j + 1]:
            continue
        a, b = d[j - 1], d[j + 1]
        if (a @ b - (a @ eye) * (b @ eye)) < -0.47 and a @ b > -0.99:
            mid = a + b
            d[j] = mid / np.linalg.norm(mid)
    normal = np.cross(shaft, d)
    s = np.linalg.norm(normal, axis=1)
    angle = np.arctan2(s, np.sum(shaft * d, axis=1))
    return (
        Rotation.from_rotvec(
            normal * (angle / np.maximum(s, 1e-9))[:, None]
        ).as_matrix()
        @ axes
    )


def smooth_hinge(upper, lower, normal, strength):
    """Regularise elbow swivel without translating shoulder or wrist.

    Near full extension a tiny change to the target can flip the forearm's
    roll. Carry each bend plane onto the next shoulder-to-wrist axis before
    comparing its swivel. Limit any correction by both arc and elbow travel.
    """
    axis = upper + lower
    axis /= np.linalg.norm(axis, axis=1)[:, None]
    cross = np.cross(axis[:-1], axis[1:])
    sine = np.linalg.norm(cross, axis=1)
    step = np.arctan2(sine, (axis[:-1] * axis[1:]).sum(1))
    rot = Rotation.from_rotvec(cross * (step / np.maximum(sine, 1e-9))[:, None])
    transported = rot.apply(normal[:-1])
    twist = np.arctan2(
        np.sum(axis[1:] * np.cross(transported, normal[1:]), axis=1),
        np.sum(transported * normal[1:], axis=1),
    )
    phase = np.r_[0.0, np.cumsum(twist)]
    anchors = np.zeros(len(axis), bool)
    anchors[:-1] |= step > np.pi - 0.001
    anchors[1:] |= step > np.pi - 0.001
    correction = smooth_samples(phase, anchors, strength) - phase
    radial = np.linalg.norm(np.cross(axis, upper), axis=1)
    limit = np.minimum(0.94, 0.065 / np.maximum(radial, 1.0e-8))
    effect = Rotation.from_rotvec(axis * np.clip(correction, -limit, limit)[:, None])
    return effect.apply(upper), effect.apply(lower), effect.apply(normal)
