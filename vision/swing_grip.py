"""Sculpt one overlapping right-handed grip in the iron's *final* shaft frame.

+Z goes up the shaft, +X points downrange at square address and +Y points
under the handle towards the player. Thumb webs and curled fingers belong on
opposite sides. Keep these shapes independent of legacy left/right mirroring.
"""

import argparse
from pathlib import Path

import numpy as np

from vision.omni_grasp import _surfaces
from vision.omni_hands import _sweep
from vision.swing_fingers import LEFT, RIGHT, WRISTS_MM
from vision.video_club_assets import _material, _mesh


def digit_surface(row, thumb=False, little=False):
    """Round each bone about its centreline and taper after the last joint."""
    from scipy.interpolate import PchipInterpolator

    pts = np.array(row[-4:], float)
    scale = 1.04 if thumb else 0.92 if little else 1.0
    n = np.array(
        [0, 0.25, 0.49, 0.80, 1, 1.17, 1.37, 1.63, 1.87, 2, 2.2, 2.5, 2.73, 2.9, 3]
    )
    p = PchipInterpolator(np.arange(4), pts)(n)
    # Fingertips extend beyond the distalmost skeletal landmark.
    end = pts[-1] - pts[-2]
    end /= np.linalg.norm(end)
    p = np.vstack([p, p[-1] + end * 3.1, p[-1] + end * 4.4])
    if thumb:
        sizes = [17, 18, 17, 16, 15, 14, 13, 12, 11, 11, 10, 10, 9.8, 9, 7, 5, 0.6]
    else:
        sizes = [
            12.2,
            11.1,
            10.5,
            9.9,
            10.2,
            9.7,
            9.2,
            9.0,
            9,
            9.5,
            9.1,
            9.2,
            9,
            8.6,
            7,
            4,
            0.5,
        ]
    return _sweep(p, np.array(sizes) * scale, [0, 1, 0] if thumb else [0, 0, 1], 1.0)


def hands():
    """Use the same anatomical chains for the skin and the joint study."""
    result = []
    for i, chains in enumerate((LEFT, RIGHT)):
        wrist = WRISTS_MM[i]
        hand = [
            digit_surface(row, digit == "Thumb", digit == "Little")
            for digit, row in chains.items()
        ]
        for digit, row in chains.items():
            if digit == "Thumb":
                continue
            # Metacarpal pad from the carpus to this knuckle.
            base, mcp = np.array(row[:2], float)
            path = np.vstack(
                [
                    wrist,
                    (wrist + base) * 0.5,
                    base,
                    base * 0.64 + mcp * 0.36,
                    base * 0.32 + mcp * 0.68,
                    mcp,
                ]
            )
            hand.append(_sweep(path, [20, 20, 17, 16, 15, 13], [0, 0, 1], 1.05))
        # The broad heel follows the carpus into the sleeve, then thins
        # toward the thumb. Keep the overlap pads on the shaft side.
        if not i:
            hand.append(
                _sweep(
                    [
                        [46, -73, 65],
                        wrist,
                        [41, -51, 49],
                        [39, -35, 39],
                        [39, -23, 27],
                        [37, -17, 15],
                        [34, -12, 4],
                    ],
                    [18, 23, 24, 23, 21, 18, 12],
                    [1, 0, 0],
                    1.07,
                )
            )
            hand.append(
                _sweep(
                    [
                        [34, -39, 56],
                        [27, -15, 49],
                        [17, -22, 38],
                        [6, -25, 26],
                        [-2, -25, 12],
                        [-6, -24, -7],
                    ],
                    [14, 15, 15, 14, 13, 10],
                    [1, 0, 0],
                    1.02,
                )
            )
            hand.append(
                _sweep(
                    [
                        [34, -26, 61],
                        [37, -18, 49],
                        [37, -1, 37],
                        [33, -12, 24],
                        [28, -19, 12],
                        [22, -23, 0],
                        [19, -22, -10],
                    ],
                    [16, 21, 22, 23, 21, 15, 9],
                    [1, 0, 0],
                    1.12,
                )
            )
        else:
            hand.append(
                _sweep(
                    [
                        [-61, -51, 9],
                        wrist,
                        [-52, -37, -12],
                        [-46, -28, -23],
                        [-42, -21, -35],
                        [-40, -14, -50],
                        [-37, -10, -63],
                    ],
                    [17, 23, 24, 23, 21, 17, 12],
                    [1, 0, 0],
                    1.09,
                )
            )
            hand.append(
                _sweep(
                    [
                        [-45, -32, -5],
                        [-35, -12, -9],
                        [-29, -23, -15],
                        [-20, -32, -21],
                        [-11, -36, -25],
                        [-4, -37, -29],
                        [1, -34, -34],
                        [4, -31, -41],
                    ],
                    [12, 15, 16, 17, 16, 14, 10, 3],
                    [0, 1, 0],
                    0.86,
                )
            )
            hand.append(
                _sweep(
                    [
                        [-44, -22, -18],
                        [-40, -14, -23],
                        [-40, -10, -32],
                        [-35, -20, -42],
                        [-28, -27, -52],
                        [-23, -29, -62],
                        [-19, -25, -70],
                    ],
                    [14, 18, 20, 21, 18, 13, 6],
                    [1, 0, 0],
                    1.06,
                )
            )
            hand.append(
                _sweep(
                    [
                        [-29, -25, -8],
                        [-24, -30, -18],
                        [-18, -35, -27],
                        [-13, -37, -39],
                        [-8, -35, -49],
                        [0, -29, -60],
                        [5, -24, -67],
                    ],
                    [9, 13, 15, 16, 14, 12, 8],
                    [1, 0, 0],
                    1.1,
                )
            )
        result.append(hand)
    return result


