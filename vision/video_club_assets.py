"""Anonymous golfers and rigid paired grasps in the Y-up video swing rig.

All geometry is in metres. The shaft origin lies 100 mm below the butt. At
address +X is downrange and +Z is toward the butt. For a right-handed swing
+Y is on the golfer side of the handle. Mirroring a grasp changes mesh winding,
never the world transform. The static head profiles are illustrative.
"""

from pathlib import Path

import numpy as np

from vision.omni_equipment import club_spec, fairway_shell, resize_crown
from vision.omni_hands import _WRISTS
from vision.omni_stage import _forged_head
from vision.video_swing_rig import _NAMES, _OFFSET, _PARENT

_SKIN = (0.52, 0.275, 0.145)
_WHITE = (0.84, 0.86, 0.85)
_OUTFITS = {
    "blue": ((0.034, 0.218, 0.469), (0.205, 0.236, 0.265)),
    "coral": ((0.650, 0.136, 0.079), (0.024, 0.048, 0.095)),
    "pine": ((0.024, 0.205, 0.128), (0.52, 0.446, 0.334)),
}
# Toe distance and face reference height from the sole, in metres.
_HEADS = {
    "Driver": (0.046, 0.031),
    "3W": (0.036, 0.023),
    "7i": (0.041, 0.011),
    "PW": (0.040, 0.009),
}
_N = 20


def wrist_offsets(lefty):
    """Anatomical left then right, local to the rigid grip frame."""
    if lefty:
        return _WRISTS[::-1] * 0.001
    return _WRISTS * [0.001, -0.001, 0.001]


def _face(club, lefty):
    # Other measured bag lengths share a family head envelope, with their
    # own loft, shaft, lie and sole geometry. These are visual approximations.
    family = (
        "7i"
        if club.endswith("i")
        else "3W"
        if club.endswith("W") and club[0].isdigit()
        else "PW"
    )
    span, height = _HEADS.get(club, _HEADS[family])
    spec = club_spec(club)
    lie, loft = np.deg2rad([spec["lie_deg"], spec["loft_deg"]])
    sign = -1 if lefty else 1
    toe = np.array([0, -sign * np.sin(lie), -np.cos(lie)])
    up = np.array([0, -sign * np.cos(lie), np.sin(lie)])
    x = np.array([1.0, 0.0, 0.0])
    center = (
        np.array([0.011, 0, 0.100 - spec["shaft_span_m"]])
        + span * toe
        + (height - spec["assumed_socket_height_m"]) * up
    )
    basis = np.stack(
        [
            np.cos(loft) * x + np.sin(loft) * up,
            -toe,
            np.cos(loft) * up - np.sin(loft) * x,
        ]
    )
    return center, basis


def sweet_spot(club, lefty):
    """Nominal contact datum on the striking plane, relative to grip origin."""
    return _face(club, lefty)[0]


def _stage(root_name):
    from pxr import Usd, UsdGeom

    stage = Usd.Stage.CreateInMemory()
    UsdGeom.SetStageUpAxis(stage, "Y")
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    stage.SetDefaultPrim(root_name(stage).GetPrim())
    return stage


def _material(stage, name, color, roughness=0.66, metallic=0):
    from pxr import Gf, Sdf, UsdGeom, UsdShade

    looks = stage.GetDefaultPrim().GetPath().AppendChild("Looks")
    UsdGeom.Scope.Define(stage, looks)
    material = UsdShade.Material.Define(stage, looks.AppendChild(name))
    shader = UsdShade.Shader.Define(stage, material.GetPath().AppendChild("Surface"))
    shader.CreateIdAttr("UsdPreviewSurface")
    shader.CreateInput("diffuseColor", Sdf.ValueTypeNames.Color3f).Set(
        Gf.Vec3f(*map(float, color))
    )
    shader.CreateInput("roughness", Sdf.ValueTypeNames.Float).Set(float(roughness))
    shader.CreateInput("metallic", Sdf.ValueTypeNames.Float).Set(float(metallic))
    material.CreateSurfaceOutput().ConnectToSource(
        shader.CreateOutput("surface", Sdf.ValueTypeNames.Token)
    )
    return material


