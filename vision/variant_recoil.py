"""Review archived club recoil in the Range without changing any camera source."""

import argparse
import json
import os
from pathlib import Path

import numpy as np

from . import omni_eval, swing_response
from .review_output import review_output
from .swing_fingers import WRISTS_MM
from .venue_contact import FPS, IMPACT
from .video_club_assets import _face
from .video_detail_course import BALL_RADIUS, TO_STAGE

# The reviewed camera sweep ends 100 ms after the strike. Tee placement in
# this window is not a landing model, and the full range is not level.
_END = IMPACT + 24
_PLANS = {omni_eval.EXPANSION_PLAN, omni_eval.SWEEP_PLAN}
_BALL = "/World/ShotBall"
_PLAYER = "/World/Variant"
_SIGNS = np.array([1, -1, 1])


def _ball_keys(origin, shot):
    positions = np.asarray(shot["positions_m"][: _END + 1], float)
    if (
        shot["fps"] != FPS
        or shot["impact"] != IMPACT
        or shot["position_axes"] != ["forward", "right", "up"]
        or shot["model"]["radius_m"] != BALL_RADIUS
        or positions.shape != (_END + 1, 3)
        or not np.isfinite(positions).all()
        or np.any(positions[: IMPACT + 1] != 0)
        or positions[IMPACT + 1, 0] <= 0
    ):
        raise ValueError("Unexpected archived flight or timing")
    return origin + positions * _SIGNS


def _write_stage(path, source, swing, row, points, plan):
    from pxr import Gf, Sdf, Usd, UsdGeom

    stage = Usd.Stage.CreateNew(str(path))
    root = stage.GetRootLayer()
    root.subLayerPaths = [os.path.relpath(source, path.parent)]
    root.customLayerData = {
        "reviewOnly": True,
        "replayMode": "VariantRecoil",
        "sourcePlan": plan,
        "motionId": row["id"],
    }
    stage.SetDefaultPrim(stage.GetPrimAtPath("/World"))
    stage.SetTimeCodesPerSecond(FPS)
    stage.SetFramesPerSecond(FPS)
    stage.SetStartTimeCode(0)
    stage.SetEndTimeCode(_END)
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    # Replacing only Equipment leaves the reference actor's iron blade
    # composed under wood heads. Mount the entire variant on a clean root.
    stage.GetPrimAtPath("/World/Actor").SetActive(False)
    UsdGeom.Xform.Define(stage, _PLAYER).AddRotateXOp().Set(90)
    for name in ("/Golfer", "/Equipment"):
        prim = stage.DefinePrim(_PLAYER + name)
        prim.GetReferences().SetReferences([Sdf.Reference("./" + swing.name, name)])
    sphere = UsdGeom.Sphere.Get(stage, _BALL)
    sphere.GetVisibilityAttr().Set(UsdGeom.Tokens.inherited)
    track = sphere.GetPrim().GetAttribute("xformOp:translate")
    track.Set(Gf.Vec3d(*points[0]))
    for t in range(_END + 1):
        track.Set(Gf.Vec3d(*points[t]), t)
    tee = row.get("tee_m", 0)
    if tee:
        peg = UsdGeom.Cylinder.Define(stage, "/World/Tee")
        peg.CreateHeightAttr(tee)
        peg.CreateRadiusAttr(0.003)
        peg.AddTranslateOp().Set(Gf.Vec3d(*(points[0] - [0, 0, BALL_RADIUS + tee / 2])))
    camera = UsdGeom.Camera.Define(stage, "/World/Impact")
    camera.CreateHorizontalApertureAttr(36)
    camera.CreateVerticalApertureAttr(20.25)
    camera.CreateFocalLengthAttr(38)
    camera.CreateClippingRangeAttr((0.03, 500))
    camera.AddTransformOp().Set(
        Gf.Matrix4d()
        .SetLookAt(
            Gf.Vec3d(*(points[0] + [0.03, -0.63, 0.16])),
            Gf.Vec3d(*(points[0] + [0, 0, 0.055])),
            Gf.Vec3d(0, 0, 1),
        )
        .GetInverse()
    )
    root.Save()


