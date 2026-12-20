"""One-way cutting by a prescribed iron, in local right/forward/up metres.

The lie is specified independently of the trajectory. A surface can bend
elastically before yielding. Only newly excavated volume does permanent work.
This is an illustrative cutting model, not a measured soil calibration.
"""

from dataclasses import dataclass

import numpy as np

DX = 0.0025
X = np.linspace(-0.2, 0.2, 161)
Y = np.linspace(0, 0.25, 101)


def lie(x, y, rise=0.010):
    """Smooth undulation just forward of the ball. Both contacts at address are level."""

    def profile(v):
        return 0.5 + 0.5 * np.cos(np.pi * np.clip(v, -1, 1))

    return rise * profile(x / 0.16) * profile((y - 0.10) / 0.10)


def _edges(mesh):
    """Densify original polygon edges so the sweep resolves the rounded sole."""
    points = np.asarray(mesh.GetPointsAttr().Get(), float)
    ix = np.array(mesh.GetFaceVertexIndicesAttr().Get())
    edge = np.arange(len(ix)) + 1
    ends = np.cumsum(np.asarray(mesh.GetFaceVertexCountsAttr().Get()))
    edge[ends - 1] = np.r_[0, ends[:-1]]
    pairs = np.unique(np.sort(np.column_stack([ix, ix[edge]]), axis=1), axis=0)
    a, b = points[pairs].transpose(1, 0, 2)
    return np.concatenate(
        [
            np.linspace(p, q, max(2, int(np.ceil(np.linalg.norm(q - p) / 0.001)) + 1))
            for p, q in zip(a, b)
        ]
    )


def sample_sole(stage, shot):
    """Read the actual club from the composed stage. Include sub-tick contact."""
    from pxr import UsdGeom

    parts = []
    for item in ("Blade", "Rim"):
        m = UsdGeom.Mesh.Get(stage, "/World/Actor/PlayerIron/Equipment/Head/" + item)
        parts.append(
            (m, _edges(m), m.GetPointsAttr(), np.asarray(m.GetPointsAttr().Get()[0]))
        )
    origin = np.asarray(shot["ball_m"])[[0, 2, 1]] * [1, -1, 0]
    # Sweep in 25 microsecond steps, under 1 mm travel at this delivery.
    for us in range(-12000, 16001, 25):
        t = us * 1e-6
        tick = shot["impact"] + shot["fps"] * t
        points = []
        for m, p, attr, start in parts:
            mat = np.asarray(m.ComputeLocalToWorldTransform(tick))
            # The reaction layer translates the blade rigidly relative to the grip.
            delta = (
                np.asarray(attr.Get(tick)[0]) - start
                if attr.ValueMightBeTimeVarying()
                else 0
            )
            world = (p + delta) @ mat[:3, :3] + mat[3, :3] - origin
            points.append(world[:, [1, 0, 2]] * [-1, 1, 1])
        yield t, np.concatenate(points)


@dataclass
class Cut:
    rise: float
    depth: np.ndarray
    onset: np.ndarray
    peak_time: np.ndarray
    velocity: np.ndarray
    min_sole: float
    soil_entry: float | None
    penetration: float
    yield_depth: float

    @property
    def volume(self):
        return self.depth.sum() * DX**2

    def remaining(self, x, y):
        a = np.clip((x - X[0]) / DX, 0, len(X) - 1.00001)
        b = np.clip((y - Y[0]) / DX, 0, len(Y) - 1.00001)
        i, j = a.astype(int), b.astype(int)

        def row(k):
            return self.depth[k, j] * (1 - (b - j)) + self.depth[k, j + 1] * (b - j)

        return lie(x, y, self.rise) - row(i) * (1 - (a - i)) - row(i + 1) * (a - i)


