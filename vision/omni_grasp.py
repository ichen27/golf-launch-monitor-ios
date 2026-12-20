"""Blend the palm, thumb web and curled digits into a continuous surface per hand."""

from pathlib import Path

import numpy as np


def _field(sweeps, origin, shape):
    from scipy.ndimage import binary_fill_holes, distance_transform_edt, gaussian_filter
    from scipy.spatial import ConvexHull

    # Rasterize each short segment separately to retain the bent knuckles and
    # finger gaps. Smoothing the union removes the joints between primitives.
    solid = np.zeros(shape, bool)
    for sweep in sweeps:
        for a, b in zip(sweep[:-1], sweep[1:], strict=True):
            p = np.concatenate([a, b]) - origin
            hull = ConvexHull(p).equations
            low = np.floor(p.min(0)).astype(int)
            high = np.ceil(p.max(0)).astype(int) + 1
            # Restrict the half-space tests to this pair's bounding box.
            idx = np.indices(high - low).reshape(3, -1).T + low
            ids = np.arange(len(idx))
            for batch in np.array_split(hull, 5):
                ids = ids[(idx[ids] @ batch[:, :3].T + batch[:, 3] <= 1e-7).all(axis=1)]
            solid[tuple(idx[ids].T)] = True
    # Smooth a signed distance field on a shared 1 mm grid. A plain
    # occupancy blur saturates inside overlapping palms and leaves no
    # information about which surface is nearest.
    solid = binary_fill_holes(solid)
    field = distance_transform_edt(solid).astype("f")
    field -= distance_transform_edt(~solid).astype("f")
    field -= 0.5 * np.sign(field)
    return gaussian_filter(field, 1.35)


def _bevel(a, b, width):
    """Smooth intersection of two volumes, with material inside positive."""
    return np.minimum(a, b) - 0.25 / width * np.maximum(width - abs(a - b), 0) ** 2


def _surfaces(hands):
    from skimage.measure import marching_cubes

    all_points = np.concatenate([s.reshape(-1, 3) for hand in hands for s in hand])
    origin = np.floor(all_points.min(0)) - 6
    shape = np.ceil(all_points.max(0) - origin + 6).astype(int)
    x, y, z = np.ogrid[tuple(slice(lo, lo + n) for lo, n in zip(origin, shape))]
    radius = np.hypot(x, y).astype("f")
    lead, trail = [_field(hand, origin, shape) for hand in hands]
    # Soft pads flatten onto the grip. The 14 mm rubber core and helical
    # cord (315 microns proud) remain clear across the triangulated bore.
    support = np.clip((20 - radius) / 4, 0, 1)
    lead += 1.25 * support
    trail += 1.25 * support
    # Share compressed regions across the two hands, sheltering the upper
    # thumb inside the hollow of the lower palm. The narrow split avoids
    # coincident triangles while keeping surface contact visually closed.
    cover = np.clip((-y - 12) / 8, 0, 1) * np.clip((8 - z) / 12, 0, 1)
    ratio = (0.50 + 0.23 * cover).astype("f")
    split = ratio * lead - (1 - ratio) * trail
    for hand, side in ((lead, split), (trail, -split)):
        surface = _bevel(hand, side - 0.13, 0.86)
        surface = _bevel(surface, radius - 14.405, 0.56)
        points, triangles, normals, _ = marching_cubes(
            surface, 0, allow_degenerate=False
        )
        yield (origin + points) * 0.001, triangles[:, ::-1].astype("i"), normals


def prepare(path):
    """Bake the grasp without any character or motion-capture input."""
    from vision.omni_hands import _WRISTS, _hold, _sweep

    parts = _hold()
    hands = []
    for i, (side, mat) in enumerate((("Lead", "Glove"), ("Trail", "Skin"))):
        sweeps = [
            v
            for k, (m, v) in parts.items()
            if k.startswith(side) and m == mat and not k.endswith("Patch")
        ]
        # Taper the heel into the wrist. The moving cuffs overlap this end.
        wrist = _WRISTS[i]
        sign = 1 if i == 0 else -1
        heel = np.array(
            [
                [sign * 34, -4, wrist[2] - 37],
                [sign * 36, -10, wrist[2] - 24],
                [sign * 35, -21, wrist[2] - 12],
                wrist,
                wrist + [sign * 2, 0, 9],
                wrist + [sign * 3, 0, 14],
            ]
        )
        sweeps.append(_sweep(heel, [12, 20, 23, 23, 22, 13], [1, 0, 0], 1.12))
        if i == 0:
            # Fill the web between the glove thumb and curled forefinger.
            sweeps.append(
                _sweep(
                    [
                        [35, -17, 51],
                        [35, -18, 34],
                        [30, -17, 21],
                        [25, -13, 9],
                        [21, -9, 3],
                    ],
                    [17, 19, 18, 14, 8],
                    [1, 0, 0],
                    0.92,
                )
            )
            sweeps.append(
                _sweep(
                    [
                        [37, -8, 65],
                        [32, -21, 48],
                        [28, -25, 36],
                        [21, -27, 24],
                        [13, -26, 16],
                    ],
                    [16, 19, 17, 13, 7],
                    [0, 1, 0],
                    0.79,
                )
            )
        else:
            # The hollow in the trail palm folds over the lead thumb.
            sweeps.append(
                _sweep(
                    [
                        [-31, -26, -3],
                        [-25, -34, -7],
                        [-16, -38, -10],
                        [-5, -38, -16],
                        [1, -35, -22],
                        [4, -30, -37],
                    ],
                    [19, 22, 22, 20, 14, 5],
                    [0, 1, 0],
                    0.75,
                )
            )
            sweeps.append(
                _sweep(
                    [[-28, -24, -17], [-17, -29, -27], [-5, -29, -38], [-3, -30, -51]],
                    [22, 20, 15, 8],
                    [0, 1, 0],
                    0.86,
                )
            )
        hands.append(sweeps)
    arrays = {}
    for side, surface in zip(("Lead", "Trail"), _surfaces(hands), strict=True):
        for key, val in zip(("points", "faces", "normals"), surface, strict=True):
            arrays[side + key] = val
    with Path(path).open("wb") as file:
        np.savez_compressed(file, **arrays)