def _contact(stage, row, shot, *, composed):
    """Follow the same material point of the moving face on each side of impact."""
    from pxr import UsdGeom

    club = row["club"]
    part = "Face" if club in ("Driver", "3W", "5W") else "Blade"
    base = _PLAYER if composed else ""
    blade = UsdGeom.Mesh.Get(stage, base + "/Equipment/Head/" + part)
    points = blade.GetPointsAttr()
    rest = np.asarray(points.Get(IMPACT), float)
    center, (normal, heel, up) = _face(club, False)
    d = row["delivery"]
    patch = center + (up * d["high_mm"] - heel * d["toe_mm"]) / 1000

    def at(t):
        # The shaft bends, the head translates as one rigid piece in grip axes.
        displacement = np.asarray(points.Get(t), float) - rest
        if np.max(np.ptp(displacement, axis=0)) > 1e-6:
            raise ValueError("Club face lost rigidity")
        mat = np.asarray(blade.ComputeLocalToWorldTransform(t))
        p = (patch + displacement.mean(0)) @ mat[:3, :3] + mat[3, :3]
        return p if composed else p @ TO_STAGE

    point = at(IMPACT)
    if not np.allclose(point, d["contact_world_m"], rtol=0, atol=1e-6):
        raise ValueError("Strike location moved")
    outcome = {}
    for direction, label in ((-1, "pre"), (1, "post")):
        target = np.asarray(shot["impact_result"][label + "_club_velocity_mps"])
        for divisor, span in ((128, "tangent"), (8, "window")):
            dt = direction / divisor
            velocity = (at(IMPACT + dt) - point) * _SIGNS * (FPS / dt)
            error = np.linalg.norm(velocity - target)
            outcome[f"{label}_{span}_error_mps"] = float(error)
            if span == "tangent":
                outcome[f"{label}_velocity_mps"] = velocity.tolist()
                if composed and not error < 0.005:
                    raise ValueError("Club velocity differs from the archived impact")
    if composed:
        m = np.asarray(blade.ComputeLocalToWorldTransform(IMPACT))
        ball = UsdGeom.Sphere.Get(stage, _BALL)
        origin = np.array(
            ball.ComputeLocalToWorldTransform(IMPACT).ExtractTranslation()
        )
        gap = np.linalg.norm(point + (normal @ m[:3, :3]) * BALL_RADIUS - origin)
        if not gap < 1e-6:
            raise ValueError("Face and ball are no longer tangent")
        outcome["tangency_error_mm"] = float(gap * 1000)
    return outcome


def _alignment(stage, *, composed):
    """Check both hand sockets, shaft ends and sole in the composed stage."""
    from pxr import Usd, UsdGeom, UsdSkel

    cache = UsdSkel.Cache()
    player = _PLAYER if composed else ""
    vertical = 2 if composed else 1
    root = player + "/Golfer"
    cache.Populate(UsdSkel.Root.Get(stage, root), Usd.PrimDefaultPredicate)
    skel = UsdSkel.Skeleton.Get(stage, root + "/Skeleton")
    query = cache.GetSkelQuery(skel)
    names = [str(n).split("/")[-1] for n in query.GetJointOrder()]
    wrists = [names.index(s + "Hand") for s in ("Left", "Right")]
    equipment = player + "/Equipment"
    grip = UsdGeom.Xformable(stage.GetPrimAtPath(equipment))
    head = [
        UsdGeom.Mesh(p).GetPointsAttr()
        for p in stage.GetPrimAtPath(equipment + "/Head").GetChildren()
        if p.IsA(UsdGeom.Mesh)
    ]
    shaft = UsdGeom.Mesh.Get(stage, equipment + "/Shaft/Tube").GetPointsAttr()
    neutral = np.asarray(shaft.Get(IMPACT), float)
    top, bottom = (
        neutral[:, 2] == neutral[:, 2].max(),
        neutral[:, 2] == neutral[:, 2].min(),
    )
    times = np.unique(
        np.r_[
            np.arange(_END + 1),
            IMPACT + np.arange(-1, 10, 1 / 32),
            IMPACT + np.array([-1, 1]) / 128,
        ]
    )
    gaps, ends, soles = [], [], []
    for t in times:
        m = np.asarray(grip.ComputeLocalToWorldTransform(t))
        sockets = WRISTS_MM * 0.001 @ m[:3, :3] + m[3, :3]
        joints = np.asarray(query.ComputeJointSkelTransforms(t))[wrists, 3, :3]
        s = np.asarray(UsdGeom.Xformable(skel).ComputeLocalToWorldTransform(t))
        gaps.append(
            np.linalg.norm(joints @ s[:3, :3] + s[3, :3] - sockets, axis=1).max()
        )
        if IMPACT - 1 <= t <= IMPACT + 10:
            vertices = np.vstack([np.asarray(attr.Get(t), float) for attr in head])
            soles.append(np.min(vertices @ m[:3, vertical] + m[3, vertical]))
            shift = np.asarray(shaft.Get(t), float) - neutral
            head_shift = np.asarray(head[0].Get(t), float) - np.asarray(
                head[0].Get(IMPACT), float
            )
            ends.append(
                max(
                    np.linalg.norm(shift[top], axis=1).max(),
                    np.linalg.norm(shift[bottom] - head_shift.mean(0), axis=1).max(),
                )
            )
    if not (max(gaps) < 0.001 and max(ends) < 1e-6 and min(soles) >= 0):
        raise ValueError(
            f"Check grip, shaft and mat in metres: {max(gaps)}, {max(ends)}, {min(soles)}"
        )
    return dict(
        max_wrist_gap_mm=float(max(gaps) * 1000),
        max_shaft_end_error_mm=float(max(ends) * 1000),
        min_sole_clearance_mm=float(min(soles) * 1000),
        samples=len(times),
    )


