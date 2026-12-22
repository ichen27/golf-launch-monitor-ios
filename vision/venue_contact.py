"""Indoor impact and rebound against the shared seven-iron room geometry."""

import numpy as np


def distance(center, triangles):
    """Minimum distance to either a triangle interior or one of its edges."""

    def dot(a, b):
        return (a * b).sum(axis=1)

    a, b, c = triangles.transpose(1, 0, 2)
    normal = np.cross(b - a, c - a)
    norm = np.linalg.norm(normal, axis=1, keepdims=True)
    normal = normal / np.maximum(norm, 1e-16)
    inside = norm[:, 0] > 1e-14
    squared = np.full(len(a), np.inf)
    for v, w in ((a, b), (b, c), (c, a)):
        edge = w - v
        inside &= dot(np.cross(edge, center - v), normal) >= 0
        fraction = np.clip(
            dot(center - v, edge) / np.maximum(dot(edge, edge), 1e-16), 0, 1
        )
        delta = center - v - fraction[:, None] * edge
        squared = np.minimum(squared, dot(delta, delta))
    return np.sqrt(np.where(inside, dot(center - a, normal) ** 2, squared).min())


def _faces(mesh, vertices):
    """The exported room surfaces consist of triangles and convex quads."""
    indices = mesh.GetFaceVertexIndicesAttr().Get()
    triangles = []
    first = 0
    for count in mesh.GetFaceVertexCountsAttr().Get():
        if count not in (3, 4):
            raise ValueError("Unexpected indoor surface topology")
        for i in range(1, count - 1):
            triangles.append(
                [indices[first], indices[first + i], indices[first + i + 1]]
            )
        first += count
    return vertices[np.array(triangles)]


def indoor_contact(root, venue):
    """Bracket and refine the first intersection along the baked 240 Hz path.

    Only used for the pinned indoor shot. Sampling every 1/16 tick advances
    the centre by less than a radius. A glancing hit between samples is
    possible, so test the expected surface and time for each reference room.
    """
    if venue not in ("Home", "Bay"):
        return None
    from pxr import Usd, UsdGeom

    stage = Usd.Stage.Open(str(root / venue / "Views.usda"))
    ball = UsdGeom.Sphere.Get(stage, "/World/ShotBall")
    path = ball.GetPrim().GetAttribute("xformOp:translate")
    radius = ball.GetRadiusAttr().Get()
    return _first_hit(path, radius, _objects(stage))


def _first_hit(path, radius, room):
    step = 1 / 16
    times = np.arange(324 + step, 372 + step, step)
    centers = np.array([path.Get(float(t)) for t in times])
    if np.linalg.norm(np.diff(centers, axis=0), axis=1).max() >= radius:
        raise ValueError("Indoor collision sampling too sparse")
    hits = []
    for name, mesh, vertices in room:
        inside = (centers >= vertices.min(0) - radius) & (
            centers <= vertices.max(0) + radius
        )
        indices = np.flatnonzero(inside.all(axis=1))
        if not indices.size:
            continue
        triangles = _faces(mesh, vertices)
        lo, hi = triangles.min(axis=1) - radius, triangles.max(axis=1) + radius
        for i in indices:
            near = triangles[((centers[i] >= lo) & (centers[i] <= hi)).all(axis=1)]
            if len(near) and distance(centers[i], near) <= radius:
                start, end = float(times[i] - step), float(times[i])
                for _ in range(16):
                    mid = (start + end) / 2
                    if distance(np.asarray(path.Get(mid)), near) <= radius:
                        end = mid
                    else:
                        start = mid
                hits.append((end, name))
                break
    if not hits:
        raise ValueError("Expected a physical stop in the indoor reference")
    tick, name = min(hits)
    return dict(tick=tick, object=name)


FPS = 240
IMPACT = 324
GRAVITY = 9.80665
# Effective low-speed losses for a padded wall or loose screen and the
# corresponding floor. These are scenario assumptions, not measured constants.
_MATERIALS = {
    "Bay": dict(
        barrier="Projected_fairway",
        restitution=0.045,
        tangent_retained=0.10,
        floor="Run_out",
        floor_restitution=0.32,
        friction=0.35,
        rolling_deceleration_mps2=1.0,
    ),
    "Home": dict(
        barrier="Padded_practice_wall",
        restitution=0.025,
        tangent_retained=0.09,
        floor="Ash_plank",
        floor_restitution=0.55,
        friction=0.23,
        rolling_deceleration_mps2=0.48,
    ),
}


