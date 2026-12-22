"""Package an editable USD range with portable dependencies and lighting variants."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import shutil
from pathlib import Path


def export(folder, output):
    from pxr import Gf, Sdf, Usd, UsdGeom, UsdUtils

    from .range_capture import setup
    from .swing_stage import TO_STAGE, ball_position

    folder, output = Path(folder), Path(output)
    output.mkdir(parents=True, exist_ok=False)
    for subdir in ("assets", "venue", "animated"):
        shutil.copytree(folder / subdir, output / subdir)
    plan = json.loads((folder / "plan.json").read_text())
    shot = json.loads((folder / "shot.json").read_text())
    asset = output / "animated/Iron.usdc"
    source = Usd.Stage.Open(str(asset))
    if source.GetTimeCodesPerSecond() != shot["fps"] or source.GetStartTimeCode() != 0:
        raise ValueError("Unexpected iron clock")
    path = output.resolve() / "Range.usdc"
    stage = Usd.Stage.CreateNew(str(path))
    model, _, light, select = setup(stage, output, plan, shot)
    stage.SetTimeCodesPerSecond(shot["fps"])
    stage.SetFramesPerSecond(shot["fps"])
    stage.SetStartTimeCode(0)
    stage.SetEndTimeCode(source.GetEndTimeCode())
    world = stage.GetPrimAtPath("/World")
    stage.SetDefaultPrim(world)
    # RTX uses freshly deformed geometry at each shutter time. Author references
    # to the same animated meshes here so the exported stage stays editable.
    actor = model.GetPath()
    stage.RemovePrim(actor)
    UsdGeom.Xform.Define(stage, actor).AddRotateXOp().Set(90)
    for key in ("Golfer", "Equipment"):
        stage.DefinePrim(actor.AppendChild(key)).GetReferences().AddReference(
            "./animated/Iron.usdc", "/" + key
        )
    ball = UsdGeom.Sphere.Get(stage, "/World/ShotBall")
    translate = ball.GetOrderedXformOps()[0]
    for k in range(shot["impact"], int(stage.GetEndTimeCode()) + 1):
        point = ball_position(shot, k)
        if point is None:
            ball.CreateVisibilityAttr().Set("invisible", k)
            break
        translate.Set(Gf.Vec3d(*(point @ TO_STAGE).tolist()), k)
        ball.CreateVisibilityAttr().Set("inherited", k)
    select(True)
    if not Sdf.CopySpec(
        stage.GetRootLayer(),
        Sdf.Path("/World/Camera"),
        stage.GetRootLayer(),
        Sdf.Path("/World/Overview"),
    ):
        raise ValueError("Could not author overview camera")
    select(False)

    # Direct opinions are stronger than variants in USD. Clear the values
    # used for the live viewport before authoring the selectable daylight.
    for lamp, attrs in (
        (
            "Sun",
            (
                "xformOp:orient",
                "inputs:intensity",
                "inputs:angle",
                "inputs:colorTemperature",
            ),
        ),
        ("Sky", ("inputs:intensity", "inputs:color")),
    ):
        shape = stage.GetPrimAtPath("/World/Range/" + lamp)
        for attr in attrs:
            shape.GetAttribute(attr).Clear()
    lights = world.GetVariantSets().AddVariantSet("daylight")
    for name, parameters in plan["lights"].items():
        lights.AddVariant(name)
        lights.SetVariantSelection(name)
        with lights.GetVariantEditContext():
            light(*parameters)
    lights.SetVariantSelection("sun")
    # Change only authored texture paths. The actor's references are already
    # relative to their own layers.
    for prim in Usd.PrimRange(stage.GetPrimAtPath("/World/Range")):
        for att in prim.GetAttributes():
            if att.GetTypeName() == Sdf.ValueTypeNames.Asset and att.Get():
                relative = Path(att.Get().path).relative_to(output.resolve())
                att.Set(Sdf.AssetPath("./" + relative.as_posix()))
    stage.GetRootLayer().Save()
    # Reopen through a separate session layer to test the serialized opinions.
    saved = Usd.Stage.Open(str(path))
    saved.SetEditTarget(saved.GetSessionLayer())
    variations = saved.GetDefaultPrim().GetVariantSet("daylight")
    for name, (_, _, sun, sky, kelvin) in plan["lights"].items():
        variations.SetVariantSelection(name)
        direct = saved.GetPrimAtPath("/World/Range/Sun")
        dome = saved.GetPrimAtPath("/World/Range/Sky")
        if (
            direct.GetAttribute("inputs:intensity").Get(),
            dome.GetAttribute("inputs:intensity").Get(),
            direct.GetAttribute("inputs:colorTemperature").Get(),
        ) != (sun, sky, kelvin):
            raise ValueError(f"Daylight did not compose correctly for {name}")
    layers, assets, broken = UsdUtils.ComputeAllDependencies(str(path))
    if (
        broken
        or stage.GetCompositionErrors()
        or not all(
            Path(k).resolve().is_relative_to(output.resolve())
            for k in [*(layer.realPath for layer in layers), *assets]
        )
    ):
        raise ValueError("Range contains unresolved or external references")
    return path


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    print(export(args.input, args.output))