def sculpt():
    return {
        side + part: value
        for side, surface in zip(["Lead", "Trail"], _surfaces(hands()), strict=True)
        for part, value in zip(["points", "faces", "normals"], surface, strict=True)
    }


def patch(points, triangles, normal, along, center, width, height, roundness):
    """Lay a thin rounded patch along the outer surface of the baked mesh."""
    from scipy.spatial import cKDTree

    normal = np.array(normal, float)
    normal /= np.linalg.norm(normal)
    v = np.array(along, float)
    v -= normal * (normal @ v)
    v /= np.linalg.norm(v)
    u = np.cross(v, normal)
    frame = np.stack([u, v, normal], axis=1)
    local = (points * 1000 - center) @ frame
    # Resolve the frontmost surface near each sample. Soften the edge
    # into the underlying mesh with a return ring.
    a = np.arange(64) * np.pi / 32
    h = np.stack([np.cos(a), np.sin(a)], axis=1)
    outline = np.sign(h) * np.abs(h) ** roundness * [width / 2, height / 2]
    ring = np.linspace(0.003, 1.0, 20)[:, None, None]
    uv = outline[None] * ring
    # Trace each sample against the actual outside triangles. Their
    # diameter is bounded by a marching-cubes cell.
    xy = uv.reshape(-1, 2)
    vertices = local[triangles]
    tree = cKDTree(vertices[:, :, :2].mean(1))
    _, idx = tree.query(xy, k=52)
    a, b, c = vertices[idx].transpose(2, 0, 1, 3)

    def cross(e, f):
        return e[..., 0] * f[..., 1] - e[..., 1] * f[..., 0]

    x, y, z = [item[:, :, :2] - xy[:, None] for item in (a, b, c)]
    w = np.stack([cross(y, z), cross(z, x), cross(x, y)], axis=2)
    den = w.sum(2)
    w /= np.where(abs(den) > 1e-12, den, 1)[:, :, None]
    values = (w * np.stack([a[:, :, 2], b[:, :, 2], c[:, :, 2]], axis=2)).sum(2)
    depth = np.where((w.min(2) > -1e-6) & (abs(den) > 1e-12), values, -np.inf).max(1)
    if not np.isfinite(depth).all():
        raise ValueError("Patch must sit entirely on the hand")
    depth = depth.reshape(uv.shape[:2])
    depth += 1.08 - 0.45 * ring[:, :, 0] ** 2
    depth[-1] -= 1.12
    pos = np.dstack([uv, depth]).reshape(-1, 3)
    ij = np.arange(len(pos)).reshape(-1, 64)
    j = np.roll(ij, -1, axis=1)
    faces = np.stack([ij[:-1], ij[1:], j[1:], j[:-1]], axis=-1).reshape(-1, 4)
    return (pos @ frame.T + center) * 0.001, faces