def _mesh(stage, name, points, faces, paint, normals=None):
    from pxr import Gf, UsdGeom, UsdShade, Vt

    mesh = UsdGeom.Mesh.Define(
        stage, str(stage.GetDefaultPrim().GetPath()) + "/" + name
    )
    xyz = np.ascontiguousarray(points, dtype="f")
    counts = (
        np.fromiter(map(len, faces), dtype="i")
        if not isinstance(faces, np.ndarray)
        else np.full(len(faces), faces.shape[1], "i")
    )
    idx = (
        np.concatenate(faces).astype("i")
        if not isinstance(faces, np.ndarray)
        else np.ascontiguousarray(faces, dtype="i").ravel()
    )
    mesh.CreatePointsAttr(Vt.Vec3fArray.FromNumpy(xyz))
    mesh.CreateFaceVertexCountsAttr(Vt.IntArray.FromNumpy(counts))
    mesh.CreateFaceVertexIndicesAttr(Vt.IntArray.FromNumpy(idx))
    mesh.CreateSubdivisionSchemeAttr("none")
    if normals is not None:
        mesh.CreateNormalsAttr(
            Vt.Vec3fArray.FromNumpy(np.ascontiguousarray(normals, dtype="f"))
        )
        mesh.SetNormalsInterpolation("vertex")
    color = paint.ComputeSurfaceSource()[0].GetInput("diffuseColor").Get()
    mesh.CreateDisplayColorAttr([Gf.Vec3f(color)])
    UsdShade.MaterialBindingAPI.Apply(mesh.GetPrim()).Bind(paint)
    return mesh


def _save(stage, path):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    if not stage.GetRootLayer().Export(str(path)):
        raise OSError(path)


