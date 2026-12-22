"""Centre-ray visibility for the held final pose in a venue review.

Use the unmodified composed USD stage. Test opaque, two-sided mesh triangles
at tick 588. Frustum clipping and ball screen size are separate decisions.
"""

import numpy as np

TICK = 588


def _fixture(prim, transform):
    """Mat supports, range rails and the pin. Approximate round edges with 32 sides."""
    if prim.GetTypeName() == "Cube":
        r = prim.GetAttribute("size").Get(TICK) / 2
        ring = np.array([[-r, -r], [r, -r], [r, r], [-r, r]])
        half = r
        axis = 2
    else:
        a = np.arange(32) * np.pi / 16
        ring = np.column_stack([np.cos(a), np.sin(a)]) * prim.GetAttribute(
            "radius"
        ).Get(TICK)
        half = prim.GetAttribute("height").Get(TICK) / 2
        axis = "XYZ".index(prim.GetAttribute("axis").Get(TICK))
    i = np.arange(len(ring))
    j = (i + 1) % len(ring)
    n = len(ring)
    corners = np.concatenate([np.insert(ring, axis, z, axis=1) for z in (-half, half)])
    xyz = corners @ transform[:3, :3] + transform[3, :3]
    cap = np.column_stack((i * 0, i, j))[1:-1]
    return xyz[
        np.vstack(
            (
                np.column_stack((i, j, i + n)),
                np.column_stack((j, j + n, i + n)),
                cap,
                cap + n,
            )
        )
    ]


def _triangles(stage, turf_only=False):
    from pxr import Usd, UsdGeom, UsdSkel

    cache = UsdGeom.XformCache(TICK)
    golfer = "/World/Actor/PlayerIron/Golfer"
    skel = UsdSkel.Cache()
    if not turf_only and stage.GetPrimAtPath(golfer):
        skel.Populate(UsdSkel.Root.Get(stage, golfer), Usd.PrimDefaultPredicate)
        skeleton = UsdSkel.Skeleton.Get(stage, golfer + "/Skeleton")
        skin = skel.GetSkelQuery(skeleton).ComputeSkinningTransforms(TICK)
    for prim in stage.Traverse():
        if turf_only and not str(prim.GetPath()).startswith(
            "/World/Venue/Set/Field/Turf"
        ):
            continue
        if prim.GetTypeName() not in ("Mesh", "Cube", "Cylinder"):
            continue
        item = UsdGeom.Imageable(prim)
        if item.ComputeVisibility(TICK) == "invisible" or item.ComputePurpose() in (
            "guide",
            "proxy",
        ):
            continue
        transform = cache.GetLocalToWorldTransform(prim)
        if not prim.IsA(UsdGeom.Mesh):
            yield _fixture(prim, np.asarray(transform))
            continue
        mesh = UsdGeom.Mesh(prim)
        points = mesh.GetPointsAttr().Get(TICK)
        if prim.GetPath().HasPrefix(golfer):
            binding = skel.GetSkinningQuery(prim)
            if not binding or not binding.ComputeSkinnedPoints(skin, points, TICK):
                raise ValueError("Missing final pose for golfer")
            transform = cache.GetLocalToWorldTransform(skeleton.GetPrim())
        m = np.asarray(transform)
        xyz = np.asarray(points) @ m[:3, :3] + m[3, :3]
        indices = np.asarray(mesh.GetFaceVertexIndicesAttr().Get(TICK))
        counts = np.asarray(mesh.GetFaceVertexCountsAttr().Get(TICK))
        start = np.cumsum(counts) - counts
        # Fans for the venue triangles, quads and convex club caps.
        for i in range(1, counts.max(initial=0) - 1):
            s = start[counts > i + 1]
            yield xyz[indices[np.column_stack((s, s + i, s + i + 1))]]


def _intersections(tri, origin, ray):
    """Return segment parameters where the ray hits a triangle."""
    a, b, c = tri.transpose(1, 0, 2)
    e, f = b - a, c - a
    h = np.cross(ray, f)
    det = np.einsum("ij,ij->i", e, h)
    delta = origin - a
    q = np.cross(delta, e)
    with np.errstate(divide="ignore", invalid="ignore"):
        u = np.einsum("ij,ij->i", delta, h) / det
        v = np.einsum("ij,j->i", q, ray) / det
        t = np.einsum("ij,ij->i", q, f) / det
        hit = (np.abs(det) > 1e-12) & (u >= -1e-9) & (v >= -1e-9) & (u + v <= 1 + 1e-9)
    return t[hit]


