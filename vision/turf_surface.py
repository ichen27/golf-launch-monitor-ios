"""Bake the cut and ejected turf onto a fresh copy of the native Fairway set."""

import numpy as np

from . import omni_fairway, omni_venue, range_venue, turf_cut, turf_debris

ROOT = "/Fairway/Response"


def _sample(mesh, pts, tick):
    from pxr import UsdGeom, Vt

    data = Vt.Vec3fArray.FromNumpy(np.ascontiguousarray(pts.reshape(-1, 3), dtype="f"))
    mesh.GetPointsAttr().Set(data, float(tick))
    mesh.CreateExtentAttr().Set(UsdGeom.PointBased.ComputeExtent(data), float(tick))


def _extract(mesh, sides):
    """Move whole faces into the deforming patch. Leave the original UVs intact."""
    from pxr import Vt

    pts = np.asarray(mesh.GetPointsAttr().Get())
    faces = np.asarray(mesh.GetFaceVertexIndicesAttr().Get()).reshape(-1, sides)
    p = pts[faces]
    x, y, _ = p[:, : 2 if sides == 3 else 4].mean(axis=1).T
    inside = (abs(x) < 0.2) & (y > 0) & (y < 0.25)
    if sides == 4 and inside.sum() != 2:
        raise ValueError("Expected two intact Fairway quads at the strike")
    keep = faces[~inside]
    mesh.GetFaceVertexIndicesAttr().Set(Vt.IntArray.FromNumpy(keep.ravel()))
    mesh.GetFaceVertexCountsAttr().Set(Vt.IntArray(len(keep), sides))
    return p[inside]


def _grass(stage, field, times, phases):
    from pxr import UsdGeom, UsdShade

    for i in range(3):
        src = UsdGeom.Mesh.Get(stage, f"/Fairway/Turf/Blades{i}")
        blades = _extract(src, 3)
        if not len(blades):
            continue
        roots = blades[:, :2].mean(axis=1)
        blades[:, :, 2] += turf_cut.lie(*roots[:, :2].T, field.rise)[:, None]
        ix, iy = np.rint((roots[:, :2] - [-0.2, 0]) / turf_cut.DX).astype(int).T
        mat = UsdShade.Material.Get(stage, f"/Fairway/Looks/Tip{i}")
        mesh = range_venue._mesh(
            stage,
            ROOT + f"/Grass{i}",
            blades.reshape(-1, 3),
            np.arange(len(blades) * 3).reshape(-1, 3),
            mat,
        )
        for tick, q in zip(times, phases):
            verts = blades.copy()
            verts[:, :, 2] -= (q[ix, iy] * (0.012 + field.depth[ix, iy]))[:, None]
            _sample(mesh, verts, tick)


def _debris(stage, field, c, impact, fps, soil):
    from pxr import UsdShade

    birth = impact + c["birth"] * fps
    ticks = np.unique(
        np.r_[
            birth,
            np.arange(min(impact, birth.min()) - 0.125, impact + 5, 0.125),
            np.arange(impact + 5, impact + 20, 0.5),
            np.arange(impact + 20, impact + 120, 2),
            np.arange(impact + 120, 592, 4),
            592,
        ]
    )

    def ground(x, y):
        # The lie is a local displacement. Long flights reach a sloped section
        # of the native course beyond the flat 2.6 m strike area.
        return field.remaining(x, y) + omni_fairway._height(x, y)

    centers = turf_debris.simulate(
        (ticks - impact) / fps,
        c["birth"],
        c["xyz"],
        c["velocity"],
        c["mass"],
        c["area"],
        c["radius"],
        ground,
    )
    # Each ragged clod has a soil underside and a green cap. Tumble is
    # illustrative and freezes with travel. Insert exact birth keys so USD
    # interpolation cannot reveal geometry before release.
    n = len(birth)
    rng = np.random.default_rng(140)
    # Uneven rings with a ragged surface and short blades on the upper side.
    # All points stay within the sphere used by the contact integrator.
    sides = 9
    theta = 2 * np.pi * np.arange(sides) / sides
    rings = []
    for height, width in ((-0.59, 0.57), (-0.12, 0.96), (0.39, 0.83), (0.53, 0.55)):
        a = theta + rng.uniform(-0.18, 0.18, (n, sides))
        rings.append(
            np.stack(
                (
                    np.cos(a) * width,
                    np.sin(a) * width,
                    height + rng.uniform(-0.14, 0.14, a.shape),
                ),
                axis=-1,
            )
        )
    body = np.concatenate(rings, axis=1)
    tuft = body[:, :6].copy()
    tuft[:, :, :2] *= 0.86
    tuft[:, :, 2] = 0.44
    leaves = np.stack(
        (
            tuft,
            tuft + [0.12, 0.035, 0],
            tuft + rng.uniform([-0.2, -0.3, 0.17], [0.2, 0.3, 0.53], tuft.shape),
        ),
        axis=2,
    )
    shape = np.concatenate((body, leaves.reshape(n, -1, 3)), axis=1)
    shape *= rng.uniform([0.62, 0.69, 0.61], [1.11, 1.07, 1.03], (n, 1, 3))
    shape /= np.maximum(np.linalg.norm(shape, axis=2, keepdims=True), 1.0)
    dist = np.linalg.norm(np.diff(centers, axis=0, prepend=centers[:1]), axis=2)
    spin = dist.cumsum(axis=0) * rng.uniform(6, 16, n)
    j = np.arange(sides)
    rim = np.c_[j, np.roll(j, -1), np.roll(j, -1) + sides, j + sides]
    wall = np.vstack((rim[:, [0, 1, 2]], rim[:, [0, 2, 3]]))
    disk = np.array([[0, k, k + 1] for k in range(1, sides - 1)])
    cap = UsdShade.Material.Get(stage, "/Fairway/Looks/Tip1")
    for name, material, faces in (
        ("Earth", soil, np.vstack((disk[:, ::-1], wall, wall + sides))),
        (
            "Caps",
            cap,
            np.vstack(
                (
                    wall + 2 * sides,
                    disk + 3 * sides,
                    4 * sides + np.arange(18).reshape(-1, 3),
                )
            ),
        ),
    ):
        count = shape.shape[1]
        idx = (faces + count * np.arange(n)[:, None, None]).reshape(-1, 3)
        mesh = range_venue._mesh(
            stage, ROOT + "/" + name, c["xyz"].repeat(count, axis=0), idx, material
        )
        for tick, xyz, angle in zip(ticks, centers, spin):
            pts = shape.copy()
            co, si = np.cos(angle[:, None]), np.sin(angle[:, None])
            y, z = shape[:, :, 1], shape[:, :, 2]
            pts[:, :, 1], pts[:, :, 2] = co * y - si * z, si * y + co * z
            r = c["radius"] * np.clip((tick - birth) / 0.1, 0, 1)
            _sample(mesh, xyz[:, None, :] + pts * r[:, None, None], tick)


