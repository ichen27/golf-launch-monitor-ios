"""Optional tailoring for the animated ring mesh. Only NumPy and OpenUSD in Kit."""

import numpy as np

# Strip order from whole_render.player, including the two hand accessories.
_LENGTHS = (4, 2, 10, 3, 8, 12, 12, 12, 12, 12, 12) + 2 * (
    12,
    12,
    7,
    8,
    12,
    12,
    12,
    12,
    12,
    12,
    8,
    7,
    7,
    12,
    8,
)
_ENDS = np.cumsum(_LENGTHS) - 1
_PHI = np.arange(20) * np.pi / 10


def _unit(vector):
    return vector / np.maximum(np.linalg.norm(vector, axis=-1, keepdims=True), 1e-9)


def _tailor(points):
    """Deform clothing in garment coordinates so folds stay put during turns."""
    if points.shape != (sum(_LENGTHS) * 20, 3) or not np.isfinite(points).all():
        raise ValueError("Unexpected golfer geometry")
    grid = points.reshape(-1, 20, 3).copy()
    strips = np.split(grid, _ENDS[:-1] + 1)
    scale = np.linalg.norm(strips[1][0, 0] - strips[1][0, 10]) / 0.334

    def crease(index, strength, offset=0):
        rows = strips[index]
        radial = rows - rows.mean(axis=1, keepdims=True)
        level = np.arange(len(rows))[:, None]
        # Asymmetric gathers at belt, knees and sleeve hems, in millimetres.
        folds = np.sin(6 * _PHI + level * 1.6 + offset)
        folds += 0.57 * np.sin(3 * _PHI - level * 2.3 + offset)
        rows += (
            _unit(radial)
            * (np.array(strength)[:, None] * folds)[..., None]
            * scale
            * 0.001
        )

    crease(2, [0, 5, 9, 7, 5, 3, 2, 1, 0, 0])
    for side in (11, 26):
        crease(side + 2, [0, 3, 3, 4, 5, 2, 0], side)
        crease(side + 3, [0, 5, 7, 4, 3, 5, 1, 0], side)
        crease(side + 11, [0, 1, 2, 4, 4, 1, 0], side)

    # Bring in the lower face towards the jaw. Keep the eyes, ears and
    # wrist centres and both feet untouched.
    jaw = strips[5][:5]
    center = jaw.mean(axis=1, keepdims=True)
    jaw -= (jaw - center) * np.array([0.19, 0.16, 0.11, 0.05, 0.01])[:, None, None]
    along = np.roll(grid, -1, 0) - np.roll(grid, 1, 0)
    starts = np.r_[0, _ENDS[:-1] + 1]
    along[starts] = grid[starts + 1] - grid[starts]
    along[_ENDS] = grid[_ENDS] - grid[_ENDS - 1]
    normals = _unit(np.cross(along, np.roll(grid, -1, 1) - np.roll(grid, 1, 1)))
    return grid, normals, strips, scale


def _details(strips, scale):
    """Lay panels on the actual moving surface using fractional ring indices."""
    sections = []

    def panel(part, finish, levels, center, width, lift=2, count=5):
        # Each row follows the polygonal cross section, including the seam.
        ring = strips[part]
        v = np.asarray(levels)[:, None]
        u = np.asarray(center).reshape(-1, 1) + np.asarray(width).reshape(
            -1, 1
        ) * np.linspace(-1, 1, count)
        row = np.minimum(v.astype(int), len(ring) - 2).ravel()
        sample = ring[row] + (ring[row + 1] - ring[row]) * (v - row[:, None])[..., None]
        index = np.floor(u).astype(int)
        i = np.arange(len(v))[:, None]
        start = sample[i, index % 20]
        end = sample[i, (index + 1) % 20]
        xyz = start + (end - start) * (u - index)[..., None]
        radial = _unit(xyz - sample.mean(axis=1, keepdims=True))
        xyz += radial * (scale * 0.001 * np.asarray(lift).reshape(-1, 1, 1))
        sections.append((finish, xyz))

    def band(part, finish, levels, lift):
        panel(part, finish, levels, 10, 10, lift, count=21)

    # Raised half placket with three small buttons. Angle the collar
    # points outwards, overlapping the existing neck band.
    panel(2, "Collar", [4.65, 5, 6, 7, 7.8], 5, [0.19, 0.18, 0.18, 0.26, 0.39], 3)
    for level in [4.85, 5.44, 6.32]:
        panel(
            2,
            "Cap",
            [level - 0.05, level, level + 0.05],
            5,
            [0.04, 0.08, 0.04],
            [4, 6, 4],
        )
    for sign in (-1, 1):
        panel(
            2,
            "Collar",
            [5.55, 6, 7, 7.9],
            5 + sign * np.array([0.88, 0.76, 0.84, 1.34]),
            [0.025, 0.32, 0.63, 0.92],
            [6, 8, 12, 15],
        )
        # Belt loops and the curved brows below the brim.
        for offset in (2, 6):
            panel(1, "Trousers", [0, 0.5, 1], 5 + sign * offset, 0.14, [1, 4, 1])
        panel(5, "Hair", [6.04, 6.15], 5 + sign * 1.26, 0.65, 5)
    panel(1, "ShoeTrim", [0.08, 0.92], 5, 0.59, 5)
    panel(1, "Belt", [0.22, 0.78], 5, 0.41, 6)
    panel(5, "Lip", [3.92, 4, 4.08], 5, [0.48, 0.85, 0.44], [1, 3, 1])
    band(8, "Trim", [4.51, 4.78], 1.6)
    for side in (11, 26):
        # Folded hems, rubber welt, curved side panels, glove/hand knuckles.
        band(side + 3, "Trousers", [4.84, 5, 5.27, 5.52], [1, 4, 5, 1])
        band(side + 11, "Collar", [3.90, 4, 4.32], [1, 4, 1])
        band(side + 5, "ShoeTrim", [3.76, 4, 4.74], [1, 2, 2])
        for sign in (-1, 1):
            panel(
                side + 5,
                "Trim",
                [4.74, 5, 6, 7, 7.84],
                5 + sign * np.array([4, 4.14, 4.64, 5.12, 5.45]),
                [0.1, 0.29, 0.36, 0.33, 0.05],
                2,
            )
        for i in range(4):
            level = 3.28 + 1.12 * i
            panel(
                side + 13,
                "Glove" if side == 11 else "Skin",
                [level, level + 0.5, level + 1],
                5.0,
                [1.4, 2.1, 1.4],
                [0.6, 5, 0.6],
                9,
            )
    return sections


