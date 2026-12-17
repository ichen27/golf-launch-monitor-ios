"""Camera-study scenery with photographic radiance, ground and fabric maps."""

from pathlib import Path
from shutil import copyfile

import numpy as np

DAY = "limpopo_golf_course_2k.hdr"
DUSK = "sunset_fairway_2k.hdr"
GRASS = "Grass001_1K-JPG_Color.jpg"
NORMAL = "Grass001_1K-JPG_NormalGL.jpg"
MAT = "Grass005_1K-JPG_Color.jpg"
SAND = "sand_01_diff_1k.jpg"
GRAIN = "sand_01_nor_gl_1k.jpg"
CLOTH = "cotton_jersey_nor_gl_1k.jpg"
MAPS = (DAY, DUSK, GRASS, NORMAL, MAT, SAND, GRAIN, CLOTH)


def stage_maps(folder):
    """Copy the portable package next to an exported USDC."""
    src = Path(__file__).resolve().parents[1] / "examples/omniverse/fidelity/maps"
    dest = Path(folder) / "maps"
    dest.mkdir(exist_ok=True)
    for name in MAPS:
        if src.resolve() != dest.resolve():
            copyfile(src / name, dest / name)


def _uv(mesh, coordinates):
    from pxr import Sdf, UsdGeom, Vt

    uv = UsdGeom.PrimvarsAPI(mesh).CreatePrimvar(
        "st", Sdf.ValueTypeNames.TexCoord2fArray, UsdGeom.Tokens.vertex
    )
    uv.Set(Vt.Vec2fArray.FromNumpy(np.ascontiguousarray(coordinates, dtype="f")))


def _texture(stage, path, file, normal=False, projection=False):
    from pxr import Gf, Sdf, UsdShade

    t = Sdf.ValueTypeNames
    shader = UsdShade.Shader.Get(stage, path + "/Surface")
    st = UsdShade.Shader.Define(stage, path + "/Coordinates")
    st.CreateIdAttr("UsdPrimvarReader_float2")
    st.CreateInput("varname", t.String).Set("st")
    src = st.CreateOutput("result", t.Float2)
    tex = UsdShade.Shader.Define(stage, path + ("/Normal" if normal else "/Color"))
    tex.CreateIdAttr("UsdUVTexture")
    asset = "maps/" + file
    if stage.GetRootLayer().anonymous or not __package__:
        asset = str(Path(__file__).resolve().parent / asset)
    tex.CreateInput("file", t.Asset).Set(Sdf.AssetPath(asset))
    tex.CreateInput("st", t.Float2).ConnectToSource(src)
    tex.CreateInput("sourceColorSpace", t.Token).Set(
        "raw" if normal or projection else "sRGB"
    )
    for axis in "ST":
        tex.CreateInput("wrap" + axis, t.Token).Set("repeat")
    if normal:
        tex.CreateInput("scale", t.Float4).Set(Gf.Vec4f(2, 2, 2, 1))
        tex.CreateInput("bias", t.Float4).Set(Gf.Vec4f(-1, -1, -1, 0))
    if projection:
        tex.CreateInput("scale", t.Float4).Set(Gf.Vec4f(200, 200, 200, 1))
    slot = "normal" if normal else "emissiveColor" if projection else "diffuseColor"
    shader.CreateInput(slot, t.Normal3f if normal else t.Color3f).ConnectToSource(
        tex.CreateOutput("rgb", t.Float3)
    )


