"""Build portable paired-grip animations from private body tracks and line observations."""

import argparse
import csv
import json
import os
from pathlib import Path

import numpy as np
from scipy.spatial.transform import Rotation

from vision.video_club_motion import solve
from vision.video_swing_bind import _joints
from vision.video_swing_rig import _OFFSET, _PARENT

CLUBS = {
    "Iron": "7i",
    "Driver": "Driver",
    "Wedge": "PW",
    "Fairway-wood": "3W",
    "Approach": "7i",
    "Tee-shot": "Driver",
}


def read_body(path):
    from pxr import Usd, UsdSkel

    s = Usd.Stage.Open(str(path))
    c = UsdSkel.Cache()
    c.Populate(UsdSkel.Root.Get(s, "/Swing"), Usd.PrimDefaultPredicate)
    sk = UsdSkel.Skeleton.Get(s, "/Swing/Skeleton")
    if list(sk.GetJointsAttr().Get()) != _joints():
        raise ValueError("Unexpected skeleton")
    q = c.GetSkelQuery(sk)
    m = np.array(
        [
            np.asarray(q.ComputeJointSkelTransforms(j))
            for j in range(int(s.GetEndTimeCode()) + 1)
        ]
    )
    return m[:, :, 3, :3], Rotation.from_matrix(
        m[:, :, :3, :3].transpose(0, 1, 3, 2).reshape(-1, 3, 3)
    ).as_matrix().reshape(*m.shape[:2], 3, 3)


def head_vertices(path):
    from pxr import Usd, UsdGeom

    s = Usd.Stage.Open(str(path))
    return np.vstack(
        [
            np.asarray(UsdGeom.Mesh(p).GetPointsAttr().Get())
            for p in s.Traverse()
            if p.IsA(UsdGeom.Mesh) and str(p.GetPath()).startswith("/Equipment/Head/")
        ]
    )


def quaternions(matrices):
    q = (
        Rotation.from_matrix(matrices.reshape(-1, 3, 3))
        .as_quat()
        .reshape(*matrices.shape[:-2], 4)
    )
    flip = np.where(np.sum(q[1:] * q[:-1], axis=-1, keepdims=True) < 0, -1, 1)
    q[1:] *= np.cumprod(flip, axis=0)
    return q.astype("f")


def match_trail_hand(stage):
    """Match the bare hand to the darker wrist without modifying the shared club."""
    from pxr import Gf

    skin = stage.GetAttributeAtPath("/Golfer/Looks/Skin/Map.inputs:file")
    if skin and skin.Get() and Path(skin.Get().path).name == "coral.png":
        # Approximate median sRGB of the distal 110 mm of the forearm,
        # converted to linear albedo with the body texture multiplier.
        channel = np.array([101.0, 62.0, 42.0]) / 255.0
        albedo = ((channel + 0.055) / 1.055) ** 2.4 * [1.24, 1.18, 1.10]
        trail = stage.GetAttributeAtPath(
            "/Equipment/Looks/Skin/Surface.inputs:diffuseColor"
        )
        if not trail:
            raise ValueError("Missing trail hand material")
        trail.Set(Gf.Vec3f(*albedo.tolist()))