def _topology(sections):
    faces, materials, uv = [], [], []
    start = 0
    for name, points in sections:
        h, w, _ = points.shape
        row, col = np.indices((h, w))
        idx = start + row[:-1, :-1].ravel() * w + col[:-1, :-1].ravel()
        faces.append(idx[:, None] + [0, w, w + 1, 1])
        materials.extend([name] * len(idx))
        uv.append(np.column_stack((col.ravel(), row.ravel())) / 10)
        start += h * w
    return np.concatenate(faces), np.asarray(materials), np.concatenate(uv)


def attach_apparel(stage, plan):
    """Call after attach_golfer. Invoke the returned updater just after
    golfer(pose, time), once at each identical time code (or both default).
    """
    from pxr import Gf, Sdf, Usd, UsdGeom, UsdShade, Vt

    body = UsdGeom.Mesh.Get(stage, "/World/Golfer")
    if not body:
        raise ValueError("Attach the golfer before tailoring it")
    mesh = UsdGeom.Mesh.Define(stage, "/World/Apparel")
    mesh.CreateSubdivisionSchemeAttr("none")
    mesh.CreateDoubleSidedAttr(True)
    authored = False

    def topology(sections):
        faces, regions, uv = _topology(sections)
        mesh.CreateFaceVertexCountsAttr([4] * len(faces))
        mesh.CreateFaceVertexIndicesAttr(faces.ravel().tolist())
        st = UsdGeom.PrimvarsAPI(mesh).CreatePrimvar(
            "st", Sdf.ValueTypeNames.TexCoord2fArray, UsdGeom.Tokens.vertex
        )
        st.Set(Vt.Vec2fArray.FromNumpy(np.ascontiguousarray(uv, dtype="f")))
        binding = UsdShade.MaterialBindingAPI.Apply(mesh.GetPrim())
        for name in np.unique(regions):
            path = "/World/Looks/Golfer" + name
            if name == "Lip":
                mat = UsdShade.Material.Define(stage, path)
                shader = UsdShade.Shader.Define(stage, path + "/Surface")
                shader.CreateIdAttr("UsdPreviewSurface")
                tint = np.array(plan["scene"]["golfer"]["skin"]) * [0.73, 0.38, 0.37]
                shader.CreateInput("diffuseColor", Sdf.ValueTypeNames.Color3f).Set(
                    Gf.Vec3f(*tint)
                )
                mat.CreateSurfaceOutput().ConnectToSource(
                    shader.ConnectableAPI(), "surface"
                )
            mat = UsdShade.Material.Get(stage, path)
            subset = binding.CreateMaterialBindSubset(
                str(name), np.flatnonzero(regions == name).tolist()
            )
            UsdShade.MaterialBindingAPI.Apply(subset.GetPrim()).Bind(mat)
        binding.SetMaterialBindSubsetsFamilyType(UsdGeom.Tokens.partition)

    def update(pose, time=None):
        nonlocal authored
        if not np.array_equal(pose["golfer"]["ends"], _ENDS):
            raise ValueError("Unexpected golfer strip layout")
        tick = Usd.TimeCode.Default() if time is None else Usd.TimeCode(float(time))
        grid, normals, strips, scale = _tailor(
            np.asarray(body.GetPointsAttr().Get(tick))
        )
        panels = _details(strips, scale)
        if not authored:
            topology(panels)
            authored = True
        xyz = np.concatenate([panel.reshape(-1, 3) for _, panel in panels])

        def write(attr, values):
            attr.Set(
                Vt.Vec3fArray.FromNumpy(np.ascontiguousarray(values, dtype="f")), tick
            )

        write(body.GetNormalsAttr(), normals.reshape(-1, 3))
        for obj, vertices in [(mesh, xyz), (body, grid.reshape(-1, 3))]:
            write(obj.GetPointsAttr(), vertices)
            write(
                obj.GetExtentAttr(),
                np.stack((vertices.min(axis=0), vertices.max(axis=0))),
            )

    return update