def build_venue(stage, scene, mesh, box, cylinder, material):
    """Detailed foreground on the strike plane, distant landscape from the dome."""
    from pxr import Gf, Sdf, UsdLux

    ground = scene["ground"]
    indoor = scene["environment"] == "simulator"
    driving = scene["environment"] == "range"
    late = scene["lighting"] == "low-sun"
    rng = np.random.default_rng(scene["seed"] + 762)
    sky = UsdLux.DomeLight.Get(stage, "/World/Sky")
    if not indoor:
        # The photographed sun already contributes energy.
        stage.RemovePrim("/World/Sun")
        file = DUSK if late else DAY
        path = "maps/" + file
        if stage.GetRootLayer().anonymous or not __package__:
            path = str(Path(__file__).resolve().parent / path)
        sky.CreateTextureFileAttr(Sdf.AssetPath(path))
        sky.CreateTextureFormatAttr("latlong")
        sunny = scene["lighting"] == "sun"
        sky.CreateIntensityAttr(1.08 if late else (1.12 if sunny else 0.85))
        sky.CreateColorAttr(Gf.Vec3f(1))
        sky.AddRotateZOp().Set(72 if late else (-33 if sunny else -63))
        # Level 3D lie. Roll away outside the hitting area into the panorama.
        x, y = np.meshgrid(
            np.linspace(-6, 12, 260 if ground == "sand" else 88),
            np.linspace(-16, 16, 440 if ground == "sand" else 173),
            indexing="ij",
        )
        rim = np.maximum(0, x - 4)
        z = -0.04 * (ground == "mat") - rim**2 * 0.017
        z += np.sin(1.7 * y + 0.8 * x) * 0.008 * rim
        ramp = np.clip((x - 2.0) / 4, 0, 1)
        z += ramp * (
            0.13 * np.sin(0.72 * y + 0.63 * x) + 0.07 * np.cos(1.73 * y - 0.3 * x)
        )
        if ground == "sand":
            p = (x / 3.05) ** 2 + ((y + 0.22 * np.sin(1.2 * x)) / 3.5) ** 2
            z += 0.21 * np.exp(-(((p - 1.04) * 5) ** 2))
        points = np.stack((x, y, z), axis=-1).reshape(-1, 3)
        base = np.arange(x.size).reshape(x.shape)[:-1, :-1].ravel()
        faces = base[:, None] + [0, x.shape[1], x.shape[1] + 1, 1]
        patches = np.zeros(len(faces), dtype=bool)
        if ground == "sand":
            patches = p[:-1, :-1].ravel() < 1
        for sandy, name in [(False, "Grass"), (True, "Sand")]:
            take = faces[patches == sandy]
            if not len(take):
                continue
            paint = material(
                "Field" + name,
                (0.14, 0.31, 0.06) if not sandy else (0.68, 0.53, 0.33),
                0.88,
            )
            idx, loc = np.unique(take.ravel(), return_inverse=True)
            surface = mesh("Surface" + name, points[idx], loc.reshape(-1, 4), paint)
            _uv(
                surface,
                points[idx, :2] / (2.3 if sandy else 1.4) + rng.uniform(0, 1, 2),
            )
            for normal, asset in [
                (False, SAND if sandy else GRASS),
                (True, GRAIN if sandy else NORMAL),
            ]:
                _texture(stage, "/World/Looks/Field" + name, asset, normal=normal)
        if ground != "mat":
            # Sparse blades interrupt the edges of the photographed grass.
            if ground != "sand":
                n = 22000
                roots = rng.uniform([-2.4, -2.5, 0], [3, 2.5, 0], (n, 3))
                heights = (
                    rng.uniform(0.25, 1, n)
                    * {"tee-grass": 0.006, "fairway": 0.011, "rough": 0.049}[ground]
                )
                tips = roots + np.stack(
                    [0.33 * heights, rng.uniform(-0.5, 0.5, n) * heights, heights],
                    axis=1,
                )
                blades = np.stack([roots, roots + [0.002, 0.002, 0], tips], axis=1)
                mesh(
                    "TurfTips",
                    blades.reshape(-1, 3),
                    np.arange(3 * n).reshape(-1, 3),
                    material("GrassTips", (0.086, 0.18, 0.029), 0.91),
                ).CreateDoubleSidedAttr(True)
        # A strip of uncut grass along the slope breaks the straight horizon.
        n = 18000
        xx = rng.uniform(5.0, 10.8, n)
        yy = rng.uniform(-9.8, 9.8, n)
        rr = xx - 4.0
        zz = (
            -(0.04 if ground == "mat" else 0)
            - rr**2 * 0.017
            + np.sin(1.7 * yy + 0.8 * xx) * 0.008 * rr
        )
        zz += np.clip((xx - 2) / 4, 0, 1) * (
            0.13 * np.sin(0.72 * yy + 0.63 * xx) + 0.07 * np.cos(1.73 * yy - 0.3 * xx)
        )
        roots = np.column_stack([xx, yy, zz - 0.016])
        h = rng.uniform(0.045, 0.125, n) * (1 + 0.38 * np.sin(yy * 4))
        peaks = roots + np.column_stack([0.24 * h, -0.45 * h, h])
        leaves = np.stack([roots, roots + [0, 0.016, 0], peaks], axis=1)
        mesh(
            "Fringe",
            leaves.reshape(-1, 3),
            np.arange(3 * n).reshape(n, 3),
            material("FringeGreen", (0.14, 0.235, 0.047), 0.9),
        ).CreateDoubleSidedAttr(True)
        if driving:
            for obj in list(stage.GetDefaultPrim().GetChildren()):
                if obj.GetName().startswith(("NetPost", "NetCable", "Cable")):
                    stage.RemovePrim(obj.GetPath())
            metal = material("AluminumRail", (0.18, 0.23, 0.23), 0.38, 0.67)
            mesh_color = material("NetCord", (0.031, 0.052, 0.047), 0.89)
            for i, y in enumerate((-2.65, 2.85)):
                box(f"Crossbar{i}", (-0.6, y, 2.93), (6.2, 0.055, 0.084), metal)
                cylinder(f"BayPost{i}", -0.04, 2.9, 0.063, metal, (1.92, y))
                for j in range(24):
                    box(
                        f"Guide{i}_{j}",
                        (1.85 - j * 0.151, y, 0.55),
                        (0.002, 0.002, 1.1),
                        mesh_color,
                    )
                for j in range(9):
                    box(
                        f"Strand{i}_{j}",
                        (0.1, y, 0.13 * j),
                        (3.6, 0.002, 0.002),
                        mesh_color,
                    )
    if ground == "mat":
        fibers = material("Artificial", (0.086, 0.22, 0.063), 0.93)
        points = np.array(
            [[-0.895, -1.31, 0], [0.895, -1.31, 0], [0.895, 1.31, 0], [-0.895, 1.31, 0]]
        )
        stage.RemovePrim("/World/Mat")
        surface = mesh("Mat", points, [[0, 1, 2, 3]], fibers)
        _uv(surface, points[:, :2] / 1.45)
        _texture(stage, "/World/Looks/Artificial", MAT)
        _texture(stage, "/World/Looks/Artificial", NORMAL, normal=True)
        box(
            "RubberUnderlay",
            (0, 0, -0.0045),
            (1.79, 2.62, 0.008),
            material("Foam", (0.05, 0.08, 0.05), 0.94),
        )
    if indoor:
        for obj in (
            "ProjectionFloor",
            "ProjectionRidge",
            "ProjectionLane",
            "Projection",
        ):
            stage.RemovePrim("/World/" + obj)
        sheet = material("ScreenLight", (0.038, 0.038, 0.038), 0.98)
        y = np.linspace(2.435, -2.435, 151)
        x = 4.335 + 0.004 * np.sin(62 * y) + 0.008 * np.sin(13 * y)
        pts = np.array([(a, b, h) for a, b in zip(x, y) for h in (0.133, 3.29)])
        idx = np.arange(len(y) - 1)[:, None] * 2 + [0, 2, 3, 1]
        screen = mesh("Projection", pts, idx, sheet)
        screen.CreateDoubleSidedAttr(True)
        _uv(
            screen,
            np.stack([0.343 - pts[:, 1] * 0.043, 0.402 + pts[:, 2] * 0.085], axis=1),
        )
        _texture(stage, "/World/Looks/ScreenLight", DAY, projection=True)
        trim = material("Frame", (0.023, 0.028, 0.034), 0.5, 0.32)
        led = material("LED", (0.82, 0.91, 0.93), 0.41)
        for i, side in enumerate((-1, 1)):
            for j in range(7):
                box(
                    f"Baffle{i}_{j}",
                    (3.53 - 0.91 * j, side * 2.472, 1.745),
                    (0.026, 0.035, 3.26),
                    trim,
                )
            box(f"LightStrip{i}", (1.45, side * 1.92, 3.34), (5.1, 0.075, 0.03), led)
        box("Radar", (0.22, -1.04, 0.064), (0.105, 0.11, 0.128), trim)
        box("Sensor", (0.22, -0.984, 0.079), (0.074, 0.004, 0.057), led)