def fit(template, output, mesh, *, gloves=False):
    from pxr import Usd, UsdGeom, Vt

    if template.resolve() == output.resolve():
        raise ValueError("Write the study to its own asset file")
    stage = Usd.Stage.Open(str(template))
    for side in ["Lead", "Trail"]:
        shape = UsdGeom.Mesh.Get(stage, "/Equipment/Hands/" + side)
        pts = np.ascontiguousarray(mesh[side + "points"], dtype="f")
        norms = np.ascontiguousarray(mesh[side + "normals"], dtype="f")
        tri = np.ascontiguousarray(mesh[side + "faces"], dtype="i")
        shape.GetPointsAttr().Set(Vt.Vec3fArray.FromNumpy(pts))
        shape.GetNormalsAttr().Set(Vt.Vec3fArray.FromNumpy(norms))
        shape.GetFaceVertexIndicesAttr().Set(Vt.IntArray.FromNumpy(tri.ravel()))
        shape.GetFaceVertexCountsAttr().Set(
            Vt.IntArray.FromNumpy(np.full(len(tri), 3, dtype="i"))
        )
        shape.GetExtentAttr().Set(
            Vt.Vec3fArray.FromNumpy(np.array([pts.min(0), pts.max(0)]))
        )
    tab = patch(
        mesh["Leadpoints"],
        mesh["Leadfaces"],
        [0.74, -0.67, 0],
        [0.24, 0.38, 1],
        [40, -21, 33],
        30,
        21,
        0.48,
    )
    nail = patch(
        mesh["Trailpoints"],
        mesh["Trailfaces"],
        [0.49, -0.87, 0],
        [-0.44, -0.18, 1],
        [12, -25, -76],
        11.5,
        13,
        0.69,
    )
    _mesh(
        stage,
        "Hands/GloveTab",
        *tab,
        _material(stage, "GloveTab", (0.018, 0.036, 0.063)),
    )
    _mesh(
        stage,
        "Hands/TrailNail",
        *nail,
        _material(stage, "Nail", (0.64, 0.39, 0.27), 0.43),
    )
    if gloves:
        # Keep the closed hand surfaces in the two neutral glove tones even
        # when the stage is opened without the browser's studio lighting.
        from pxr import Gf, UsdShade

        for part, color in {
            "Lead": (0.79, 0.80, 0.80),
            "Trail": (0.55, 0.60, 0.64),
            "TrailNail": (0.55, 0.60, 0.64),
            "GloveTab": (0.40, 0.47, 0.53),
        }.items():
            glove = UsdGeom.Mesh.Get(stage, "/Equipment/Hands/" + part)
            material = _material(stage, "Studio" + part, color, 0.72)
            UsdShade.MaterialBindingAPI.Apply(glove.GetPrim()).Bind(material)
            glove.GetDisplayColorAttr().Set([Gf.Vec3f(*color)])
    if not stage.GetRootLayer().Export(str(output)):
        raise OSError(output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("template", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--archive", type=Path)
    parser.add_argument(
        "--gloves", action="store_true", help="Use two neutral glove tones"
    )
    args = parser.parse_args()
    data = sculpt()
    if args.archive:
        np.savez_compressed(args.archive, **data)
    fit(args.template, args.output, data, gloves=args.gloves)
