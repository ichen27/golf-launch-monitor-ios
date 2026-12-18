"""Export a standalone bare OpenUSD skeleton for the private iron study.

    python -m vision.swing_skeleton Study

The 21 source channels keep their original indices and local transforms.
LeftHand and RightHand are the wrist sockets. Each holds five articulating
chains in an authored, closed grip. The finger angles are constant in wrist
space. They are not observations of independent finger movement. +X points
toward the next finger joint, +Z tracks the bend axis, and tips inherit the
last segment's orientation. Matrices below use USD row-vector conventions.

Rig.usdc contains the editable skeleton and animation, a rigid club, and
sampled point/line guides for viewing the original clip without a mesh.
Regenerate or hide the guides when editing animation channels.
"""

import argparse
import json
import re
import tempfile
from pathlib import Path

import numpy as np

from vision.video_club_export import quaternions
from vision.video_club_validate import fk, norm, require, rigid
from vision.video_swing_bind import _joints
from vision.video_swing_rig import _NAMES, _PARENT


def hand_frames(hand):
    """Return 50 grip-space frames with their parents, reusing both wrists."""
    names, parents = hand["names"], hand["parents"]
    xyz = np.asarray(hand["xyz_m"], float)
    roles = hand["role"]
    require(
        len(names) == len(parents) == len(roles) == 50
        and xyz.shape == (50, 3)
        and np.isfinite(xyz).all()
        and len(set(names)) == len(names)
        and not set(names).intersection(_NAMES)
        and all(re.fullmatch(r"[A-Za-z_][A-Za-z_0-9]*", n) for n in names),
        "invalid hand positions or joint names",
    )
    children = [[] for _ in names]
    for i, p in enumerate(parents):
        root = i // 25 * 25
        require(
            type(p) is int
            and (
                (i == root and p == -1 and roles[i] == "wrist")
                or (root <= p < i and roles[i] != "wrist")
            ),
            "expected topologically ordered hand parents",
        )
        if p >= 0:
            children[p].append(i)
    frames = np.tile(np.eye(4), (50, 1, 1))
    frames[:, 3, :3] = xyz
    for root in (0, 25):
        require(len(children[root]) == 5, "expected five digits per wrist")
        lengths = []
        for base in children[root]:
            chain = [base]
            while children[chain[-1]]:
                successor = children[chain[-1]]
                require(len(successor) == 1, "branched finger")
                chain.append(successor[0])
            require(roles[chain[-1]] == "tip", "missing fingertip")
            lengths.append(len(chain))
            bones = np.diff(xyz[chain], axis=0)
            require(
                norm(xyz[base] - xyz[root]) > 1e-6 and np.all(norm(bones) > 1e-6),
                "zero length bone",
            )
            axes = bones / norm(bones)[:, None]
            # Start with the strongest bend in the digit, then transport
            # the normal continuously along the chain, even at straight IPs.
            bends = np.cross(axes[:-1], axes[1:])
            require(len(bends) > 0, "incomplete finger")
            z = bends[np.argmax(norm(bends))]
            for i, x in zip(chain[:-1], axes, strict=True):
                y = np.cross(z, x)
                if norm(y) < 1e-6:
                    y = np.cross(np.eye(3)[np.argmin(abs(x))], x)
                y /= norm(y)
                z = np.cross(x, y)
                frames[i, :3, :3] = [x, y, z]
            frames[chain[-1], :3, :3] = frames[chain[-2], :3, :3]
        require(sorted(lengths) == [4, 5, 5, 5, 5], "expected a thumb and four fingers")
    rigid(frames)
    return frames


