"""Transfer Dimple's procedural swing rig to an animated OpenUSD mesh.

Only the sampler needs the local rig. Kit receives ellipse coefficients at
each sharp exposure sample, with the original strip order and no video.
"""

import numpy as np

# Each strip in whole_render.player has a single surface finish. Keep the
# white lead glove, dark watch, laces, cap and collar independently shaded.
_TRUNK = "Trousers Belt Shirt Collar Skin Skin Skin Hair Cap Trim Trim".split()
_LIMBS = (
    "Skin Eyes Trousers Trousers Sole Shoe ShoeTrim Laces Laces Laces Skin Shirt Skin"
).split()
_PARTS = _TRUNK + _LIMBS + ["Glove", "Glove"] + _LIMBS + ["Skin", "Belt"]
_STEPS = 20
_SCALE = 100_000  # 10 micrometres per integer


def _color(style, key):
    rgb = np.asarray(style[key], dtype=float)
    if rgb.shape != (3,) or not np.all((0 <= rgb) & (rgb <= 1)):
        raise ValueError(f"Invalid golfer color for {key}")
    return rgb


def sample_golfer(swing, seconds, style):
    """Sample the same grip, feet and body as Dimple at this exact instant."""
    from vision.whole_render import player

    joints, axes = swing.body(seconds)
    vertices, ends = player(joints, axes, swing.scale, np.sqrt(_color(style, "shirt")))
    if vertices.shape[1] != _STEPS or len(ends) != len(_PARTS):
        raise ValueError("Unrecognized whole-swing mesh topology")
    # Recover each ellipse exactly (before quantization) from opposing points.
    a, b, c, d = vertices[:, :: _STEPS // 4, :3].astype(float).transpose(1, 0, 2)
    rings = np.stack((a + c, a - c, b - d), axis=1) / 2
    # The oval shoe model can float slightly at address or intersect the
    # mat on a pivot. Plant each sole, preserving foot orientation and joints.
    for i, part in enumerate(_PARTS):
        if part == "Sole":
            start = ends[i - 1] + 1
            ground = vertices[start : ends[i] + 1, :, 2].min()
            rings[start : ends[i + 5] + 1, 0, 2] -= ground
    if not np.isfinite(rings).all():
        raise ValueError("Non-finite golfer pose")
    return {
        "ends": ends,
        "rings": np.rint(rings * _SCALE).astype(np.int32).reshape(-1, 9).tolist(),
    }


def _surface(sample, ends):
    """Reconstruct rings in right-handed USD metres and smooth each strip."""
    rings = np.asarray(sample["rings"], dtype=float)
    if (
        sample["ends"] != ends
        or rings.shape != (ends[-1] + 1, 9)
        or not np.isfinite(rings).all()
    ):
        raise ValueError("Invalid golfer sample or changed topology")
    center, a, b = rings.reshape(-1, 3, 3).transpose(1, 0, 2)[:, :, None, :]
    angle = np.arange(_STEPS)[None, :, None] * (2 * np.pi / _STEPS)
    xyz = center + np.cos(angle) * a + np.sin(angle) * b
    # Mirror Y just like the ball, club and camera in omni_stage.
    xyz *= np.array([1, -1, 1]) / _SCALE
    starts = np.r_[0, np.array(ends[:-1]) + 1]
    along = np.roll(xyz, -1, 0) - np.roll(xyz, 1, 0)
    along[starts] = xyz[starts + 1] - xyz[starts]
    along[ends] = xyz[ends] - xyz[np.array(ends) - 1]
    around = np.roll(xyz, -1, 1) - np.roll(xyz, 1, 1)
    normals = np.cross(along, around)
    normals /= np.maximum(np.linalg.norm(normals, axis=2, keepdims=True), 1e-12)
    return xyz.reshape(-1, 3), normals.reshape(-1, 3)


def attach_golfer(stage, plan):
    """Attach one animated surface and return the sharp-pose/keyframe updater."""
    from pxr import Gf, Sdf, Usd, UsdGeom, UsdShade, Vt

    style = plan["scene"]["golfer"]
    shirt = _color(style, "shirt")
    # Linear diffuse color plus roughness, with distinct cloth, rubber and leather.
    finishes = {
        "Shirt": (shirt, 0.87),
        "Collar": (shirt * 0.55, 0.81),
        "Trousers": (_color(style, "trousers"), 0.85),
        "Skin": (_color(style, "skin"), 0.56),
        "Hair": ((0.033, 0.019, 0.011), 0.87),
        "Eyes": ((0.018, 0.012, 0.009), 0.29),
        "Belt": ((0.028, 0.023, 0.022), 0.47),
        "Cap": ((0.83, 0.82, 0.78), 0.76),
        "Trim": ((0.015, 0.04, 0.071), 0.69),
        "Sole": ((0.049, 0.063, 0.077), 0.78),
        "Shoe": ((0.83, 0.86, 0.87), 0.48),
        "ShoeTrim": ((0.54, 0.61, 0.65), 0.66),
        "Laces": ((0.045, 0.092, 0.123), 0.91),
        "Glove": ((0.87, 0.84, 0.75), 0.58),
    }
    ends = plan["frames"][0][0]["golfer"]["ends"]
    lengths = np.diff([-1, *ends])
    if len(ends) != len(_PARTS) or np.any(lengths < 2) or np.any(lengths > 64):
        raise ValueError("Invalid golfer strip boundaries")
    mesh = UsdGeom.Mesh.Define(stage, "/World/Golfer")
    mesh.CreateSubdivisionSchemeAttr("none")
    mesh.SetNormalsInterpolation(UsdGeom.Tokens.vertex)
    # Close each ring, skipping connections between separate body parts.
    rows = np.delete(np.arange(ends[-1]), ends[:-1])
    first = (rows[:, None] * _STEPS + np.arange(_STEPS)).ravel()
    second = first + 1 - (first % _STEPS == _STEPS - 1) * _STEPS
    quads = np.column_stack((first, first + _STEPS, second + _STEPS, second))
    mesh.CreateFaceVertexCountsAttr([4] * len(first))
    mesh.CreateFaceVertexIndicesAttr(quads.ravel().tolist())
    regions = np.repeat(_PARTS, (lengths - 1) * _STEPS)
    # Contrast piping on each short sleeve above the elbow.
    for i, part in enumerate(_PARTS):
        if part == "Shirt" and i >= len(_TRUNK):
            regions[(first // _STEPS) == ends[i] - 2] = "Collar"
    binding = UsdShade.MaterialBindingAPI.Apply(mesh.GetPrim())
    for name, (color, roughness) in finishes.items():
        path = "/World/Looks/Golfer" + name
        mat = UsdShade.Material.Define(stage, path)
        shader = UsdShade.Shader.Define(stage, path + "/Surface")
        shader.CreateIdAttr("UsdPreviewSurface")
        shader.CreateInput("diffuseColor", Sdf.ValueTypeNames.Color3f).Set(
            Gf.Vec3f(*color)
        )
        shader.CreateInput("roughness", Sdf.ValueTypeNames.Float).Set(roughness)
        mat.CreateSurfaceOutput().ConnectToSource(shader.ConnectableAPI(), "surface")
        subset = binding.CreateMaterialBindSubset(
            name, np.flatnonzero(regions == name).tolist()
        )
        UsdShade.MaterialBindingAPI.Apply(subset.GetPrim()).Bind(mat)
    binding.SetMaterialBindSubsetsFamilyType(UsdGeom.Tokens.partition)

    def update(pose, time=None):
        tick = Usd.TimeCode.Default() if time is None else Usd.TimeCode(float(time))
        xyz, normals = _surface(pose["golfer"], ends)
        for attr, values in (
            (mesh.GetPointsAttr(), xyz),
            (mesh.GetNormalsAttr(), normals),
            (mesh.GetExtentAttr(), np.stack((xyz.min(axis=0), xyz.max(axis=0)))),
        ):
            attr.Set(
                Vt.Vec3fArray.FromNumpy(np.ascontiguousarray(values, dtype=np.float32)),
                tick,
            )

    return update