def _objects(stage):
    from pxr import Usd, UsdGeom

    objects = stage.GetPrimAtPath("/World/Venue/Set/Objects")
    for prim in Usd.PrimRange(objects, Usd.TraverseInstanceProxies()):
        if prim.IsA(UsdGeom.Mesh):
            mesh = UsdGeom.Mesh(prim)
            transform = np.asarray(mesh.ComputeLocalToWorldTransform(IMPACT))
            points = np.asarray(mesh.GetPointsAttr().Get(IMPACT))
            yield prim.GetName(), mesh, points @ transform[:3, :3] + transform[3, :3]


def _wall(venue, path, radius, first, room):
    if venue == "Home":
        # Add a visible padded partition ahead of the billiard table. Reject
        # it if the layout would obstruct the panel or the first flight leg.
        panel = dict(
            object="Padded_practice_wall",
            center_m=[2.04, -0.85, 1.0395],
            size_m=[0.08, 2.0, 2.10],
        )
        half = np.array(panel["size_m"]) / 2
        low, high = panel["center_m"] - half, panel["center_m"] + half
        for name, _, xyz in room:
            overlap = np.minimum(high, xyz.max(0)) - np.maximum(low, xyz.min(0))
            if np.all(overlap > 1e-6):
                raise ValueError(f"Panel intersects {name}")
        start, end = IMPACT, first["tick"]
        target = low[0] - radius
        if not path.Get(start)[0] < target < path.Get(end)[0]:
            raise ValueError("Home wall must intercept the ball before the furniture")
        for _ in range(32):
            mid = (start + end) / 2
            if path.Get(mid)[0] < target:
                start = mid
            else:
                end = mid
        yz = np.asarray(path.Get(end))[1:]
        if np.any(yz < low[1:] + radius) or np.any(yz > high[1:] - radius):
            raise ValueError("Shot misses the padded panel")
        return end, np.array([-1.0, 0, 0]), [panel]

    if first["object"] != "Projected_fairway":
        raise ValueError("Expected the projection screen to intercept the shot")
    tick = first["tick"]
    center = np.asarray(path.Get(tick))
    mesh, xyz = next((m, p) for name, m, p in room if name == first["object"])
    triangles = _faces(mesh, xyz)
    near = triangles[
        (
            (center >= triangles.min(1) - radius)
            & (center <= triangles.max(1) + radius)
        ).all(1)
    ]
    # The screen bows. Use the local distance gradient pointing out of the cloth.
    normal = np.array(
        [
            distance(center + dx, near) - distance(center - dx, near)
            for dx in np.eye(3) * 1e-6
        ]
    )
    if np.linalg.norm(normal) < 1e-8:
        raise ValueError("Undefined screen normal")
    return tick, normal / np.linalg.norm(normal), []


def _return_path(tick, center, incoming, normal, surface, floor_z):
    """Integrate free flight exactly between fractional contacts, then roll."""
    contacts = []
    samples = []
    next_tick = int(np.ceil(tick))

    def record(name, before, after):
        contacts.append(
            dict(
                tick=float(tick),
                object=name,
                position_m=center.tolist(),
                before_mps=before.tolist(),
                after_mps=after.tolist(),
            )
        )

    def advance(duration, acceleration):
        nonlocal next_tick, tick, center, velocity
        end = tick + duration * FPS
        while next_tick < end:
            t = (next_tick - tick) / FPS
            samples.append((center + t * (velocity + 0.5 * t * acceleration)).tolist())
            next_tick += 1
        center = center + duration * (velocity + 0.5 * duration * acceleration)
        velocity = velocity + duration * acceleration
        tick = end

    vn = incoming @ normal
    if vn >= 0 or center[2] <= floor_z:
        raise ValueError("Invalid approach to indoor barrier")
    velocity = (incoming - vn * normal) * surface["tangent_retained"] - vn * surface[
        "restitution"
    ] * normal
    record(surface["barrier"], incoming, velocity)
    for _ in range(32):
        vz = velocity[2]
        t = (vz + np.sqrt(vz**2 + 2 * GRAVITY * (center[2] - floor_z))) / GRAVITY
        advance(t, np.array([0, 0, -GRAVITY]))
        center[2] = floor_z
        before = velocity.copy()
        velocity[2] *= -surface["floor_restitution"]
        # Collapse bounces below a quarter millimetre into rolling contact.
        if velocity[2] ** 2 / (2 * GRAVITY) < 0.00025:
            velocity[2] = 0
        speed = np.linalg.norm(velocity[:2])
        # Effective tangential loss, Coulomb limited. No resolved spin after
        # hitting the barrier. Cap each slide impulse at the rolling transition
        # of a nonspinning solid sphere to avoid an abrupt stop.
        loss = min(2 * speed / 7, surface["friction"] * (velocity[2] - before[2]))
        if speed:
            velocity[:2] *= 1 - loss / speed
        record(surface["floor"], before, velocity)
        if velocity[2] == 0:
            break
    else:
        raise ValueError("Ball did not settle")
    speed = np.linalg.norm(velocity)
    if speed:
        duration = speed / surface["rolling_deceleration_mps2"]
        advance(duration, -velocity / duration)
    samples.extend([center.tolist(), center.tolist()])
    return samples, contacts, float(tick)