def skeleton(stage, source, hand, times):
    """Append the 48 wrist-relative finger channels in topological order."""
    from pxr import Gf, Sdf, UsdSkel, Vt

    frames = hand_frames(hand)
    original = UsdSkel.Skeleton.Get(source, "/Golfer/Skeleton")
    clip = UsdSkel.Animation.Get(source, "/Golfer/ClubAnimation")
    joints = _joints()
    require(list(original.GetJointsAttr().Get()) == joints, "unexpected body hierarchy")
    parents = _PARENT.tolist()
    rest = list(np.asarray(original.GetRestTransformsAttr().Get()))
    bind = list(np.asarray(original.GetBindTransformsAttr().Get()))
    finger_ids = []
    for i, p in enumerate(hand["parents"]):
        if p == -1:
            finger_ids.append(8 if i == 0 else 12)
            continue
        parent = finger_ids[p]
        finger_ids.append(len(joints))
        parents.append(parent)
        joints.append(joints[parent] + "/" + hand["names"][i])
        local = frames[i] @ np.linalg.inv(frames[p])
        rest.append(local)
        bind.append(local @ bind[parent])

    sk = UsdSkel.Skeleton.Define(stage, "/Rig/Skeleton")
    sk.CreateJointsAttr(joints)
    sk.CreateJointNamesAttr([j.split("/")[-1] for j in joints])
    rest = np.array(rest)
    sk.CreateRestTransformsAttr(Vt.Matrix4dArray.FromNumpy(rest))
    sk.CreateBindTransformsAttr(Vt.Matrix4dArray.FromNumpy(np.array(bind)))
    sk.GetPrim().CreateAttribute(
        "rig:boneLengthsM", Sdf.ValueTypeNames.DoubleArray
    ).Set(Vt.DoubleArray.FromNumpy(np.r_[0.0, norm(rest[1:, 3, :3])]))
    # Suppress the viewport's generic bone pyramids in favor of thin guides.
    sk.CreateVisibilityAttr("invisible")
    anim = UsdSkel.Animation.Define(stage, "/Rig/Animation")
    anim.CreateJointsAttr(joints)
    anim.CreateScalesAttr(Vt.Vec3hArray(len(joints), Gf.Vec3h(1)))
    UsdSkel.BindingAPI.Apply(sk.GetPrim()).CreateAnimationSourceRel().SetTargets(
        [anim.GetPath()]
    )
    n = len(_NAMES)
    q = quaternions(rest[None, n:, :3, :3].swapaxes(-1, -2))[0]
    offsets = rest[n:, 3, :3].astype("f")
    tr, rot = anim.CreateTranslationsAttr(), anim.CreateRotationsAttr()
    for t in times:
        translation = np.vstack(
            (np.asarray(clip.GetTranslationsAttr().Get(t)), offsets)
        )
        rotation = np.vstack((np.asarray(clip.GetRotationsAttr().Get(t)), q))
        tr.Set(Vt.Vec3fArray.FromNumpy(translation), t)
        rot.Set(Vt.QuatfArray.FromNumpy(rotation), t)
    tr.Set(tr.Get(0))
    rot.Set(rot.Get(0))
    return np.array(parents), np.array(finger_ids)