def range_ground(stage, points_xyz):
    """Height of the authored driving range turf, NaN outside its footprint."""
    xyz = np.asarray(points_xyz, dtype=float)
    tri = np.concatenate(list(_triangles(stage, True)))
    low, high = tri[:, :, :2].min(axis=1), tri[:, :, :2].max(axis=1)
    heights = np.full(len(xyz), np.nan)
    for i, (x, y, _) in enumerate(xyz):
        candidates = (
            (low[:, 0] <= x) & (x <= high[:, 0]) & (low[:, 1] <= y) & (y <= high[:, 1])
        )
        if candidates.any():
            hits = _intersections(
                tri[candidates], np.array([x, y, 0.0]), np.array([0.0, 0.0, 1.0])
            )
            if hits.size:
                heights[i] = hits.max()
    return heights


def unobstructed(stage, view, points_xyz):
    """Return a mask for absolute USD points in front of the named camera."""
    from pxr import UsdGeom

    camera = UsdGeom.Camera.Get(stage, "/World/" + view)
    if not camera:
        raise ValueError("Missing venue camera")
    m = np.asarray(camera.ComputeLocalToWorldTransform(TICK))
    xyz = np.asarray(points_xyz, dtype=float)
    if xyz.ndim != 2 or xyz.shape[1] != 3 or not np.isfinite(xyz).all():
        raise ValueError("Expected finite 3D points")
    # The local camera looks along -Z. Project each triangle's bounds once.
    rays = (xyz - m[3, :3]) @ m[:3, :3].T
    visible = rays[:, 2] < 0
    if not visible.any():
        return visible
    meshes = list(_triangles(stage))
    if not meshes:
        return visible
    tri = (np.concatenate(meshes) - m[3, :3]) @ m[:3, :3].T
    tri = tri[tri[:, :, 2].min(axis=1) < 0]
    depth = -tri[:, :, 2]
    uv = tri[:, :, :2] / np.maximum(depth[:, :, None], 1e-12)
    lo, hi = uv.min(axis=1), uv.max(axis=1)
    # A triangle crossing the eye plane may project outside these bounds.
    crossing = depth.min(axis=1) <= 0
    lo[crossing] = -np.inf
    hi[crossing] = np.inf
    # Only triangles overlapping the total projected ray window can occlude.
    bounds = rays[visible, :2] / -rays[visible, 2:]
    keep = ((lo <= bounds.max(axis=0)) & (hi >= bounds.min(axis=0))).all(axis=1)
    lo, hi, tri = lo[keep], hi[keep], tri[keep]
    for i in np.flatnonzero(visible):
        ray = rays[i]
        x, y = ray[:2] / -ray[2]
        candidates = (
            (lo[:, 0] <= x) & (x <= hi[:, 0]) & (lo[:, 1] <= y) & (y <= hi[:, 1])
        )
        if candidates.any():
            t = _intersections(tri[candidates], np.zeros(3), ray)
            visible[i] = not np.any((t > 1e-9) & (t < 1 - 1e-9))
    return visible


def range_path(stage, level):
    """Return absolute USD centres through rest for the driving-range review.

    This is a visual approximation. Stop the original level flight on the first
    240 Hz sample touching the mesh, then translate the nearest level-contact
    bounce and rollout to that location. Preserve each subsequent height above
    the local turf. No collision response or slope dynamics are recalculated.
    """
    from pxr import UsdGeom

    ball = UsdGeom.Sphere.Get(stage, "/World/ShotBall")
    impact = level["impact"]
    radius = ball.GetRadiusAttr().Get(impact)
    origin = np.asarray(ball.GetPrim().GetAttribute("xformOp:translate").Get(impact))
    if level["fps"] != 240 or level["position_axes"] != ["forward", "right", "up"]:
        raise ValueError("Expected level flight in 240 Hz Dimple coordinates")
    path = origin + np.asarray(level["positions_m"]) * [1, -1, 1]
    old = impact + round(level["ground"]["contacts"][0]["t"] * level["fps"])
    start = int(np.argmax(path[: old + 1, 2]))
    ground = range_ground(stage, path[start : old + 1])
    hits = np.flatnonzero(path[start : old + 1, 2] <= ground + radius)
    if not len(hits):
        raise ValueError("No range contact before the level-ground bounce")
    first = start + hits[0]
    roll = path[old:].copy()
    roll[:, :2] += path[first, :2] - roll[0, :2]
    surface = range_ground(stage, roll)
    if not np.isfinite(surface).all():
        raise ValueError("Rollout leaves the range turf")
    clearance = np.maximum(0, roll[:, 2] - origin[2])
    clearance[0] = 0
    roll[:, 2] = surface + radius + clearance
    return np.concatenate((path[:first], roll))
