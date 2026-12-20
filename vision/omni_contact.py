"""Sample the swept club sole for visual, time-dependent ground response.

The input and plan use metres and seconds relative to planned ball contact.
Neither the resulting effect nor its absence feeds back into the delivery.
"""

from functools import lru_cache

import numpy as np

# Effective compressed pile in metres above the plane, not blade tip height.
_PILE = {
    "mat": 0.0015,
    "tee-grass": 0.003,
    "fairway": 0.006,
    "rough": 0.019,
    "sand": 0.0,
}


@lru_cache(maxsize=96)
def _sole(club, volume_cc=None, sole_profile=False, level_driver=False):
    """Standard head proxy in face-local Dimple coordinates, +Y toward toe."""
    if club == "Driver" or club[0].isdigit() and club.endswith(("W", "H")):
        scale = 1.0 if club == "Driver" else 0.79 if club.endswith("W") else 0.67
        a = np.linspace(np.arccos(0.041 / 0.064), np.pi - 0.01, 16)[:, None]
        b = np.arange(40) * np.pi / 20
        x = np.broadcast_to(0.064 * np.cos(a) - 0.041, (16, 40))
        shell = scale * np.stack(
            (x, 0.062 * np.sin(a) * np.cos(b), 0.030 * np.sin(a) * np.sin(b)), axis=2
        )
        if sole_profile and (club != "Driver" or level_driver):
            if __package__:
                from .omni_equipment import fairway_shell
            else:
                from omni_equipment import fairway_shell
            shell = fairway_shell(shell, club)
        if club == "Driver" and volume_cc is not None:
            if __package__:
                from .omni_equipment import resize_crown
            else:
                from omni_equipment import resize_crown
            shell = resize_crown(shell, volume_cc)
        return shell[:, [*range(20, 40), 0]].reshape(-1, 3) * [1, -1, 1]

    if __package__:
        from .omni_stage import _forged_head
    else:
        from omni_stage import _forged_head

    parts = []

    def collect(name, vertices, faces, finish):
        if name in ("Head/Blade", "Head/Rim"):
            parts.append(vertices)

    _forged_head(club, collect, None, None, None, sole_profile)
    return np.concatenate(parts) * [1, -1, 1]


def make_interaction(swing, row):
    """Find the deepest contiguous grazing pass, independent of the strike label.

    A whiff can still scrape the turf. Never fabricate a collision from a preset.
    Path rows contain time, ground center XY, half-width and penetration in metres.
    """
    scene = row["scene"]
    ground = scene["ground"]
    surface = _PILE[ground]
    sole = _sole(
        row["club"],
        (getattr(swing, "specification", None) or {}).get("volume_cc"),
        getattr(swing, "sole_profile", False),
        "tee_mm" in scene,
    )
    times = np.arange(-320, 321) * 0.00025
    samples = [swing.pose(t) for t in times]
    heads = np.array([p[2] for p in samples])
    faces = np.array([p[3] for p in samples])
    if not (np.isfinite(heads).all() and np.isfinite(faces).all()):
        raise ValueError("Nonfinite club pose")
    swept = sole @ faces.transpose(0, 2, 1) + heads[:, None, :]
    below = surface - swept[:, :, 2]
    immersion = below.max(axis=1)
    event = dict(
        kind="none",
        ground=ground,
        seed=int(scene["seed"]),
        onset=None,
        depth=0.0,
        clipped=False,
        training_ok=True,
        exclusions=[],
        path=[],
    )
    peak = int(np.argmax(immersion))
    # Report impossible overlap as a diagnostic even on a non-cutting mat.
    event["overlap"] = float(max(0.0, immersion[peak] - surface))
    if immersion[peak] <= 0:
        return event
    if ground == "sand":
        kind = "sand-splash"
    elif ground == "mat" or event["overlap"] < 0.001:
        kind = "brush"
    else:
        kind = "divot"
        # A divot must begin at soil, not at the top of the grass.
        below -= surface
        immersion -= surface
    # Suppress a second, separate pass. Don't bridge an interval above ground.
    left = right = peak
    while left > 0 and immersion[left - 1] > 0:
        left -= 1
    while right < len(times) - 1 and immersion[right + 1] > 0:
        right += 1
    start = times[left]
    if left:
        start = np.interp(
            0.0, immersion[left - 1 : left + 1], times[left - 1 : left + 1]
        )
    depth = float(immersion[peak])
    event["clipped"] = bool(right == len(times) - 1 or left == 0)
    # Visual QA only. These limits are study assumptions, not measured tolerances.
    reason, limit = {
        "mat": ("mat_overlap", 0.002),
        "sand": ("sand_overlap", 0.040),
    }.get(ground, ("soil_overlap", 0.025))
    if event["overlap"] > limit:
        event["exclusions"].append(reason)
    if event["clipped"]:
        event["exclusions"].append("contact_window_clipped")
    event["training_ok"] = not event["exclusions"]
    path = []
    for k in range(left, right + 1):
        points = swept[k, below[k] > 0]
        center = np.average(points[:, :2], axis=0, weights=below[k, below[k] > 0])
        half = np.clip(0.5 * np.ptp(points[:, 1]), 0.002, 0.054)
        path.append(
            [float(times[k]), *center.tolist(), float(half), float(immersion[k])]
        )
    # Interpolate the start of the mark between the first submerged sample
    # and its dry predecessor. The first strip tapers to zero width.
    if start < times[left]:
        entry = (
            heads[left]
            + (heads[left] - heads[left - 1]) * (start - times[left]) / 0.00025
        )
        origin = path[0][1:3] + (entry - heads[left])[:2]
        path.insert(0, [float(start), *origin.tolist(), 0.0, 0.0])
    velocity = np.gradient(heads, times, axis=0)[peak]
    event.update(
        kind=kind,
        onset=float(start),
        depth=depth,
        path=path,
        velocity=velocity.tolist(),
    )
    return event


