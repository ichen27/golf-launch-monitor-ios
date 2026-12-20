"""Four metre-scale outdoor practice stations with approximate site lighting.

The station coordinates are relative to the point on the mat under the ball.
The greens, shadows and wear are synthetic. No recording pixels are used.
"""

from pathlib import Path

import numpy as np

if __package__:
    from . import range_venue as venue
else:
    import range_venue as venue

# Sun azimuth and altitude, relative direct light, dome intensity, lamp kelvin.
LIGHTS = {
    "daylight": [113, 41, 1590, 5980, 5600],
    "overcast": [230, 56, 112, 365, 5850],
    "olive": [281, 52, 68, 333, 6200],
    "dusk": [130, 14, 18, 595, 4100],
}
_WHITE = (0.89, 0.9, 0.88)
_YELLOW = (0.94, 0.82, 0.032)
BALL_COLORS = {
    "daylight": _WHITE,
    "overcast": _YELLOW,
    "olive": _YELLOW,
    "dusk": _WHITE,
}
# Bounds and insert seams in metres on the ground plane, X downrange, Y left.
# The origin is the centre of the strike lane, not the centre of the pad.
PADS = {
    "daylight": (-0.62, 0.73, -0.49, 1.19, (-0.162,)),
    "overcast": (-0.60, 0.82, -0.37, 1.23, ()),
    "olive": (-0.52, 0.69, -0.48, 1.53, (-0.17, 0.18)),
    "dusk": (-0.58, 0.39, -0.40, 1.19, (-0.075,)),
}
# Position and exposed height of the unused rubber tee.
TEES = {
    "daylight": (-0.024, -0.399, 0.044),
    "overcast": (0.126, -0.205, 0.047),
    "olive": (0.193, -0.078, 0.041),
    "dusk": (0.077, -0.165, 0.046),
}
_BASE = "/World/Range"
_MAT = {
    "daylight": (0.154, 0.262, 0.148),
    "overcast": (0.247, 0.252, 0.094),
    "olive": (0.166, 0.172, 0.080),
    "dusk": (0.058, 0.189, 0.084),
}
_FIELD = {
    "daylight": (2.65, 2.38, 2.95),
    "overcast": (4.63, 2.80, 3.04),
    "olive": (2.18, 1.56, 1.34),
    "dusk": (1.93, 1.57, 1.22),
}


def _weave(stage, path, maps, color, contrast):
    """Set the diffuse level separately from the fine weave in the shared maps."""
    from pxr import Gf, UsdShade

    rgb = np.asarray(color)
    coeff = rgb * contrast / (0.13555, 0.23977, 0.02251)
    mat = venue._ground_material(stage, path, maps / "carpet", coeff)
    shader = UsdShade.Shader.Get(stage, path + "/Color")
    shader.CreateInput("bias", shader.GetInput("scale").GetTypeName()).Set(
        Gf.Vec4f(*(rgb * (1 - contrast)), 0.0)
    )
    # The fine fibres on the artificial mat are flatter than the real grass.
    normals = UsdShade.Shader.Get(stage, path + "/NormalGL")
    normals.GetInput("scale").Set(Gf.Vec4f(0.68, 0.68, 0.68, 1))
    normals.GetInput("bias").Set(Gf.Vec4f(-0.34, -0.34, 0.32, 0))
    return mat


