"""Metre-scale, Z-up outdoor swing stages with discrete camera and lighting choices."""

from pathlib import Path

import numpy as np

BALL_RADIUS = 0.04267 / 2
TO_STAGE = np.array([[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]])


def lens(view):
    """Match the fitted image plane at the golfer. Distance is an explicit prior."""
    right, up, eye = np.asarray([view[k] for k in ("right", "up", "toward")])
    rotation = np.stack([right, up, eye]) @ TO_STAGE
    distance = float(view["distance_m"])
    if not (
        np.isfinite(distance)
        and 2.5 <= distance <= 80
        and view["side_px"] > 0
        and view["scale"] > 0
    ):
        raise ValueError("Invalid field of view or distance")
    if (
        not np.allclose(rotation @ rotation.T, np.eye(3), atol=1.0e-5)
        or np.linalg.det(rotation) < 0
    ):
        raise ValueError("Camera needs a right-handed orthonormal basis")
    pixel_offset = (np.array(view["crop_center"]) - view["center"]) / view["scale"]
    matrix = np.eye(4)
    matrix[:3, :3] = rotation
    matrix[3, :3] = (
        pixel_offset[0] * right - pixel_offset[1] * up + distance * eye
    ) @ TO_STAGE
    return matrix, 36 * distance * view["scale"] / view["side_px"]


def flight(origin, seconds, velocity):
    """Illustrative launch for the brief exit from the frame, never a measured shot."""
    t = max(0.0, float(seconds))
    return (
        np.asarray(origin) + t * np.array(velocity) - np.array([0.0, 0.0, 4.905 * t**2])
    )


def contours(x, y):
    """Smooth falloff behind a level hitting area. Inputs in lateral and forward metres."""
    t = np.clip((y - 2) / 9, 0, 1)
    grade = t * t * (3 - 2 * t)
    return (
        grade
        * (
            0.085
            + 0.069 * np.sin(0.81 * x + 0.63 * y)
            + 0.047 * np.sin(1.5 * y - 0.27 * x)
        )
        - 0.038 * np.maximum(0, y - 11) ** 2
    )


def _mesh(stage, path, pts, indices, mat, uv=None):
    from pxr import Sdf, UsdGeom, UsdShade, Vt

    mesh = UsdGeom.Mesh.Define(stage, path)
    mesh.CreatePointsAttr(Vt.Vec3fArray.FromNumpy(np.ascontiguousarray(pts, dtype="f")))
    mesh.CreateFaceVertexCountsAttr(Vt.IntArray(len(indices), indices.shape[1]))
    mesh.CreateFaceVertexIndicesAttr(
        Vt.IntArray.FromNumpy(np.ascontiguousarray(indices.ravel(), dtype="i"))
    )
    mesh.CreateSubdivisionSchemeAttr("none")
    mesh.CreateDoubleSidedAttr(True)
    if uv is not None:
        st = UsdGeom.PrimvarsAPI(mesh).CreatePrimvar(
            "st", Sdf.ValueTypeNames.TexCoord2fArray, UsdGeom.Tokens.vertex
        )
        st.Set(Vt.Vec2fArray.FromNumpy(np.ascontiguousarray(uv, dtype="f")))
    UsdShade.MaterialBindingAPI.Apply(mesh.GetPrim()).Bind(mat)
    return mesh


def _material(stage, path, color, roughness=0.76, metal=0):
    from pxr import Gf, Sdf, UsdShade

    surface = UsdShade.Material.Define(stage, path)
    shader = UsdShade.Shader.Define(stage, path + "/Surface")
    shader.CreateIdAttr("UsdPreviewSurface")
    t = Sdf.ValueTypeNames
    shader.CreateInput("diffuseColor", t.Color3f).Set(Gf.Vec3f(*color))
    shader.CreateInput("roughness", t.Float).Set(roughness)
    shader.CreateInput("metallic", t.Float).Set(float(metal))
    surface.CreateSurfaceOutput().ConnectToSource(shader.ConnectableAPI(), "surface")
    return surface