def write(path, model, tool, fps, body, world, center, axes):
    from pxr import Gf, Usd, UsdGeom, UsdSkel, Vt

    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    stage = Usd.Stage.CreateInMemory()
    stage.SetStartTimeCode(0)
    stage.SetEndTimeCode(len(world) - 1)
    stage.SetTimeCodesPerSecond(fps)
    stage.SetFramesPerSecond(fps)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.y)
    UsdGeom.SetStageMetersPerUnit(stage, 1.0)
    golfer = UsdSkel.Root.Define(stage, "/Golfer")
    golfer.GetPrim().GetReferences().AddReference(str(model.resolve()))
    equipment = UsdGeom.Xform.Define(stage, "/Equipment")
    equipment.GetPrim().GetReferences().AddReference(str(tool.resolve()))
    match_trail_hand(stage)
    xyz = equipment.AddTranslateOp()
    orient = equipment.AddOrientOp()
    anim = UsdSkel.Animation.Define(stage, "/Golfer/ClubAnimation")
    anim.CreateJointsAttr(_joints())
    anim.CreateScalesAttr(Vt.Vec3hArray(len(_PARENT), Gf.Vec3h(1)))
    tr = anim.CreateTranslationsAttr()
    rot = anim.CreateRotationsAttr()
    sk = stage.GetPrimAtPath("/Golfer/Skeleton")
    UsdSkel.BindingAPI.Apply(sk).CreateAnimationSourceRel().SetTargets([anim.GetPath()])
    local = world.copy()
    local[:, 1:] = world[:, _PARENT[1:]].swapaxes(-1, -2) @ world[:, 1:]
    qr = quaternions(local)
    qc = quaternions(axes)
    offset = _OFFSET.astype("f")
    for i in range(len(world)):
        offset[0] = body[i, 0]
        tr.Set(Vt.Vec3fArray.FromNumpy(offset), i)
        rot.Set(Vt.QuatfArray.FromNumpy(qr[i]), i)
        xyz.Set(Gf.Vec3d(*center[i].tolist()), i)
        a, b, c, w = qc[i].tolist()
        orient.Set(Gf.Quatf(w, a, b, c), i)
    # Rebase only the reference arcs. The two scene roots travel together.
    from pxr import Sdf

    layer = Sdf.Layer.CreateAnonymous()
    layer.TransferContent(stage.GetRootLayer())
    for prim, asset in [("/Golfer", model), ("/Equipment", tool)]:
        layer.GetPrimAtPath(prim).referenceList.prependedItems = [
            Sdf.Reference(os.path.relpath(asset, path.parent))
        ]
    if not layer.Export(str(path)):
        raise OSError(path)


def build(motions, labels, cameras, observations, output):
    assets = output / "assets"
    target = output / "animated"
    heads = {}
    results = []
    labels = list(labels)
    if not labels or len({r["id"] for r in labels}) != len(labels):
        raise ValueError("Empty or repeated selection")
    for row in labels:
        k = row["id"]
        if len(k) not in (4, 5) or k[0] not in ("G", "H") or not k[1:].isdigit():
            raise ValueError("Invalid motion ID")
        lefty = row["hand"] == "L"
        suffix = "L" if lefty else "R"
        club = row["model"]
        if (
            club not in CLUBS.values()
            or row["variant"] not in ("pine", "coral", "blue")
            or row["hand"] not in ("L", "R")
        ):
            raise ValueError("Unknown asset")
        model = assets / (row["variant"] + "_" + suffix + ".usdc")
        tool = assets / (club + "_" + suffix + ".usdc")
        if tool not in heads:
            heads[tool] = head_vertices(tool)
        p, rot = read_body(motions / (k + ".usdc"))
        fps = float(row["fps"])
        if len(p) != int(row["frames"]):
            raise ValueError("Wrong frame count")
        ev = [int(n) for n in row["events"].split()] or None
        args = solve(
            p,
            rot,
            int(row["top_key"]),
            int(row["impact_key"]),
            fps,
            club,
            lefty,
            cameras[k],
            observations[k],
            heads[tool],
            ev,
            [int(i) for i in row.get("review_keys", "").split()],
            [int(i) for i in row.get("recheck_keys", "").split()],
            detail_keys=[int(i) for i in row.get("detail_keys", "").split()],
            detail_asset=model,
            smooth=float(row.get("smooth", 0)),
            elbow_smooth=float(row.get("elbow_smooth", 0)),
            address_backoff_mm=float(row.get("address_backoff_mm", 0)),
        )
        body, world, center, axes, report = args
        if not np.isfinite(axes).all() or report["max_grip_gap_mm"] > 0.1:
            raise ValueError(f"Invalid grip for {k}")
        write(target / (k + ".usdc"), model, tool, fps, body, world, center, axes)
        results.append(dict(**row, **report, clearance="private_review"))
    with (output / "index.csv").open("w", newline="") as f:
        w = csv.DictWriter(f, results[0].keys())
        w.writeheader()
        w.writerows(results)
    return results


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ["motions", "labels", "cameras", "observations", "output"]:
        parser.add_argument(name, type=Path)
    a = parser.parse_args()
    with a.labels.open(newline="") as f:
        labels = list(csv.DictReader(f))
    print(
        len(
            build(
                a.motions,
                labels,
                json.loads(a.cameras.read_text()),
                json.loads(a.observations.read_text()),
                a.output,
            )
        )
    )
