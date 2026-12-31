"""Reduce independently reconstructed 3-D marker tracks to impact measurements.

The head survey uses the mass center as origin and axes along the local normal
(toward the ball), toe and up the face, in a right-handed frame. World vectors
must also be right-handed. No launch-monitor, solver or camera-model inputs.
"""

import numpy as np
from scipy.spatial.transform import Rotation


def _numbers(value, shape, name):
    raw = np.asarray(value)
    if raw.shape != shape or raw.dtype.kind not in "iuf" or not np.isfinite(raw).all():
        raise ValueError(f"Expected finite numeric {name} of shape {shape}")
    return raw.astype(float)


def _positive(value, name):
    x = float(_numbers(value, (), name))
    if x <= 0:
        raise ValueError(f"Expected positive {name}")
    return x


def _array(value):
    return isinstance(value, (list, np.ndarray)) and np.ndim(value) > 0


def _survey(markers):
    if not _array(markers) or len(markers) < 4:
        raise ValueError("Need at least four surveyed head markers")
    points = _numbers(markers, (len(markers), 3), "head survey")
    spread = np.linalg.svd(points - points.mean(axis=0), compute_uv=False)
    if spread[1] < 0.01 or spread[1] < 0.1 * spread[0]:
        raise ValueError("Insufficient transverse marker spread")
    return points


def _slope(t, points):
    # Center time to avoid poorly conditioned sub-millisecond differences.
    dt = t - t.mean()
    v = dt @ points / (dt @ dt)
    origin = points.mean(axis=0) - t.mean() * v
    residual = points - (origin + t[:, None] * v)
    return origin, v, float(np.max(np.linalg.norm(residual, axis=1)))


def _motion(points, segment, boundary, incoming):
    if not isinstance(segment, dict):
        raise ValueError("Missing marker segment")
    times = segment.get("timeS")
    if not _array(times) or len(times) < 5:
        raise ValueError("Need at least five frames on each side of impact")
    n = len(times)
    t = _numbers(times, (n,), "frame times") - boundary
    dt = np.diff(t)
    gap = -t[-1] if incoming else t[0]
    if (dt <= 0).any() or gap <= 0 or gap > 0.000150001 or dt.max() > 0.000100001:
        raise ValueError("Check order, cadence and distance to contact")
    if not 0.00015 - 1e-10 <= np.ptp(t) <= 0.001000001:
        raise ValueError("Use a 0.15 to 1 ms window on each side of contact")
    observed = _numbers(segment.get("headM"), (n, len(points), 3), "marker positions")
    anchor = points.mean(axis=0)
    centers = observed.mean(axis=1)
    # Absolute orientation with proper rotations. A reflection is never a pose.
    cov = (observed - centers[:, None]).transpose(0, 2, 1) @ (points - anchor)
    u, _, vh = np.linalg.svd(cov)
    u[:, :, -1] *= np.sign(np.linalg.det(u @ vh))[:, None]
    poses = u @ vh
    cg = centers - poses @ anchor
    predicted = points @ poses.transpose(0, 2, 1) + cg[:, None]
    marker_error = float(np.max(np.linalg.norm(predicted - observed, axis=2)))
    origin, v, travel_error = _slope(t, cg)
    # Form world-relative rotations about the nearest measured pose. Fit on
    # only one side so that a velocity jump cannot get smoothed across impact.
    nearest = poses[-1 if incoming else 0]
    angles = Rotation.from_matrix(poses @ nearest.T).as_rotvec()
    if np.max(np.linalg.norm(angles, axis=1)) > 0.5:
        raise ValueError("Excessive head rotation within measurement window")
    offset, omega, angular_error = _slope(t, angles)
    frame = Rotation.from_rotvec(offset).as_matrix() @ nearest
    if marker_error > 0.0003 or travel_error > 0.0003 or angular_error > 0.003:
        raise ValueError("Non-rigid markers or inconsistent head motion")
    if incoming and np.any(np.abs(frame.T @ omega) > 500):
        raise ValueError("Initial head rotation outside the solver range")
    return {
        "time": t,
        "frame": frame,
        "origin": origin,
        "v": v,
        "omega": omega,
        "local": frame.T @ omega,
        "quality": {
            "frames": n,
            "spanS": float(np.ptp(t)),
            "gapS": float(gap),
            "maxMarkerErrorM": marker_error,
            "maxCenterErrorM": travel_error,
            "maxAngleErrorRad": angular_error,
        },
    }


def rotation_input(markers_m, before, first_touch_s):
    """The sole forward-facing measurement. Needs no ball or post-impact data."""
    t = float(_numbers(first_touch_s, (), "first touch"))
    head = _motion(_survey(markers_m), before, t, True)
    return {"headOmegaRadS": head["local"].tolist()}


def _ball(segment, motion):
    t = motion["time"]
    points = _numbers(segment.get("ballM"), (len(t), 3), "ball positions")
    center, speed, error = _slope(t, points)
    if error > 0.0003:
        raise ValueError("Inconsistent ball track")
    motion["quality"]["maxBallErrorM"] = error
    return center, speed