def cut(sweep, *, rise=0.010, yield_depth=0.00065):
    """Integrate a height field without double-counting repeated passes."""
    if not 0 <= rise <= 0.020 or not 0 <= yield_depth <= 0.01:
        raise ValueError("Invalid lie or yield depth")
    depth = np.zeros((len(X), len(Y)))
    onset = np.full_like(depth, np.inf)
    peak = np.zeros_like(depth)
    minimum = np.inf
    penetration = 0.0
    entry = None
    samples = []
    for t, pts in sweep:
        if (
            not np.isfinite(t)
            or (samples and t <= samples[-1][0])
            or pts.ndim != 2
            or pts.shape[1] != 3
            or not np.isfinite(pts).all()
        ):
            raise ValueError("Invalid club sweep")
        samples.append((t, pts.mean(axis=0)))
        minimum = min(minimum, float(pts[:, 2].min()))
        if pts[:, 2].min() >= rise:
            continue
        x, y, z = pts.T
        d = lie(x, y, rise) - z
        if d.max() > 0:
            if entry is None:
                entry = t
            penetration = max(penetration, float(d.max()))
        keep = d > yield_depth
        if not keep.any():
            continue
        i = np.rint((x[keep] - X[0]) / DX).astype(int)
        j = np.rint((y[keep] - Y[0]) / DX).astype(int)
        if np.any((i <= 0) | (i >= len(X) - 1) | (j <= 0) | (j >= len(Y) - 1)):
            raise ValueError("Cut beyond the supported soil patch")
        delta = d[keep] - yield_depth
        growing = delta > depth[i, j]
        peak[i[growing], j[growing]] = t
        np.maximum.at(depth, (i, j), delta)
        np.minimum.at(onset, (i, j), t)
    if len(samples) < 2:
        raise ValueError("Need at least two poses")
    times, centres = zip(*samples)
    k = np.argmin(np.abs(times))
    velocity = np.gradient(centres, times, axis=0)[k]
    return Cut(
        rise, depth, onset, peak, velocity, minimum, entry, penetration, yield_depth
    )


def fragments(field, *, density=1150.0, resistance=120000.0, fraction=0.12, seed=171):
    """Partition removed mass. Cap ejection energy by cutting work and tool speed."""
    if not 0 < fraction <= 1 or not 0 < density < 5000 or not 0 < resistance < 1e7:
        raise ValueError("Invalid turf parameters")
    ii, jj = np.nonzero(field.depth)
    if not len(ii):
        return None
    rng = np.random.default_rng(seed)
    m = field.depth[ii, jj] * DX**2 * density
    xy = np.column_stack([X[ii], Y[jj]])
    # Irregular Voronoi clumps carry the mass and time of their source cells.
    n = min(39, len(ii), max(1, round(field.volume / 4e-7)))
    seeds = xy[rng.choice(len(m), n, replace=False, p=m / m.sum())]
    groups = np.argmin(np.sum((xy[:, None, :] - seeds) ** 2, axis=2), axis=1)
    mass = np.bincount(groups, weights=m)

    def avg(values):
        return np.bincount(groups, weights=m * values) / mass

    x, y = avg(xy[:, 0]), avg(xy[:, 1])
    birth = np.zeros(n)
    birth.fill(-np.inf)
    np.maximum.at(birth, groups, field.peak_time[ii, jj])
    radius = (3 * mass / (4 * np.pi * density)) ** (1 / 3)
    area = np.pi * radius**2
    positions = np.column_stack([x, y, field.remaining(x, y) + radius])
    v = field.velocity[:2]
    heading = v / max(1e-9, np.linalg.norm(v))
    across = np.array([-heading[1], heading[0]])
    raw = np.column_stack(
        [heading + rng.normal(0, 0.21, (n, 1)) * across, rng.uniform(0.24, 0.69, n)]
    )
    raw *= rng.uniform(0.62, 1.30, (n, 1))
    work = field.volume * resistance
    scale = np.sqrt(fraction * work / (0.5 * np.sum(mass[:, None] * raw**2)))
    scale = min(scale, 0.55 * np.linalg.norm(v) / np.linalg.norm(raw, axis=1).max())
    velocity = raw * scale
    return dict(
        birth=birth,
        xyz=positions,
        velocity=velocity,
        mass=mass,
        area=area,
        radius=radius,
        work=work,
        energy=float(0.5 * np.sum(mass[:, None] * velocity**2)),
    )


def metrics(field, clumps):
    i, j = np.nonzero(field.depth)
    return dict(
        min_sole_mm=field.min_sole * 1000,
        rise_mm=field.rise * 1000,
        penetration_mm=field.penetration * 1000,
        depth_mm=field.depth.max() * 1000,
        contact_ms=field.soil_entry * 1000 if field.soil_entry is not None else None,
        forward_mm=[float(1000 * Y[j].min()), float(1000 * Y[j].max())]
        if len(j)
        else None,
        width_mm=float(1000 * (np.ptp(X[i]) + DX)) if len(i) else 0.0,
        volume_cm3=field.volume * 1e6,
        fragments=0 if clumps is None else len(clumps["mass"]),
        grams=0.0 if clumps is None else clumps["mass"].sum() * 1000,
        work_j=0.0 if clumps is None else clumps["work"],
        ejection_j=0.0 if clumps is None else clumps["energy"],
    )
