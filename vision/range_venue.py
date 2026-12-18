"""Z-up range set for the private iron camera study. Author all lengths in metres."""

from pathlib import Path
from shutil import copyfile

import numpy as np

if __package__:
    from .video_detail_course import (
        BALL_RADIUS,
        TO_STAGE,
        _ground_material,
        _material,
        _mesh,
    )
else:  # Isaac Sim loads the two files beside one another.
    from video_detail_course import (
        BALL_RADIUS,
        TO_STAGE,
        _ground_material,
        _material,
        _mesh,
    )

_COLOR = "Grass001_1K-JPG_Color.jpg"
_NORMAL = "Grass001_1K-JPG_NormalGL.jpg"
_DOME = "range.hdr"
_BASE = "/World/Range"


def prepare(root, hdr=None, grass=None, normal=None):
    """Stage CC0 course maps once on the host, before running Kit."""
    import cv2

    maps = Path(__file__).resolve().parents[1] / "examples/omniverse/fidelity/maps"
    out = Path(root) / "venue"
    out.mkdir(parents=True, exist_ok=True)
    sky = cv2.imread(
        str(hdr or maps / "limpopo_golf_course_2k.hdr"), cv2.IMREAD_UNCHANGED
    )
    if sky is None or sky.dtype != np.float32 or sky.shape[1:] != (2 * len(sky), 3):
        raise ValueError("Supply a floating point 2:1 radiance panorama")
    # Suppress the photographed sun so a separately aimed light casts the
    # only hard shadow. Preserve hue and relative exposure of the horizon.
    for i in range(0, len(sky), 128):
        strip = sky[i : i + 128]
        strip /= np.maximum(1, strip.max(axis=2, keepdims=True) / 4)
    if not cv2.imwrite(str(out / _DOME), sky):
        raise OSError("Could not write range radiance map")
    for kind, source in (
        ("fairway", grass or maps / _COLOR),
        ("carpet", maps / "Grass005_1K-JPG_Color.jpg"),
    ):
        dest = out / kind
        dest.mkdir(exist_ok=True)
        copyfile(source, dest / _COLOR)
        copyfile(normal or maps / _NORMAL, dest / _NORMAL)
    copyfile(maps / "SOURCES.md", out / "SOURCES.md")
    with (out / "SOURCES.md").open("a") as f:
        f.write(
            "\nRange variant uses a peak-limited Limpopo panorama. The carpet colour is Grass005, stored under the shared shader's Grass001 filename. Both surfaces use Grass001 normals.\n"
        )
    return out


def _daylight(stage, path):
    from pxr import Gf, Sdf, UsdLux

    sky = UsdLux.DomeLight.Define(stage, _BASE + "/Sky")
    sky.CreateTextureFormatAttr("latlong")
    sky.CreateTextureFileAttr(Sdf.AssetPath(str(path)))
    # Keep the landmarks fixed when changing sun direction.
    sky.AddRotateZOp().Set(84)
    sun = UsdLux.DistantLight.Define(stage, _BASE + "/Sun")
    orientation = sun.AddOrientOp()
    sun.CreateEnableColorTemperatureAttr(True)

    def light(azimuth_deg, altitude_deg, sun_lux, sky_intensity, kelvin):
        """Azimuth from +X toward +Y. Both intensities use relative renderer units."""
        args = (azimuth_deg, altitude_deg, sun_lux, sky_intensity, kelvin)
        if (
            not np.isfinite(args).all()
            or not 0 < altitude_deg <= 90
            or min(sun_lux, sky_intensity) < 0
            or not 1000 <= kelvin <= 10000
        ):
            raise ValueError("Invalid daylight parameters")
        az, alt = np.radians([azimuth_deg, altitude_deg])
        # USD light emission follows local -Z.
        direction = Gf.Vec3d(
            np.cos(az) * np.cos(alt), np.sin(az) * np.cos(alt), np.sin(alt)
        )
        orientation.Set(Gf.Quatf(Gf.Rotation(Gf.Vec3d.ZAxis(), direction).GetQuat()))
        sun.CreateAngleAttr().Set(8.0 if sun_lux < 300 else 0.75)
        sun.CreateIntensityAttr().Set(float(sun_lux))
        sun.CreateColorTemperatureAttr().Set(float(kelvin))
        sky.CreateIntensityAttr().Set(float(sky_intensity))
        warmth = float(np.clip((kelvin - 5550) / 2000, -1, 1))
        sky.CreateColorAttr().Set((1 - 0.09 * warmth, 1, 1 + 0.12 * warmth))

    light(292, 56, 1300, 640, 5550)
    return light


