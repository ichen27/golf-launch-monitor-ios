"""Recover the right-handed 7i delivery from the composed fairway, in SI.

World X is downrange, negative Y is right, Z is up. Angles are in degrees.
Use the actual face material point at contact and a symmetric one-key
difference on each side. This smooths a velocity discontinuity in the
keyframed rig. It is not an independent measurement of pre-impact velocity.
"""

import argparse
import json
from pathlib import Path

import numpy as np

from .video_club_assets import _face

PLAYER = "/World/Actor/PlayerIron"
# Arc Lab's 7 Iron impact model uses this effective mass. The animated USD
# does not identify inertia or shaft coupling. No extra shaft mass is added.
MASS_KG = 0.266


def _angles(v):
    x, y, z = v
    return float(np.degrees(np.arctan2(-y, x))), float(
        np.degrees(np.arctan2(z, np.hypot(x, y)))
    )


def _transform(points, mat):
    return points @ mat[:3, :3] + mat[3, :3]


def measure(vertices, frames, ball, radius, fps):
    """Measure the contact and carry that fixed point to both adjacent keys."""
    if (
        np.shape(frames) != (3, 4, 4)
        or np.shape(ball) != (3,)
        or not all(np.isfinite(x).all() for x in (vertices, frames, ball, radius, fps))
        or min(radius, fps) <= 0
    ):
        raise ValueError("Invalid geometry or clock")
    center, basis = _face("7i", False)
    ring = vertices[np.abs((vertices - center) @ basis[0]) < 2e-6]
    if len(ring) < 3:
        raise ValueError("Missing iron face")
    _, values, axes = np.linalg.svd(ring - ring.mean(0), full_matrices=False)
    if values[1] < 1e-6:
        raise ValueError("Degenerate iron face")
    normal = axes[-1] * np.sign(axes[-1] @ basis[0])
    rotation = frames[1, :3, :3]
    if not np.allclose(rotation @ rotation.T, np.eye(3), atol=1e-6):
        raise ValueError("Expected rigid club transform")
    local_ball = (ball - frames[1, 3, :3]) @ rotation.T
    distance = normal @ (local_ball - ring.mean(0))
    contact = local_ball - distance * normal
    # The front ring of this iron is convex. Tangency outside it is a miss.
    edges = np.roll(ring, -1, axis=0) - ring
    sides = np.cross(edges, contact - ring) @ normal
    if abs(distance - radius) > 0.0001 or (sides.min() < -1e-9 and sides.max() > 1e-9):
        raise ValueError("Ball is not tangent inside the modeled face")
    points = np.array([_transform(contact, m) for m in frames])
    incoming, outgoing = np.diff(points, axis=0) * fps
    velocity = (incoming + outgoing) / 2
    world_normal = normal @ rotation
    if velocity @ world_normal <= 0:
        raise ValueError("Club is not approaching the ball")
    path, attack = _angles(velocity)
    face, loft = _angles(world_normal)
    _, heel, high = basis @ (contact - center) * 1000
    return dict(
        club_speed_mps=float(np.linalg.norm(velocity)),
        attack_deg=attack,
        path_deg=path,
        face_deg=face,
        dynamic_loft_deg=loft,
        toe_mm=float(-heel),
        high_mm=float(high),
        effective_mass_kg=MASS_KG,
        prior_work_j=0.0,
        contact_residual_mm=float((distance - radius) * 1000),
        contact_world_m=points[1].tolist(),
        face_normal_world=world_normal.tolist(),
        club_velocity_world_mps=velocity.tolist(),
        incoming_interval_mps=float(np.linalg.norm(incoming)),
        outgoing_interval_mps=float(np.linalg.norm(outgoing)),
    )


def _body(stage, keys, fps):
    from pxr import Usd, UsdGeom, UsdSkel

    cache = UsdSkel.Cache()
    root = PLAYER + "/Golfer"
    cache.Populate(UsdSkel.Root.Get(stage, root), Usd.PrimDefaultPredicate)
    skeleton = UsdSkel.Skeleton.Get(stage, root + "/Skeleton")
    q = cache.GetSkelQuery(skeleton)
    names = [str(n).split("/")[-1] for n in q.GetJointOrder()]
    body = np.array(
        [
            np.asarray(q.ComputeJointSkelTransforms(t))
            @ np.asarray(UsdGeom.Xformable(skeleton).ComputeLocalToWorldTransform(t))
            for t in keys
        ]
    )
    result = {}
    for joint in ("Hips", "Chest", "LeftHand", "RightHand"):
        mats = body[:, names.index(joint)]
        vel = (mats[2, 3, :3] - mats[0, 3, :3]) * fps / 2
        rotation = mats[2, :3, :3] @ mats[0, :3, :3].T
        angle = np.arccos(np.clip((np.trace(rotation) - 1) / 2, -1, 1))
        result[joint] = dict(
            position_world_m=mats[1, 3, :3].tolist(),
            velocity_world_mps=vel.tolist(),
            speed_mps=float(np.linalg.norm(vel)),
            angular_speed_deg_s=float(np.degrees(angle) * fps / 2),
        )
    return result


def read_delivery(root):
    from pxr import Usd, UsdGeom

    root = Path(root)
    shot = json.loads((root / "Rig/shot.json").read_text())
    t, fps = shot["impact"], shot["fps"]
    keys = (t - 1, t, t + 1)
    stage = Usd.Stage.Open(str(root / "Fairway/Views.usda"))
    if (
        stage.GetCompositionErrors()
        or stage.GetTimeCodesPerSecond() != fps
        or UsdGeom.GetStageMetersPerUnit(stage) != 1
        or UsdGeom.GetStageUpAxis(stage) != "Z"
        or keys[0] < stage.GetStartTimeCode()
        or keys[2] > stage.GetEndTimeCode()
    ):
        raise ValueError("Invalid fairway stage or timing")
    blade = UsdGeom.Mesh.Get(stage, PLAYER + "/Equipment/Head/Blade")
    sphere = UsdGeom.Sphere.Get(stage, "/World/ShotBall")
    result = measure(
        np.asarray(blade.GetPointsAttr().Get(), float),
        np.array([blade.ComputeLocalToWorldTransform(k) for k in keys]),
        np.array(sphere.ComputeLocalToWorldTransform(t).ExtractTranslation()),
        sphere.GetRadiusAttr().Get(t),
        fps,
    )
    result.update(
        impact_tick=t,
        fps=fps,
        body=_body(stage, keys, fps),
        velocity_window_ticks=list(keys),
        conventions="World X downrange, -Y right, Z up. Toe and high from the modeled 7i sweet spot.",
        assumptions="Arc Lab 7 Iron effective mass, no extra shaft term. Ball-first strike, no prior turf work. Central velocity from authored motion.",
    )
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scenes", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.write_text(
        json.dumps(read_delivery(args.scenes), indent=2, allow_nan=False) + "\n"
    )