def _response(event):
    """Parameterize a small visible cut and time each fragment to the passing sole."""
    kind = event["kind"]
    path = np.array(event["path"], float)
    if (
        path.ndim != 2
        or path.shape[1] != 5
        or not len(path)
        or not np.isfinite(path).all()
        or np.any(np.diff(path[:, 0]) <= 0)
    ):
        raise ValueError("Invalid ground-contact path")
    # A grass scrape is allowed on a practice swing. Never spray soil on a mat.
    if kind not in ("brush", "divot", "sand-splash") or (
        event["ground"] == "mat" and kind != "brush"
    ):
        raise ValueError("Invalid surface response")
    sand = kind == "sand-splash"
    velocity = np.array(event["velocity"])
    speed = np.linalg.norm(velocity[:2])
    heading = velocity[:2] / max(speed, 1e-8) if speed > 1e-8 else np.array([1.0, 0.0])
    across = np.array([-heading[1], heading[0]])
    rng = np.random.default_rng(event["seed"])
    # Restrict visible disturbance to the impact neighborhood rather than
    # gouging the full length of an unconstrained underground replay arc.
    mid = np.argmin(np.abs(path[:, 1]))
    along = (path[:, 1:3] - path[mid, 1:3]) @ heading
    local = path[(along >= -0.12) & (along <= 0.20)]
    times = np.linspace(local[0, 0], local[-1, 0], 32)
    xyw = np.column_stack([np.interp(times, local[:, 0], col) for col in local.T[1:4]])
    sizes = xyw[:, 2] * np.sin(np.linspace(0, np.pi, len(times))) ** 0.4
    sizes *= rng.uniform(0.75, 1.05, len(times))
    strip = np.zeros((len(times), 4, 3))
    strip[:, :, :2] = (
        xyw[:, None, :2]
        + sizes[:, None, None] * np.array([-1, -0.82, 0.82, 1])[None, :, None] * across
    )
    scale = float(np.clip((event["depth"] / 0.020) ** 0.5, 0.10, 1.0))
    strip[:, :, 2] = 0.0006
    strip[:, [0, 3], 2] += 0.004 * scale if kind != "brush" else 0.0
    strip[:, :, 1] *= -1  # USD Y points left
    if kind == "brush":
        return times, strip, None

    n = int((210 if sand else 78) * scale)
    birth = rng.uniform(times[0], times[-1], n)
    starts = np.column_stack([np.interp(birth, times, col) for col in xyw.T[:2]])
    starts += (
        rng.uniform(-1, 1, (n, 1)) * np.interp(birth, times, sizes)[:, None] * across
    )
    # A shallower, slower pass ejects fewer fragments at a lower speed.
    impulse = np.clip(speed * 0.17 + max(0, -velocity[2]) * 0.5, 0.6, 9.0) * scale
    lateral = rng.uniform(-0.29, 0.29, (n, 1))
    xyvel = impulse * (rng.uniform(0.28, 1, (n, 1)) * heading + lateral * across)
    vz = rng.uniform(0.16, 0.64 if sand else 0.43, n) * impulse
    radius = rng.uniform(0.001, 0.0038 if sand else 0.009, (n, 1, 1)) * (
        0.45 + 0.55 * scale
    )
    shapes = radius * np.array(
        [[1, 0, 0], [-0.8, 0.6, 0], [-0.6, -0.72, 0.2], [0, 0, 1]]
    )
    spin = rng.uniform(-116.0, 116.0, (n, 1))

    def particles(t):
        age = np.clip(t - birth, 0.0, 2 * vz / 9.81)
        points = shapes.copy()
        c, s = np.cos(spin * age[:, None]), np.sin(spin * age[:, None])
        points[:, :, 0] = shapes[:, :, 0] * c - shapes[:, :, 2] * s
        points[:, :, 2] = shapes[:, :, 0] * s + shapes[:, :, 2] * c
        points[:, :, :2] += (starts + xyvel * age[:, None])[:, None, :]
        points[:, :, 1] *= -1
        points[:, :, 2] += (vz * age - 4.905 * age**2)[:, None]
        points[t < birth, :, 2] = -0.05
        return points

    return times, strip, particles


