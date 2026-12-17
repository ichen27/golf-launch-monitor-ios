"""A self-contained OpenUSD impact bay for the offline Dimple camera pilot.

The geometry follows vision/optics.frag in metres. The same delivery drives both
renderers. Only the ball, head and shaft transforms change between sharp samples.
"""

import numpy as np

# Dimple uses X forward, Y right, Z up. In the right-handed USD scene Y points
# left. Mirror local bases too, so all object transforms remain proper rotations.
_TO_USD = np.array([1.0, -1.0, 1.0])
_RADIUS = 0.021335


def _transform(origin, basis):
    # USD matrices operate on row vectors. EngineSwing uses column vectors.
    m = np.eye(4)
    m[3, :3] = _TO_USD * origin
    m[:3, :3] = _TO_USD[:, None] * np.asarray(basis).T * _TO_USD
    return m


def camera_transform(camera):
    """Place a USD camera (-Z optical axis) at the Dimple pinhole."""
    m = np.eye(4)
    m[3, :3] = _TO_USD * camera["eye"]
    m[:3, :3] = np.asarray(camera["matrix"]) * _TO_USD
    m[2] *= -1
    return m


def pose_transforms(pose, wood):
    """Map the face origin, hosel offset and spinning cover to stage space."""
    head = np.asarray(pose["head"])
    face = np.asarray(pose["face"])
    base = head - 0.011 * face[:, 0] - (0.046 if wood else 0.041) * face[:, 1]
    shaft = np.asarray(pose["shaft"], dtype=float)
    # The shaft is a surface of revolution, so only its direction matters.
    cross = np.cross(shaft, face[:, 0])
    norm = np.linalg.norm(cross)
    if not np.isfinite(norm) or norm < 1e-8:
        raise ValueError("Expected a shaft direction distinct from the face normal")
    cross /= norm
    shaft_basis = np.column_stack((cross, np.cross(shaft, cross), shaft))
    return (
        _transform(pose["ball"], pose["spin"]),
        _transform(head, face),
        _transform(base, shaft_basis),
    )