def _verify(path, row, shot, points, plan):
    from pxr import Usd, UsdGeom

    stage = Usd.Stage.Open(str(path))
    meta = stage.GetRootLayer().customLayerData
    sphere = UsdGeom.Sphere.Get(stage, _BALL)
    if (
        stage.GetCompositionErrors()
        or meta.get("reviewOnly") is not True
        or meta.get("sourcePlan") != plan
        or meta.get("motionId") != row["id"]
        or stage.GetTimeCodesPerSecond() != FPS
        or stage.GetFramesPerSecond() != FPS
        or stage.GetStartTimeCode() != 0
        or stage.GetEndTimeCode() != _END
        or UsdGeom.GetStageMetersPerUnit(stage) != 1
        or UsdGeom.GetStageUpAxis(stage) != "Z"
        or stage.GetPrimAtPath("/World/Actor").IsActive()
        or not UsdGeom.Camera.Get(stage, "/World/Impact")
        or sphere.GetRadiusAttr().Get() != BALL_RADIUS
    ):
        raise ValueError(f"Invalid recoil review: {path.name}")
    attr = sphere.GetPrim().GetAttribute("xformOp:translate")
    if attr.GetTimeSamples() != list(range(_END + 1)) or not np.array_equal(
        [attr.Get(t) for t in range(_END + 1)], points
    ):
        raise ValueError("Archived ball path changed")
    return _contact(stage, row, shot, composed=True) | _alignment(stage, composed=True)


def export(package, output, shot_id=None):
    """Select a verified source plan, bake sidecars and reopen each review."""
    package, output = Path(package).resolve(), Path(output).resolve()
    if output.is_relative_to(package) or output.exists():
        raise ValueError("Choose a fresh review folder outside the input package")
    receipt, plan, rows = omni_eval.checked_plan(package, _PLANS)
    if shot_id is not None:
        rows = [row for row in rows if row["id"] == shot_id]
        if len(rows) != 1:
            raise ValueError("Motion ID not in the verified plan")
    output.parent.mkdir(parents=True, exist_ok=True)
    with review_output(output) as staging:
        return _write_reviews(package, staging, receipt, plan, rows)


def _write_reviews(package, output, receipt, plan, rows):
    from pxr import Usd

    source = package / "Release"
    ball = (
        np.array(json.loads((source / "Rig/shot.json").read_text())["ball_m"])
        @ TO_STAGE
    )
    variants = package / "Variants"
    results = []
    for row in rows:
        ident = row["id"]
        motion = variants / (ident + ".usdc")
        shot = json.loads((variants / (ident + "-flight.json")).read_text())
        points = _ball_keys(ball + [0, 0, row.get("tee_m", 0)], shot)
        original = Usd.Stage.Open(str(motion))
        before = _contact(original, row, shot, composed=False) | _alignment(
            original, composed=False
        )
        swing = output / (ident + "-swing.usdc")
        response = swing_response.write_swing(
            motion, swing, shot, variant_club=row["club"]
        )
        path = output / (ident + ".usdc")
        _write_stage(path, source / "Range/Views.usda", swing, row, points, plan)
        after = _verify(path, row, shot, points, plan)
        results.append(
            dict(
                id=ident,
                club=row["club"],
                before=before,
                after=after,
                response=response,
            )
        )
    report = dict(
        review_only=True,
        source=receipt,
        plan_sha256=plan,
        fps=FPS,
        impact=IMPACT,
        end=_END,
        results=results,
    )
    (output / "Review.json").write_text(
        json.dumps(report, allow_nan=False, indent=2) + "\n"
    )
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("package", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument(
        "--shot", help="One motion ID from the verified plan (default: all)"
    )
    args = parser.parse_args()
    result = export(args.package, args.output, args.shot)
    print(f"Verified {len(result['results'])} review-only impact stages")