def apply(stage, field, clumps, impact, fps):
    """Modify the supplied stage in memory. Time codes are the native shot ticks."""
    from pxr import UsdGeom, UsdShade

    if not field.rise and not field.volume:
        return
    UsdGeom.Scope.Define(stage, ROOT)
    terrain = UsdGeom.Mesh.Get(stage, "/Fairway/Terrain/CutAway")
    _extract(terrain, 4)
    p, faces = range_venue._grid(
        turf_cut.X, turf_cut.Y, lambda x, y: turf_cut.lie(x, y, field.rise)
    )
    # Interpolate the original six UVs along the original quad edges.
    uv = (
        p[:, :2] / omni_fairway.GRASS_TILE
        + 0.033 * p[:, 1::-1] * (np.sin(1.3 * np.array([0.25, 0.2])) / [0.25, 0.2])
        + [0.37, 0.59]
    )
    sod = range_venue._mesh(
        stage,
        ROOT + "/Sod",
        p,
        faces,
        UsdShade.Material.Get(stage, "/Fairway/Looks/CutAway"),
        uv,
    )
    soil = range_venue._material(
        stage, "/Fairway/Looks/Soil", (0.102, 0.047, 0.017), 0.95
    )
    active = field.depth > 0
    ticks = [impact]
    if active.any():
        first = np.floor(field.onset[active].min() * fps * 8)
        last = np.ceil(field.peak_time[active].max() * fps * 8)
        ticks = impact + np.arange(first - 1, last + 2) / 8
        affected = faces[active.ravel()[faces].any(axis=1)]
        ids, local = np.unique(affected, return_inverse=True)
        # Add sub-grid relief to the exposed boundary, independent of excavated
        # volume. Reuse the native granular normal scan at a smaller scale.
        earth = range_venue._material(
            stage, "/Fairway/Looks/Loam", (0.071, 0.033, 0.013), 0.98
        )
        if not stage.GetRootLayer().anonymous:
            omni_venue._texture(
                stage, "/Fairway/Looks/Loam", omni_venue.GRAIN, normal=True
            )
        rng = np.random.default_rng(178)
        rough = rng.uniform(0.00006, 0.00155, len(ids))
        rough *= np.clip(field.depth.ravel()[ids] / 0.003, 0.14, 1.0)
        dirt = range_venue._mesh(
            stage,
            ROOT + "/Soil",
            p[ids] - [0, 0, 0.0006],
            local.reshape(-1, 4),
            earth,
            p[ids, :2] / 0.24,
        )
    phases = []
    for tick in ticks:
        t = (tick - impact) / fps
        q = np.clip(
            (t - field.onset) / np.maximum(field.peak_time - field.onset, 0.000025),
            0,
            1,
        )
        phases.append(q)
        pts = p.copy()
        pts[:, 2] -= (field.depth * q).ravel()
        _sample(sod, pts, tick)
        if active.any():
            exposed = pts[ids]
            exposed[:, 2] += (0.00070 + rough) * q.ravel()[ids] - 0.0006
            _sample(dirt, exposed, tick)
    _grass(stage, field, ticks, phases)
    if clumps is not None:
        _debris(stage, field, clumps, impact, fps, soil)
