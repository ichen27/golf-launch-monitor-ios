"""Compose four RTX stages over one swing and three Dimple cameras.

Deprecated gravity-only scaffold. Never use directly for model inputs.
Run python -m vision.omni_venues SHARED STUDY/Scenes after exporting the
indoor and fairway sets into that folder. The rig is pinned by shared_rig.
"""

import argparse
import json
import shutil
from pathlib import Path

import numpy as np

from . import shared_rig
from .matched_capture import define_camera
from .range_capture import camera_pose
from .range_views import cameras, dependencies
from .swing_stage import BALL_RADIUS, TO_STAGE, ball_position

WHITE = (0.89, 0.9, 0.88)
PAINTS = {
    "Range": WHITE,
    "Home": (1.0, 0.116, 0.006),
    "Bay": (0.94, 0.82, 0.032),
    "Fairway": WHITE,
}
INDOOR = ("Home", "Bay")


def placement(shot):
    """Rotate right/downrange/up onto the original X-forward range stage."""
    frame = np.eye(4)
    frame[:3, :3] = [[0, -1, 0], [1, 0, 0], [0, 0, 1]]
    frame[3, :2] = (np.array(shot["ball_m"]) @ TO_STAGE)[:2]
    return frame


def _world(path):
    from pxr import Usd, UsdGeom

    stage = Usd.Stage.CreateNew(str(path))
    stage.SetDefaultPrim(UsdGeom.Xform.Define(stage, "/World").GetPrim())
    stage.SetFramesPerSecond(240)
    stage.SetTimeCodesPerSecond(240)
    stage.SetStartTimeCode(0)
    stage.SetEndTimeCode(592)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    return stage


def _motion(root, shot):
    from pxr import Gf, Sdf, UsdGeom, UsdShade

    stage = _world(root / "Motion.usda")
    actor = UsdGeom.Xform.Define(stage, "/World/Actor")
    actor.AddTransformOp().Set(Gf.Matrix4d(placement(shot).tolist()))
    stage.DefinePrim("/World/Actor/PlayerIron").GetReferences().AddReference(
        "./Rig/Actor.usda"
    )
    for name, cam in cameras().items():
        define_camera(stage, "/World/" + name.title(), cam, *camera_pose(cam, shot))
    ball = UsdGeom.Sphere.Define(stage, "/World/ShotBall")
    ball.CreateRadiusAttr(BALL_RADIUS)
    paint = UsdShade.Material.Define(stage, "/World/BallPaint")
    surface = UsdShade.Shader.Define(stage, "/World/BallPaint/Surface")
    surface.CreateIdAttr("UsdPreviewSurface")
    surface.CreateInput("diffuseColor", Sdf.ValueTypeNames.Color3f).Set(
        Gf.Vec3f(*WHITE)
    )
    surface.CreateInput("roughness", Sdf.ValueTypeNames.Float).Set(0.48)
    paint.CreateSurfaceOutput().ConnectToSource(surface.ConnectableAPI(), "surface")
    UsdShade.MaterialBindingAPI.Apply(ball.GetPrim()).Bind(paint)
    pos = ball.AddTranslateOp()
    initial = Gf.Vec3d(*(np.array(shot["ball_m"]) @ TO_STAGE).tolist())
    pos.Set(initial)
    pos.Set(initial, 0)
    for t in range(shot["impact"], 593):
        pos.Set(
            Gf.Vec3d(
                *(ball_position(shot, t, flight_seconds=None) @ TO_STAGE).tolist()
            ),
            t,
        )
    stage.GetRootLayer().Save()


def _copy_range(src, dest):
    """Keep just the daylight range geometry, maps and lights."""
    from pxr import Sdf

    dest.mkdir()
    shutil.copytree(src / "venue", dest / "venue")
    layer = Sdf.Layer.CreateNew(str(dest / "Set.usdc"))
    source = Sdf.Layer.FindOrOpen(str(src / "daylight.usdc"))
    Sdf.CopySpec(source, "/World/Range", layer, "/Range")
    layer.defaultPrim = "Range"
    layer.pseudoRoot.SetInfo("upAxis", "Z")
    layer.pseudoRoot.SetInfo("metersPerUnit", 1.0)
    layer.Save()


def _compose(root, name, shot):
    from pxr import Gf, Usd, UsdGeom, UsdShade

    site = root / name
    source = Usd.Stage.Open(str(site / "Set.usdc"))
    if (
        not source.GetDefaultPrim()
        or UsdGeom.GetStageUpAxis(source) != "Z"
        or UsdGeom.GetStageMetersPerUnit(source) != 1
        or source.GetCompositionErrors()
        or any(
            p.IsA(UsdGeom.Camera) or p.GetName() in {"ShotBall", "PlayerIron"}
            for p in source.Traverse()
        )
    ):
        raise ValueError("Expected a self-contained static metre-scale set: " + name)
    path = site / "Views.usda"
    stage = _world(path)
    stage.GetRootLayer().subLayerPaths = ["../Motion.usda"]
    venue = UsdGeom.Xform.Define(stage, "/World/Venue")
    if name != "Range":
        venue.AddTransformOp().Set(Gf.Matrix4d(placement(shot).tolist()))
    stage.DefinePrim("/World/Venue/Set").GetReferences().AddReference("./Set.usdc")
    paint = UsdShade.Shader.Get(stage, "/World/BallPaint/Surface")
    paint.GetInput("diffuseColor").Set(Gf.Vec3f(*PAINTS[name]))
    if name in INDOOR:
        ball = UsdGeom.Sphere.Get(stage, "/World/ShotBall")
        ball.MakeVisible(0)
        ball.CreateVisibilityAttr().Set(UsdGeom.Tokens.inherited, 0)
        ball.MakeInvisible(shot["impact"] + 13)
    stage.GetRootLayer().Save()
    if stage.GetCompositionErrors():
        raise ValueError("Invalid scene composition")
    files = dependencies(path, root)
    if Path("Rig/Actor.usda") not in files:
        raise ValueError("Missing common actor")
    return sorted(map(str, files))


def build(shared, root):
    shared = shared.resolve()
    root = root.resolve()
    root.mkdir(exist_ok=True, parents=True)
    info = shared_rig.verify(shared / "Rig")
    if not (root / "Rig").exists():
        shutil.copytree(shared / "Rig", root / "Rig")
    if shared_rig.verify(root / "Rig") != info:
        raise ValueError("Rig mismatch")
    shot = json.loads((root / "Rig/shot.json").read_text())
    _copy_range(shared / "Range", root / "Range")
    _motion(root, shot)
    files = {name: _compose(root, name, shot) for name in PAINTS}
    manifest = dict(
        rig_id=info["id"],
        cameras=cameras(),
        shot=shot,
        assets=files,
        flight_end={
            name: shot["impact"] + 12 if name in INDOOR else 592 for name in PAINTS
        },
    )
    (root / "venues.json").write_text(json.dumps(manifest, indent=2))
    return manifest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("shared", type=Path)
    parser.add_argument("root", type=Path)
    args = parser.parse_args()
    print("Deprecated gravity-only scaffold. Not approved for model use.")
    print(build(args.shared, args.root)["rig_id"])
