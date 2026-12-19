"""Opt-in bag for the camera study. Published playing lengths are not shaft lengths."""

import math

import numpy as np

# (family, loft in degrees, lie in degrees, men's playing length in inches).
# See docs/SCENE-FIDELITY.md for sources and assumptions.
_BAG = {
    "Driver": ("G440 MAX", 10.5, 58.5, 46),
    "3W": ("GT3", 15, 56.5, 43),
    "5W": ("GT3", 18, 57.5, 42),
    **{
        f"{i}i": ("P790 2025", loft, 61 + (i - 4) / 2, 38.5 - (i - 4) / 2)
        for i, loft in enumerate((20, 23, 26.5, 30, 34, 39), 4)
    },
    "PW": ("P790 2025", 44, 64, 35.75),
    "GW": ("P790 2025", 49, 64, 35.50),
    "SW": ("SM10 56.12 D", 56, 64, 35.25),
    "LW": ("SM10 60.08 M", 60, 64, 35),
}

# Additional picker options are illustrative, without manufacturer references.
# Reuse the hybrid and fairway woods loft series from vision/curriculum.py.
# Keep this file self-contained for the standalone Isaac render package.
for n, loft in enumerate((15, 16.5, 18, 19.5, 21, 22.5, 24), 3):
    _BAG.setdefault(
        f"{n}W", ("Generic fairway wood", loft, 56.5 + (n - 3) / 2, 43 - (n - 3) / 2)
    )
for n, loft in enumerate((17.5, 20, 22.5, 25.5, 29, 33, 37, 41), 2):
    _BAG[f"{n}H"] = ("Generic hybrid", loft, 58 + (n - 2) / 2, 40.75 - (n - 2) / 2)
_BAG["2i"] = ("Generic long iron", 17, 60, 39.5)
_BAG["3i"] = ("Generic long iron", 19, 60.5, 39)
for loft in range(44, 65, 2):
    group = "PW" if loft <= 48 else "GW" if loft <= 52 else "SW" if loft <= 56 else "LW"
    _BAG[f"{group}{loft}°"] = (
        "Generic loft wedge",
        loft,
        64,
        35.875 - (loft - 44) / 16,
    )


def tee_height(club, scene):
    """Ball-to-ground gap in metres. Preserve default lies for legacy scenes."""
    mm = scene.get("tee_mm", 35 if club == "Driver" else 0)
    if type(mm) is not int or not 0 <= mm <= 102:
        raise ValueError("tee_mm must be an integer from 0 to 102")
    return mm / 1000


def club_spec(club):
    name, loft, lie, inches = _BAG[club]
    playing = inches * 0.0254
    # The modeled shaft starts inside the head, above the sole. Estimate the
    # unmodeled lower segment along the shaft with the reference address lie.
    clearance = 0.028 if club == "Driver" else 0.012
    if club[0].isdigit() and club.endswith("W"):
        clearance = (24 - int(club[0])) / 1000
    if club.endswith("H"):
        clearance = 0.016
    length = playing - clearance / math.sin(math.radians(lie))
    return dict(
        reference=name,
        loft_deg=loft,
        lie_deg=lie,
        playing_m=playing,
        shaft_span_m=length,
        assumed_socket_height_m=clearance,
        bounce_deg={"SW": 12, "LW": 8}.get(club[:2]),
        volume_cc=460 if club == "Driver" else None,
    )


def equip(swing, club):
    """Set the wrist midpoint 100 mm below the butt, keeping original delivery."""
    spec = club_spec(club)
    swing.grip_length = spec["shaft_span_m"]
    swing.equipment_club = club
    swing.specification = spec
    return spec


def resize_crown(vertices, target_cc):
    """Close the truncated shell and solve its uniform scale about the face."""
    points = np.asarray(vertices, dtype=float)
    x = points[:, 0, 0]
    # Area of the polygonal cross sections. Adjacent rings are homothetic.
    yz = points[:, :, 1:3]
    area = (
        abs(
            np.sum(
                yz[:, :, 0] * np.roll(yz[:, :, 1], -1, axis=1)
                - yz[:, :, 1] * np.roll(yz[:, :, 0], -1, axis=1),
                axis=1,
            )
        )
        * 0.5
    )
    volume_cc = 1e6 * np.sum(
        (x[:-1] - x[1:]) * (area[:-1] + area[1:] + np.sqrt(area[:-1] * area[1:])) / 3
    )
    if not (target_cc > 0 and np.isfinite(target_cc) and volume_cc > 0):
        raise ValueError("Invalid shell volume")
    return points * (target_cc / volume_cc) ** (1 / 3)