def guides(stage, path, xyz, color, width, curves=False):
    """Draw either individual joints or a sequence of independent line segments."""
    from pxr import UsdGeom, Vt

    if curves:
        geo = UsdGeom.BasisCurves.Define(stage, path)
        geo.CreateTypeAttr("linear")
        geo.CreateWrapAttr("nonperiodic")
        geo.CreateCurveVertexCountsAttr([2] * (xyz.shape[-2] // 2))
    else:
        geo = UsdGeom.Points.Define(stage, path)
    geo.CreateWidthsAttr([width])
    geo.SetWidthsInterpolation("constant")
    geo.CreateDisplayColorAttr([color])
    attr = geo.CreatePointsAttr()
    if xyz.ndim == 2:
        attr.Set(Vt.Vec3fArray.FromNumpy(np.ascontiguousarray(xyz, dtype="f")))
    else:
        for t, row in enumerate(np.ascontiguousarray(xyz, dtype="f")):
            attr.Set(Vt.Vec3fArray.FromNumpy(row), t)
        attr.Set(attr.Get(0))
    return geo


def equipment(stage, source, times):
    """Use actual shaft limits and score lines for a rigid stick model."""
    from pxr import Sdf, UsdGeom

    club = UsdGeom.Xform.Define(stage, "/Rig/Equipment")
    src = UsdGeom.Xform.Get(source, "/Equipment")
    require(src.GetTimeSamples() == times, "club and body clocks differ")
    tr, rot = club.AddTranslateOp(), club.AddOrientOp()
    for t in times:
        tr.Set(src.GetPrim().GetAttribute("xformOp:translate").Get(t), t)
        rot.Set(src.GetPrim().GetAttribute("xformOp:orient").Get(t), t)

    tr.Set(tr.Get(0))
    rot.Set(rot.Get(0))

    def vertices(path):
        mesh = UsdGeom.Mesh.Get(source, "/Equipment/" + path)
        require(
            mesh and not mesh.GetPointsAttr().GetTimeSamples(),
            "expected fixed club parts",
        )
        return np.asarray(mesh.GetPointsAttr().Get(), float)

    butt = [0, 0, vertices("Shaft/Butt")[:, 2].max()]
    grip = [0, 0, vertices("Shaft/Grip")[:, 2].min()]
    hosel = [0, 0, vertices("Shaft/Hosel")[:, 2].min()]
    grooves = vertices("Head/Grooves")
    # Four vertices per score line. The central witness matches swing_orbit.
    require(len(grooves) >= 8 and len(grooves) % 4 == 0, "missing iron score lines")
    a, b, c, d = grooves[[0, 1, -3, -4]]
    face = grooves.mean(0)
    path = "/Rig/Equipment/"
    guides(
        stage, path + "Grip", np.array([butt, grip]), (0.17, 0.35, 0.43), 0.020, True
    )
    guides(
        stage, path + "Shaft", np.array([grip, hosel]), (0.76, 0.82, 0.92), 0.009, True
    )
    guides(
        stage,
        path + "Clubhead",
        np.array([hosel, b, b, a, a, d, d, c, c, b]),
        (1, 0.56, 0.13),
        0.007,
        True,
    )
    marks = guides(
        stage,
        path + "Landmarks",
        np.array([butt, [0, 0, 0], grip, hosel, a, b, c, d, face]),
        (1, 0.67, 0.12),
        0.012,
    )
    marks.GetPrim().CreateAttribute("rig:labels", Sdf.ValueTypeNames.TokenArray).Set(
        [
            "Butt",
            "GripOrigin",
            "GripEnd",
            "Hosel",
            "ToeLow",
            "HeelLow",
            "HeelHigh",
            "ToeHigh",
            "FaceCenter",
        ]
    )
    matrices = np.array([src.GetLocalTransformation(t) for t in times])
    rigid(matrices)
    return matrices


def validate(path, body, matrices, hand, finger_ids):
    """Reopen the serialized USD and compare every key through UsdSkel FK."""
    from pxr import Usd, UsdGeom, UsdSkel

    stage = Usd.Stage.Open(str(path))
    cache = UsdSkel.Cache()
    cache.Populate(UsdSkel.Root.Get(stage, "/Rig"), Usd.PrimDefaultPredicate)
    sk = UsdSkel.Skeleton.Get(stage, "/Rig/Skeleton")
    query = cache.GetSkelQuery(sk)
    require(query and query.HasRestPose() and query.HasBindPose(), "missing rig poses")
    parents = np.array(query.GetTopology().GetParentIndices())
    rest, bind = (
        np.array(sk.GetRestTransformsAttr().Get()),
        np.array(sk.GetBindTransformsAttr().Get()),
    )
    rigid(rest)
    rigid(bind)
    require(
        np.allclose(rest[1:] @ bind[parents[1:]], bind[1:], atol=1e-8, rtol=0),
        "invalid bind pose",
    )
    times = range(len(body))
    actual = np.stack([np.asarray(query.ComputeJointSkelTransforms(t)) for t in times])
    rigid(actual)
    club = UsdGeom.Xform.Get(stage, "/Rig/Equipment")
    equipment_error = np.max(
        abs(np.array([club.GetLocalTransformation(t) for t in times]) - matrices)
    )
    body_error = np.max(abs(actual[:, : len(_NAMES)] - body))
    target = hand_frames(hand) @ matrices[:, None]
    hand_error = norm(actual[:, finger_ids, 3, :3] - target[:, :, 3, :3]).max()
    axes_error = np.max(abs(actual[:, finger_ids, :3, :3] - target[:, :, :3, :3]))
    require(equipment_error < 1e-9 and body_error < 1e-7, "body or club motion changed")
    require(
        hand_error < 3e-6 and axes_error < 4e-6,
        "finger FK or wrist attachment mismatch",
    )
    return dict(
        keys=len(body),
        joints=len(parents),
        max_body_error=float(body_error),
        max_hand_gap_m=float(hand_error),
        max_hand_axis_error=float(axes_error),
        max_club_error=float(equipment_error),
    )


def export(study):
    from pxr import Usd, UsdGeom, UsdSkel

    study = Path(study)
    hand = json.loads((study / "hand_frame.json").read_text())
    source = Usd.Stage.Open(str(study / "animated" / "Iron.usdc"))
    fps = source.GetTimeCodesPerSecond()
    require(
        source.GetStartTimeCode() == 0
        and source.GetFramesPerSecond() == fps
        and fps > 0
        and UsdGeom.GetStageUpAxis(source) == "Y"
        and UsdGeom.GetStageMetersPerUnit(source) == 1,
        "expected Y-up metres and a single body clock",
    )
    times = list(range(int(source.GetEndTimeCode()) + 1))
    _, _, _, body, _, _ = fk(source, "/Golfer", "ClubAnimation", times)
    stage = Usd.Stage.CreateInMemory()
    stage.SetDefaultPrim(UsdSkel.Root.Define(stage, "/Rig").GetPrim())
    stage.SetStartTimeCode(0)
    stage.SetEndTimeCode(times[-1])
    stage.SetTimeCodesPerSecond(fps)
    stage.SetFramesPerSecond(fps)
    UsdGeom.SetStageUpAxis(stage, "Y")
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    parents, finger_ids = skeleton(stage, source, hand, times)
    matrices = equipment(stage, source, times)
    hands = np.array(hand["xyz_m"]) @ matrices[:, :3, :3] + matrices[:, None, 3, :3]
    xyz = np.concatenate(
        (body[:, :, 3, :3], hands[:, finger_ids >= len(_NAMES)]), axis=1
    )
    for name, ids, color, w in (
        ("Body", np.arange(len(_NAMES)), (0.27, 0.81, 0.91), 0.014),
        ("Lead", finger_ids[1:25], (0.45, 0.92, 0.65), 0.0035),
        ("Trail", finger_ids[26:], (1, 0.56, 0.28), 0.0035),
    ):
        end = ids[ids != 0]
        pairs = np.stack([parents[end], end], axis=1).ravel()
        guides(stage, "/Rig/" + name + "Bones", xyz[:, pairs], color, w, True)
        guides(
            stage,
            "/Rig/" + name + "Joints",
            xyz[:, ids],
            np.sqrt(color).tolist(),
            w * 2,
        )
    # Never replace a verified clip if a new hand pose fails to mate.
    with tempfile.TemporaryDirectory(dir=study) as tmp:
        path = Path(tmp) / "Rig.usdc"
        if not stage.GetRootLayer().Export(str(path)):
            raise OSError(path)
        path.chmod(0o600)
        report = validate(path, body, matrices, hand, finger_ids)
        path.replace(study / "Rig.usdc")
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("study", type=Path)
    print(json.dumps(export(parser.parse_args().study), indent=2))