def _ground_material(stage, path, maps, tint):
    from pxr import Gf, Sdf, UsdShade

    mat = _material(stage, path, (0.16, 0.24, 0.067), 0.9)
    shader = UsdShade.Shader.Get(stage, path + "/Surface")
    t = Sdf.ValueTypeNames
    st = UsdShade.Shader.Define(stage, path + "/UV")
    st.CreateIdAttr("UsdPrimvarReader_float2")
    st.CreateInput("varname", t.String).Set("st")
    coords = st.CreateOutput("result", t.Float2)
    for slot, suffix in [("diffuseColor", "Color"), ("normal", "NormalGL")]:
        tex = UsdShade.Shader.Define(stage, path + "/" + suffix)
        tex.CreateIdAttr("UsdUVTexture")
        tex.CreateInput("file", t.Asset).Set(
            Sdf.AssetPath(str(maps / f"Grass001_1K-JPG_{suffix}.jpg"))
        )
        tex.CreateInput("st", t.Float2).ConnectToSource(coords)
        for axis in "ST":
            tex.CreateInput("wrap" + axis, t.Token).Set("repeat")
        scale = (*tint, 1)
        if slot == "normal":
            scale = (2, 2, 2, 1)
            tex.CreateInput("bias", t.Float4).Set(Gf.Vec4f(-1, -1, -1, 0))
        tex.CreateInput("scale", t.Float4).Set(Gf.Vec4f(*scale))
        tex.CreateInput("sourceColorSpace", t.Token).Set(
            "raw" if slot == "normal" else "sRGB"
        )
        shader.CreateInput(
            slot, t.Normal3f if slot == "normal" else t.Color3f
        ).ConnectToSource(tex.CreateOutput("rgb", t.Float3))
    return mat


def _boundary(stage, base, style):
    """Rope, stake lines, tee blocks and a practice bag behind the hitting strip."""
    from pxr import Gf, UsdGeom, UsdShade

    metal = _material(stage, base + "/Metal", (0.44, 0.48, 0.52), 0.22, 0.77)
    white = _material(stage, base + "/Chalk", (0.83, 0.84, 0.8), 0.55)
    dark = _material(stage, base + "/Navy", (0.009, 0.022, 0.042))
    trim = _material(stage, base + "/Detail", (0.31, 0.062, 0.028))

    def pole(name, start, end, radius, paint):
        tube = UsdGeom.Cylinder.Define(stage, base + "/" + name)
        a, b = map(lambda p: Gf.Vec3d(*p), (start, end))
        tube.CreateRadiusAttr(radius)
        tube.CreateHeightAttr((b - a).GetLength())
        tube.AddTranslateOp().Set((a + b) * 0.5)
        tube.AddOrientOp().Set(Gf.Quatf(Gf.Rotation(Gf.Vec3d.ZAxis(), b - a).GetQuat()))
        UsdShade.MaterialBindingAPI.Apply(tube.GetPrim()).Bind(paint)

    def box(name, at, extent, paint, yaw=0):
        block = UsdGeom.Cube.Define(stage, base + "/" + name)
        block.CreateSizeAttr(1.0)
        block.AddTranslateOp().Set(Gf.Vec3d(*at))
        block.AddRotateZOp().Set(float(yaw))
        block.AddScaleOp().Set(Gf.Vec3f(*extent))
        UsdShade.MaterialBindingAPI.Apply(block.GetPrim()).Bind(paint)

    if style in ("tee", "practice"):
        x, y = (-0.88, 0.18) if style == "tee" else (1.18, 2.28)
        box("TeeMarker", (x, y, 0.084), (0.201, 0.19, 0.17), white, -12)
        box("TeeSeam", (x, y, 0.14), (0.202, 0.191, 0.008), dark, -12)
    if style == "tee":
        for j, (x, y) in enumerate([(2.31, 7.2), (-2.3, 8.8)]):
            pole(f"Marker{j}", (x, y, 0), (x, y, 0.63), 0.018, trim)
        return
    y = 6.7 if style == "practice" else 9.8
    stakes = np.arange(-5.1, 7.0, 2.9)
    for i, x in enumerate(stakes):
        pole(f"Post{i}", (x, y, -0.13), (x, y, 0.92), 0.012, dark)
    for i, (a, b) in enumerate(zip(stakes, stakes[1:])):
        t = np.linspace(0, 1, 16)
        p = np.stack(
            [a + t * (b - a), np.full_like(t, y), 0.86 - 0.26 * t * (1 - t)], 1
        )
        for j, (u, v) in enumerate(zip(p, p[1:])):
            pole(f"Cord{i}_{j}", u, v, 0.005, white)
    if style == "practice":
        foot = np.array([0.96, 4.02, 0.049 + float(contours(0.96, 4.02))])
        top = foot + np.array([0.34, -0.065, 0.766])
        axis = top - foot
        pole("Stand", foot, top, 0.126, dark)
        for k in [-1, 1]:
            pole(
                f"Leg{k + 1}",
                top - 0.17 * axis,
                foot + [0.62, k * 0.22, -0.082],
                0.008,
                metal,
            )
        for i, (a, b) in enumerate(
            [(-0.04, 0.03), (0.12, 0.24), (0.35, 0.86), (0.94, 0.963)]
        ):
            pole(f"Band{i}", foot + a * axis, foot + b * axis, 0.129, white)
        pole(
            "Pocket",
            foot + 0.12 * axis + [0, -0.065, 0],
            foot + 0.70 * axis + [0, -0.065, 0],
            0.102,
            dark,
        )
        for i in range(8):
            off = np.array([0.086 * np.cos(i * 2.4), 0.08 * np.sin(i * 2.4), 0])
            tip = top + axis * (0.14 + 0.044 * (i % 5)) + off * 1.64
            pole(f"Stick{i}", top - 0.05 * axis + off, tip, 0.006, metal)
            box(f"Blade{i}", tip, (0.079, 0.025, 0.044), metal, i * 69)


