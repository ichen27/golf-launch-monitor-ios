"""Bind a Dimple swing to an already rigged OpenUSD character.

    python -m vision.video_swing_bind character.usdc H015.usdc animated.usdc

Keep the character and its assets with the overlay. The motion is copied into
the overlay and can be moved separately. A supported character has one
editable 21-joint skeleton under a SkelRoot, in Y-up metres, using the
exporter's joint paths, order, unrotated axes and T-pose bone directions.
Bone lengths can differ. Hips are absolute, so a ground-height bind pelvis
is not added a second time. Changing proportions may introduce foot slide or
wrist gaps. No skin weights, IK, finger motion, or club motion are generated.
"""

import argparse
import os
from pathlib import Path

import numpy as np

from vision.video_swing_rig import _NAMES, _OFFSET, _PARENT


def _joints():
    paths = []
    for name, parent in zip(_NAMES, _PARENT, strict=True):
        paths.append(f"{paths[parent]}/{name}" if parent >= 0 else name)
    return paths


def _rest(skeleton):
    if not skeleton or list(skeleton.GetJointsAttr().Get() or []) != _joints():
        raise ValueError("Incompatible skeleton topology or joint order")
    rest = np.asarray(skeleton.GetRestTransformsAttr().Get(), dtype=float)
    bind = np.asarray(skeleton.GetBindTransformsAttr().Get(), dtype=float)
    expected = np.tile(np.eye(4), (len(_NAMES), 1, 1))
    if (
        rest.shape != expected.shape
        or bind.shape != rest.shape
        or not np.isfinite(rest).all()
    ):
        raise ValueError("Missing or malformed rest or bind transforms")
    offsets = rest[:, 3, :3].copy()
    expected[:, 3, :3] = offsets
    if not np.allclose(rest, expected, atol=1e-6, rtol=0):
        raise ValueError("Incompatible rest rotations, scales or shear")
    for j, parent in enumerate(_PARENT[1:], 1):
        expected[j, 3, :3] += expected[parent, 3, :3]
    if not np.allclose(bind, expected, atol=1e-5, rtol=0):
        raise ValueError("Bind transforms must match the T-pose rest hierarchy")

    def directions(v):
        return v / np.maximum(np.linalg.norm(v, axis=1, keepdims=True), 1e-10)

    if not np.allclose(directions(offsets[1:]), directions(_OFFSET[1:]), atol=1e-5):
        raise ValueError("Incompatible T-pose bone directions")
    return offsets


def _legs(offsets):
    # Average hip-to-knee plus knee-to-ankle distance over the two legs.
    return (
        sum(
            np.linalg.norm(offsets[_NAMES.index(side + name)])
            for side in ("Left", "Right")
            for name in ("Leg", "Foot")
        )
        / 2
    )


def bind_clip(character, motion, output):
    """Create a new USD overlay and return its skeleton path, frame count and scale."""
    from pxr import Sdf, Usd, UsdGeom, UsdSkel, Vt

    character = Path(character).resolve(strict=True)
    motion = Path(motion).resolve(strict=True)
    output = Path(output)
    if output.exists() or output.is_symlink():
        raise FileExistsError(output)
    if output.suffix not in (".usd", ".usda", ".usdc"):
        raise ValueError("Expected a USD output layer")

    source = Usd.Stage.Open(str(motion))
    model = Usd.Stage.Open(str(character))
    for stage in (model, source):
        if (
            UsdGeom.GetStageUpAxis(stage) != "Y"
            or UsdGeom.GetStageMetersPerUnit(stage) != 1
        ):
            raise ValueError("Both stages must use Y-up metres")
    targets = [UsdSkel.Skeleton(p) for p in model.Traverse() if p.IsA(UsdSkel.Skeleton)]
    if len(targets) != 1 or not UsdSkel.Root.Find(targets[0].GetPrim()):
        raise ValueError("Expected one skeleton under a SkelRoot")
    target = targets[0]
    offsets = _rest(target)
    source_offsets = _rest(UsdSkel.Skeleton.Get(source, "/Swing/Skeleton"))
    clip = UsdSkel.Animation.Get(source, "/Swing/Animation")
    if (
        not clip
        or list(clip.GetJointsAttr().Get() or []) != _joints()
        or not np.allclose(source_offsets, _OFFSET)
    ):
        raise ValueError("Expected an exported Dimple animation and skeleton")

    translations, rotations = clip.GetTranslationsAttr(), clip.GetRotationsAttr()
    times = rotations.GetTimeSamples()
    scales = clip.GetScalesAttr()
    if (
        len(times) < 2
        or times != translations.GetTimeSamples()
        or scales.GetNumTimeSamples()
        or not np.array_equal(scales.Get(), np.ones_like(offsets))
    ):
        raise ValueError("Expected matching TR samples and constant unit scales")

    ratio = _legs(offsets) / _legs(source_offsets)
    stage = Usd.Stage.CreateInMemory()
    layer = stage.GetRootLayer()
    layer.subLayerPaths.append(str(character))
    if model.GetDefaultPrim():
        stage.SetDefaultPrim(stage.GetPrimAtPath(model.GetDefaultPrim().GetPath()))
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.y)
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    stage.SetTimeCodesPerSecond(source.GetTimeCodesPerSecond())
    stage.SetFramesPerSecond(source.GetFramesPerSecond())
    stage.SetStartTimeCode(times[0])
    stage.SetEndTimeCode(times[-1])

    path = target.GetPath()
    anim_path = path.GetParentPath().AppendChild("DimpleSwingAnimation")
    if model.GetPrimAtPath(anim_path):
        raise ValueError(f"Character already uses {anim_path}")
    anim = UsdSkel.Animation.Define(stage, anim_path)
    anim.CreateJointsAttr(_joints())
    anim.CreateScalesAttr(scales.Get())
    out_t, out_r = anim.CreateTranslationsAttr(), anim.CreateRotationsAttr()
    for time in times:
        positions = np.asarray(translations.Get(time))
        quats = rotations.Get(time)
        q = np.asarray(quats)
        if (
            positions.shape != offsets.shape
            or not np.isfinite(positions).all()
            or not np.allclose(positions[1:], source_offsets[1:])
            or q.shape != (len(_NAMES), 4)
            or not np.allclose(np.linalg.norm(q, axis=1), 1, atol=1e-5)
        ):
            raise ValueError(f"Invalid Dimple animation sample at {time}")
        offsets[0] = ratio * positions[0]
        out_t.Set(Vt.Vec3fArray.FromNumpy(offsets.astype("f")), time)
        out_r.Set(quats, time)
    binding = UsdSkel.BindingAPI.Apply(stage.GetPrimAtPath(path))
    binding.CreateAnimationSourceRel().SetTargets([anim_path])

    # Make the dependency relocatable without resolving it against the cwd.
    overlay = Sdf.Layer.CreateAnonymous()
    overlay.TransferContent(layer)
    overlay.subLayerPaths = [os.path.relpath(character, output.parent.resolve())]
    if not overlay.Export(str(output)):
        raise OSError(f"Could not write {output}")
    return dict(skeleton=str(path), frames=len(times), root_scale=float(ratio))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for argument in ("character", "motion", "output"):
        parser.add_argument(argument, type=Path)
    args = parser.parse_args()
    print(bind_clip(args.character, args.motion, args.output))