def _crossings(vertices, faces, others):
    """Count transverse edge/triangle hits between two closed skin meshes."""
    from scipy.spatial import cKDTree

    edges = np.column_stack((faces.ravel(), np.roll(faces, -1, axis=1).ravel()))
    # Consistent winding gives each undirected edge one ascending instance.
    lines = vertices[edges[edges[:, 0] < edges[:, 1]]]
    mids, center = lines.mean(1), others.mean(1)
    radius = np.linalg.norm(lines[:, 0] - mids, axis=1).max()
    radius += np.linalg.norm(others - center[:, None, :], axis=2).max()
    pairs = cKDTree(mids).sparse_distance_matrix(
        cKDTree(center), radius, output_type="coo_matrix"
    )
    # Möller–Trumbore with the line parameter restricted to the edge.
    start, end = lines[pairs.row].transpose(1, 0, 2)
    a, b, c = others[pairs.col].transpose(1, 0, 2)
    h, q = np.cross(end - start, c - a), np.cross(start - a, b - a)
    det = np.sum((b - a) * h, axis=1)
    with np.errstate(divide="ignore", invalid="ignore"):
        u = np.sum((start - a) * h, axis=1) / det
        v = np.sum((end - start) * q, axis=1) / det
        t = np.sum((c - a) * q, axis=1) / det
        hit = (
            (abs(det) > 1e-10) & (u >= 0) & (v >= 0) & (u + v <= 1) & (t > 0) & (t < 1)
        )
    return int(hit.sum())


def audit(path):
    """Probe baked skin in shaft coordinates, excluding nails and moving cuffs.

    Distances are in mm. Measure the digit bands on the curved underside
    and opposing thumb side of the *final* mesh. The little finger on the
    trail hand rests on the glove, so only nine pads approach the handle.
    """
    from scipy.spatial import cKDTree

    with np.load(path, allow_pickle=False) as data:
        pts = [data[side + "points"] * 1000 for side in ("Lead", "Trail")]
        faces = [data[side + "faces"] for side in ("Lead", "Trail")]
    tris = [p[f] for p, f in zip(pts, faces, strict=True)]
    bands = (
        {"Little": 64, "Ring": 45, "Middle": 25, "Index": 5, "Thumb": -13},
        {"Ring": -21, "Middle": -41, "Index": -65, "Thumb": -62},
    )
    gaps = {}
    crossings = 0
    for i, side in enumerate(("Lead", "Trail")):
        crossings += _crossings(pts[i], faces[i], tris[1 - i])
        x, y, z = tris[i].mean(axis=1).T
        gap = np.hypot(x, y) - 14.315
        for name, level in bands[i].items():
            pad = (np.abs(z - level) < 5) & (y < -13 if name == "Thumb" else y > 5)
            gaps[side + name] = round(float(gap[pad].min()), 4)

    # Closest opposing samples in each independent attachment area.
    x, y, z = pts[1].T
    separation = cKDTree(pts[0]).query(pts[1])[0]
    overlap = (x > 0) & (y > 20) & (z > 0)
    cover = (y < -20) & (abs(x) < 10) & (z < -4)
    return dict(
        skin_edge_crossings=crossings,
        finger_envelope_gap_mm=gaps,
        little_glove_gap_mm=round(float(separation[overlap].min()), 4),
        thumb_palm_gap_mm=round(float(separation[cover].min()), 4),
    )


def attach(stage, materials):
    from pxr import UsdGeom, UsdShade, Vt

    folder = (
        Path(__file__).resolve().parent
        if not __package__
        else Path(stage.GetRootLayer().realPath).parent
    )
    with np.load(folder / "grasp.npz", allow_pickle=False) as data:
        for side, mat in (("Lead", "Glove"), ("Trail", "Skin")):
            prim = UsdGeom.Mesh.Define(stage, "/World/Hands/" + side)
            faces = data[side + "faces"]
            prim.CreateSubdivisionSchemeAttr("none")
            prim.CreatePointsAttr(
                Vt.Vec3fArray.FromNumpy(
                    np.ascontiguousarray(data[side + "points"], dtype="f")
                )
            )
            prim.CreateFaceVertexCountsAttr(
                Vt.IntArray.FromNumpy(np.full(len(faces), 3, "i"))
            )
            prim.CreateFaceVertexIndicesAttr(Vt.IntArray.FromNumpy(faces.ravel()))
            prim.CreateNormalsAttr(
                Vt.Vec3fArray.FromNumpy(
                    np.ascontiguousarray(data[side + "normals"], dtype="f")
                )
            )
            prim.SetNormalsInterpolation("vertex")
            prim.CreateDoubleSidedAttr(True)
            UsdShade.MaterialBindingAPI.Apply(prim.GetPrim()).Bind(materials[mat])
        return data["Trailpoints"] * 1000, data["Trailnormals"]


if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    prepare(parser.parse_args().output)