def make_character(path, variant, lefty):
    """Write an unscaled 21-joint character with arms ending at the grasp sockets."""
    from pxr import Gf, UsdSkel, Vt

    polo, pants = _OUTFITS[variant]
    stage = _stage(lambda s: UsdSkel.Root.Define(s, "/Golfer"))

    skeleton = UsdSkel.Skeleton.Define(stage, "/Golfer/Skeleton")
    rest = np.tile(np.eye(4), (len(_NAMES), 1, 1))
    rest[:, 3, :3] = _OFFSET
    rest[0, 3, 1] = 0.94
    bind = rest.copy()
    paths = []
    for i, (key, parent) in enumerate(zip(_NAMES, _PARENT, strict=True)):
        paths.append(paths[parent] + "/" + key if i else key)
        if i:
            bind[i] = rest[i] @ bind[parent]
    skeleton.CreateJointsAttr(paths)
    skeleton.CreateJointNamesAttr(_NAMES)
    skeleton.CreateRestTransformsAttr(Vt.Matrix4dArray.FromNumpy(rest))
    skeleton.CreateBindTransformsAttr(Vt.Matrix4dArray.FromNumpy(bind))
    colors = dict(
        Polo=polo,
        Slacks=pants,
        Skin=_SKIN,
        White=_WHITE,
        Rubber=(0.048, 0.055, 0.07),
        Trim=np.array(polo) * 0.52,
        Silver=(0.38, 0.42, 0.46),
        Canvas=(0.52, 0.55, 0.57),
    )
    parts = {}
    theta = np.arange(_N) * 2 * np.pi / _N

    # Circular cross sections. Each ring has up to two bone influences.
    def loft(mat, rings, weights, center=(0, 0, 0), side=None):
        points, faces, bones, strengths = parts.setdefault(mat, ([], [], [], []))
        first = len(points)
        for row in rings:
            y, a, b, *shift = row
            delta = shift[0] if shift else 0
            if side is None:
                xyz = np.column_stack(
                    (a * np.cos(theta), np.full(_N, y), b * np.sin(theta) + delta)
                )
            else:
                xyz = np.column_stack(
                    (
                        np.full(_N, side * y),
                        a * np.cos(theta),
                        b * np.sin(theta) + delta,
                    )
                )
            points.extend(xyz + center)
            left, right, w = weights(y) if callable(weights) else (weights, weights, 0)
            bones.extend([(_NAMES.index(left), _NAMES.index(right))] * _N)
            strengths.extend([(1 - w, w)] * _N)
        hull = [list(range(first, first + _N))]
        for row in range(len(rings) - 1):
            start = first + row * _N
            for k in range(_N):
                a = start + k
                b = start + (k + 1) % _N
                hull.append([a, a + _N, b + _N, b])
        hull.append(list(range(len(points) - 1, len(points) - _N - 1, -1)))
        faces.extend([f[::-1] if side == 1 else f for f in hull])

    def oval(mat, joint, center, radii):
        a, h, b = radii
        angles = np.linspace(-1.49, 1.49, 9)
        loft(
            mat,
            [(h * np.sin(t), a * np.cos(t), b * np.cos(t)) for t in angles],
            joint,
            center,
        )

    def blend(first, second, start, end):
        return lambda t: (
            first,
            second,
            float(np.clip((t - start) / (end - start), 0, 1)),
        )

    def trunk(y):
        if y < 0.22:
            return blend("Hips", "Spine", 0.04, 0.22)(y)
        return blend("Spine", "Chest", 0.22, 0.46)(y)

    # Tucked polo, raised collar, front placket, buttons, waistband and buckle.
    loft(
        "Polo",
        [
            (0.019, 0.143, 0.093),
            (0.067, 0.148, 0.098),
            (0.080, 0.153, 0.101),
            (0.092, 0.148, 0.095),
            (0.102, 0.156, 0.10),
            (0.12, 0.152, 0.096),
            (0.155, 0.149, 0.094),
            (0.235, 0.158, 0.097),
            (0.33, 0.173, 0.112),
            (0.417, 0.183, 0.12),
            (0.48, 0.197, 0.104),
            (0.51, 0.199, 0.096),
            (0.542, 0.176, 0.084),
            (0.569, 0.092, 0.077),
        ],
        trunk,
    )
    loft(
        "Trim",
        [(0.550, 0.104, 0.084), (0.566, 0.099, 0.081), (0.591, 0.077, 0.071)],
        "Chest",
    )
    loft(
        "Polo",
        [(0.569, 0.085, 0.075), (0.578, 0.082, 0.074), (0.596, 0.076, 0.070)],
        "Chest",
    )
    loft(
        "Trim",
        [
            (0.44, 0.013, 0.004, 0.115),
            (0.49, 0.015, 0.005, 0.102),
            (0.552, 0.014, 0.005, 0.083),
        ],
        "Chest",
    )
    for y, z in [(0.462, 0.114), (0.497, 0.104), (0.532, 0.093)]:
        oval("White", "Chest", (0, y, z), (0.004, 0.004, 0.003))
    loft(
        "Slacks",
        [
            (-0.093, 0.086, 0.074),
            (-0.065, 0.145, 0.091),
            (-0.02, 0.164, 0.109),
            (0.015, 0.16, 0.105),
            (0.059, 0.149, 0.099),
        ],
        "Hips",
    )
    loft("Rubber", [(0.018, 0.161, 0.107), (0.052, 0.154, 0.104)], "Hips")
    oval("Silver", "Hips", (0, 0.036, 0.107), (0.034, 0.020, 0.006))

    # Anonymous profile, separate neck, cap crown, band and brim.
    loft(
        "Skin",
        [
            (0.524, 0.063, 0.060),
            (0.586, 0.057, 0.056),
            (0.638, 0.055, 0.055),
            (0.690, 0.068, 0.060),
        ],
        blend("Chest", "Neck", 0.54, 0.62),
    )
    loft(
        "Skin",
        [
            (-0.114, 0.028, 0.037, 0.041),
            (-0.104, 0.047, 0.064, 0.029),
            (-0.08, 0.065, 0.083, 0.015),
            (-0.025, 0.077, 0.094, 0.005),
            (0.023, 0.078, 0.094),
            (0.074, 0.063, 0.076),
            (0.097, 0.027, 0.039),
        ],
        "Head",
        (0, 0.74, 0),
    )
    oval("Skin", "Head", (0, 0.711, 0.095), (0.013, 0.020, 0.012))
    for sign in (-1, 1):
        oval("Skin", "Head", (sign * 0.075, 0.726, 0), (0.012, 0.027, 0.016))
    loft(
        "White",
        [
            (0.756, 0.085, 0.102),
            (0.775, 0.086, 0.103),
            (0.812, 0.081, 0.094),
            (0.84, 0.055, 0.059),
            (0.85, 0.013, 0.016),
        ],
        "Head",
    )
    loft("Trim", [(0.757, 0.086, 0.103), (0.766, 0.087, 0.104)], "Head")
    oval("White", "Head", (0, 0.755, 0.108), (0.087, 0.008, 0.064))
    oval("Trim", "Head", (0, 0.85, 0), (0.009, 0.005, 0.009))

    for s, side in ((1, "Left"), (-1, "Right")):
        arm, fore = side + "Arm", side + "ForeArm"

        def arm_part(mat, rows, weights):
            loft(mat, rows, weights, (0, 0.52, 0), s)

        arm_part(
            "Polo",
            [
                (0.132, 0.017, 0.019),
                (0.145, 0.043, 0.053),
                (0.173, 0.060, 0.069),
                (0.21, 0.066, 0.074),
                (0.253, 0.064, 0.071),
                (0.30, 0.06, 0.066),
                (0.313, 0.061, 0.065),
                (0.335, 0.058, 0.063),
            ],
            arm,
        )
        arm_part("Trim", [(0.315, 0.063, 0.066), (0.335, 0.060, 0.064)], arm)
        arm_part(
            "Skin",
            [
                (0.30, 0.049, 0.053),
                (0.37, 0.052, 0.051),
                (0.414, 0.049, 0.049),
                (0.475, 0.04, 0.041),
                (0.505, 0.038, 0.04),
                (0.521, 0.036, 0.039),
                (0.538, 0.038, 0.04),
                (0.59, 0.041, 0.042),
                (0.662, 0.036, 0.037),
                (0.748, 0.027, 0.028),
                (0.794, 0.024, 0.024),
                (0.802, 0.018, 0.018),
            ],
            blend(arm, fore, 0.49, 0.55),
        )
        if (s == 1) != lefty:
            arm_part(
                "White",
                [(0.765, 0.029, 0.029), (0.795, 0.026, 0.026), (0.802, 0.021, 0.021)],
                fore,
            )
            arm_part("Trim", [(0.764, 0.0295, 0.0295), (0.769, 0.0295, 0.0295)], fore)

        thigh, shin, foot = [side + k for k in ("UpLeg", "Leg", "Foot")]
        loft(
            "Slacks",
            [
                (-0.849, 0.058, 0.070, 0.015),
                (-0.829, 0.06, 0.068, 0.01),
                (-0.818, 0.063, 0.068, 0.006),
                (-0.799, 0.060, 0.064),
                (-0.775, 0.056, 0.061),
                (-0.729, 0.054, 0.059),
                (-0.625, 0.059, 0.067),
                (-0.531, 0.065, 0.073),
                (-0.467, 0.063, 0.071),
                (-0.446, 0.064, 0.071),
                (-0.427, 0.066, 0.069),
                (-0.410, 0.064, 0.071),
                (-0.349, 0.071, 0.078),
                (-0.241, 0.082, 0.089),
                (-0.135, 0.093, 0.100),
                (-0.055, 0.089, 0.09),
                (-0.015, 0.072, 0.079),
                (0.026, 0.048, 0.063),
            ],
            blend(thigh, shin, -0.39, -0.482),
            (s * 0.098, 0, 0),
        )

        def shoe(mat, rows):
            loft(mat, rows, foot, (s * 0.098, 0, 0))

        shoe("Rubber", [(-0.94, 0.056, 0.136, 0.062), (-0.929, 0.058, 0.14, 0.062)])
        shoe(
            "White",
            [
                (-0.929, 0.059, 0.14, 0.062),
                (-0.912, 0.059, 0.141, 0.062),
                (-0.905, 0.058, 0.139, 0.061),
                (-0.884, 0.055, 0.131, 0.058),
                (-0.869, 0.048, 0.115, 0.046),
                (-0.846, 0.046, 0.084, 0.021),
                (-0.826, 0.045, 0.071, 0.005),
            ],
        )
        for y, z in [(-0.868, 0.145), (-0.859, 0.126), (-0.850, 0.108)]:
            oval("Canvas", foot, (s * 0.098, y, z), (0.026, 0.004, 0.01))

    for key, (points, faces, bones, strengths) in parts.items():
        points = np.asarray(points) + [0, 0.94, 0]
        # Smooth, area-weighted rest normals.
        normals = np.zeros_like(points)
        for face in faces:
            q = points[face]
            normals[face] += np.cross(q[1] - q[0], q[2] - q[0])
        normals /= np.maximum(np.linalg.norm(normals, axis=1, keepdims=True), 1e-10)
        material = _material(stage, key, colors[key])
        mesh = _mesh(stage, key, points, faces, material, normals)
        skin_api = UsdSkel.BindingAPI.Apply(mesh.GetPrim())
        skin_api.CreateSkeletonRel().SetTargets([skeleton.GetPath()])
        skin_api.CreateGeomBindTransformAttr(Gf.Matrix4d(1))
        skin_api.CreateJointIndicesPrimvar(False, 2).Set(
            Vt.IntArray.FromNumpy(np.array(bones, "i").ravel())
        )
        skin_api.CreateJointWeightsPrimvar(False, 2).Set(
            Vt.FloatArray.FromNumpy(np.array(strengths, "f").ravel())
        )
    _save(stage, path)


