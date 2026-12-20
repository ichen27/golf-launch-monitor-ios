"""Export the approved right-handed golfer, grip and seven-iron as one portable rig.

The three source layers are the actual range assets. A single rigid transform
puts the ground under the resting ball at the origin, with +Y downrange and
+Z up. No venue is allowed to change the player or club independently.
"""

import argparse
import hashlib
import json
import shutil
from pathlib import Path

# Immutable revision used for the original daylight render. Upgrading the rig
# requires an explicit change here followed by a new cross-venue comparison.
SOURCES = {
    "assets/blue_R.usdc": "191ad5da4e4a44697d36181386e447ab8caf6ba18cd1cb8d5a430980036dbf3c",
    "assets/7i_R.usdc": "4d1158e4872902f046d0595af1c8f9e3f66fbe5a8978b53dfada00d95dd92449",
    "animated/Iron.usdc": "c69594cdb0358cfc96a64daa436884f1d0e6d83e7120fc98c2d30ec3ecac2f97",
    "shot.json": "16d18cc7da72b896d8d590b470260e184f6c94dc4153c62e713e313341bc68fb",
}


def _layer(shot):
    # Explicit transform groups preserve equipment parenting during Blender import.
    x, _, z = shot["ball_m"]
    return f"""#usda 1.0
(
    defaultPrim = "PlayerIron"
    startTimeCode = 0
    endTimeCode = 592
    framesPerSecond = 240
    timeCodesPerSecond = 240
    metersPerUnit = 1
    upAxis = "Z"
)

def Xform "PlayerIron"
{{
    matrix4d xformOp:transform = ((0,1,0,0), (0,0,1,0), (1,0,0,0), ({-z},{-x},0,1))
    uniform token[] xformOpOrder = ["xformOp:transform"]

    def "Golfer" (prepend references = @./animated/Iron.usdc@</Golfer>) {{}}
    def "Equipment" (prepend references = @./animated/Iron.usdc@</Equipment>) {{
        def Xform "Hands" {{}}
        def Xform "Head" {{}}
        def Xform "Shaft" {{}}
    }}
}}
""".encode()


def _sha(data):
    return hashlib.sha256(data).hexdigest()


def _manifest(shot):
    files = {**SOURCES, "Actor.usda": _sha(_layer(shot))}
    return {
        "id": _sha(json.dumps(files, sort_keys=True).encode()),
        "files": files,
        "frames": 593,
        "fps": 240,
        "impact": shot["impact"],
        "ball_center_m": [0, 0, shot["ball_m"][1]],
    }


def verify(output):
    """Verify the entire actor package using only the Python standard library."""
    root = Path(output).resolve()
    for name, digest in SOURCES.items():
        file = root / name
        if file.resolve() != file or _sha(file.read_bytes()) != digest:
            raise ValueError(f"Unexpected rig asset: {name}")
    shot = json.loads((root / "shot.json").read_text())
    layer = root / "Actor.usda"
    if layer.resolve() != layer or layer.read_bytes() != _layer(shot):
        raise ValueError("Unexpected actor layer")
    expected = _manifest(shot)
    if json.loads((root / "manifest.json").read_text()) != expected:
        raise ValueError("Unexpected rig manifest")
    return expected


def _audit(root):
    from pxr import Usd, UsdGeom, UsdSkel, UsdUtils

    path = str(root / "Actor.usda")
    layers, textures, missing = UsdUtils.ComputeAllDependencies(path)
    expected = {root / f for f in SOURCES if f.endswith(".usdc")} | {Path(path)}
    if (
        textures
        or missing
        or {Path(layer.realPath).resolve() for layer in layers} != expected
    ):
        raise ValueError("Unexpected rig dependencies")
    stage = Usd.Stage.Open(path)
    if stage.GetCompositionErrors():
        raise ValueError("Rig composition errors")
    cache = UsdSkel.Cache()
    golfer = "/PlayerIron/Golfer"
    cache.Populate(UsdSkel.Root.Get(stage, golfer), Usd.PrimDefaultPredicate)
    query = cache.GetSkelQuery(UsdSkel.Skeleton.Get(stage, golfer + "/Skeleton"))
    keys = list(range(593))
    if not query or query.GetAnimQuery().GetJointTransformTimeSamples() != keys:
        raise ValueError("Missing golfer keys")
    equipment = stage.GetPrimAtPath("/PlayerIron/Equipment")
    for op in ("orient", "translate"):
        if equipment.GetAttribute("xformOp:" + op).GetTimeSamples() != keys:
            raise ValueError("Missing club keys")
    for group in ("Hands", "Head", "Shaft"):
        if not UsdGeom.Xform.Get(stage, "/PlayerIron/Equipment/" + group):
            raise ValueError(f"Missing equipment transform: {group}")
    for part in ("Hands/Lead", "Hands/Trail", "Shaft/Grip", "Shaft/Tube", "Head/Blade"):
        if not UsdGeom.Mesh.Get(stage, "/PlayerIron/Equipment/" + part):
            raise ValueError(f"Missing equipment mesh: {part}")