def rebound(root, venue, *, flight=None, tee=0.0):
    """Continue the pinned indoor shot or a new delivery in USD world metres until rest.

    Room surfaces are static. The screen and practice wall use effective
    energy loss rather than cloth deformation. Approximate plank seams by a
    plane and neglect air resistance during the slow return to the floor.
    """
    if venue not in _MATERIALS:
        raise ValueError("Expected Bay or Home")
    from pxr import Usd, UsdGeom

    stage = Usd.Stage.Open(str(root / venue / "Views.usda"))
    ball = UsdGeom.Sphere.Get(stage, "/World/ShotBall")
    path = ball.GetPrim().GetAttribute("xformOp:translate")
    radius = ball.GetRadiusAttr().Get()
    if flight is not None:
        # Use a fresh session so other views retain the reference animation.
        from pxr import Gf

        offsets = np.asarray(flight, dtype=float)
        if (
            offsets.ndim != 2
            or offsets.shape[1] != 3
            or len(offsets) < 373
            or not np.isfinite(offsets).all()
            or offsets[:325].any()
        ):
            raise ValueError("Expected relative forward, right, up from address")
        if not 0 <= tee <= 0.102:
            raise ValueError("Invalid tee height")
        anchor = np.asarray(path.Get(IMPACT)) + [0, 0, tee]
        session = stage.GetSessionLayer()
        session.timeCodesPerSecond = FPS
        with Usd.EditContext(stage, session):
            for k, delta in enumerate(offsets[:373]):
                path.Set(Gf.Vec3d(*(anchor + delta * [1, -1, 1])), float(k))
    room = list(_objects(stage))
    first = _first_hit(path, radius, room)
    surface = _MATERIALS[venue].copy()
    tick, normal, changes = _wall(venue, path, radius, first, room)
    floor = max(
        p[:, 2].max() for name, _, p in room if name.startswith(surface["floor"])
    )
    i = int(np.floor(tick))
    incoming = np.array(path.Get(i + 1) - path.Get(i)) * FPS
    samples, contacts, rest = _return_path(
        tick, np.array(path.Get(tick)), incoming, normal, surface, floor + radius
    )
    # Reject a scenario that would require modeling further obstacles or
    # the step back onto the raised hitting mat. Test swept sphere bounds.
    points = np.array([contacts[0]["position_m"], *samples])
    lo = np.minimum(points[:-1], points[1:]) - radius
    hi = np.maximum(points[:-1], points[1:]) + radius
    for name, _, xyz in room:
        if name.startswith(surface["floor"]) or name == surface["barrier"]:
            continue
        if np.any(((hi > xyz.min(0)) & (lo < xyz.max(0))).all(1)):
            raise ValueError(f"Return intersects {name}")
    return dict(
        positions_m=[list(path.Get(k)) for k in range(int(np.ceil(tick)))] + samples,
        fps=FPS,
        impact=IMPACT,
        contacts=contacts,
        materials=surface,
        changed_objects=changes,
        floor_z_m=float(floor),
        rest_tick=rest,
    )


def install_room(stage, motion):
    """Add the physical screen to the new working layer, never to the reference."""
    from pxr import Gf, UsdGeom

    for panel in motion["changed_objects"]:
        cube = UsdGeom.Cube.Define(stage, "/World/Venue/Set/Objects/" + panel["object"])
        cube.CreateSizeAttr(1.0)
        cube.AddTranslateOp().Set(Gf.Vec3d(*panel["center_m"]))
        cube.AddScaleOp().Set(Gf.Vec3f(*panel["size_m"]))
        cube.CreateDisplayColorAttr([Gf.Vec3f(0.028, 0.070, 0.052)])


def keyed_centers(motion):
    """Insert exact contacts between ticks so a short shutter sees the turn."""
    keys = dict(enumerate(motion["positions_m"]))
    for hit in motion["contacts"]:
        keys[hit["tick"]] = hit["position_m"]
    return sorted(keys.items())