def _band(count, sides):
    a = np.arange((count - 1) * sides, dtype="i")
    b = a + (1 - np.where(a % sides == sides - 1, sides, 0))
    return np.stack([a, b, b + sides, a + sides], axis=1)


def _shaft(stage, club, paints):
    length = club_spec(club)["shaft_span_m"]
    wood = club in ("Driver", "3W", "5W")
    base = 0.100 - length
    angle = 2 * np.pi * np.arange(48) / 48
    radial = np.stack((np.cos(angle), np.sin(angle)), axis=1)

    def lathe(name, rows, finish):
        z, r = np.asarray(rows).T
        xyz = np.empty((len(z), len(angle), 3))
        xyz[:, :, :2] = r[:, None, None] * radial
        xyz[:, :, 2] = z[:, None]
        n = len(angle)
        sides = _band(len(z), n).tolist()
        sides.extend([range(n - 1, -1, -1), range((len(z) - 1) * n, len(z) * n)])
        _mesh(stage, "Shaft/" + name, xyz.reshape(-1, 3), sides, paints[finish])

    profile = [(base + 0.035, 0.0046)]
    if not wood:
        for i in range(9):
            z = base + 0.110 + i * 0.045
            r = 0.0047 + i * 0.00018
            profile.extend([(z, r), (z + 0.001, r + 0.00015)])
    profile.append((-0.141, 0.0073))
    lathe("Tube", profile, "Graphite" if wood else "Chrome")
    lathe(
        "Hosel",
        [(base - 0.003, 0.0085), (base + 0.012, 0.0084), (base + 0.045, 0.0075)],
        "Chrome",
    )
    lathe(
        "Ferrule",
        [
            (base + 0.045, 0.00755),
            (base + 0.049, 0.00755),
            (base + 0.063, 0.0051),
            (base + 0.066, 0.0049),
        ],
        "Graphite",
    )
    lathe("Band", [(base + 0.048, 0.0076), (base + 0.0495, 0.0076)], "Alloy")

    # Keep the 14 mm bore through the palms. Taper the exposed lower handle.
    grip = [
        (-0.15, 0.0108),
        (-0.147, 0.0116),
        (-0.084, 0.01385),
        (-0.050, 0.014),
        (0.093, 0.014),
    ]
    lathe("Grip", grip, "Rubber")
    lathe(
        "Butt",
        [(0.093, 0.014), (0.095, 0.0149), (0.099, 0.0149), (0.1, 0.013)],
        "Graphite",
    )
    lathe("Ring", [(0.094, 0.0149), (0.095, 0.015)], "Alloy")
    a = np.linspace(0, 32 * 2 * np.pi, 1537)
    z = np.linspace(-0.143, 0.091, len(a))
    # Triangular cross-section with embedded edges, 315 microns proud.
    zz = z[:, None] + [-0.00048, 0, 0.00048]
    rr = np.interp(zz, *np.asarray(grip).T) + [-0.00008, 0.000315, -0.00008]
    xyz = np.stack((rr * np.cos(a[:, None]), rr * np.sin(a[:, None]), zz), axis=-1)
    j = np.arange(len(a) - 1)[:, None] * 3 + np.arange(2)
    faces = np.stack([j, j + 3, j + 4, j + 1], axis=-1).reshape(-1, 4)
    _mesh(stage, "Shaft/Winding", xyz.reshape(-1, 3), faces, paints["Cord"])


