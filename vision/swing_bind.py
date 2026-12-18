"""Fit the study's meshes to the bare 69-joint iron skeleton.

    python -m vision.swing_bind Study

Keep Fitted.usdc beside Rig.usdc and the assets directory. The overlay
references the exact skeleton and motion. Each digit has separate, editable
linear blend weights. The sustained closed grip is verified against the
original rigid hands. A temporary joint edit also tests independent movement
without changing the delivered clip.
"""

import argparse
import json
import uuid
from pathlib import Path

import numpy as np

from vision.video_club_validate import fk, norm, require

_HANDS = {"Lead": "Lead", "GloveTab": "Lead", "Trail": "Trail", "TrailNail": "Trail"}


def influences(points, xyz, parents, sigma=0.004):
    """Blend nearby phalanges by distance and position along each segment."""
    points, xyz, parents = np.asarray(points), np.asarray(xyz), np.asarray(parents)
    require(
        xyz.shape == (25, 3)
        and points.ndim == 2
        and points.shape[1] == 3
        and len(points)
        and parents.shape == (25,)
        and parents.dtype.kind == "i"
        and parents[0] == -1
        and np.all((parents[1:] >= 0) & (parents[1:] < np.arange(1, 25)))
        and np.isfinite(points).all()
        and np.isfinite(xyz).all()
        and np.isfinite(sigma)
        and sigma > 0,
        "invalid hand geometry",
    )
    p = parents[1:]
    start = xyz[p]
    vec = xyz[1:] - start
    length2 = np.sum(vec**2, axis=1)
    require(length2.min() > 1e-12, "collapsed finger")
    indices = np.empty((len(points), 4), dtype="i")
    weights = np.empty((len(points), 4), dtype="f")
    for k in range(0, len(points), 2048):
        batch = slice(k, k + 2048)
        offset = points[batch, None] - start
        t = np.clip(np.einsum("bni,ni->bn", offset, vec) / length2, 0, 1)
        d2 = np.sum((offset - t[:, :, None] * vec) ** 2, axis=2)
        affinity = np.exp(-(d2 - d2.min(axis=1, keepdims=True)) / (2 * sigma**2))
        # A segment moves with its proximal joint. Blend across the distal
        # knuckle near the end to avoid letting it move the whole phalanx.
        blend = np.clip((t - 0.55) / 0.45, 0, 1)
        blend = blend**2 * (3 - 2 * blend)
        score = np.zeros((len(offset), 25))
        score[:, 1:] = affinity * blend
        for j, parent in enumerate(p):
            score[:, parent] += affinity[:, j] * (1 - blend[:, j])
        ids = np.argsort(-score, axis=1)[:, :4]
        w = np.take_along_axis(score, ids, axis=1)
        indices[batch] = ids
        weights[batch] = w / w.sum(axis=1, keepdims=True)
    return indices, weights