def _inputs(src):
    assets = {}
    for name, digest in SOURCES.items():
        file = src / name if name == "shot.json" else src / "Scene" / name
        assets[name] = file.read_bytes()
        if _sha(assets[name]) != digest:
            raise ValueError(f"Unexpected range source: {name}")
    return assets


def export(outdoor, output):
    """Make a fresh rig directory from the range camera study folder."""
    assets = _inputs(Path(outdoor))
    dest = Path(output).resolve()
    dest.mkdir(parents=True, exist_ok=False)
    for name, data in assets.items():
        (dest / name).parent.mkdir(exist_ok=True)
        (dest / name).write_bytes(data)
    shot = json.loads((dest / "shot.json").read_text())
    (dest / "Actor.usda").write_bytes(_layer(shot))
    (dest / "manifest.json").write_text(json.dumps(_manifest(shot), indent=2) + "\n")
    result = verify(dest)
    _audit(dest)
    return result


def assemble_range(outdoor, rig, destination):
    """Reference the same actor in a sibling range folder and verify the relocatable stage."""
    from pxr import Gf, Sdf, Usd, UsdGeom, UsdUtils

    src = Path(outdoor).resolve() / "Scene"
    rig, dest = Path(rig).resolve(), Path(destination).resolve()
    if rig.parent != dest.parent or rig == dest:
        raise ValueError("Range and rig folders must be siblings")
    verify(rig)
    _inputs(src.parent)
    original = Usd.Stage.Open(str(src / "Views.usda"))
    actor = Usd.Stage.Open(str(rig / "Actor.usda"))
    player = "/World/PlayerIron"
    shared = player + "/Actor"

    # A referenced actor applies its own parent transform first in USD row order.
    # Move that coordinate frame back to the placement of the daylight actor.
    def matrix(stage, prim, t=0):
        return UsdGeom.Xformable(
            stage.GetPrimAtPath(prim)
        ).ComputeLocalToWorldTransform(t)

    placement = matrix(actor, "/PlayerIron").GetInverse() * matrix(original, player)
    dest.mkdir(exist_ok=False)
    shutil.copyfile(src / "Views.usda", dest / "Views.usda")
    shutil.copytree(src / "venue", dest / "venue")
    layer = Sdf.Layer.CreateNew(str(dest / "daylight.usdc"))
    layer.TransferContent(Sdf.Layer.FindOrOpen(str(src / "daylight.usdc")))
    del layer.GetPrimAtPath("/World").nameChildren["PlayerIron"]
    daylight = Usd.Stage.Open(layer)
    UsdGeom.Xform.Define(daylight, player).AddTransformOp().Set(placement)
    daylight.DefinePrim(shared).GetReferences().AddReference(
        f"../{rig.name}/Actor.usda"
    )
    layer.Save()

    path = str(dest / "Views.usda")
    revised = Usd.Stage.Open(path)
    layers, maps, unresolved = UsdUtils.ComputeAllDependencies(path)
    expected = {dest / "Views.usda", dest / "daylight.usdc", rig / "Actor.usda"} | {
        rig / f for f in SOURCES if f.endswith(".usdc")
    }
    source_maps = UsdUtils.ComputeAllDependencies(str(src / "Views.usda"))[1]
    if (
        unresolved
        or revised.GetCompositionErrors()
        or {Path(x.realPath).resolve() for x in layers} != expected
        or {Path(x).resolve().relative_to(dest / "venue") for x in maps}
        != {Path(x).resolve().relative_to(src / "venue") for x in source_maps}
    ):
        raise ValueError("Unexpected range dependencies")
    for part in (
        "Golfer",
        "Equipment",
        "Equipment/Hands/Lead",
        "Equipment/Hands/Trail",
        "Equipment/Shaft/Grip",
        "Equipment/Head/Blade",
    ):
        for tick in range(593):
            if not Gf.IsClose(
                matrix(original, player + "/" + part, tick),
                matrix(revised, shared + "/" + part, tick),
                1e-9,
            ):
                raise ValueError(f"Range pose changed for {part} at {tick}")
    return dest / "Views.usda"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("outdoor", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument(
        "--range",
        dest="venue",
        type=Path,
        help="Also save the daylight range in a fresh sibling folder",
    )
    args = parser.parse_args()
    print(export(args.outdoor, args.output)["id"])
    if args.venue:
        print(assemble_range(args.outdoor, args.output, args.venue))
