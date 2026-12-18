"""A procedural practice room. The only image inputs are public surface maps."""

import numpy as np


def build_room(stage, mesh, box, cylinder, material):
    """Z-up metres in USD. Keep the launch corridor and stance clear."""
    from pxr import Gf, Sdf, UsdGeom, UsdLux

    if __package__:
        from .omni_venue import MAT, NORMAL, _texture, _uv
    else:
        from omni_venue import MAT, NORMAL, _texture, _uv

    ivory = material("Plaster", (0.76, 0.72, 0.615), 0.88)
    ceramic = material("Enamel", (0.82, 0.8, 0.74), 0.33)
    linen = material("Linen", (0.58, 0.55, 0.48), 0.72)
    iron = material("PaintedSteel", (0.016, 0.018, 0.021), 0.35, 0.38)
    graphite = material("Vinyl", (0.019, 0.021, 0.028), 0.59)
    walnut = material("Timber", (0.22, 0.108, 0.056), 0.49)
    maple = material("Maple", (0.62, 0.442, 0.269), 0.36)
    alloy = material("Aluminium", (0.51, 0.51, 0.53), 0.27, 0.65)
    brass = material("Brass", (0.49, 0.33, 0.14), 0.32, 0.68)
    blue = material("Denim", (0.016, 0.044, 0.073), 0.9)
    pink = material("Cotton", (0.73, 0.318, 0.385), 0.93)
    orange = material("FlaskOrange", (0.82, 0.096, 0.009), 0.32, 0.16)

    def rod(name, a, b, r, paint):
        # Cylinders oriented along the line between their endpoints.
        delta = np.subtract(b, a)
        length = float(np.linalg.norm(delta))
        cylinder(name, -length / 2, length / 2, r, paint)
        xf = UsdGeom.Xformable(stage.GetPrimAtPath("/World/" + name))
        xf.GetPrim().GetAttribute("xformOp:translate").Set(
            Gf.Vec3d(*((np.array(a) + b) / 2))
        )
        rot = Gf.Rotation(Gf.Vec3d(0, 0, 1), Gf.Vec3d(*(delta / length)))
        xf.AddOrientOp().Set(Gf.Quatf(rot.GetQuat()))

    def mapped(name, points, coords, paint, asset, scale, bias, normal=False):
        top = mesh(name, points, [[0, 1, 2, 3]], paint)
        _uv(top, coords)
        path = str(paint.GetPath())
        _texture(stage, path, asset)
        sampler = stage.GetPrimAtPath(path + "/Color")

        for attr, v in (("scale", (*scale, 1)), ("bias", (*bias, 0))):
            sampler.CreateAttribute("inputs:" + attr, Sdf.ValueTypeNames.Float4).Set(
                Gf.Vec4f(*v)
            )
        if normal:
            _texture(stage, path, NORMAL, normal=True)
        return top

    # One continuous floor with the grain running across the hitting line.
    floor = np.array(
        [
            [-3.1, -3.54, -0.006],
            [4.4, -3.54, -0.006],
            [4.4, 2.38, -0.006],
            [-3.1, 2.38, -0.006],
        ]
    )
    mapped(
        "Floor",
        floor,
        floor[:, [1, 0]] / [1.95, 1.80],
        material("Oak", (0.29, 0.21, 0.16), 0.46),
        "wood.jpg",
        (0.91, 1.26, 1.54),
        (0.075, 0.126, 0.126),
    )
    # Footprint estimated on the calibrated ground plane. Dimple Y is mirrored.
    corners = np.array(
        [[0.433, 0.296, 0], [-0.383, 0.249, 0], [-0.370, -0.258, 0], [0.432, -0.212, 0]]
    )
    mapped(
        "Mat",
        corners,
        np.array([[1, 1], [0, 1], [0, 0], [1, 0]]) * [0.85, 0.54],
        material("PracticeTurf", (0.024, 0.08, 0.044), 0.93),
        MAT,
        (0.128, 0.245, 0.68),
        (0.001, 0.005, 0.012),
        True,
    )
    mesh(
        "MatSkirt",
        np.vstack([corners, corners - [0, 0, 0.006]]),
        [[k, k + 4, 4 + (k + 1) % 4, (k + 1) % 4] for k in range(4)],
        graphite,
    )
    rng = np.random.default_rng(764)
    uv = rng.uniform(0.004, 0.996, (2, 5400, 1))
    u, v = uv
    roots = (1 - u) * ((1 - v) * corners[0] + v * corners[3]) + u * (
        (1 - v) * corners[1] + v * corners[2]
    )
    tips = roots + rng.uniform(
        [-0.002, -0.002, 0.0005], [0.002, 0.002, 0.0023], roots.shape
    )
    tufts = np.stack((roots, roots + [0.0013, 0, 0], tips), axis=1)
    mesh(
        "Pile",
        tufts.reshape(-1, 3),
        np.arange(tufts.size // 3).reshape(-1, 3),
        material("Filament", (0.013, 0.065, 0.044), 0.94),
    ).CreateDoubleSidedAttr(True)
    box("WovenTab", (0.09, -0.195, 0.0012), (0.080, 0.051, 0.001), ceramic)
    box("WovenStripe", (0.09, -0.195, 0.0018), (0.018, 0.051, 0.0004), blue)

    # Painted walls, baseboards, a louvered closet and a framed rear door.
    box("Ceiling", (0.65, -0.57, 3.03), (7.6, 6, 0.08), ceramic)
    for side, x, y, w, d in (
        ("Left", 0.65, 2.36, 7.6, 0.06),
        ("Right", 0.65, -3.5, 7.6, 0.06),
        ("Back", 4.34, -0.57, 0.06, 5.8),
        ("Near", -3.06, -0.57, 0.06, 5.8),
    ):
        box(side + "Wall", (x, y, 1.49), (w, d, 3), ivory)
        box(side + "Base", (x, y, 0.041), (w + 0.036, d + 0.036, 0.094), ceramic)
    for i, x in enumerate((0.81, 1.54)):
        box(f"Closet{i}", (x, 2.30, 1.04), (0.724, 0.05, 2.08), ceramic)
        for j in range(43):
            z = 0.15 + 0.041 * j + 0.064 * (j >= 21)
            box(f"Louver{i}_{j}", (x, 2.265, z), (0.578, 0.025, 0.036), linen)
            slat = UsdGeom.Xformable(stage.GetPrimAtPath(f"/World/Louver{i}_{j}"))
            tr, sz = slat.GetOrderedXformOps()
            angle = slat.AddRotateXOp()
            angle.Set(18.0)
            slat.SetXformOpOrder([tr, angle, sz])
        rod(
            f"Pull{i}", (x + 0.26, 2.279, 0.935), (x + 0.26, 2.214, 0.935), 0.023, brass
        )
    box("Door", (4.275, 1.31, 1.04), (0.05, 0.906, 2.08), linen)
    for i, y in enumerate((0.832, 1.79)):
        box(f"Jamb{i}", (4.251, y, 1.073), (0.063, 0.061, 2.152), ceramic)
    box("Header", (4.251, 1.31, 2.12), (0.063, 0.99, 0.075), ceramic)
    for i, z in enumerate((0.49, 1.485)):
        box(f"PanelField{i}", (4.244, 1.31, z), (0.015, 0.732, 0.812), ivory)
        box(f"PanelFace{i}", (4.237, 1.31, z), (0.017, 0.687, 0.766), ceramic)
    rod("LeverBase", (4.24, 0.975, 0.955), (4.17, 0.975, 0.955), 0.024, brass)
    rod("Lever", (4.17, 0.975, 0.955), (4.17, 1.09, 0.955), 0.014, brass)
    box("WindowFrame", (2.58, 2.272, 1.35), (1.025, 0.064, 1.5), iron)
    for i in range(28):
        box(f"Blind{i}", (2.58, 2.23, 0.65 + 0.052 * i), (0.95, 0.03, 0.049), linen)
    box("WindowSill", (2.58, 2.21, 0.585), (1.095, 0.21, 0.048), maple)
    for i, y in enumerate((0.42, -1.75)):
        box(f"WallPlate{i}", (4.295, y, 0.285), (0.036, 0.084, 0.13), ceramic)
        for j in range(2):
            for k in range(2):
                box(
                    f"Outlet{i}_{j}_{k}",
                    (4.275, y - 0.008 + 0.016 * k, 0.26 + 0.05 * j),
                    (0.004, 0.004, 0.012),
                    iron,
                )

    # Desk, laptop with open lid, thermal bottle and a small can.
    box("Desk", (0.74, 1.85, 0.659), (1.96, 0.606, 0.039), maple)
    box("Apron", (0.74, 1.85, 0.612), (1.936, 0.595, 0.057), iron)
    for i, x in enumerate((0.02, 1.48)):
        box(f"DeskPost{i}", (x, 1.77, 0.299), (0.055, 0.075, 0.61), iron)
        box(f"DeskFoot{i}", (x, 1.82, 0.011), (0.058, 0.58, 0.034), iron)
    box("Notebook", (0.535, 1.842, 0.688), (0.284, 0.359, 0.016), alloy)
    box("Keys", (0.477, 1.842, 0.697), (0.13, 0.317, 0.004), iron)
    box("Lid", (0.675, 1.842, 0.809), (0.014, 0.354, 0.233), alloy)
    lid = UsdGeom.Xformable(stage.GetPrimAtPath("/World/Lid"))
    # Translate then tilt before applying the non-uniform scale.
    tr, sz = lid.GetOrderedXformOps()
    tilt = lid.AddRotateYOp()
    tilt.Set(-9.0)
    lid.SetXformOpOrder([tr, tilt, sz])
    rod("Hinge", (0.662, 1.683, 0.699), (0.662, 2.001, 0.699), 0.011, iron)
    for name, h0, h1, r, mat in (
        ("Bottle", 0.68, 0.911, 0.044, orange),
        ("Collar", 0.91, 0.928, 0.035, orange),
        ("Cap", 0.927, 0.96, 0.029, alloy),
        ("BottleBase", 0.679, 0.693, 0.0442, alloy),
    ):
        cylinder(name, h0, h1, r, mat, (1.158, 1.664))
    cylinder("Can", 0.679, 0.846, 0.035, pink, (0.972, 1.659))
    cylinder("Rim", 0.845, 0.851, 0.036, alloy, (0.972, 1.659))
    cylinder("Coaster", 0.679, 0.685, 0.081, iron, (0.93, 1.64))

    # Powder coated steel folding chairs with skid bases.
    for i, (x, y) in enumerate(((-0.29, 1.283), (1.11, 1.345))):
        box(f"Seat{i}", (x, y, 0.402), (0.40, 0.37, 0.046), graphite)
        box(f"Rest{i}", (x, y + 0.162, 0.684), (0.41, 0.041, 0.20), graphite)
        for side, sd in enumerate((-1, 1)):
            k = x + 0.167 * sd
            path = [
                (k, y + 0.168, 0.74),
                (k, y + 0.162, 0.425),
                (k, y - 0.16, 0.008),
                (k, y + 0.16, 0.008),
                (k, y - 0.135, 0.39),
            ]
            for idx, (a, b) in enumerate(zip(path, path[1:])):
                rod(f"Frame{i}_{side}_{idx}", a, b, 0.0115, iron)
    # Rear games table, overhanging rails, loose folds and storage carton.
    box("GamesTable", (2.98, -0.145, 0.605), (1.45, 2.24, 0.177), graphite)
    box("Cloth", (2.98, -0.145, 0.701), (1.51, 2.33, 0.045), blue)
    for k, x in enumerate((2.245, 3.71)):
        box(f"Cushion{k}", (x, -0.145, 0.713), (0.127, 2.4, 0.082), iron)
        for j, y in enumerate((-0.96, 0.689)):
            box(
                f"Pedestal{k}_{j}",
                (x + 0.095 * (1 - 2 * k), y, 0.253),
                (0.18, 0.205, 0.52),
                graphite,
            )
    for j, y in enumerate((-1.295, 1.005)):
        box(f"EndRail{j}", (2.98, y, 0.711), (1.38, 0.122, 0.08), iron)
    box("Storage", (2.57, -0.16, 0.136), (0.56, 0.668, 0.28), linen)
    box("CartonTape", (2.286, -0.16, 0.136), (0.012, 0.048, 0.28), walnut)
    # A draped towel curls around the near cushion.
    a, b = np.meshgrid(np.linspace(0, 1, 30), np.linspace(0, 1, 22), indexing="ij")
    x = 2.57 - 0.41 * np.minimum(1, a * 1.65)
    y = 0.21 + 0.385 * b + 0.018 * np.sin(5 * a)
    z = (
        0.767
        + 0.028 * np.sin(7 * np.pi * b + a) * (0.6 + 0.4 * a)
        - 0.72 * np.maximum(a - 0.59, 0)
    )
    x += 0.012 * np.sin(7 * np.pi * b) * a**2
    idx = np.arange(a.size).reshape(a.shape)[:-1, :-1].ravel()
    mesh(
        "Towel",
        np.stack([x, y, z], axis=-1).reshape(-1, 3),
        idx[:, None] + [0, 1, 23, 22],
        pink,
    ).CreateDoubleSidedAttr(True)
    for j in range(3):
        rod(
            f"Roll{j}",
            (2.31, 0.7 - 0.235 * j, 0.806),
            (2.63, 0.745 - 0.23 * j, 0.806),
            0.069,
            (walnut, blue, linen)[j],
        )

    sky = UsdLux.DomeLight.Define(stage, "/World/Sky")
    sky.CreateIntensityAttr(105.0)
    sky.CreateColorAttr((1, 0.87, 0.73))
    for i, (x, y, power) in enumerate(((-0.44, -0.87, 5100.0), (2.06, 0.48, 3900.0))):
        lamp = UsdLux.RectLight.Define(stage, f"/World/Panel{i}")
        lamp.CreateWidthAttr(0.88)
        lamp.CreateHeightAttr(1.35)
        lamp.CreateIntensityAttr(power)
        lamp.CreateColorAttr((1, 0.86, 0.695))
        lamp.AddTranslateOp().Set(Gf.Vec3d(x, y, 2.945))