def compose(path, hand):
    from pxr import Gf, Sdf, Usd, UsdGeom, UsdSkel, Vt

    stage = Usd.Stage.CreateNew(str(path))
    rig = Usd.Stage.Open(str(path.parent / "Rig.usdc"))
    stage.SetStartTimeCode(rig.GetStartTimeCode())
    stage.SetEndTimeCode(rig.GetEndTimeCode())
    stage.SetFramesPerSecond(rig.GetFramesPerSecond())
    stage.SetTimeCodesPerSecond(rig.GetTimeCodesPerSecond())
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    UsdGeom.SetStageUpAxis(stage, "Y")
    root = UsdSkel.Root.Define(stage, "/Rig").GetPrim()
    stage.SetDefaultPrim(root)
    # Only the stronger bare rig supplies the skeleton and animation.
    root.GetReferences().SetReferences(
        [Sdf.Reference("./Rig.usdc"), Sdf.Reference("./assets/blue_R.usdc")]
    )
    for p in root.GetChildren():
        if p.IsA(UsdGeom.Points) or p.IsA(UsdGeom.BasisCurves):
            p.SetActive(False)
    club = stage.GetPrimAtPath("/Rig/Equipment")
    for p in club.GetChildren():
        p.SetActive(False)
    for name, exclude in (
        ("/Rig/Equipment/Iron", ["Hands"]),
        ("/Rig/Gloves", ["Shaft", "Head"]),
    ):
        obj = stage.OverridePrim(name)
        obj.GetReferences().AddReference("./assets/7i_R.usdc")
        for child in exclude:
            obj.GetChild(child).SetActive(False)
    sk = UsdSkel.Skeleton.Get(stage, "/Rig/Skeleton")
    names = list(sk.GetJointNamesAttr().Get())
    bind = np.array(sk.GetBindTransformsAttr().Get())
    require(len(names) == 69, "expected the complete skeleton")
    # UsdSkel traversal prunes typeless intermediate prims in the club asset.
    group = UsdGeom.Scope.Define(stage, "/Rig/Gloves/Hands")
    for prim in group.GetPrim().GetChildren():
        side = _HANDS[prim.GetName()]
        base, wrist = (0, 8) if side == "Lead" else (25, 12)
        pts = np.asarray(UsdGeom.Mesh(prim).GetPointsAttr().Get(), float)
        xyz = np.asarray(hand["xyz_m"][base : base + 25], float)
        parents = np.r_[-1, np.array(hand["parents"][base + 1 : base + 25]) - base]
        ids = np.array(
            [wrist] + [names.index(n) for n in hand["names"][base + 1 : base + 25]],
            dtype="i",
        )
        # Grip-local mesh points must first map into the T-pose wrist bind.
        geom = bind[wrist].copy()
        geom[3, :3] -= xyz[0] @ geom[:3, :3]
        require(
            np.allclose(
                xyz @ geom[:3, :3] + geom[3, :3], bind[ids, 3, :3], atol=1e-7, rtol=0
            ),
            "finger definitions changed, rebuild Rig.usdc",
        )
        idx, w = influences(pts, xyz, parents)
        if prim.GetName() == side:
            require(len(np.unique(idx[w > 1e-4])) == 25, "missing joint influences")
        binding = UsdSkel.BindingAPI.Apply(prim)
        binding.CreateSkeletonRel().SetTargets([sk.GetPath()])
        binding.CreateGeomBindTransformAttr(Gf.Matrix4d(geom.tolist()))
        binding.CreateJointIndicesPrimvar(False, 4).Set(
            Vt.IntArray.FromNumpy(ids[idx].ravel())
        )
        binding.CreateJointWeightsPrimvar(False, 4).Set(
            Vt.FloatArray.FromNumpy(w.ravel())
        )
    stage.GetRootLayer().Save()


def skin(query, rest, bones, t):
    from pxr import Vt

    posed = Vt.Vec3fArray(rest)
    require(query.ComputeSkinnedPoints(bones, posed, t), "USD skinning failed")
    return np.asarray(posed)


