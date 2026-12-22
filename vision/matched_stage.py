"""Portable, editable scenes for the four portrait camera reconstructions."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import shutil
from pathlib import Path

from .matched_capture import STYLES, setup


def export(folder, output):
    from pxr import Sdf, Usd, UsdGeom, UsdSkel, UsdUtils

    folder = Path(folder).resolve()
    output = Path(output).resolve()
    output.mkdir(parents=True, exist_ok=False)
    for sub in ("assets", "animated", "venue"):
        shutil.copytree(folder / sub, output / sub)
    cameras = json.loads((folder / "cameras.json").read_text())
    shot = json.loads((folder / "shot.json").read_text())
    original = Usd.Stage.Open(str(output / "animated" / "Iron.usdc"))
    if (
        original.GetStartTimeCode(),
        original.GetEndTimeCode(),
        original.GetTimeCodesPerSecond(),
    ) != (0, 592, 240) or shot["fps"] != 240:
        raise ValueError("Expected the neutral seven-iron motion")
    for style in STYLES:
        path = output / f"{style}.usdc"
        stage = Usd.Stage.CreateNew(str(path))
        place = setup(stage, output, cameras[style], shot, style)
        stage.SetTimeCodesPerSecond(240)
        stage.SetFramesPerSecond(240)
        stage.SetStartTimeCode(0)
        stage.SetEndTimeCode(592)
        root = UsdGeom.Xform.Define(stage, "/World/PlayerIron")
        root.AddRotateXOp().Set(90)
        for key in ("Golfer", "Equipment"):
            actor = stage.DefinePrim(root.GetPath().AppendChild(key))
            actor.GetReferences().AddReference("./animated/Iron.usdc", "/" + key)
        for t in range(shot["impact"], 593):
            place(t, t)
        for prim in Usd.PrimRange(stage.GetPrimAtPath("/World/Range")):
            for attr in prim.GetAttributes():
                if attr.GetTypeName() == Sdf.ValueTypeNames.Asset and attr.Get():
                    local = Path(attr.Get().path).relative_to(output)
                    attr.Set(Sdf.AssetPath("./" + local.as_posix()))
        stage.GetRootLayer().Save()
        saved = Usd.Stage.Open(str(path))
        cache = UsdSkel.Cache()
        skel = "/World/PlayerIron/Golfer"
        cache.Populate(UsdSkel.Root.Get(saved, skel), Usd.PrimDefaultPredicate)
        query = cache.GetSkelQuery(UsdSkel.Skeleton.Get(saved, skel + "/Skeleton"))
        if not query or len(query.GetAnimQuery().GetJointTransformTimeSamples()) != 593:
            raise ValueError("No playable swing")
        layers, assets, unresolved = UsdUtils.ComputeAllDependencies(str(path))
        if (
            unresolved
            or saved.GetCompositionErrors()
            or not all(
                Path(k).resolve().is_relative_to(output)
                for k in [*(layer.realPath for layer in layers), *assets]
            )
        ):
            raise ValueError("Broken or external stage dependency")
        print(style, "layers", len(layers), "maps", len(assets), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    export(args.input, args.output)
