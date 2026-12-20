"""A self-contained OpenUSD impact bay for the offline Dimple camera pilot.

The geometry follows vision/optics.frag in metres. The same delivery drives both
renderers. Motion and ground disturbances are sampled at the camera's shutter times.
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
    if "socket" in pose:
        base = np.asarray(pose["socket"])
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

    scene = plan.get("scene")
    if scene and "tee_mm" in scene:
        if __package__:
            from .omni_equipment import tee_height
        else:
            from omni_equipment import tee_height
        height = tee_height(plan["club"], scene)
        if plan["tee"] != height or (
            plan.get("lie") and plan["lie"]["support_m"] != height
        ):
            raise ValueError("Inconsistent tee geometry")
    camera = plan["camera"]
    eye = UsdGeom.Camera.Define(stage, "/World/Camera")
    # USD aperture and focal length use tenths of a scene unit. Their ratio
    # matches the pixel calibration. No depth of field or second shutter pass.
    eye.CreateHorizontalApertureAttr(0.06)
    eye.CreateVerticalApertureAttr(0.06 * camera["height"] / camera["width"])
    eye.CreateFocalLengthAttr(0.06 * camera["focal"] / camera["width"])
    eye.CreateClippingRangeAttr((0.01, 240.0 if scene else 40.0))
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

    def cylinder(name, low, high, radius, appearance, xy=(0, 0)):
        shape = UsdGeom.Cylinder.Define(stage, "/World/" + name)
        shape.CreateRadiusAttr(radius)
        shape.CreateHeightAttr(high - low)
        finish(shape, appearance, (*xy, (high + low) / 2))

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
    room = plan.get("room")
    color = scene["ball"] if scene else "white"
    ivory = material(
        "Cover",
        {
            "white": (0.86, 0.86, 0.82),
            "yellow": (0.94, 0.92, 0.022),
            "orange": (0.92, 0.055, 0.004) if room else (1.0, 0.22, 0.012),
            "pink": (0.98, 0.064, 0.39),
        }[color],
        0.74 if room else 0.34,
    )
    if scene:
        brushed = {"chrome": chrome, "satin": brushed, "black": carbon}[scene["finish"]]
    turf = material("Turf", (0.043, 0.155, 0.065), 0.92)
    fiber = material("Pile", (0.067, 0.213, 0.082), 0.86)
    felt = material("Felt", (0.036, 0.055, 0.063), 0.83)
    screen = material("Screen", (0.36, 0.39, 0.38), 0.93)

    simulator = not room and (not scene or scene["environment"] == "simulator")
    if simulator:
        box("Floor", (0, 0, -0.06), (14, 9, 0.04), felt)
    if simulator or (not room and scene["ground"] == "mat"):
        box("Backing", (0, 0, -0.023), (1.84, 2.68, 0.033), black)
        box("Mat", (0, 0, -0.004), (1.79, 2.62, 0.008), turf)
        # One mesh of short leaning tufts, fixed for every temporal sample.
        rng = np.random.default_rng(scene["seed"] if scene else 319)
        n = 16000
        roots = rng.uniform([-0.89, -1.3, 0], [0.89, 1.3, 0], (n, 3))
        tips = roots + rng.uniform(
            [-0.003, -0.002, 0.0008], [0.003, 0.002, 0.0025], (n, 3)
        )
        points = np.stack((roots, roots + (0.004, 0, 0), tips), axis=1)
        mesh(
            "Pile", points.reshape(-1, 3), np.arange(3 * n).reshape(-1, 3), fiber
        ).CreateDoubleSidedAttr(True)
        for i, y in enumerate((-0.45, 0.45)):
            box(f"Inlay{i}", (0, y, 0.0001), (1.56, 0.009, 0.0002), screen)
    if simulator:
        box("ImpactScreen", (4.4, 0, 1.7), (0.04, 5.0, 3.4), screen)
        box("Skirt", (4.36, 0, 0.06), (0.12, 5.0, 0.12), black)
        for i, y in enumerate((-2.55, 2.55)):
            for j in range(8):
                box(f"Pad{i}_{j}", (3.93 - 0.9 * j, y, 1.7), (0.888, 0.13, 3.4), felt)
    if scene and not room:
        rng = np.random.default_rng(scene["seed"])
        if not simulator:
            if "venue" not in plan:
                _outdoors(scene, rng, material, mesh, cylinder)
            if scene["environment"] == "range":
                _practice_bay(stage, rng, finish, material, box, cylinder, mesh)
        else:
            _simulator(box, material, mesh, cylinder)
    if plan["tee"] > 0:
        cylinder(
            "Tee", 0, plan["tee"], 0.0035, material("Birch", (0.7, 0.49, 0.28), 0.65)
        )

    if room:
        if __package__:
            from .omni_room import build_room
        else:
            from omni_room import build_room
        build_room(stage, mesh, box, cylinder, material)
    elif scene:
        _lighting(stage, scene["lighting"])
        if "venue" in plan:
            if __package__:
                from .omni_venue import build_venue
            else:
                from omni_venue import build_venue
            build_venue(stage, scene, mesh, box, cylinder, material)
    else:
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

    if scene:
        trim = material("Alloy", (0.42, 0.50, 0.54), 0.26, 0.77)
        cylinder("Shaft/Trim", 0.060, 0.062, 0.00755, trim)
        cylinder("Shaft/Butt", length - 0.006, length + 0.001, 0.0144, carbon)
        # Tapered ridges catch highlights around the lower grip.
        for i in range(7):
            lo = length - 0.238 + 0.011 * i
            cylinder(f"Shaft/Wrap{i}", lo, lo + 0.0015, 0.01425, carbon)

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
        if plan.get("lie") and (club != "Driver" or "tee_mm" in scene):
            if __package__:
                from .omni_equipment import fairway_shell
            else:
                from omni_equipment import fairway_shell
            points = fairway_shell(points, club)
        if plan.get("equipment", {}).get("volume_cc"):
            if __package__:
                from .omni_equipment import resize_crown
            else:
                from omni_equipment import resize_crown
            points = resize_crown(points, plan["equipment"]["volume_cc"])
        faces = []
        for r in range(rings - 1):
            for i in range(sides):
                a, b = r * sides + i, r * sides + (i + 1) % sides
                faces.append([a, a + sides, b + sides, b])
        faces.append(list(reversed(range((rings - 1) * sides, rings * sides))))
        mesh("Head/Crown", points.reshape(-1, 3), faces, carbon)
        mesh("Head/Face", points[0], [range(sides)], brushed)
        if scene:
            # Thin inset band around the crown and a curved sole plate on the
            # cropped ellipsoid. Follow the same surface as the underlying hull.
            skin = points * 1.003
            skin[:, :, 0] += 0.041 * scale * 0.003
            band = skin[[1, 2]].copy()
            band[1] = 0.84 * band[0] + 0.16 * band[1]
            mesh("Head/CrownTrim", band.reshape(-1, 3), faces[:sides], trim)
            sole = skin[4:13, 25:36]
            mesh("Head/SolePlate", sole.reshape(-1, 3), _grid(9, 11), brushed)
        groove_width = 0.064 * scale
    elif scene:
        _forged_head(club, mesh, brushed, trim, carbon, bool(plan.get("lie")))
        groove_width = 0.063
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

    if "equipment" in plan:
        if __package__:
            from .omni_equipment import details
        else:
            from omni_equipment import details
        details(stage, plan)

    disturbance = None
    if plan.get("interaction") is not None:
        if __package__:
            from .omni_contact import contact_effect
        else:
            from omni_contact import contact_effect
        disturbance = contact_effect(plan["interaction"], mesh, material)
    elif scene and scene["disturbance"] != "none":
        disturbance = _disturbance(scene["disturbance"], rng, mesh, material)

    def update(pose, time=None):
        """Set the current RTX pose or keyframe an exported stage in USD time codes."""
        tick = Usd.TimeCode.Default() if time is None else Usd.TimeCode(float(time))
        if disturbance:
            disturbance(pose["seconds"], tick)
        for op, matrix in zip(ops, pose_transforms(pose, wood)):
            op.Set(Gf.Matrix4d(*matrix.ravel()), tick)

    return update


def _forged_head(club, mesh, finish, trim, carbon, sole_profile=False):
    """Rounded heel, cambered sole and cavity. These profiles are illustrative."""
    wedge = not club.endswith("i")
    progression = (
        (int(club[2:-1]) - 44) / 20
        if wedge and club.endswith("°") and club[:2] in ("PW", "GW", "SW", "LW")
        else {"PW": 0.0, "GW": 0.35, "SW": 0.7, "LW": 1.0}.get(club, 0.5)
        if wedge
        else (int(club[:-1]) - 4) / 5
    )
    width = 0.043 if wedge else 0.044 - 0.002 * progression
    height = 0.028 + 0.003 * progression if wedge else 0.023 + 0.002 * progression
    sole = 0.022 + 0.004 * progression if wedge else 0.022 - 0.005 * progression
    angle = np.linspace(0, 2 * np.pi, 40, endpoint=False)
    exponent = 0.82 if wedge else 0.51
    u, v = np.cos(angle), np.sin(angle)
    u, v = (np.sign(a) * np.abs(a) ** exponent for a in (u, v))
    y = width * u
    z = (height - 0.0045 * u) * (v + 1) - 0.010 + 0.002 * u * u
    depth = 0.006 + (sole - 0.006) * ((1 - v) / 2) ** 1.45
    profile = np.stack((y, z), axis=1)
    center = np.array([0, height - 0.010])

    # The old rear wall followed the face normal, dipping the trailing edge
    # underground even at address. Extrude along the nominal sole instead.
    # Bounce away from the face is estimated at 4 degrees for unspecified irons.
    grind = 0.0
    if sole_profile:
        if __package__:
            from .omni_equipment import club_spec
        else:
            from omni_equipment import club_spec
        spec = club_spec(club)
        grind = np.deg2rad(spec["loft_deg"] - (spec["bounce_deg"] or 4))

    def ring(x, scale):
        result = np.column_stack(
            (np.broadcast_to(x, len(angle)), center + scale * (profile - center))
        )

        if sole_profile:
            result[:, 2] -= result[:, 0] * np.sin(grind)
            result[:, 0] *= np.cos(grind)
        return result

    def band(name, rows, paint, closed=False):
        n = len(angle)
        faces = []
        for j in range(len(rows) - 1):
            for i in range(n):
                a, b = n * j + i, n * j + (i + 1) % n
                faces.append([a, a + n, b + n, b])
        if closed:
            faces.append(range(n))
            faces.append(list(reversed(range(n * (len(rows) - 1), n * len(rows)))))
        mesh("Head/" + name, np.concatenate(rows), faces, paint)

    band(
        "Blade",
        [ring(0, 0.94), ring(-0.001, 1), ring(-depth + 0.0025, 1), ring(-depth, 0.93)],
        finish,
        True,
    )
    # The rear of the blade has a raised rim and contrasting inset. Broad,
    # deeper cavities distinguish long irons from compact, solid wedges.
    inset = 0.60 if wedge else 0.79 - 0.08 * progression
    band(
        "Rim",
        [
            ring(-depth, 0.93),
            ring(-depth - 0.0025, 0.87),
            ring(-depth - 0.0025, inset),
            ring(-depth, inset - 0.03),
        ],
        trim,
    )
    if not wedge:
        band(
            "Cavity", [ring(-depth - 0.0002, inset - 0.04), ring(-0.014, 0.16)], carbon
        )
        badge = ring(-0.014, 0.16)
        mesh("Head/Inset", badge, [list(reversed(range(len(angle))))], trim)


def _lighting(stage, mode):
    from pxr import Gf, UsdLux

    sky = UsdLux.DomeLight.Define(stage, "/World/Sky")
    if mode in ("warm-led", "cool-led"):
        warm = mode == "warm-led"
        sky.CreateIntensityAttr(220 if warm else 350)
        for i, x in enumerate((-1.15, 0.65)):
            panel = UsdLux.RectLight.Define(stage, f"/World/Panel{i}")
            panel.CreateWidthAttr(0.36)
            panel.CreateHeightAttr(2.5)
            panel.CreateIntensityAttr(4400)
            panel.AddTranslateOp().Set(Gf.Vec3d(x, 0.3, 3.12))
            panel.CreateColorAttr((1, 0.69, 0.41) if warm else (0.78, 0.88, 1))
        return
    fill, direct, elevation, angle, tint = {
        "overcast": (615, 310, 58, 18, (0.88, 0.94, 1)),
        "sun": (390, 1900, 51, 0.8, (1, 0.93, 0.81)),
        "low-sun": (205, 2450, 16, 1.2, (1, 0.58, 0.28)),
    }[mode]
    sky.CreateColorAttr((0.72, 0.82, 1.0) if mode == "overcast" else (0.52, 0.71, 1.0))
    sky.CreateIntensityAttr(fill)
    sun = UsdLux.DistantLight.Define(stage, "/World/Sun")
    sun.CreateAngleAttr(angle)
    sun.CreateIntensityAttr(direct)
    sun.CreateColorAttr(tint)
    sun.AddRotateXYZOp().Set(Gf.Vec3f(90 - elevation, 0, -31))


def _grid(n, m):
    """Adjacent quads on a regular n by m array of vertices."""
    base = np.arange(n * m).reshape(n, m)[:-1, :-1].ravel()
    return base[:, None] + [0, m, m + 1, 1]


def _flag(x, y, z, material, mesh, cylinder):
    # Dimensions from docs/GOLF-SCALE.md. Wind displacement folds the cloth.
    pole = material("Pin", (0.92, 0.89, 0.79), 0.33)
    red = material("FlagRed", (0.74, 0.034, 0.022), 0.74)
    cylinder("Flagstick", z, z + 2.286, 0.00635, pole, (x, y))
    v = np.linspace(0, 1, 20)
    crest = np.sin(2 * np.pi * v * 1.25)
    cloth = np.array(
        [
            np.stack(
                (
                    x + 0.040 * crest,
                    y + 0.508 * v,
                    z + 2.286 - h - 0.051 * v + 0.012 * v * crest,
                ),
                axis=1,
            )
            for h in (0, 0.3556)
        ]
    )
    mesh("Flag", cloth.reshape(-1, 3), _grid(2, len(v)), red).CreateDoubleSidedAttr(
        True
    )


def _outdoors(scene, rng, material, mesh, cylinder):
    """Sculpt a level hitting zone, a narrow approach and a raised tree line."""
    ground = scene["ground"]
    practice = scene["environment"] == "range"
    sand = material("Bunker", (0.66, 0.51, 0.28), 0.9)
    lawn = material("Apron", (0.15, 0.31, 0.062), 0.88)
    stripe = material("Mowing", (0.125, 0.271, 0.054), 0.9)
    rough = material("Rough", (0.064, 0.161, 0.028), 0.96)
    green = material("Green", (0.23, 0.405, 0.10), 0.82)
    phase = rng.uniform(0, 2 * np.pi)

    def elevation(x, y):
        edge = np.hypot(x, y)
        # Keep the turf coincident with the tee. Sink the ground under a mat.
        out = np.clip((edge - 5) / 14, 0, 1)
        hills = 0.58 * np.sin(x * 0.11 + phase) + 0.35 * np.cos(0.25 * y + x * 0.18)
        rims = np.maximum(0, np.abs(y) - 22) * 0.12 + np.maximum(0, x - 78) * 0.19
        return out * (
            hills + rims * (1 + 0.32 * np.cos(0.25 * y + 0.12 * x))
        ) - 0.04 * (ground == "mat")

    # Refine the nearby sand lip without paying for fine cells at the horizon.
    near_step = 0.055 if ground == "sand" else 0.2
    x, y = np.meshgrid(
        np.r_[
            np.arange(-24, -5, 2),
            np.arange(-5, 6, near_step),
            np.arange(6, 15),
            np.arange(15, 30, 0.25),
            np.arange(30, 167, 2),
        ],
        np.r_[
            np.arange(-85, -10, 2), np.arange(-10, 6, near_step), np.arange(6, 86, 2)
        ],
        indexing="ij",
    )
    bunker = ((x - 22) / 5.5) ** 2 + ((y + 6 - 0.8 * np.sin(x * 0.7)) / 2.3) ** 2
    z = elevation(x, y)
    if not practice:
        z += np.exp(-(((bunker - 1.24) * 3) ** 2)) * 0.19 - 0.33 * np.maximum(
            0, 1 - bunker
        )
    if ground == "sand":
        lie = (x / 4) ** 2 + ((y + 0.39 * np.sin(1.7 * x)) / 3) ** 2
        z += 0.19 * np.exp(-(((lie - 1.08) * 5) ** 2))
    points = np.stack((x, y, z), axis=-1).reshape(-1, 3)
    cells = _grid(*x.shape)
    x, y, _ = points[cells].mean(axis=1).T
    patches = np.where(abs(y - 3 * np.sin(x * 0.06)) < 15, (x // 5).astype(int) % 2, 2)
    patches[((x - 35) / 10) ** 2 + (y / 9) ** 2 < 1] = 3
    if not practice:
        patches[
            ((x - 22) / 5.5) ** 2 + ((y + 6 - 0.8 * np.sin(x * 0.7)) / 2.3) ** 2 < 1
        ] = 4
    if ground == "sand":
        patches[(x / 4) ** 2 + ((y + 0.39 * np.sin(1.7 * x)) / 3) ** 2 < 1] = 4
    elif ground == "rough":
        patches[np.hypot(x, y) < 6] = 2
    for i, mat in enumerate((lawn, stripe, rough, green, sand)):
        selected = cells[patches == i]
        if len(selected):
            indices, local = np.unique(selected.ravel(), return_inverse=True)
            mesh(f"Land{i}", points[indices], local.reshape(-1, 4), mat)
    if practice:
        _targets(elevation, material, mesh)
    else:
        _flag(35.0, 0.0, float(elevation(35, 0)), material, mesh, cylinder)
    if ground == "tee-grass":
        for i, side in enumerate([-1, 1]):
            cylinder(f"TeeMarker{i}", 0, 0.080, 0.0635, green, (0.2, side * 1.74))
    if ground != "mat":
        # Single meshes batch the pile rather than instancing every blade.
        height = {"sand": 0.002, "rough": 0.055, "fairway": 0.012, "tee-grass": 0.006}[
            ground
        ]
        for i, tone in enumerate((0.72, 1.18)):
            base = (0.67, 0.54, 0.33) if ground == "sand" else (0.10, 0.27, 0.042)
            paint = material(f"Blade{i}", np.array(base) * tone, 0.94)
            n = 10500
            roots = rng.uniform([-2, -2, 0], [2, 2, 0], (n, 3))
            roots[: n // 3] *= 0.32
            h = height * rng.uniform(0.45, 1.14, n)
            tip = roots + np.stack((0.31 * h, h * rng.uniform(-0.5, 0.5, n), h), axis=1)
            ends = roots + rng.uniform([-0.004, 0.002, 0], [0.004, 0.006, 0], (n, 3))
            blades = np.stack((roots, ends, tip), axis=1)
            mesh(
                f"Blades{i}",
                blades.reshape(-1, 3),
                np.arange(3 * n).reshape(n, 3),
                paint,
            ).CreateDoubleSidedAttr(True)
    # Do not let additional foliage change the location of ejecta.
    _trees(
        np.random.default_rng(scene["seed"] + 371), elevation, material, cylinder, mesh
    )


def _trees(rng, elevation, material, cylinder, mesh):
    bark = material("Bark", (0.113, 0.071, 0.041), 0.89)
    # A canopy is several overlapping, irregular lobes. Batch by leaf tone.
    positions = []
    for i in range(101):
        x, y = (
            (rng.uniform(5, 100), rng.choice([-1, 1]) * rng.uniform(20, 41))
            if i < 67
            else (rng.uniform(71, 102), rng.uniform(-28, 28))
        )
        z = float(elevation(x, y))
        h = rng.uniform(4.0, 10.0)
        cylinder(f"Trunk{i}", z - 0.54, z + 0.75 * h, 0.031 * h, bark, (x, y))
        positions.append((x, y, z, h))
    lon, lat = np.meshgrid(
        np.linspace(0, 2 * np.pi, 10), np.linspace(-1.53, 1.53, 7), indexing="ij"
    )
    unit = np.stack(
        (np.cos(lon) * np.cos(lat), np.sin(lon) * np.cos(lat), np.sin(lat)), axis=-1
    ).reshape(-1, 3)
    for j, color in enumerate(
        ((0.023, 0.076, 0.021), (0.062, 0.154, 0.036), (0.147, 0.231, 0.053))
    ):
        pts = []
        for i, (x, y, z, h) in enumerate(positions):
            shift = [
                rng.uniform(-0.14, 0.14),
                rng.uniform(-0.14, 0.14),
                0.70 + j * 0.103,
            ]
            scale = [0.37 - 0.06 * j, 0.36 - 0.05 * j, 0.32 - 0.05 * j]
            lobe = unit * rng.uniform(0.77, 1.19, (len(unit), 1)) * scale
            if i % 4 == 1:  # narrower evergreens among broad crowns
                lobe[:, :2] *= 0.49 - 1.12 * lobe[:, 2:3]
                shift = [0, 0, 0.47 + j * 0.19]
            lobe[-lon.shape[1] :] = lobe[: lon.shape[1]]
            pts.append([x, y, z] + h * (lobe + shift))
            # Small irregular sprays break up the silhouette under backlighting.
            for idx in rng.choice(len(unit), 8, replace=False):
                sprig = unit * rng.uniform(0.56, 1.36, (len(unit), 1))
                sprig *= rng.uniform(0.055, 0.13, (1, 3))
                if i % 4 == 1:
                    sprig[:, :2] *= 0.54
                sprig[-lon.shape[1] :] = sprig[: lon.shape[1]]
                pts.append([x, y, z] + h * (sprig + lobe[idx] + shift))
        faces = (
            _grid(*lon.shape)[None, :, :]
            + len(unit) * np.arange(len(pts))[:, None, None]
        )
        mesh(
            f"Canopy{j}",
            np.concatenate(pts),
            faces.reshape(-1, 4),
            material(f"Leaf{j}", color, 0.89),
        )


def _practice_bay(stage, rng, finish, material, box, cylinder, mesh):
    from pxr import UsdGeom

    aluminum = material("Aluminum", (0.35, 0.42, 0.46), 0.35, 0.66)
    rubber = material("Rail", (0.021, 0.054, 0.056), 0.74)
    teal = material("Divider", (0.018, 0.18, 0.16), 0.62)
    white = material("SpareCover", (0.81, 0.81, 0.76), 0.45)
    # Low barriers flank the hitting station. Leave the trailing camera open.
    for i, y in enumerate((-1.78, 2.31)):
        box(f"Divider{i}", (0, y, 0.245), (2.38, 0.055, 0.56), teal)
        box(f"Cap{i}", (0, y, 0.53), (2.43, 0.065, 0.045), rubber)
        for j, x in enumerate((-1.19, 1.19)):
            cylinder(f"Support{i}_{j}", -0.04, 0.55, 0.032, aluminum, (x, y))
        for j, x in enumerate((4, 21, 38, 55, 72)):
            cylinder(f"NetPost{i}_{j}", -1, 10.5, 0.079, aluminum, (x, 12 * y))
        # Edge cables sag between the posts.
        x = np.linspace(4, 72, 97)
        z = 10.5 - 0.58 * np.abs(np.sin((x - 4) * np.pi / 17))
        points = [(a, 12 * y, b + h) for a, b in zip(x, z) for h in (-0.021, 0.021)]
        mesh(f"Cable{i}", points, _grid(len(x), 2), rubber).CreateDoubleSidedAttr(True)

    box("Tray", (0.18, -0.80, 0.012), (0.432, 0.29, 0.024), rubber)
    for i, y in enumerate((-0.669, -0.931)):
        box(f"TrayLip{i}", (0.18, y, 0.033), (0.42, 0.013, 0.046), teal)
    for row in range(5):
        for col in range(rng.integers(4, 9)):
            ball = UsdGeom.Sphere.Define(stage, f"/World/Spare{row}_{col}")
            ball.CreateRadiusAttr(_RADIUS)
            finish(
                ball,
                white,
                (
                    0.014 + 0.045 * col + 0.017 * (row % 2),
                    -0.89 + 0.045 * row,
                    0.024 + _RADIUS,
                ),
            )


def _targets(elevation, material, mesh):
    # Ground-hugging range targets. Query the same height field as the tee.
    chalk = material("Ring", (0.84, 0.85, 0.76), 0.7)
    for i, (x, y, color) in enumerate(
        (
            (19, -4, (0.97, 0.30, 0.04)),
            (37, 6, (0.07, 0.31, 0.54)),
            (61, -1, (0.62, 0.08, 0.06)),
        )
    ):
        paint = material(f"Bullseye{i}", color, 0.72)
        a = np.linspace(0, 2 * np.pi, 49)
        for j, (inner, outer) in enumerate(((0.001, 1.45), (1.45, 1.94), (1.94, 2.86))):
            radius = np.array([inner, outer])[:, None]
            u = x + radius * np.cos(a)
            v = y + radius * np.sin(a)
            points = np.stack((u, v, elevation(u, v) + 0.066), axis=2)
            mesh(
                f"Target{i}_{j}",
                points.reshape(-1, 3),
                _grid(2, len(a)),
                paint if j != 1 else chalk,
            )


def _simulator(box, material, mesh, cylinder):
    # Layer a projected fairway against the screen and pad the bottom rail.
    sky = material("Projector", (0.39, 0.63, 0.81), 0.94)
    land = material("DisplayTurf", (0.13, 0.29, 0.068), 0.93)
    pines = material("DisplayRidge", (0.051, 0.145, 0.13), 0.98)
    road = material("DisplayFairway", (0.31, 0.51, 0.15), 0.9)
    rail = material("Pelmet", (0.015, 0.022, 0.029), 0.79)
    box("Projection", (4.368, 0, 1.71), (0.009, 4.89, 3.16), sky)
    box("ProjectionFloor", (4.355, 0, 0.76), (0.008, 4.86, 1.25), land)
    y = np.linspace(-2.43, 2.43, 129)
    line = 1.60 + 0.16 * np.sin(y * 3.5) + 0.03 * np.cos(51 * y) + 0.03 * np.cos(27 * y)
    points = [(4.346, a, h) for a, b in zip(y, line) for h in (1.375, b)]
    mesh("ProjectionRidge", points, _grid(len(y), 2), pines).CreateDoubleSidedAttr(True)
    h = np.linspace(0.14, 1.38, 32)
    points = [
        (4.338, 0.20 * np.sin(z * 4) + s * (1.73 - 1.15 * z), z)
        for z in h
        for s in (-1, 1)
    ]
    mesh("ProjectionLane", points, _grid(len(h), 2), road).CreateDoubleSidedAttr(True)
    box("Return", (4.33, 0, 0.055), (0.21, 4.94, 0.16), rail)
    box("Ceiling", (0, 0, 3.41), (9, 5, 0.04), rail)
    for i, y in enumerate((-2.45, 2.45)):
        cylinder(f"Corner{i}", -0.04, 3.4, 0.079, rail, (4.31, y))
        box(f"Baseboard{i}", (0, y, 0.06), (8.7, 0.07, 0.14), rail)


def _disturbance(kind, rng, mesh, material):
    """Keyframe a short visual spray independent of Dimple's launch solver."""
    from pxr import UsdGeom, Vt

    sand = kind == "sand-splash"
    count = 182 if sand else 52
    paint = material(
        "Ejecta", (0.79, 0.64, 0.41) if sand else (0.125, 0.084, 0.029), 0.95
    )
    soil = material("Cut", (0.48, 0.36, 0.18) if sand else (0.081, 0.041, 0.015), 0.95)
    origin = rng.uniform((-0.02, -0.036, 0), (0.111, 0.036, 0.002), (count, 3))
    velocity = rng.uniform((1.7, -1.3, 0.45), (9, 1.3, 4.3), (count, 3))
    radius = (
        rng.uniform(0.001, 0.0035, (count, 1, 1))
        if sand
        else rng.uniform(0.002, 0.009, (count, 1, 1))
    )
    fragments = radius * np.array(
        [[1, 0, 0], [-0.8, 0.6, 0], [-0.6, -0.72, 0.2], [0, 0, 1]]
    )
    sides = np.array([[0, 2, 1], [0, 1, 3], [1, 2, 3], [0, 3, 2]])
    faces = 4 * np.arange(count)[:, None, None] + sides[None]
    grains = mesh("Spray", fragments.reshape(-1, 3), faces.reshape(-1, 3), paint)
    a = np.linspace(0, 2 * np.pi, 40, endpoint=False)
    cut = np.stack(
        (
            0.071 + 0.084 * np.cos(a),
            0.035 * np.sin(a) * rng.uniform(0.9, 1.1, len(a)),
            np.full_like(a, 0.001),
        ),
        axis=1,
    )
    mark = mesh("StrikeMark", cut, [range(len(a))], soil)
    spin = rng.uniform(29, 112, (count, 1))

    def animate(t, tick):
        if not np.isfinite(t):
            raise ValueError("Expected a finite time relative to impact")
        for obj, active in ((grains, 0 < t < 0.9), (mark, t > 0)):
            obj.GetVisibilityAttr().Set(
                UsdGeom.Tokens.inherited if active else UsdGeom.Tokens.invisible, tick
            )
        if t <= 0:
            return
        if t < 0.9:
            age = np.minimum(t, 2 * velocity[:, 2] / 9.81)[:, None]
            center = origin + velocity * age
            center[:, 2] -= 4.905 * age[:, 0] ** 2
            c, s = np.cos(spin * age), np.sin(spin * age)
            points = fragments.copy()
            points[:, :, 0] = fragments[:, :, 0] * c - fragments[:, :, 2] * s
            points[:, :, 2] = fragments[:, :, 0] * s + fragments[:, :, 2] * c
            points += center[:, None, :]
            grains.GetPointsAttr().Set(
                Vt.Vec3fArray.FromNumpy(points.reshape(-1, 3).astype("f")), tick
            )
        scar = cut * [min(1, t / 0.005), 1, 1]
        mark.GetPointsAttr().Set(Vt.Vec3fArray.FromNumpy(scar.astype("f")), tick)

    return animate
