"""SI trajectories for ejected turf fragments on a static height field.

Each clump is independent, with constant projected area and vertical clearance
radius. Drag, restitution and friction defaults are illustrative assumptions.
"""

import numpy as np


def _height(ground, x, y):
    z = np.broadcast_to(np.asarray(ground(x, y), dtype=float), x.shape)
    if not np.isfinite(z).all():
        raise ValueError("Ground height must be finite")
    return z


def _contact(ground, points, velocity, radius, restitution, friction, quiet):
    """Resolve inward normal velocity and cap the tangential friction impulse."""
    x, y, z = points.T
    floor = _height(ground, x, y) + radius
    hit = np.flatnonzero(z <= floor)
    if not len(hit):
        return hit
    z[hit] = floor[hit]
    x, y = x[hit], y[hit]
    # Average the slope over approximately the fragment footprint.
    d = np.maximum(radius[hit], 0.00025)
    dx = _height(ground, x + d, y) - _height(ground, x - d, y)
    dy = _height(ground, x, y + d) - _height(ground, x, y - d)
    normal = np.column_stack((-dx, -dy, 2 * d))
    normal /= np.linalg.norm(normal, axis=1, keepdims=True)
    v = velocity[hit]
    vn = np.sum(v * normal, axis=1)
    tangent = v - vn[:, None] * normal
    vt = np.linalg.norm(tangent, axis=1)
    rebound = np.where(vn < 0, -restitution * vn, vn)
    rebound[(vn < 0) & (rebound <= quiet)] = 0
    slip = np.maximum(vt - friction * (rebound - vn), 0)
    velocity[hit] = (
        rebound[:, None] * normal + tangent * (slip / np.maximum(vt, 1e-15))[:, None]
    )
    stable = np.hypot(dx, dy) <= friction * (2 * d)
    return hit[stable & (slip == 0) & (rebound == 0)]


def simulate(
    times,
    birth,
    xyz,
    velocity,
    mass,
    area,
    radius,
    ground,
    *,
    gravity=9.81,
    air_density=1.225,
    drag=0.9,
    restitution=0.16,
    friction=0.65,
    step=0.0005,
):
    """Return centres (samples, fragments, 3), Z up, with no pre-birth motion.

    Samples and birth times are in seconds on one clock. Coordinates in metres
    and velocities in m/s have shape (n, 3). Birth, mass (kg), area (m²) and
    clearance radius (m) can be scalars or one value per fragment. The caller
    controls birth visibility and supplies vectorized ground(x, y) in metres.
    """
    times = np.asarray(times, dtype=float)
    p = np.array(xyz, dtype=float, copy=True)
    v = np.array(velocity, dtype=float, copy=True)
    if p.ndim != 2 or p.shape[1] != 3 or p.shape != v.shape:
        raise ValueError("Expected matching (n, 3) positions and velocities")
    if times.ndim != 1 or np.any(np.diff(times) <= 0):
        raise ValueError("Expected increasing sample times")
    n = len(p)
    born, mass, area, radius = [
        np.broadcast_to(np.asarray(value, dtype=float), (n,))
        for value in (birth, mass, area, radius)
    ]
    parameters = (gravity, air_density, drag, restitution, friction, step)
    if not all(
        np.isfinite(q).all()
        for q in (parameters, times, p, v, born, mass, area, radius)
    ):
        raise ValueError("Expected finite fragment inputs")
    if (
        min(parameters) < 0
        or restitution > 1
        or not 0 < step <= 0.001
        or np.any(mass <= 0)
        or np.any(area < 0)
        or np.any(radius < 0)
    ):
        raise ValueError("Invalid physical parameters or integration step")

    out = np.empty((len(times), n, 3))
    if not n:
        return out
    initial = p.copy()
    p[:, 2] = np.maximum(p[:, 2], _height(ground, p[:, 0], p[:, 1]) + radius)
    resistance = 0.5 * air_density * drag * area / mass
    resting = np.zeros(n, dtype=bool)
    clock = born.copy()
    for i, t in enumerate(times):
        duration = np.maximum(t - clock, 0)
        clock = np.maximum(clock, t)
        active = np.flatnonzero((duration > 0) & ~resting)
        if len(active):
            count = int(np.ceil(duration[active].max() / step))
            dt = duration / count
            for _ in range(count):
                h = dt[active]
                pos, speed = p[active], v[active]
                # Split gravity around the exact still-air quadratic drag flow.
                speed[:, 2] -= 0.5 * gravity * h
                q = resistance[active] * np.linalg.norm(speed, axis=1) * h
                scale = np.divide(np.log1p(q), q, out=np.ones_like(q), where=q > 0)
                pos += speed * (h * scale)[:, None]
                speed /= (1 + q)[:, None]
                speed[:, 2] -= 0.5 * gravity * h
                settled = _contact(
                    ground,
                    pos,
                    speed,
                    radius[active],
                    restitution,
                    friction,
                    gravity * step,
                )
                p[active], v[active] = pos, speed
                if len(settled):
                    resting[active[settled]] = True
                    active = active[~resting[active]]
                    if not len(active):
                        break
        out[i] = np.where((t < born)[:, None], initial, p)
    return out
