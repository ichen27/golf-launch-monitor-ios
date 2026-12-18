"""Blend the palm, thumb web and curled digits into a continuous surface per hand."""

from pathlib import Path

import numpy as np


def _volume(sweeps, pitch=1.0):
    from scipy.ndimage import binary_fill_holes, gaussian_filter
    from scipy.spatial import ConvexHull
    from skimage.measure import marching_cubes

    # Rasterize each short segment separately to retain the bent knuckles and
    # finger gaps. Smoothing the union removes the joints between primitives.
    cloud = np.concatenate([s.reshape(-1, 3) for s in sweeps])
    origin = cloud.min(0) - 6
    shape = np.ceil((cloud.max(0) + 6 - origin) / pitch).astype(int)
    solid = np.zeros(shape, bool)
    for sweep in sweeps:
        for a, b in zip(sweep[:-1], sweep[1:], strict=True):
            p = (np.concatenate([a, b]) - origin) / pitch
            hull = ConvexHull(p).equations
            low = np.floor(p.min(0)).astype(int)
            high = np.ceil(p.max(0)).astype(int) + 1
            # Restrict the half-space tests to this pair's bounding box.
            idx = np.indices(high - low).reshape(3, -1).T + low
            ids = np.arange(len(idx))
            for batch in np.array_split(hull, 5):
                ids = ids[(idx[ids] @ batch[:, :3].T + batch[:, 3] <= 1e-7).all(axis=1)]
            solid[tuple(idx[ids].T)] = True
    surface = gaussian_filter(binary_fill_holes(solid).astype("f"), 1.6 / pitch)
    points, triangles, normals, _ = marching_cubes(
        surface, 0.46, allow_degenerate=False
    )
    points = origin + points * pitch
    # Preserve the void around the shaft, even at the thumb overlap.
    radius = np.linalg.norm(points[:, :2], axis=1)
    points[:, :2] *= np.maximum(1, 14.51 / np.maximum(radius, 0.01))[:, None]
    return points * 0.001, triangles[:, ::-1].astype("i"), normals


def prepare(path):
    """Bake the grasp without any character or motion-capture input."""
    from vision.omni_hands import _WRISTS, _hold, _sweep

    parts = _hold()
    arrays = {}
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
        for key, val in zip(
            ["points", "faces", "normals"], _volume(sweeps), strict=True
        ):
            arrays[side + key] = val
    with Path(path).open("wb") as file:
        np.savez_compressed(file, **arrays)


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


if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    prepare(parser.parse_args().output)
