"""Time-sampled OpenUSD motion for private range review."""

import numpy as np

from .material_review import _BALL, _TO_USD, _keys
from .trackman_landmarks import reconstruct
from .venue_contact import FPS, IMPACT
from .video_detail_course import BALL_RADIUS, _material


def matched(shot, target):
    """Discard ground motion before applying first-flight constraints."""
    hit = next(event for event in shot["events"] if event["kind"] == "ground")
    t = np.arange(len(shot["positions_m"])) / FPS
    count = np.count_nonzero(t < hit["time"] - 1e-10)
    return reconstruct(
        np.r_[t[:count], hit["time"]],
        np.vstack([shot["positions_m"][:count], hit["position"]]),
        shot["velocity"],
        target,
    )


def motion(shot, origin, target=None):
    if target is None:
        keys = _keys(shot, origin)
        return np.array(list(keys)) - IMPACT, np.array(list(keys.values()))
    times, points = matched(shot, target)
    return times * FPS, origin + points * _TO_USD


def _follow(stage, times, points):
    from pxr import Gf, UsdGeom

    cam = UsdGeom.Camera.Define(stage, "/World/Follow")
    cam.CreateHorizontalApertureAttr(36)
    cam.CreateVerticalApertureAttr(20.25)
    cam.CreateFocalLengthAttr(32)
    cam.CreateClippingRangeAttr((0.03, 1500))
    # A separate camera track keeps the ball at physical scale. Start close
    # to the mat and ease back as the ball climbs, leaving room for the horizon.
    translate = cam.AddTranslateOp()
    orientation = (
        Gf.Matrix4d()
        .SetLookAt(Gf.Vec3d(0), Gf.Vec3d(1, 0, -0.236), Gf.Vec3d(0, 0, 1))
        .GetInverse()
    )
    cam.AddTransformOp().Set(orientation)
    for i in np.unique(np.r_[np.arange(0, len(times), 4), len(times) - 1]):
        p = points[i]
        dist = 1.45 + 1.25 * np.tanh(p[2] / 6.0)
        eye = p + [-dist, 0.14 * np.cos(p[0] / 43), 0.30 * dist]
        translate.Set(Gf.Vec3d(*eye), float(times[i]))


def write_stage(path, mode, times, points, radius=BALL_RADIUS):
    from pxr import Gf, Usd, UsdGeom, UsdShade

    if times[0] != 0 or np.any(np.diff(times) <= 0) or not np.isfinite(points).all():
        raise ValueError("Invalid replay keys")
    stage = Usd.Stage.CreateNew(str(path))
    layer = stage.GetRootLayer()
    layer.subLayerPaths = ["../Venue.usdc"]
    layer.customLayerData = {"reviewOnly": True, "replayMode": mode}
    stage.SetTimeCodesPerSecond(FPS)
    stage.SetFramesPerSecond(FPS)
    stage.SetStartTimeCode(0)
    stage.SetEndTimeCode(float(times[-1]))
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    stage.SetDefaultPrim(UsdGeom.Xform.Define(stage, "/World").GetPrim())
    sphere = UsdGeom.Sphere.Define(stage, _BALL)
    sphere.CreateRadiusAttr(radius)
    sphere.CreateExtentAttr([Gf.Vec3f(-radius), Gf.Vec3f(radius)])
    mat = _material(stage, "/World/Cover", (0.92, 0.92, 0.90), 0.38)
    UsdShade.MaterialBindingAPI.Apply(sphere.GetPrim()).Bind(mat)
    track = sphere.AddTranslateOp()
    for t, p in zip(times, points, strict=True):
        track.Set(Gf.Vec3d(*p), float(t))
    _follow(stage, times, points)
    layer.Save()


def verify_stage(path, times, points, radius=BALL_RADIUS):
    """Reopen the file and compare every key, including fractional contacts."""
    from pxr import Gf, Usd, UsdGeom

    stage = Usd.Stage.Open(str(path))
    ball = UsdGeom.Sphere.Get(stage, _BALL)
    if (
        not ball
        or not UsdGeom.Camera.Get(stage, "/World/Follow")
        or not stage.GetPrimAtPath("/World/Venue/Set")
        or ball.GetRadiusAttr().Get() != radius
        or list(ball.GetExtentAttr().Get() or [])
        != [Gf.Vec3f(-radius), Gf.Vec3f(radius)]
        or stage.GetTimeCodesPerSecond() != FPS
        or stage.GetFramesPerSecond() != FPS
        or stage.GetStartTimeCode() != 0
        or stage.GetEndTimeCode() != times[-1]
        or UsdGeom.GetStageMetersPerUnit(stage) != 1
        or UsdGeom.GetStageUpAxis(stage) != UsdGeom.Tokens.z
    ):
        raise ValueError(f"Unexpected scene or timebase in {path.name}")
    attr = ball.GetPrim().GetAttribute("xformOp:translate")
    ticks = attr.GetTimeSamples()
    if not np.array_equal(ticks, times):
        raise ValueError("Replay time mismatch")
    actual = np.asarray([attr.Get(t) for t in ticks])
    if not np.array_equal(actual, points):
        raise ValueError("Replay position mismatch")
    return len(ticks)