def _face(motion, arm):
    return motion["v"] + np.cross(motion["omega"], motion["frame"] @ arm)


def _check_release(pre, post, arm, start, end, velocity, radius, duration):
    # Independent fits can look arbitrarily clean even for two different hits.
    # Screen gross discontinuities while allowing compression and sliding.
    travel = np.linalg.norm(post["origin"] - pre["origin"])
    head_speed = max(np.linalg.norm(h["v"]) for h in (pre, post))
    if (
        travel > 2 * duration * head_speed + 0.001
        or np.linalg.norm(end - start) > 2 * duration * np.linalg.norm(velocity) + 0.001
    ):
        raise ValueError("Discontinuous motion across contact")
    local = post["frame"].T @ (end - post["origin"]) - arm
    if abs(local[0] - radius) > 0.004 or np.linalg.norm(local[1:]) > 0.020:
        raise ValueError("Inconsistent separation geometry")
    turn = Rotation.from_matrix(post["frame"] @ pre["frame"].T).magnitude()
    max_rate = max(np.linalg.norm(h["omega"]) for h in (pre, post))
    if turn > 2 * duration * max_rate + 0.01:
        raise ValueError("Discontinuous orientation across contact")


def measure(record):
    """Return SI measurements for an initially stationary ball. For scoring only."""
    if not isinstance(record, dict):
        raise ValueError("Expected one synchronized impact record")
    touch = float(_numbers(record.get("firstTouchS"), (), "first touch"))
    release = float(_numbers(record.get("separationS"), (), "separation"))
    if not 0 < release - touch <= 0.002:
        raise ValueError("Invalid contact duration")
    markers = _survey(record.get("markersM"))
    arm = _numbers(record.get("strikeM"), (3,), "contact arm")
    head_mass = _positive(record.get("headMassKg"), "head mass")
    ball_mass = _positive(record.get("ballMassKg"), "ball mass")
    radius = _positive(record.get("ballRadiusM"), "ball radius")
    tensor = _numbers(record.get("headInertiaKgM2"), (3, 3), "head inertia")
    eig = np.linalg.eigvalsh(tensor)
    if (
        not np.allclose(tensor, tensor.T, rtol=0, atol=1e-12)
        or eig[0] <= 0
        or eig[-1] > eig[0] + eig[1] + 1e-12
    ):
        raise ValueError("Invalid head inertia about mass center")
    pre = _motion(markers, record.get("before"), touch, True)
    post = _motion(markers, record.get("after"), release, False)
    start, drift = _ball(record["before"], pre)
    end, velocity = _ball(record["after"], post)
    normal = pre["frame"][:, 0]
    expected = pre["origin"] + pre["frame"] @ arm + radius * normal
    if np.linalg.norm(drift) > 0.5 or np.linalg.norm(start - expected) > 0.001:
        raise ValueError("Check static ball, strike survey and first-touch timing")
    if np.dot(end - start, normal) < -0.001:
        raise ValueError("Ball moved behind the strike")
    _check_release(pre, post, arm, start, end, velocity, radius, release - touch)
    # The undeformed ball starts at rest. Track drift is a check, not
    # independent evidence that a ball resting on a tee was moving.
    approach = float(normal @ _face(pre, arm))
    separation = float(normal @ (velocity - _face(post, arm)))
    if approach <= 0 or separation < 0:
        raise ValueError("Expected approach followed by separation")
    incoming = 0.5 * float(
        head_mass * (pre["v"] @ pre["v"]) + pre["local"] @ tensor @ pre["local"]
    )
    translation = 0.5 * ball_mass * float(velocity @ velocity)
    if incoming <= 0:
        raise ValueError("Missing incoming head energy")
    result = {
        "rotationInput": {"headOmegaRadS": pre["local"].tolist()},
        "postHeadOmegaRadS": post["local"].tolist(),
        "contactTimeS": release - touch,
        "approachMps": approach,
        "separationMps": separation,
        "normalRestitution": separation / approach,
        "incomingHeadJ": incoming,
        "ballTranslationJ": translation,
        "translationFraction": translation / incoming,
        "beforeQuality": pre["quality"],
        "afterQuality": post["quality"],
    }
    if "ballOmegaRadS" in record or "ballInertiaKgM2" in record:
        inertia = _positive(record.get("ballInertiaKgM2"), "ball moment of inertia")
        spin = _numbers(record.get("ballOmegaRadS"), (3,), "outgoing spin")
        spin_energy = 0.5 * inertia * float(spin @ spin)
        result.update(
            ballSpinJ=spin_energy,
            ballEnergyFraction=(translation + spin_energy) / incoming,
        )
    # Shaft work and measurement error can produce apparent gains. Never
    # clip observations into the range of a passive material calibration.
    result["outsidePassiveRange"] = bool(
        result["normalRestitution"] > 1
        or result.get("ballEnergyFraction", result["translationFraction"]) > 1
    )
    return result