def build_stage(stage, plan):
    """Author a static bay and return a function applying one EngineSwing pose."""
    from pxr import Gf, Sdf, Usd, UsdGeom, UsdLux, UsdShade, Vt

    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    UsdGeom.SetStageMetersPerUnit(stage, 1.0)
    world = UsdGeom.Xform.Define(stage, "/World")
    stage.SetDefaultPrim(world.GetPrim())

    camera = plan["camera"]
    eye = UsdGeom.Camera.Define(stage, "/World/Camera")
    # USD aperture and focal length use tenths of a scene unit. Their ratio
    # matches the pixel calibration. No depth of field or second shutter pass.
    eye.CreateHorizontalApertureAttr(0.06)
    eye.CreateVerticalApertureAttr(0.06 * camera["height"] / camera["width"])
    eye.CreateFocalLengthAttr(0.06 * camera["focal"] / camera["width"])
    eye.CreateClippingRangeAttr((0.01, 40.0))
    eye.CreateFStopAttr(0.0)
    eye.AddTransformOp().Set(Gf.Matrix4d(*camera_transform(camera).ravel()))

    def material(name, color, roughness, metal=0.0):
        path = "/World/Looks/" + name
        mat = UsdShade.Material.Define(stage, path)
        surface = UsdShade.Shader.Define(stage, path + "/Surface")
        surface.CreateIdAttr("UsdPreviewSurface")
        types = Sdf.ValueTypeNames
        surface.CreateInput("diffuseColor", types.Color3f).Set(Gf.Vec3f(*color))
        surface.CreateInput("roughness", types.Float).Set(roughness)
        surface.CreateInput("metallic", types.Float).Set(metal)
        mat.CreateSurfaceOutput().ConnectToSource(surface.ConnectableAPI(), "surface")
        return mat

    def finish(shape, appearance, center=(0, 0, 0)):
        shape.AddTranslateOp().Set(Gf.Vec3d(*center))
        UsdShade.MaterialBindingAPI.Apply(shape.GetPrim()).Bind(appearance)
        return shape

    def box(name, center, size, appearance):
        shape = UsdGeom.Cube.Define(stage, "/World/" + name)
        shape.CreateSizeAttr(1.0)
        finish(shape, appearance, center)
        shape.AddScaleOp().Set(Gf.Vec3f(*size))

    def cylinder(name, low, high, radius, appearance):
        shape = UsdGeom.Cylinder.Define(stage, "/World/" + name)
        shape.CreateRadiusAttr(radius)
        shape.CreateHeightAttr(high - low)
        finish(shape, appearance, (0, 0, (high + low) / 2))

    def mesh(name, points, faces, appearance):
        shape = UsdGeom.Mesh.Define(stage, "/World/" + name)
        shape.CreateSubdivisionSchemeAttr("none")
        shape.CreatePointsAttr(Vt.Vec3fArray.FromNumpy(np.asarray(points, np.float32)))
        shape.CreateFaceVertexCountsAttr([len(face) for face in faces])
        shape.CreateFaceVertexIndicesAttr([int(i) for face in faces for i in face])
        finish(shape, appearance)
        return shape

    black = material("Rubber", (0.012, 0.017, 0.019), 0.71)
    chrome = material("Steel", (0.59, 0.64, 0.67), 0.23, 0.91)
    brushed = material("Brushed", (0.42, 0.47, 0.49), 0.41, 0.61)
    carbon = material("Graphite", (0.018, 0.034, 0.051), 0.19, 0.47)
    ivory = material("Cover", (0.86, 0.86, 0.82), 0.34)
    turf = material("Turf", (0.043, 0.155, 0.065), 0.92)
    fiber = material("Pile", (0.067, 0.213, 0.082), 0.86)
    felt = material("Felt", (0.036, 0.055, 0.063), 0.83)
    screen = material("Screen", (0.36, 0.39, 0.38), 0.93)

    box("Floor", (0, 0, -0.06), (14, 9, 0.04), felt)
    box("Backing", (0, 0, -0.023), (1.84, 2.68, 0.033), black)
    box("Mat", (0, 0, -0.004), (1.79, 2.62, 0.008), turf)
    # One mesh of short leaning tufts, fixed for every temporal sample.
    rng = np.random.default_rng(319)
    n = 16000
    roots = rng.uniform([-0.89, -1.3, 0], [0.89, 1.3, 0], (n, 3))
    tips = roots + rng.uniform([-0.003, -0.002, 0.0008], [0.003, 0.002, 0.0025], (n, 3))
    points = np.stack((roots, roots + (0.004, 0, 0), tips), axis=1)
    mesh(
        "Pile", points.reshape(-1, 3), np.arange(3 * n).reshape(-1, 3), fiber
    ).CreateDoubleSidedAttr(True)
    for i, y in enumerate((-0.45, 0.45)):
        box(f"Inlay{i}", (0, y, 0.0001), (1.56, 0.009, 0.0002), screen)
    box("ImpactScreen", (4.4, 0, 1.7), (0.04, 5.0, 3.4), screen)
    box("Skirt", (4.36, 0, 0.06), (0.12, 5.0, 0.12), black)
    for i, y in enumerate((-2.55, 2.55)):
        for j in range(8):
            box(f"Pad{i}_{j}", (3.93 - 0.9 * j, y, 1.7), (0.888, 0.13, 3.4), felt)
    if plan["tee"] > 0:
        cylinder(
            "Tee", 0, plan["tee"], 0.0035, material("Birch", (0.7, 0.49, 0.28), 0.65)
        )

    sky = UsdLux.DomeLight.Define(stage, "/World/Sky")
    sky.CreateIntensityAttr(420.0)
    key = UsdLux.RectLight.Define(stage, "/World/Softbox")
    key.CreateWidthAttr(1.9)
    key.CreateHeightAttr(0.7)
    key.CreateIntensityAttr(5400.0)
    key.AddTranslateOp().Set(Gf.Vec3d(-0.65, 0.64, 2.95))
    if plan["light"] == "warm":
        key.CreateColorAttr(Gf.Vec3f(1.0, 0.71, 0.45))
        sky.CreateIntensityAttr(240.0)

    ops = [
        UsdGeom.Xform.Define(stage, "/World/" + name).AddTransformOp()
        for name in ("Ball", "Head", "Shaft")
    ]
    cover = UsdGeom.Sphere.Define(stage, "/World/Ball/Cover")
    cover.CreateRadiusAttr(_RADIUS)
    finish(cover, ivory)
    # A shallow printed spot aligned to the ball's local +Z pole.
    spot = UsdGeom.Sphere.Define(stage, "/World/Ball/Ink")
    spot.CreateRadiusAttr(0.0018)
    finish(spot, carbon, (0, 0, _RADIUS - 0.00009))
    spot.AddScaleOp().Set(Gf.Vec3f(1, 1, 0.09))

    club = plan["club"]
    wood = club == "Driver" or club.endswith(("W", "H")) and club[0].isdigit()
    length = plan["length"]
    cylinder("Shaft/Tube", 0, length, 0.005, carbon if wood else chrome)
    cylinder("Shaft/Hosel", 0, 0.053, 0.0074, chrome)
    cylinder("Shaft/Ferrule", 0.053, 0.066, 0.0074, black)
    cylinder("Shaft/Grip", length - 0.25, length, 0.014, black)

    if wood:
        # Slice an ellipsoid at the striking plane. The front cap lies at
        # x=0, with the same profile and face origin as the optical renderer.
        scale = 1 if club == "Driver" else 0.79 if club.endswith("W") else 0.67
        rings, sides = 16, 40
        t = np.linspace(np.arccos(0.041 / 0.064), np.pi - 0.01, rings)[:, None]
        phi = 2 * np.pi * np.arange(sides) / sides
        x = np.broadcast_to(0.064 * np.cos(t) - 0.041, (rings, sides))
        points = scale * np.stack(
            (x, 0.062 * np.sin(t) * np.cos(phi), 0.030 * np.sin(t) * np.sin(phi)),
            axis=2,
        )
        faces = []
        for r in range(rings - 1):
            for i in range(sides):
                a, b = r * sides + i, r * sides + (i + 1) % sides
                faces.append([a, b, b + sides, a + sides])
        faces.append(list(reversed(range((rings - 1) * sides, rings * sides))))
        mesh("Head/Crown", points.reshape(-1, 3), faces, carbon)
        mesh("Head/Face", points[0], [range(sides)], brushed)
        groove_width = 0.064 * scale
    else:
        # Wide sole, thin topline, higher toe. Local -Y is the golfer's toe.
        height = 0.038 if club.endswith("i") else 0.048
        outline = [
            (0.041, -0.010),
            (0.042, height - 0.013),
            (0.038, height - 0.008),
            (-0.036, height + 0.008),
            (-0.042, height + 0.003),
            (-0.042, -0.006),
            (-0.038, -0.010),
        ]
        points = [(0, y, z) for y, z in outline] + [
            (-(0.02 if z < 0 else 0.007), y, z) for y, z in outline
        ]
        n = len(outline)
        faces = [[i, i + n, (i + 1) % n + n, (i + 1) % n] for i in range(n)]
        faces.extend([range(n), list(reversed(range(n, 2 * n)))])
        mesh("Head/Blade", points, faces, brushed)
        box("Head/Sole", (-0.012, 0, -0.006), (0.018, 0.078, 0.008), chrome)
        box("Head/Cavity", (-0.016, 0, 0.009), (0.004, 0.064, 0.014), carbon)
        groove_width = 0.066
    for j in range(-2, 5 if wood else 8):
        box(
            f"Head/Groove{j + 2}",
            (0.00002, 0, j / 310),
            (0.00007, groove_width, 0.00041),
            black,
        )

    def update(pose, time=None):
        """Set the current RTX pose or keyframe an exported stage in USD time codes."""
        tick = Usd.TimeCode.Default() if time is None else Usd.TimeCode(float(time))
        for op, matrix in zip(ops, pose_transforms(pose, wood)):
            op.Set(Gf.Matrix4d(*matrix.ravel()), tick)

    return update