def _head(stage, club, lefty, paints):
    origin, basis = _face(club, lefty)
    spec = club_spec(club)

    def emit(name, points, faces, paint):
        if lefty:
            faces = [list(reversed(f)) for f in faces]
        _mesh(stage, name, origin + np.asarray(points) @ basis, faces, paints[paint])

    if club in ("Driver", "3W", "5W"):
        # Truncate the crown at the face and carry the tail back horizontally.
        t = np.linspace(np.arccos(0.041 / 0.064), np.pi - 0.015, 20)[:, None]
        a = 2 * np.pi * np.arange(48) / 48
        x = np.broadcast_to(0.064 * np.cos(t) - 0.041, (len(t), len(a)))
        points = np.stack(
            [x, 0.062 * np.sin(t) * np.cos(a), 0.030 * np.sin(t) * np.sin(a)], axis=-1
        )
        if club == "Driver":
            loft = np.deg2rad(spec["loft_deg"])
            points[:, :, 0] = x * np.cos(loft)
            points[:, :, 2] -= x * np.sin(loft)
            points = resize_crown(points, spec["volume_cc"])
        else:
            points = fairway_shell(0.79 * points, club)
        count, sides = points.shape[:2]
        hull = _band(count, sides)[:, ::-1].tolist()
        hull.append(list(range(count * sides - 1, (count - 1) * sides - 1, -1)))
        emit("Head/Crown", points.reshape(-1, 3), hull, "Graphite")
        emit("Head/Face", points[0], [range(sides)], "Steel")
        strip = points[[1, 2]].copy()
        strip[1] = 0.8 * strip[0] + 0.2 * strip[1]
        strip[:, :, 1:] *= 1.006
        emit("Head/Trim", strip.reshape(-1, 3), _band(2, sides)[:, ::-1], "Alloy")
        levels = np.arange(-4, 5) * 0.003
        width = 0.032 if club == "Driver" else 0.022
    else:
        _forged_head(club, emit, "Steel", "Chrome", "Graphite", True)
        levels = np.arange(-2, 9) * 0.0031
        width = 0.029 if club.endswith("i") else 0.026
    # Flush score lines sit 35 microns above the striking plane.
    grooves = np.array(
        [
            [
                [0.000035, y, z + d]
                for y, d in [
                    (-width, -0.00024),
                    (width, -0.00024),
                    (width, 0.00024),
                    (-width, 0.00024),
                ]
            ]
            for z in levels
        ]
    )
    emit(
        "Head/Grooves",
        grooves.reshape(-1, 3),
        np.arange(grooves.size // 3).reshape(-1, 4),
        "Rubber",
    )


def make_equipment(path, club, lefty, grasp_path):
    """Write one rigid grip, two closed hands, shaft and lofted head in grip space."""
    from pxr import UsdGeom

    if club not in _HEADS:
        raise ValueError("Unsupported club")
    stage = _stage(lambda s: UsdGeom.Xform.Define(s, "/Equipment"))
    paints = {
        "Glove": _material(stage, "Glove", _WHITE),
        "Skin": _material(stage, "Skin", _SKIN),
        "Rubber": _material(stage, "Rubber", (0.011, 0.015, 0.019), 0.79),
        "Cord": _material(stage, "Cord", (0.076, 0.083, 0.087), 0.64),
        "Graphite": _material(stage, "Graphite", (0.020, 0.031, 0.045), 0.21, 0.32),
        "Alloy": _material(stage, "Alloy", (0.46, 0.53, 0.57), 0.26, 0.75),
        "Steel": _material(stage, "Steel", (0.44, 0.48, 0.51), 0.32, 0.7),
        "Chrome": _material(stage, "Chrome", (0.67, 0.72, 0.77), 0.18, 0.85),
    }
    # The prepared grasp has its wrists at negative Y. Reflect and reverse
    # winding for a right-handed golfer, keeping both hands anatomically paired.
    flip = np.array([1, 1 if lefty else -1, 1])
    with np.load(grasp_path, allow_pickle=False) as data:
        for side, paint in (("Lead", "Glove"), ("Trail", "Skin")):
            v = data[side + "points"]
            f = data[side + "faces"]
            n = data[side + "normals"]
            if (
                v.ndim != 2
                or v.shape[1] != 3
                or n.shape != v.shape
                or f.ndim != 2
                or f.shape[1] != 3
                or not np.issubdtype(f.dtype, np.integer)
                or not len(f)
                or f.min() < 0
                or f.max() >= len(v)
                or not np.isfinite(v).all()
                or not np.isfinite(n).all()
            ):
                raise ValueError("Malformed grasp")
            _mesh(
                stage,
                "Hands/" + side,
                v * flip,
                f if lefty else f[:, ::-1],
                paints[paint],
                n * flip,
            )
    _shaft(stage, club, paints)
    _head(stage, club, lefty, paints)
    _save(stage, path)


def build_library(folder, grasp):
    """Write every compatible combination of clothing, club and handedness."""
    folder = Path(folder)
    folder.mkdir(exist_ok=True, parents=True)
    for side, lefty in [("R", False), ("L", True)]:
        for variant in _OUTFITS:
            make_character(folder / f"{variant}_{side}.usdc", variant, lefty)
        for club in _HEADS:
            make_equipment(folder / f"{club}_{side}.usdc", club, lefty, grasp)


if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("grasp", type=Path)
    args = parser.parse_args()
    build_library(args.folder, args.grasp)
