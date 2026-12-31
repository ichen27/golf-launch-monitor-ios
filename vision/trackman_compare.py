"""Synchronized technical overview. Marker sizes are for visibility only."""

from pathlib import Path

import numpy as np

_COLORS = {
    "Matched": (1.0, 1.0, 1.0),
    "Launch": (0.0, 0.68, 1.0),
    "Club": (1.0, 0.14, 0.01),
    "Total": (1.0, 0.8, 0.02),
}


def _paint(stage, name):
    from pxr import Gf, Sdf, UsdShade

    path = "/World/Colors/" + name
    mat = UsdShade.Material.Define(stage, path)
    shader = UsdShade.Shader.Define(stage, path + "/Surface")
    shader.CreateIdAttr("UsdPreviewSurface")
    color = Gf.Vec3f(*_COLORS[name])
    for attr in ("diffuseColor", "emissiveColor"):
        shader.CreateInput(attr, Sdf.ValueTypeNames.Color3f).Set(color)
    mat.CreateSurfaceOutput().ConnectToSource(shader.ConnectableAPI(), "surface")
    return mat


def _line(stage, name, points, width, paint):
    from pxr import UsdGeom, UsdShade, Vt

    curve = UsdGeom.BasisCurves.Define(stage, "/World/" + name)
    curve.CreateTypeAttr("linear")
    curve.CreateCurveVertexCountsAttr([len(points)])
    curve.CreatePointsAttr(Vt.Vec3fArray.FromNumpy(np.ascontiguousarray(points, "f")))
    curve.CreateWidthsAttr([width])
    curve.SetWidthsInterpolation("constant")
    UsdShade.MaterialBindingAPI.Apply(curve.GetPrim()).Bind(paint)


def _overview(stage, points):
    """Fit all projected samples with room for locator rings at the edges."""
    from pxr import Gf, UsdGeom

    # Forward travels left to right. Elevate 35 degrees to show lateral errors.
    angle = np.deg2rad(35)
    forward = np.array([0, np.cos(angle), -np.sin(angle)])
    up = np.array([0, np.sin(angle), np.cos(angle)])
    axes = np.stack([[1, 0, 0], up, forward])
    view = points @ axes.T
    center = (view.min(axis=0) + view.max(axis=0)) @ axes / 2
    w, h, depth = np.ptp(view, axis=0)
    span = max(w, h * 16 / 9, 1)
    eye = center - forward * (span * 1.16 * 85 / 36 + depth / 2)
    camera = UsdGeom.Camera.Define(stage, "/World/Overview")
    camera.CreateHorizontalApertureAttr(36)
    camera.CreateVerticalApertureAttr(20.25)
    camera.CreateFocalLengthAttr(85)
    camera.CreateClippingRangeAttr((0.1, 5000))
    matrix = Gf.Matrix4d().SetLookAt(Gf.Vec3d(*eye), Gf.Vec3d(*center), Gf.Vec3d(*up))
    camera.AddTransformOp().Set(matrix.GetInverse())
    return span


def build_comparison(
    path: Path, modes: list[str], origin: np.ndarray, total: dict | None
):
    """Reference each source track, holding its last key through the longest run."""
    from pxr import Gf, Usd, UsdGeom, UsdShade

    if sorted(modes) not in (["Launch", "Matched"], ["Club", "Launch", "Matched"]):
        raise ValueError("Expected Matched, Launch and optionally Club")
    stage = Usd.Stage.CreateNew(str(path))
    layer = stage.GetRootLayer()
    layer.customLayerData = {
        "reviewOnly": True,
        "replayMode": "Compare",
        "scaledMarkers": True,
    }
    layer.subLayerPaths = ["../Venue.usdc"]
    stage.SetTimeCodesPerSecond(240)
    stage.SetFramesPerSecond(240)
    stage.SetStartTimeCode(0)
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    stage.SetDefaultPrim(UsdGeom.Xform.Define(stage, "/World").GetPrim())

    tracks = {}
    for mode in modes:
        marker = stage.OverridePrim("/World/" + mode)
        marker.GetReferences().AddReference(f"../{mode}/{path.name}", "/World/ShotBall")
        attr = marker.GetAttribute("xformOp:translate")
        if not marker.IsA(UsdGeom.Sphere) or not attr or attr.GetNumTimeSamples() < 2:
            raise ValueError(f"Missing {mode} motion for {path.name}")
        ticks = np.array(attr.GetTimeSamples())
        points = np.asarray([attr.Get(t) for t in ticks])
        if ticks[0] != 0 or not np.allclose(points[0], origin, rtol=0, atol=1e-10):
            raise ValueError(f"Unexpected {mode} origin or clock")
        tracks[mode] = (ticks, points)
    stage.SetEndTimeCode(float(max(t[-1] for t, _ in tracks.values())))

    rings = {"Landing": tracks["Matched"][1][-1]}
    if total is not None:
        rings["Total"] = origin + [total["forward"], -total["right"], 0]
    span = _overview(
        stage, np.vstack([*(p for _, p in tracks.values()), *rings.values()])
    )
    colors = {name: _paint(stage, name) for name in modes}
    for mode, (ticks, points) in tracks.items():
        sphere = UsdGeom.Sphere.Get(stage, "/World/" + mode)
        radius = span * 0.0038
        sphere.GetRadiusAttr().Set(radius)
        sphere.GetExtentAttr().Set([Gf.Vec3f(-radius), Gf.Vec3f(radius)])
        UsdShade.MaterialBindingAPI.Apply(sphere.GetPrim()).Bind(colors[mode])
        # Static guides at 30 Hz plus every fractional contact and endpoint.
        keep = (ticks % 8 == 0) | (ticks % 1 != 0)
        keep[-1] = True
        _line(stage, mode + "Trace", points[keep], span * 0.0013, colors[mode])
    angle = np.linspace(0, 2 * np.pi, 65)
    circle = np.column_stack((np.cos(angle), np.sin(angle), np.zeros_like(angle)))
    for name, center in rings.items():
        radius = span * (0.013 if name == "Landing" else 0.017)
        paint = colors["Matched"] if name == "Landing" else _paint(stage, "Total")
        _line(stage, name, center + radius * circle, span * 0.0019, paint)
    layer.Save()