def contact_effect(event, mesh, material):
    """Build the moving USD mark and airborne fragments for a planned response."""
    if event["kind"] == "none":
        return None
    from pxr import UsdGeom, Vt

    times, strip, particles = _response(event)
    color = {
        "divot": (0.085, 0.042, 0.011),
        "sand-splash": (0.49, 0.35, 0.16),
        "brush": (0.037, 0.116, 0.024),
    }[event["kind"]]
    idx = np.arange(strip.shape[0] * 4).reshape(-1, 4)[:-1, :-1].ravel()
    scar = mesh(
        "StrikeMark",
        strip.reshape(-1, 3),
        idx[:, None] + [0, 1, 5, 4],
        material("Cut", color, 0.94),
    )
    scar.CreateDoubleSidedAttr(True)
    if particles:
        grains = particles(times[0])
        color = (
            (0.80, 0.64, 0.39)
            if event["kind"] == "sand-splash"
            else (0.13, 0.078, 0.022)
        )
        triangles = np.array([[0, 1, 2], [0, 3, 1], [1, 3, 2], [0, 2, 3]])
        faces = 4 * np.arange(len(grains))[:, None, None] + triangles
        debris = mesh(
            "Spray",
            grains.reshape(-1, 3),
            faces.reshape(-1, 3),
            material("Ejecta", color, 0.91),
        )

    def write(obj, coordinates, active, tick):
        obj.GetVisibilityAttr().Set(
            UsdGeom.Tokens.inherited if active else UsdGeom.Tokens.invisible, tick
        )
        if active:
            values = Vt.Vec3fArray.FromNumpy(coordinates.reshape(-1, 3).astype("f"))
            obj.GetPointsAttr().Set(values, tick)

    def animate(t, tick):
        if not np.isfinite(t):
            raise ValueError("Expected finite seconds")
        active = t > times[0]
        mark = strip.copy()
        reached = max(0, np.searchsorted(times, t, side="right") - 1)
        mark[reached + 1 :] = mark[reached]
        write(
            scar,
            mark,
            active and (particles is not None or t < times[-1] + 0.085),
            tick,
        )
        if particles:
            write(debris, particles(t), active and t < times[-1] + 1.3, tick)

    return animate