def details(stage, plan):
    """Wear, wrap, stepped shaft, sole relief and wood weighting. SI throughout."""
    from pxr import Gf, Sdf, UsdGeom, UsdShade, Vt

    spec = plan["equipment"]
    club = plan["club"]
    wood = club == "Driver" or club[0].isdigit() and club.endswith(("W", "H"))
    rng = np.random.default_rng(plan["scene"]["seed"] + 910)
    root = stage.GetPrimAtPath("/World/Head")
    for k, v in spec.items():
        if v is None:
            continue
        t = (
            Sdf.ValueTypeNames.String
            if isinstance(v, str)
            else Sdf.ValueTypeNames.Double
        )
        root.CreateAttribute(f"reference:{k}", t, custom=True).Set(v)

    def finish(obj, mat):
        UsdShade.MaterialBindingAPI.Apply(obj.GetPrim()).Bind(
            UsdShade.Material.Get(stage, "/World/Looks/" + mat)
        )

    def disc(name, p, r, d, mat, axis="Z"):
        o = UsdGeom.Cylinder.Define(stage, "/World/" + name)
        o.CreateAxisAttr(axis)
        o.CreateHeightAttr(float(d))
        o.CreateRadiusAttr(float(r))
        o.AddTranslateOp().Set(Gf.Vec3d(*p))
        finish(o, mat)
        return o

    # Grip texture is a continuous rubber winding.
    t = np.linspace(0, 2 * np.pi * 32, 1200)
    z = plan["length"] - 0.241 + 0.232 * t / t[-1]
    pts = np.stack((0.014 * np.cos(t), 0.014 * np.sin(t), z), axis=1)
    curve = UsdGeom.BasisCurves.Define(stage, "/World/Shaft/Cord")
    curve.CreateTypeAttr("linear")
    curve.CreatePointsAttr(Vt.Vec3fArray.FromNumpy(pts.astype("f")))
    curve.CreateCurveVertexCountsAttr([len(t)])
    curve.CreateWidthsAttr([0.00063])
    curve.SetWidthsInterpolation("constant")
    finish(curve, "Rubber")
    if wood:
        disc("Shaft/Sleeve", (0, 0, 0.038), 0.0081, 0.043, "Graphite")
        disc("Shaft/Band", (0, 0, 0.052), 0.0083, 0.002, "Alloy")
        if plan.get("lie") and (club != "Driver" or "tee_mm" in plan["scene"]):
            # Anchor the weight to the actual lower meridian and follow its
            # normal. The legacy port would be suspended below the revised hull.
            hull = UsdGeom.Mesh.Get(stage, "/World/Head/Crown")
            keel = np.asarray(hull.GetPointsAttr().Get(), dtype=float).reshape(
                -1, 40, 3
            )[:, 30]
            dx, _, dz = keel[11] - keel[9]
            normal = np.array([dz, 0, -dx]) / math.hypot(dx, dz)
            for name, inset, radius, height, finish_name in (
                ("Head/Port", 0.0025, 0.0071, 0.006, "Steel"),
                ("Head/Weight", 0.00005, 0.0047, 0.002, "Rubber"),
            ):
                part = disc(
                    name, keel[10] + inset * normal, radius, height, finish_name
                )
                part.AddRotateYOp().Set(math.degrees(math.atan2(dz, -dx)))
        else:
            factor = 1 if club == "Driver" else 0.79 if club.endswith("W") else 0.67
            disc(
                "Head/Port",
                (-0.073 * factor, 0, -0.025 * factor),
                0.009 * factor,
                0.006,
                "Steel",
            )
            disc(
                "Head/Weight",
                (-0.073 * factor, 0, -0.028 * factor),
                0.006 * factor,
                0.002,
                "Rubber",
            )
    else:
        for i in range(9):
            disc(
                f"Shaft/Step{i}",
                (0, 0, 0.128 + i * 0.048),
                0.0051 + i * 0.00014,
                0.048,
                "Steel",
            )
        # Bounce is a reference for this short, rounded sole patch only.
        if spec["bounce_deg"] and not plan.get("lie"):
            sole = UsdGeom.Sphere.Define(stage, "/World/Head/Bounce")
            sole.CreateRadiusAttr(1.0)
            sole.AddTranslateOp().Set(Gf.Vec3d(-0.012, 0, -0.008))
            sole.AddRotateYOp().Set(float(-spec["bounce_deg"]))
            sole.AddScaleOp().Set(Gf.Vec3f(0.011, 0.031, 0.003))
            finish(sole, "Steel")

    # Wear is independent of the particular ball contact point and outcome.
    count = int(rng.integers(20, 55))
    y, z = rng.uniform([-0.022, -0.004], [0.022, 0.010], (count, 2)).T
    a = rng.uniform(-0.003, 0.003, count)
    b = rng.uniform(0.001, 0.004, count)
    strips = np.stack(
        [
            np.column_stack(
                (np.full(count, 0.000065), y + i * a, z + i * b + j * 0.00009)
            )
            for i, j in ((0, 0), (1, 0), (1, 1), (0, 1))
        ],
        axis=1,
    )
    marks = UsdGeom.Mesh.Define(stage, "/World/Head/Scuffs")
    marks.CreatePointsAttr(Vt.Vec3fArray.FromNumpy(strips.reshape(-1, 3).astype("f")))
    marks.CreateFaceVertexCountsAttr([4] * count)
    marks.CreateFaceVertexIndicesAttr(list(range(4 * count)))
    marks.CreateDoubleSidedAttr(True)
    marks.CreateSubdivisionSchemeAttr("none")
    finish(marks, "Alloy")


def fairway_shell(points, club):
    """Build a level rearward axis at address while retaining the lofted face."""
    if club != "Driver" and not (club[0].isdigit() and club.endswith(("W", "H"))):
        raise ValueError("Expected a metalwood or hybrid")
    hull = np.array(points, dtype=float, copy=True)
    x = hull[:, :, 0].copy()
    loft = math.radians(club_spec(club)["loft_deg"])
    # Keep each transverse ring in its own plane. The front stays unchanged.
    # The lower half of the ellipse gives the sole its heel-to-toe camber.
    # Taper the crown and sole slightly toward the tail without flattening it.
    fraction = np.clip(-x / 0.083, 0, 1)
    hull[:, :, 0] = x * math.cos(loft)
    hull[:, :, 2] = hull[:, :, 2] * (1 - 0.16 * fraction) - x * math.sin(loft)
    return hull