def _height(x, y):
    """A low, gently rolling outfield which falls into the far panorama."""
    rise = np.clip((x - 2) / 4, 0, 1)
    return (
        -0.17
        + rise
        * (
            0.17 * np.sin(0.28 * x + 0.11 * y)
            + 0.08 * np.cos(0.40 * y - 0.09 * x)
            + 0.19 * np.sin(0.1 * x + 0.08 * y)
            + 0.011 * x
        )
        - 0.015 * np.maximum(0, x - 105) ** 2
    )


def _grid(x, y, height):
    a, b = np.meshgrid(x, y, indexing="ij")
    z = height(a, b)
    vertices = np.stack((a, b, z), axis=2).reshape(-1, 3)
    starts = np.arange(a.size).reshape(a.shape)[:-1, :-1].ravel()
    return vertices, starts[:, None] + [0, len(y), len(y) + 1, 1]


def _outfield(stage, maps, pole, white, steel):
    rng = np.random.default_rng(72)
    base = _BASE + "/Outfield"
    p, faces = _grid(np.linspace(0.86, 140, 312), np.linspace(-75, 75, 257), _height)
    uv = p[:, :2] / 1.55 + 0.05 * np.sin(p[:, 1::-1] * 1.08)
    # Strips differ in albedo to suggest the direction of the cut.
    centers = p[faces].mean(axis=1)
    odd = np.sin((centers[:, 0] + centers[:, 1] * 0.44) * 0.72) > 0
    for i, mask in enumerate((odd, ~odd)):
        tint = np.array([1.45, 1.33, 0.95]) * (1 if i else 0.9)
        turf = _ground_material(stage, base + f"/Mown{i}", maps / "fairway", tint)
        ids, ind = np.unique(faces[mask], return_inverse=True)
        _mesh(stage, base + f"/Turf{i}", p[ids], ind.reshape(-1, 4), turf, uv[ids])

    # Short grass and the slope break up the silhouette at the deck edge.
    xy = rng.uniform([1.14, -5], [4.25, 5], (12200, 2))
    roots = np.column_stack([xy, _height(*xy.T) - 0.004])
    tips = roots + rng.uniform(
        [-0.009, -0.008, 0.013], [0.012, 0.012, 0.039], roots.shape
    )
    blades = np.stack((roots, roots + [0.0032, 0.001, 0], tips), axis=1)
    green = _material(stage, base + "/Grass", (0.08, 0.17, 0.024))
    _mesh(
        stage,
        base + "/Fringe",
        blades.reshape(-1, 3),
        np.arange(blades.size // 3).reshape(-1, 3),
        green,
    )

    yellow = _material(stage, base + "/Yellow", (0.95, 0.58, 0.025))
    red = _material(stage, base + "/Red", (0.82, 0.037, 0.014))
    # Target flags carry some wind curvature. Rings follow the terrain.
    for j, (yards, side, paint) in enumerate(
        [
            (26, -6.8, red),
            (46, 6.5, yellow),
            (72, -1.8, white),
            (88, 18, red),
            (102, -21, yellow),
        ]
    ):
        x = 0.9144 * yards
        z = float(_height(x, side))
        top = z + 2.35
        pole(f"FlagPole{j}", (x, side, z - 0.08), (x, side, top), 0.021, white)
        u = np.linspace(0, 1, 15)
        flag = np.column_stack(
            (x + 0.08 * np.sin(u * 8), side + 0.92 * u + 0.015, top - 0.13 * u)
        )
        fabric = np.concatenate([flag, flag - [0, 0, 0.52]])
        quads = np.arange(len(u) - 1)[:, None] + [0, 1, len(u) + 1, len(u)]
        _mesh(stage, base + f"/Flag{j}", fabric, quads, paint)
        angles = np.linspace(0, 2 * np.pi, 90)
        pair = np.array([2.6, 2.78])[:, None]
        ring_x = x + pair * np.cos(angles)
        ring_y = side + pair * np.sin(angles)
        pts = np.stack([ring_x, ring_y, _height(ring_x, ring_y) + 0.024], axis=2)
        quads = np.arange(len(angles) - 1)[:, None] + [
            0,
            1,
            len(angles) + 1,
            len(angles),
        ]
        _mesh(stage, base + f"/Ring{j}", pts.reshape(-1, 3), quads, paint)
    # A sagging boundary cable with slender steel posts on either side.
    for j, sign in enumerate((-1, 1)):
        edge = 32 * sign
        for i in range(8):
            x = 10 + 13 * i
            pole(f"Post{j}_{i}", (x, edge, -1), (x, edge, 9), 0.073, steel)
            if i:
                u = np.linspace(0, 1, 8)
                cable = np.column_stack(
                    [x - 13 + 13 * u, np.full_like(u, edge), 9 - 1.9 * u * (1 - u)]
                )
                for k, (a, b) in enumerate(zip(cable, cable[1:])):
                    pole(f"Cable{j}_{i}_{k}", a, b, 0.013, steel)


def _carpet(stage, path, extent, z, paint, width):
    x0, x1, y0, y1 = extent
    xyz = np.array([[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]])
    _mesh(stage, path, xyz, np.array([[0, 1, 2, 3]]), paint, xyz[:, :2] / width)


def _bay(stage, maps, ball, box, pole, white, steel):
    from pxr import Gf, UsdGeom, UsdShade

    base = _BASE + "/Bay"
    black = _material(stage, base + "/Rubber", (0.013, 0.02, 0.019), 0.89)
    felt = _material(stage, base + "/Felt", (0.024, 0.078, 0.044), 0.97)
    edge = _material(stage, base + "/Trim", (0.025, 0.051, 0.058), 0.42, 0.27)
    rubber = _material(stage, base + "/Deck", (0.102, 0.114, 0.101), 0.94)
    gray = _material(stage, base + "/Nonslip", (0.16, 0.17, 0.15), 0.81)
    cloth = _material(stage, base + "/Canvas", (0.019, 0.094, 0.072), 0.86)
    carpet = _ground_material(
        stage, base + "/Weave", maps / "carpet", (0.38, 0.74, 1.17)
    )
    insert = _ground_material(
        stage, base + "/Strip", maps / "carpet", (0.55, 0.94, 1.29)
    )
    cx, cy = ball[:2]
    middle = cy + 0.385
    # The deck is level with the lower face of the 40 mm mat. Small dark
    # joints between individual tiles break up the apron.
    box("Apron", (-1.45, middle, -0.129), (5.2, 20, 0.141), rubber)
    for j in range(-8, 9):
        box(
            f"Tile{j + 8}",
            (-1.45, middle + 1.15 * j, -0.049),
            (5.18, 1.146, 0.018),
            gray if j % 3 else rubber,
        )
    box("Lip", (1.15, middle, -0.104), (0.022, 20, 0.119), edge)
    for j in range(-2, 3):
        y = middle + j * 3.55
        part = f"Station{j + 2}"
        box(part + "Pad", (cx, y, -0.026), (1.57, 1.57, 0.028), black)
        box(part + "Inset", (cx, y, -0.0065), (1.544, 1.544, 0.011), felt)
        for i, (lo, hi) in enumerate(
            [(-0.771, -0.565), (-0.561, -0.209), (-0.205, 0.771)]
        ):
            _carpet(
                stage,
                base + f"/{part}Cover{i}",
                (cx - 0.771, cx + 0.771, y + lo, y + hi),
                0,
                insert if i == 1 else carpet,
                0.695 if i == 1 else 0.91,
            )
        # A fabric wind shield between bays. Keep the front open.
        rail = y - 1.775
        box(part + "Partition", (-0.35, rail, 0.258), (1.93, 0.033, 0.54), cloth)
        for k, x in enumerate((-1.325, 0.625)):
            pole(part + f"Leg{k}", (x, rail, -0.04), (x, rail, 0.565), 0.025, edge)
            box(part + f"Shoe{k}", (x, rail, -0.029), (0.12, 0.215, 0.022), steel)
        pole(part + "Top", (-1.325, rail, 0.547), (0.625, rail, 0.547), 0.022, edge)
        pole(part + "Foot", (-1.325, rail, -0.013), (0.625, rail, -0.013), 0.017, edge)
        box(part + "Binding", (-0.35, rail, 0.506), (1.935, 0.034, 0.016), white)
    # A shallow tray just beyond the hitting strip. Every practice ball
    # uses the same diameter as the moving one, with an unobstructed lane.
    tx, ty = cx - 0.17, cy - 0.57
    box("Tray", (tx, ty, -0.032), (0.52, 0.235, 0.016), black)
    for i, sign in enumerate((-1, 1)):
        box(f"Side{i}", (tx + 0.253 * sign, ty, -0.005), (0.014, 0.235, 0.043), edge)
        box(f"Rim{i}", (tx, ty + 0.11 * sign, -0.005), (0.5, 0.014, 0.043), edge)
    rng = np.random.default_rng(315)
    shell = _material(stage, base + "/Practice", (0.78, 0.78, 0.70), 0.29)
    for j in range(4):
        for i in range(10):
            if rng.random() < 0.29:
                continue
            sphere = UsdGeom.Sphere.Define(stage, base + f"/Ball{j}_{i}")
            sphere.CreateRadiusAttr(BALL_RADIUS)
            x = tx + (i - 4.5) * 0.047 + rng.uniform(-0.0017, 0.0017)
            y = ty + (j - 1.5) * 0.048 + rng.uniform(-0.002, 0.002)
            sphere.AddTranslateOp().Set(Gf.Vec3d(x, y, BALL_RADIUS - 0.024))
            UsdShade.MaterialBindingAPI.Apply(sphere.GetPrim()).Bind(shell)

    # Sparse nylon loops at the perimeter provide glancing highlights.
    # A flat central zone keeps the contact surface exactly at world z=0.
    roots = rng.uniform([-0.77, -0.771, 0], [0.77, 0.771, 0], (34000, 3))
    roots += np.array([cx, middle, 0])
    roots = roots[(np.abs(roots[:, 1] - cy) > 0.034) & (roots[:, 1] < cy + 0.29)]
    tips = roots + rng.uniform(
        [-0.0014, -0.0009, 0.00025], [0.0012, 0.001, 0.00125], roots.shape
    )
    mesh = np.stack([roots, roots + [0.00095, 0.0002, 0], tips], axis=1)
    fibre = _material(stage, base + "/Nylon", (0.065, 0.154, 0.038), 0.64)
    _mesh(
        stage,
        base + "/Pile",
        mesh.reshape(-1, 3),
        np.arange(mesh.size // 3).reshape(-1, 3),
        fibre,
    )


def install(stage, root, ball, eye):
    """Place the range around a Y-up rig and return a reusable lighting control."""
    from pxr import Gf, UsdGeom, UsdShade

    points = np.array([ball, eye], dtype=float)
    if points.shape != (2, 3) or not np.isfinite(points).all():
        raise ValueError("Expected Y-up ball and eye positions in metres")
    home, camera = points @ TO_STAGE
    if abs(home[2] - BALL_RADIUS) > 1e-5 or camera[2] < 0.1:
        raise ValueError("This setup requires a grounded ball and a raised camera")
    if stage.GetPrimAtPath(_BASE):
        raise ValueError("The range is already installed")
    maps = Path(root).resolve() / "venue"
    for path in [
        maps / _DOME,
        *(
            maps / kind / file
            for kind in ("carpet", "fairway")
            for file in (_COLOR, _NORMAL)
        ),
    ]:
        if not path.is_file():
            raise FileNotFoundError(path)
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    UsdGeom.Xform.Define(stage, _BASE)
    UsdGeom.Xform.Define(stage, _BASE + "/Structure")
    steel = _material(stage, _BASE + "/Steel", (0.21, 0.25, 0.26), 0.31, 0.81)
    white = _material(stage, _BASE + "/White", (0.76, 0.75, 0.66), 0.65)

    def pole(name, start, end, radius, paint):
        tube = UsdGeom.Cylinder.Define(stage, _BASE + "/Structure/" + name)
        a, b = Gf.Vec3d(*start), Gf.Vec3d(*end)
        tube.CreateRadiusAttr(radius)
        tube.CreateHeightAttr((b - a).GetLength())
        tube.AddTranslateOp().Set((a + b) * 0.5)
        tube.AddOrientOp().Set(Gf.Quatf(Gf.Rotation(Gf.Vec3d.ZAxis(), b - a).GetQuat()))
        UsdShade.MaterialBindingAPI.Apply(tube.GetPrim()).Bind(paint)

    def box(name, at, extent, paint):
        block = UsdGeom.Cube.Define(stage, _BASE + "/Structure/" + name)
        block.CreateSizeAttr(1)
        block.AddTranslateOp().Set(Gf.Vec3d(*at))
        block.AddScaleOp().Set(Gf.Vec3f(*extent))
        UsdShade.MaterialBindingAPI.Apply(block.GetPrim()).Bind(paint)

    _outfield(stage, maps, pole, white, steel)
    _bay(stage, maps, home, box, pole, white, steel)
    return _daylight(stage, maps / _DOME)