def cloth_shader(stage, plan):
    from pxr import UsdGeom

    body = UsdGeom.Mesh.Get(stage, "/World/Golfer")
    rings = plan["frames"][0][0]["golfer"]["ends"][-1] + 1
    steps = 20
    along, across = np.indices((rings, steps))
    _uv(body, np.stack([across.ravel() / steps, along.ravel() / 12], axis=1))
    for name in ("Shirt", "Trousers", "Collar", "Cap"):
        _texture(stage, "/World/Looks/Golfer" + name, CLOTH, normal=True)


def binding_manifest(path):
    """Record primitive bindings that Blender can omit during USD import."""
    import json

    from pxr import Usd, UsdShade

    stage = Usd.Stage.Open(str(path))
    bindings = {}
    for prim in stage.Traverse():
        if prim.GetTypeName() not in ("Cylinder", "Cube", "Sphere", "BasisCurves"):
            continue
        mat = UsdShade.MaterialBindingAPI(prim).ComputeBoundMaterial()[0]
        if not mat:
            continue
        shader = UsdShade.Shader.Get(stage, str(mat.GetPath()) + "/Surface")
        bindings[prim.GetName()] = [
            mat.GetPrim().GetName(),
            list(shader.GetInput("diffuseColor").Get()),
            shader.GetInput("metallic").Get() or 0,
            shader.GetInput("roughness").Get(),
        ]
    (path.parent / "materials.json").write_text(
        json.dumps(bindings, allow_nan=False, indent=2) + "\n"
    )