def validate(path, hand):
    """Exercise the real USD deformation path, including a disposable pose edit."""
    from pxr import Gf, Usd, UsdGeom, UsdSkel

    stage = Usd.Stage.Open(str(path))
    source = Usd.Stage.Open(str(path.parent / "animated" / "Iron.usdc"))
    times = list(range(int(stage.GetEndTimeCode()) + 1))
    _, original, ref, _, _, _ = fk(source, "/Golfer", "ClubAnimation", times)
    cache = UsdSkel.Cache()
    cache.Populate(UsdSkel.Root.Get(stage, "/Rig"), Usd.PrimDefaultPredicate)
    query = cache.GetSkelQuery(UsdSkel.Skeleton.Get(stage, "/Rig/Skeleton"))
    club = UsdGeom.Xform.Get(source, "/Equipment")
    body = []
    hands = []
    for prim in stage.Traverse():
        if not prim.IsA(UsdGeom.Mesh):
            continue
        name = str(prim.GetPath())
        if name.startswith("/Rig/Equipment/"):
            continue
        mesh = UsdGeom.Mesh(prim)
        rest = mesh.GetPointsAttr().Get()
        sample = np.linspace(0, len(rest) - 1, min(len(rest), 160), dtype=int)
        binding = cache.GetSkinningQuery(prim)
        require(binding, f"missing skin binding at {name}")
        if name.startswith("/Rig/Gloves/"):
            base = source.GetPrimAtPath("/Equipment/Hands/" + prim.GetName())
            require(
                np.array_equal(rest, UsdGeom.Mesh(base).GetPointsAttr().Get()),
                "changed hand mesh",
            )
            hands.append((prim.GetName(), binding, rest, sample))
        else:
            base = source.GetPrimAtPath("/Golfer/" + prim.GetName())
            require(
                np.array_equal(rest, UsdGeom.Mesh(base).GetPointsAttr().Get()),
                "changed body mesh",
            )
            body.append((binding, original.GetSkinningQuery(base), rest, sample))
    require(
        body and {"Lead", "Trail"} <= {h[0] for h in hands}, "incomplete fitted scene"
    )
    body_gap = hand_gap = 0.0
    for t in times:
        bones = query.ComputeSkinningTransforms(t)
        expected = ref.ComputeSkinningTransforms(t)
        for bind, src, rest, ids in body:
            a = skin(bind, rest, bones, t)[ids]
            b = skin(src, rest, expected, t)[ids]
            body_gap = np.maximum(body_gap, norm(a - b).max())
        m = np.asarray(club.GetLocalTransformation(t))
        for _, bind, rest, ids in hands:
            a = skin(bind, rest, bones, t)[ids]
            b = np.asarray(rest)[ids] @ m[:3, :3] + m[3, :3]
            hand_gap = np.maximum(hand_gap, norm(a - b).max())
    require(body_gap < 2e-6 and hand_gap < 4e-6, "skin does not reproduce the source")

    before = query.ComputeSkinningTransforms(0)
    anim = UsdSkel.Animation.Get(stage, "/Rig/Animation")
    attr = anim.GetRotationsAttr()
    names = list(UsdSkel.Skeleton.Get(stage, "/Rig/Skeleton").GetJointNamesAttr().Get())
    movement = {}
    # Temporary edits live only in the USD session layer. Start each test
    # from the unmodified animation, including for the opposite hand.
    for edited, idx in (("Lead", 6), ("Trail", 31)):
        with Usd.EditContext(stage, stage.GetSessionLayer()):
            values = attr.Get(0)
            joint = names.index(hand["names"][idx])
            theta = np.deg2rad(15) / 2
            values[joint] = values[joint] * Gf.Quatf(np.cos(theta), 0, 0, np.sin(theta))
            attr.Set(values, 0)
            # A new query resolves the stronger animation samples.
            test_cache = UsdSkel.Cache()
            test_cache.Populate(
                UsdSkel.Root.Get(stage, "/Rig"), Usd.PrimDefaultPredicate
            )
            after = test_cache.GetSkelQuery(
                UsdSkel.Skeleton.Get(stage, "/Rig/Skeleton")
            ).ComputeSkinningTransforms(0)
            for side, bind, rest, _ in hands:
                delta = norm(skin(bind, rest, before, 0) - skin(bind, rest, after, 0))
                if edited == side:
                    require(delta.max() > 0.001, "unresponsive knuckle")
                    movement[side] = float(delta.max())
                elif edited != _HANDS[side]:
                    require(delta.max() < 1e-7, "cross-hand influence")
        stage.GetSessionLayer().Clear()
    return dict(
        keys=len(times),
        body_meshes=len(body),
        hand_meshes=len(hands),
        sampled_vertices_per_key=sum(len(item[-1]) for item in body + hands),
        max_body_gap_m=float(body_gap),
        max_hand_gap_m=float(hand_gap),
        test_knuckle_max_motion_m=movement,
    )


def export(study):
    study = Path(study).resolve()
    hand = json.loads((study / "hand_frame.json").read_text())
    path = study / (".fit-" + uuid.uuid4().hex + ".usdc")
    try:
        compose(path, hand)
        path.chmod(0o600)
        results = validate(path, hand)
        path.replace(study / "Fitted.usdc")
        return results
    finally:
        path.unlink(missing_ok=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("study", type=Path)
    print(json.dumps(export(parser.parse_args().study), indent=2))