def install_course(stage, folder):
    """Mount a new background for each source framing without importing source images."""
    from pxr import Gf, Sdf, UsdGeom, UsdLux, UsdShade

    UsdGeom.SetStageMetersPerUnit(stage, 1.0)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    UsdGeom.Xform.Define(stage, "/World")
    maps = Path(folder).resolve() / "maps"
    sky = UsdLux.DomeLight.Define(stage, "/World/Sky")
    sky.CreateTextureFormatAttr("latlong")
    sky.CreateTextureFileAttr(Sdf.AssetPath(str(maps / "limpopo_golf_course_8k.hdr")))
    skyop = sky.AddOrientOp()
    camera = UsdGeom.Camera.Define(stage, "/World/Camera")
    camera.CreateHorizontalApertureAttr(36.0)
    camera.CreateVerticalApertureAttr(36.0)
    camera.CreateClippingRangeAttr(Gf.Vec2f(0.1, 200.0))
    camera.CreateFStopAttr(0.0)
    cm = camera.AddTransformOp()
    venues = []

    def mount(view):
        for venue in venues:
            venue.MakeInvisible()
        style = view["setting"]
        if style not in ("tee", "practice", "green"):
            raise ValueError("Unsupported outdoor setting")
        matrix, focal = lens(view)
        cm.Set(Gf.Matrix4d(matrix.tolist()))
        camera.GetFocalLengthAttr().Set(float(focal))
        # Same Kit daylight exposure as the earlier outdoor RTX series.
        # The source HDR has relative radiance rather than calibrated lux.
        sky.GetIntensityAttr().Set(930.0 * float(view["light"]))
        sun = Gf.Rotation(Gf.Vec3d.ZAxis(), float(view["azimuth"]))
        pitch = Gf.Rotation(Gf.Vec3d(*matrix[0, :3]), float(view.get("sky_pitch", 0)))
        skyop.Set(Gf.Quatf((sun * pitch).GetQuat()))
        base = "/World/Lie" + str(len(venues))
        venue = UsdGeom.Xform.Define(stage, base)
        venues.append(venue)
        away = -matrix[2, :3].copy()
        away[2] = 0
        away /= np.linalg.norm(away)
        axes = np.stack([np.cross(away, [0, 0, 1]), away, [0, 0, 1]])
        mat = np.eye(4)
        mat[:3, :3] = axes
        venue.AddTransformOp().Set(Gf.Matrix4d(mat.tolist()))
        rng = np.random.default_rng(view["seed"])
        x, y = np.meshgrid(
            np.linspace(-10, 10, 131), np.linspace(-4.5, 18, 161), indexing="ij"
        )
        z = contours(x, y)
        p = np.stack((x, y, z), axis=2).reshape(-1, 3)
        start = np.arange(len(p)).reshape(x.shape)[:-1, :-1].ravel()
        faces = start[:, None] + [0, len(x[0]), len(x[0]) + 1, 1]
        uv = p[:, :2] / 1.38 + rng.uniform(-0.2, 0.2, 2)
        # A mild nonlinear UV warp breaks up the repeated mower pattern.
        uv += 0.065 * np.sin(p[:, 1::-1] * 2.5 + p[:, :2])
        tint = np.array(view["tint"])
        band = np.sin((x[:-1, :-1] * 0.52 + y[:-1, :-1]) * 0.8).ravel() > 0.1
        for i, mask in enumerate((band, ~band)):
            material = _ground_material(
                stage,
                base + f"/Grass{i}",
                maps,
                (tint * (0.90 if i else 1.03)).tolist(),
            )
            _mesh(stage, base + f"/Turf{i}", p, faces[mask], material, uv)
        n = 16500
        roots = rng.uniform([-2.2, -1.9, -0.0006], [2.4, 2.9, -0.0004], (n, 3))
        h = rng.uniform(0.002, 0.007, n)
        tips = roots + np.stack([0.33 * h, rng.uniform(-0.36, 0.36, n) * h, h], 1)
        triangles = np.stack([roots, roots + [0.0017, 0.0002, 0], tips], 1)
        blade = _material(stage, base + "/Green", (0.119, 0.234, 0.059))
        _mesh(
            stage,
            base + "/Tips",
            triangles.reshape(-1, 3),
            np.arange(3 * n).reshape(n, 3),
            blade,
        )
        # Feather the back edge of the hitting strip into a band of rough.
        # Local contour heights keep the roots buried on the sloping terrain.
        nx = rng.uniform(-6, 6, 48000)
        ny = rng.uniform(5.0, 11.9, len(nx)) + 0.44 * np.sin(nx * 1.8)
        nz = contours(nx, ny) - 0.005
        roots = np.column_stack([nx, ny, nz])
        wave = 0.5 + 0.5 * np.sin(3.2 * nx + 1.7 * ny)
        high = rng.uniform(0.008, 0.049, len(nx)) * (0.84 + 0.88 * wave)
        lean = np.stack(
            [
                high * rng.uniform(-0.63, 0.92, len(nx)),
                high * rng.uniform(-0.5, 0.55, len(nx)),
                high,
            ],
            axis=1,
        )
        for j, natural in enumerate([(0.143, 0.209, 0.067), (0.225, 0.278, 0.089)]):
            patch = roots[j::2]
            pts = np.stack(
                [patch, patch + [0.014, 0.002, 0], patch + lean[j::2]], axis=1
            )
            paint = _material(stage, base + f"/Shade{j}", natural)
            _mesh(
                stage,
                base + f"/Rough{j}",
                pts.reshape(-1, 3),
                np.arange(pts.size // 3).reshape(-1, 3),
                paint,
            )
        if style == "tee":
            # Broad fill from the camera side when the tee is backlit.
            fill = UsdLux.DistantLight.Define(stage, base + "/Bounce")
            fill.CreateIntensityAttr(310.0)
            fill.CreateAngleAttr(42.0)
            fill.AddRotateXYZOp().Set(Gf.Vec3f(51, 12, -12))
        _boundary(stage, base, style)
        ball = UsdGeom.Sphere.Define(stage, base + "/Ball")
        ball.CreateRadiusAttr(BALL_RADIUS)
        translate = ball.AddTranslateOp()
        white = _material(stage, base + "/White", (0.94, 0.94, 0.91), 0.46)
        UsdShade.MaterialBindingAPI.Apply(ball.GetPrim()).Bind(white)
        home = np.array(view["ball_m"])
        if home[2] > BALL_RADIUS + 0.004:
            tee = UsdGeom.Cylinder.Define(stage, base + "/Tee")
            tee.CreateHeightAttr(float(home[2] - BALL_RADIUS + 0.003))
            tee.CreateRadiusAttr(0.0036)
            tee.AddTranslateOp().Set(
                Gf.Vec3d(
                    *(
                        home @ axes.T * [1, 1, 0]
                        + [0.0, 0.0, (home[2] - BALL_RADIUS) / 2]
                    )
                )
            )
            UsdShade.MaterialBindingAPI.Apply(tee.GetPrim()).Bind(white)

        def move(k):
            delta = (k - view["impact"]) / view["fps"]
            if delta > 0.18:
                ball.MakeInvisible()
                return
            ball.MakeVisible()
            translate.Set(
                Gf.Vec3d(*(flight(home, delta, view["velocity_mps"]) @ axes.T))
            )

        return move

    return mount


def course_view(
    stage, camera, *, setting, seed, distance, azimuth, light, tint, speed, launch
):
    """Assign environment controls and register one illustrative ball to a face plane."""
    from pxr import UsdGeom

    view = dict(camera)
    fps = stage.GetTimeCodesPerSecond()
    hit = view["impact"]
    if not 0 < view["top"] < hit < stage.GetEndTimeCode() or fps <= 0:
        raise ValueError("Invalid motion clock")
    xf = UsdGeom.Xformable(stage.GetPrimAtPath("/Equipment"))
    face = UsdGeom.Mesh.Get(stage, "/Equipment/Head/Grooves")
    matrix = np.asarray(xf.GetLocalTransformation(hit))
    pts = np.array(face.GetPointsAttr().Get(), float)
    center = pts.mean(0)
    _, spread, directions = np.linalg.svd(pts - center, full_matrices=False)
    if spread[1] < 0.001:
        raise ValueError("Cannot determine a face normal")
    # The plane lies through the score lines. Offset the ball along its normal
    # in plan, leaving the nominal height fixed for a ground or teed lie.
    normal = directions[-1]
    normal *= np.sign(normal[0])
    normal = normal @ matrix[:3, :3] @ TO_STAGE
    target = (center @ matrix[:3, :3] + matrix[3, :3]) @ TO_STAGE
    height = 0.048 if setting == "tee" else BALL_RADIUS
    if abs(normal[0]) < 0.45:
        raise ValueError("Face turned too far from target")
    xy = normal[:2]
    home = target[:2] + xy * (BALL_RADIUS - normal[2] * (height - target[2])) / (
        xy @ xy
    )
    angle = np.deg2rad(launch)
    view.update(
        setting=setting,
        seed=seed,
        distance_m=distance,
        azimuth=azimuth,
        light=light,
        tint=tint,
        fps=fps,
        ball_m=[*home, height],
        velocity_mps=[
            speed * np.cos(angle) * np.sign(normal[0]),
            0.0,
            speed * np.sin(angle),
        ],
    )
    lens(view)
    return view


def frame_grip(stage, view, model, width_m=0.48):
    """Center a close inspection on the posed equipment origin, keeping the viewing basis."""
    from pxr import Gf, UsdGeom

    if not 0.2 <= width_m <= 1.0:
        raise ValueError("Grip inspection requires a 0.2 to 1 metre window")
    club = UsdGeom.Xformable(model.GetPrim().GetChild("Club"))
    target = np.asarray(club.ComputeLocalToWorldTransform(0))[3, :3]
    matrix, _ = lens(view)
    distance = view["distance_m"]
    matrix[3, :3] = target + distance * matrix[2, :3]
    camera = UsdGeom.Camera.Get(stage, "/World/Camera")
    camera.GetPrim().GetAttribute("xformOp:transform").Set(Gf.Matrix4d(matrix.tolist()))
    camera.GetFocalLengthAttr().Set(36.0 * distance / width_m)