def _field(stage, maps, style, front, pole, white):
    base = _BASE + "/Field"

    def height(x, y):
        z = venue._height(x, y)
        if style == "olive":
            z = z + 6.0 * np.exp(-(((x - 86) / 27) ** 2) - ((y - 13) / 32) ** 2)
        if style == "dusk":
            z = z + np.minimum(80, x) * 0.023
        return z

    p, faces = venue._grid(
        np.linspace(front - 0.06, 140, 234), np.linspace(-85, 85, 222), height
    )
    uv = p[:, :2] / 1.43 + 0.045 * np.sin(p[:, 1::-1] * 1.3)
    centers = p[faces].mean(axis=1)
    strip = np.sin(centers[:, 0] * 0.81 + centers[:, 1] * 0.17) > 0
    for i, mask in enumerate([strip, ~strip]):
        material = venue._ground_material(
            stage,
            base + f"/Cut{i}",
            maps / "fairway",
            np.array(_FIELD[style]) * (1.0 if i else 0.93),
        )
        ids, ind = np.unique(faces[mask], return_inverse=True)
        venue._mesh(
            stage, base + f"/Turf{i}", p[ids], ind.reshape(-1, 4), material, uv[ids]
        )
    rng = np.random.default_rng(240)
    # A fringe of taller grass beside the slab and small scattered range balls.
    xy = rng.uniform([front, -3], [front + 1.7, 3], (18000, 2))
    roots = np.column_stack((xy, height(*xy.T) - 0.005))
    tips = roots + rng.uniform(
        [-0.012, -0.012, 0.035], [0.014, 0.014, 0.111], roots.shape
    )
    triples = np.stack([roots, roots + [0.002, 0.004, 0], tips], axis=1)
    grass = venue._material(stage, base + "/Grass", (0.09, 0.164, 0.042))
    venue._mesh(
        stage,
        base + "/Fringe",
        triples.reshape(-1, 3),
        np.arange(triples.size // 3).reshape(-1, 3),
        grass,
    )
    if style == "olive":
        orange = venue._material(stage, base + "/Orange", (0.62, 0.14, 0.023))
        for i, (x, y) in enumerate([(36, -2), (61, -17), (88, 14)]):
            z = float(height(x, y))
            pole(
                f"Marker{i}",
                (x, y, z - 0.1),
                (x, y, z + 1.45),
                0.038,
                orange if i != 2 else white,
            )
    else:
        # Combined low-poly geometry keeps the outfield cheap to render.
        xy = rng.uniform([7, -23], [68, 16], (210, 2))
        xyz = np.column_stack((xy, height(*xy.T) + 0.015))
        pts = np.vstack([np.eye(3), -np.eye(3)]) * venue.BALL_RADIUS
        tri = np.array(
            [
                [0, 1, 2],
                [1, 3, 2],
                [3, 4, 2],
                [4, 0, 2],
                [0, 5, 1],
                [1, 5, 3],
                [3, 5, 4],
                [4, 5, 0],
            ]
        )
        inds = tri[None, :, :] + np.arange(len(xyz))[:, None, None] * 6
        venue._mesh(
            stage,
            base + "/Practice",
            (xyz[:, None, :] + pts).reshape(-1, 3),
            inds.reshape(-1, 3),
            white,
        )


def _divider(stage, box, pole, steel, style):
    """Dark diamond fence on the side of the practice bay."""
    base = _BASE + "/Divider"
    y = 1.58 if style == "daylight" else 1.54
    x0, x1 = -1.04, 0.34
    z0, z1 = -0.003, 0.657
    for i, x in enumerate((x0, x1)):
        pole(f"Upright{i}", (x, y, -0.047), (x, y, z1), 0.012, steel)
        box(f"Foot{i}", (x, y, -0.043), (0.076, 0.294, 0.011), steel)
    for i, z in enumerate((z0, z1)):
        pole(f"Handrail{i}", (x0, y, z), (x1, y, z), 0.013, steel)
    segments = []
    for sign in (-1, 1):
        rate = 0.53 * sign
        for intercept in np.arange(-0.64, 1.34, 0.027):
            low, high = sorted([(z0 - intercept) / rate, (z1 - intercept) / rate])
            a, b = max(low, x0), min(high, x1)
            if b <= a:
                continue
            start = [a, y + 0.0008 * sign, intercept + rate * a]
            end = [b, y + 0.0008 * sign, intercept + rate * b]
            line = np.array([start, end])
            segments.append(np.vstack((line, line[::-1] + [0, 0, 0.005])))
    venue._mesh(
        stage,
        base + "/Screen",
        np.vstack(segments),
        np.arange(4 * len(segments)).reshape(-1, 4),
        steel,
    )


def _basket(stage, xyz, pole, paint, style, shell):
    """Tapered coated-metal wire basket beside the hitting area."""
    from pxr import Gf, UsdGeom, UsdShade

    pos = np.asarray(xyz)
    for i, a in enumerate(np.arange(16) * np.pi / 8):
        r = np.array([np.cos(a), np.sin(a), 0])
        pole(
            f"Wire{i}", pos + r * 0.078, pos + r * 0.125 + [0, 0, 0.217], 0.0035, paint
        )
    for i, h in enumerate((0, 0.04, 0.087, 0.137, 0.183, 0.217)):
        r = 0.078 + 0.047 * h / 0.217
        a = np.linspace(0, 2 * np.pi, 33)
        loop = pos + np.column_stack([r * np.cos(a), r * np.sin(a), np.full_like(a, h)])
        for j, (start, end) in enumerate(zip(loop, loop[1:])):
            pole(f"Rim{i}_{j}", start, end, 0.003 if i < 5 else 0.006, paint)
    if style == "olive":
        pole("HandleA", pos + [0.108, 0, 0.216], pos + [0.108, 0, 0.335], 0.003, paint)
        pole(
            "HandleB", pos + [-0.108, 0, 0.216], pos + [-0.108, 0, 0.335], 0.003, paint
        )
        pole("Handle", pos + [0.108, 0, 0.335], pos + [-0.108, 0, 0.335], 0.008, paint)
    # Space neighbouring rows farther apart than the practice ball diameter.
    count = 0
    for i, n in enumerate([6, 7, 8, 9] if style != "dusk" else [3]):
        for a in np.arange(n) * 2 * np.pi / n + i * 0.275:
            r = 0.048 + 0.01 * i
            center = pos + [r * np.cos(a), r * np.sin(a), venue.BALL_RADIUS + 0.043 * i]
            ball = UsdGeom.Sphere.Define(stage, _BASE + f"/Basket/Ball{count}")
            ball.CreateRadiusAttr(venue.BALL_RADIUS)
            ball.AddTranslateOp().Set(Gf.Vec3d(*center))
            UsdShade.MaterialBindingAPI.Apply(ball.GetPrim()).Bind(shell)
            count += 1


def _mat(stage, style, maps, box, pole, white):
    base = _BASE + "/Station"
    lo, hi, left, right, seams = PADS[style]
    xs, ys = (lo + hi) / 2, (left + right) / 2
    rubber = venue._material(stage, base + "/Rubber", (0.011, 0.016, 0.018), 0.94)
    black = venue._material(stage, base + "/Felt", (0.014, 0.031, 0.02), 0.93)
    box(
        "Backing",
        (xs, ys, -0.032),
        (hi - lo + 0.006, right - left + 0.006, 0.030),
        rubber,
    )
    box(
        "Cushion",
        (xs, ys, -0.009),
        (hi - lo - 0.004, right - left - 0.004, 0.016),
        black,
    )
    color = np.array(_MAT[style])
    weave = _weave(stage, base + "/Weave", maps, color, 0.48)
    insert = _weave(
        stage, base + "/Insert", maps, color * np.array([0.87, 1.06, 0.78]), 0.59
    )
    bounds = (left, *seams, right)
    for i, (a, b) in enumerate(zip(bounds, bounds[1:])):
        strip = (style == "olive" and i == 1) or (
            style in ("daylight", "dusk") and i == 0
        )
        # The top face stays at z=0. A narrow valley separates the replaceable strips.
        venue._carpet(
            stage,
            base + f"/Panel{i}",
            (lo, hi, a + 0.0028, b - 0.0028),
            0,
            insert if strip else weave,
            0.78 if strip else 0.63,
        )
    x, y, h = TEES[style]
    pole("Tee", (x, y, 0), (x, y, h), 0.009, white)
    pole("Hollow", (x, y, h), (x, y, h + 0.0002), 0.006, rubber)
    # Fine tufts parallel to the strip, with intermittent scuffing.
    rng = np.random.default_rng(723)
    xy = rng.uniform(
        [lo + 0.004, left + 0.006], [hi - 0.004, right - 0.006], (43000, 2)
    )
    for seam in seams:
        xy = xy[abs(xy[:, 1] - seam) > 0.004]
    xy = xy[np.linalg.norm(xy, axis=1) > 0.029]
    root = np.column_stack([xy, np.zeros(len(xy))])
    tip = root + rng.uniform(
        [-0.001, -0.0006, 0.0001], [0.0015, 0.0008, 0.0016], root.shape
    )
    tufts = np.stack((root, root + [0.0014, 0.0003, 0], tip), axis=1)
    nylon = venue._material(stage, base + "/Fibre", color * 1.16, 0.91)
    venue._mesh(
        stage,
        base + "/Tufts",
        tufts.reshape(-1, 3),
        np.arange(tufts.size // 3).reshape(-1, 3),
        nylon,
    )
    if style in ("olive", "overcast"):
        # Patchy abrasion in the strike area.
        pts = rng.normal([0.042, -0.018], [0.13, 0.055], (1800, 2))
        pts = pts[np.linalg.norm(pts, axis=1) > 0.031]
        roots = np.column_stack((pts, np.full(len(pts), 0.00012)))
        scratches = np.stack(
            (roots, roots + [0.009, 0.0005, 0], roots + [0.004, 0.0014, 0]), axis=1
        )
        worn = venue._material(stage, base + "/Faded", color * [1.45, 1.28, 1.39], 0.86)
        venue._mesh(
            stage,
            base + "/Wear",
            scratches.reshape(-1, 3),
            np.arange(scratches.size // 3).reshape(-1, 3),
            worn,
        )
    return rubber


def _apron(stage, style, maps, box, front):
    base = _BASE + "/Apron"
    bottom = -1.10 if style == "overcast" else -3.3
    depth = (front - bottom) / 2
    concrete = _weave(stage, base + "/Concrete", maps, [0.215, 0.211, 0.196], 0.42)
    dark = venue._material(stage, base + "/Edge", (0.1, 0.104, 0.102), 0.93)
    box("Slab", (bottom + depth, 0, -0.134), (depth * 2, 17, 0.172), dark)
    for i in range(-4, 5):
        venue._carpet(
            stage,
            base + f"/Seam{i + 4}",
            (bottom, front, 1.84 * i - 0.52, 1.84 * i + 1.314),
            -0.047,
            concrete,
            0.447,
        )
    if style == "overcast":
        # The elevated overcast view looks over the back lip of the slab.
        soil = venue._ground_material(
            stage, base + "/Bank", maps / "fairway", np.array([2.0, 1.32, 1.05])
        )
        venue._carpet(
            stage, base + "/Verge", (-4.2, bottom + 0.01, -4, 4), -0.113, soil, 0.77
        )
        rng = np.random.default_rng(1671)
        xy = rng.uniform([-1.86, -1.1], [bottom, 2.1], (20000, 2))
        roots = np.column_stack((xy, np.full(len(xy), -0.115)))
        tips = roots + rng.uniform(
            [-0.009, -0.012, 0.014], [0.014, 0.008, 0.052], roots.shape
        )
        blades = np.stack([roots, roots + [0.002, 0.002, 0], tips], axis=1)
        grass = venue._material(stage, base + "/VergeGreen", (0.172, 0.199, 0.058))
        venue._mesh(
            stage,
            base + "/VergeBlades",
            blades.reshape(-1, 3),
            np.arange(blades.size // 3).reshape(-1, 3),
            grass,
        )
        stain = venue._material(stage, base + "/Damp", (0.086, 0.081, 0.067), 0.69)
        a = np.linspace(0, 2 * np.pi, 60, endpoint=False)
        radius = 1 + 0.018 * np.sin(11 * a) + 0.028 * np.cos(5 * a)

        def shape(t):
            return radius * np.sign(t) * np.abs(t) ** 0.32

        xyz = np.column_stack(
            (
                0.08 + 0.785 * shape(np.cos(a)),
                0.43 + 0.825 * shape(np.sin(a)),
                np.full(len(a), -0.0467),
            )
        )
        pts = np.vstack((xyz, [0.08, 0.43, -0.0467]))
        faces = np.column_stack(
            (np.arange(len(a)), np.roll(np.arange(len(a)), -1), np.full(len(a), len(a)))
        )
        venue._mesh(stage, base + "/DampPatch", pts, faces, stain)


def _accessories(stage, style, box, pole, white, rubber):
    metal = venue._material(
        stage, _BASE + "/MeshFence", (0.027, 0.034, 0.033), 0.61, 0.22
    )
    green = venue._material(stage, _BASE + "/Coating", (0.031, 0.212, 0.098), 0.38)
    yellow = venue._material(stage, _BASE + "/PracticeYellow", _YELLOW, 0.61)
    if style in ("daylight", "dusk"):
        _divider(stage, box, pole, metal, style)
    if style in ("overcast", "dusk"):
        x, y = (0.20, -0.57) if style == "overcast" else (-0.31, -0.556)
        paint = metal if style == "overcast" else white
        box("Tray", (x, y, -0.034), (0.66, 0.315, 0.026), paint)
        for i, d in enumerate([-1, 1]):
            box(f"Lip{i}", (x + d * 0.32, y, -0.003), (0.022, 0.314, 0.066), paint)
            box(f"Rim{i}", (x, y + d * 0.151, -0.003), (0.65, 0.013, 0.048), paint)
        if style == "dusk":
            _basket(stage, (x + 0.003, y, -0.021), pole, green, style, white)
    if style == "olive":
        _basket(stage, (-0.225, -0.348, 0), pole, green, style, yellow)
    if style == "daylight":
        # Clumps of broadleaf canopy beyond the left edge of the view cast
        # the shade band across the bay and the near fairway.
        az, alt = np.deg2rad(LIGHTS[style][:2])
        off = 7.0 / np.tan(alt) * np.array([np.cos(az), np.sin(az)])
        rng = np.random.default_rng(81)
        centers = rng.normal([2.4, 0], [3.9, 2.4], (1250, 2)) + off
        center = np.column_stack((centers, rng.uniform(6.8, 7.2, len(centers))))
        size = rng.uniform(0.09, 0.68, (len(center), 1))
        pts = np.stack(
            [
                center + size * d
                for d in np.array(
                    [[-1, -0.3, 0], [1, -0.45, 0.19], [0.5, 0.37, 0], [-1, 0.52, -0.2]]
                )
            ],
            axis=1,
        )
        # Keep whole clumps beyond the upper or left edge of the daylight
        # camera. These conservative half-spaces are in the local pad frame.
        above = (pts[:, :, 0] + 0.49 * pts[:, :, 1] < 2.6).all(axis=1)
        left = (pts[:, :, 0] - pts[:, :, 1] < -2.8).all(axis=1)
        pts = pts[above | left]
        venue._mesh(
            stage,
            _BASE + "/Canopy",
            pts.reshape(-1, 3),
            np.arange(pts.size // 3).reshape(-1, 4),
            rubber,
        )


def install(stage, folder, ball, eye, style):
    """Place a practice station around the Y-up swing and return its light control."""
    from pxr import Gf, UsdGeom, UsdLux, UsdShade

    points = np.asarray([ball, eye], float)
    if style not in PADS or points.shape != (2, 3) or not np.isfinite(points).all():
        raise ValueError("Expected a known range style and finite Y-up coordinates")
    home, camera = points @ venue.TO_STAGE
    if abs(home[2] - venue.BALL_RADIUS) > 1e-5 or camera[2] < 0.1:
        raise ValueError("Expected a grounded ball and a raised camera")
    if stage.GetPrimAtPath(_BASE):
        raise ValueError("A range already occupies the stage")
    maps = Path(folder).resolve() / "venue"
    sky = (
        maps
        / {
            "daylight": "park.hdr",
            "overcast": "lythwood_field_2k.hdr",
            "olive": "lythwood_field_2k.hdr",
            "dusk": "sunset_fairway_2k.hdr",
        }[style]
    )
    for f in [
        sky,
        *(
            maps / d / mapfile
            for d in ("fairway", "carpet")
            for mapfile in (venue._COLOR, venue._NORMAL)
        ),
    ]:
        if not f.is_file():
            raise FileNotFoundError(f)
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    root = UsdGeom.Xform.Define(stage, _BASE)
    root.AddTranslateOp().Set(Gf.Vec3d(home[0], home[1], 0.0))
    UsdGeom.Xform.Define(stage, _BASE + "/Structure")

    def pole(name, a, b, radius, paint):
        rod = UsdGeom.Cylinder.Define(stage, _BASE + "/Structure/" + name)
        a, b = Gf.Vec3d(*a), Gf.Vec3d(*b)
        rod.CreateRadiusAttr(radius)
        rod.CreateHeightAttr((b - a).GetLength())
        rod.AddTranslateOp().Set((a + b) * 0.5)
        rod.AddOrientOp().Set(Gf.Quatf(Gf.Rotation(Gf.Vec3d.ZAxis(), b - a).GetQuat()))
        UsdShade.MaterialBindingAPI.Apply(rod.GetPrim()).Bind(paint)

    def box(name, center, size, paint):
        block = UsdGeom.Cube.Define(stage, _BASE + "/Structure/" + name)
        block.CreateSizeAttr(1)
        block.AddTranslateOp().Set(Gf.Vec3d(*center))
        block.AddScaleOp().Set(Gf.Vec3f(*size))
        UsdShade.MaterialBindingAPI.Apply(block.GetPrim()).Bind(paint)

    front = (
        PADS[style][1]
        + {"daylight": 0.55, "overcast": 0.17, "olive": 0.018, "dusk": 0.36}[style]
    )
    white = venue._material(stage, _BASE + "/White", (0.78, 0.756, 0.722), 0.72)
    _field(stage, maps, style, front, pole, white)
    _apron(stage, style, maps, box, front)
    rubber = _mat(stage, style, maps, box, pole, white)
    _accessories(stage, style, box, pole, white, rubber)
    set_daylight = venue._daylight(stage, sky)
    dome = UsdLux.DomeLight.Get(stage, _BASE + "/Sky")
    dome.GetPrim().GetAttribute("xformOp:rotateZ").Set(
        {"daylight": 93, "overcast": 303, "olive": 37, "dusk": 99}[style]
    )

    def light(*params):
        set_daylight(*params)
        # Tints compensate for the different HDR sky colours at these locations.
        dome.CreateColorAttr().Set(
            {
                "daylight": (1.24, 1.03, 0.86),
                "overcast": (1.04, 1.05, 1.00),
                "olive": (0.94, 1.01, 0.97),
                "dusk": (1.20, 1.09, 0.90),
            }[style]
        )

    light(*LIGHTS[style])
    return light
