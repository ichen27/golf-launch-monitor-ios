"""Matched, synthetic variations of the checked coupled seven-iron delivery.

Retiming, stance and equipment differ. All clips belong to the same source
motion family. The club stays rigid through follow-through, without a new
shaft recoil or turf solve. No recording or measured launch is read.
"""

import json
from pathlib import Path

import numpy as np
from scipy.spatial.transform import Rotation

from . import club_delivery, omni_eval, swing_axis, video_club_assets, video_club_export
from .swing_fingers import WRISTS_MM
from .video_swing_rig import _CALF, _THIGH, _limb, _positions, _unit

# Local phase rate at contact, then aim right in degrees. Masses correspond
# to the stock 7 Iron and Pitching wedge entries in Arc Lab's impact.js.
VARIANTS = (
    ("iron_a", "7i", 0.89, -3.0),
    ("iron_b", "7i", 1.14, 2.0),
    ("wedge_a", "PW", 0.79, 3.0),
    ("wedge_b", "PW", 1.03, -2.0),
)
_MASS = {
    "Driver": 0.203,
    "3W": 0.216,
    "5W": 0.222,
    "4i": 0.245,
    "5i": 0.252,
    "6i": 0.259,
    "7i": 0.266,
    "8i": 0.273,
    "9i": 0.280,
    "PW": 0.291,
    "GW": 0.291,
    "SW": 0.291,
    "LW": 0.291,
}
_HIT = 324
_COUNT = 593
_FPS = 240
# Y-up rig row vectors to X forward, -Y right, Z up.
_WORLD = np.array([[1, 0, 0], [0, 0, 1], [0, -1, 0]], float)


def _clock(rate):
    """Warp both halves smoothly, keeping address, strike and finish fixed."""
    ticks = np.arange(_COUNT)
    offset = ticks - _HIT
    span = np.where(offset < 0, _HIT, _COUNT - 1 - _HIT)
    keys = ticks + (rate - 1) * offset * (1 - (offset / span) ** 2) ** 2
    if not np.all(np.isfinite(keys)) or np.any(np.diff(keys) <= 0):
        raise ValueError("Invalid retiming")
    return keys


def _wedge(tool, target, club="PW"):
    """Replace only the club geometry, retaining the verified gloves and paint."""
    from pxr import Usd, UsdShade

    src = Usd.Stage.Open(str(tool))
    stage = Usd.Stage.CreateInMemory()
    stage.GetRootLayer().TransferContent(src.GetRootLayer())
    paints = {
        p.GetName(): UsdShade.Material(p)
        for p in stage.GetPrimAtPath("/Equipment/Looks").GetChildren()
    }
    for part in ("Head", "Shaft"):
        if not stage.RemovePrim("/Equipment/" + part):
            raise ValueError("Missing source club geometry")
    video_club_assets._shaft(stage, club, paints)
    video_club_assets._head(stage, club, False, paints)
    for part in ("Grip", "Butt", "Winding"):
        attr = "/Equipment/Shaft/" + part + ".points"
        if src.GetAttributeAtPath(attr).Get() != stage.GetAttributeAtPath(attr).Get():
            raise ValueError("Changed grip geometry")
    video_club_assets._save(stage, target)


def _sample(stage, keys):
    from pxr import Usd, UsdGeom, UsdSkel

    cache = UsdSkel.Cache()
    cache.Populate(UsdSkel.Root.Get(stage, "/Golfer"), Usd.PrimDefaultPredicate)
    query = cache.GetSkelQuery(UsdSkel.Skeleton.Get(stage, "/Golfer/Skeleton"))
    gear = UsdGeom.Xformable(stage.GetPrimAtPath("/Equipment"))
    joints = np.asarray([query.ComputeJointSkelTransforms(k) for k in keys])
    tool = np.asarray([gear.GetLocalTransformation(k) for k in keys])
    return joints, tool


def _rotate(matrices):
    """Project the float USD frames onto proper rotation matrices."""
    r = matrices[..., :3, :3].swapaxes(-1, -2)
    return Rotation.from_matrix(r.reshape(-1, 3, 3)).as_matrix().reshape(r.shape)


def _pose(stage, club, rate, aim, ball, vertices, *, sole_at_impact_m=0.003):
    if not 0 <= sole_at_impact_m <= 0.025:
        raise ValueError("Invalid target sole height")
    joints, gear = _sample(stage, _clock(rate))
    rotations, axes = _rotate(joints), _rotate(gear)
    body = joints[:, :, 3, :3].copy()
    grip = gear[:, 3, :3].copy()
    # Shorter club needs a slightly deeper crouch. Keep the original planted
    # feet, heel lift and leg lengths by solving both knees again.
    sole = grip[_HIT, 1] + (vertices @ axes[_HIT, 1]).min()
    dy = sole_at_impact_m - sole
    if dy > 0.001:
        # Straighten the upper body to fit a longer shaft. Keep the original
        # spine anchor above the pelvis, both wrist sockets and planted feet.
        from scipy.optimize import brentq

        spine = body[:, 1]

        def tilt(angle):
            return Rotation.from_euler("x", angle, degrees=True).as_matrix()

        def clearance(angle):
            row = tilt(angle)[1]
            return (
                spine[_HIT, 1]
                + row @ (grip[_HIT] - spine[_HIT])
                + (vertices @ (row @ axes[_HIT])).min()
            ) - sole_at_impact_m

        bend = brentq(clearance, -26, 0)
        # Keep the fitted posture at address and through the follow-through.
        turn = tilt(bend)
        rotations[:, 1:13] = turn @ rotations[:, 1:13]
        grip = spine + (grip - spine) @ turn.T
        axes = turn @ axes
        dy = 0.0
    body[:, :13, 1] += dy
    grip[:, 1] += dy
    for k in (13, 17):
        hip = body[:, k] + [0, dy, 0]
        a, b, h = _limb(
            hip, body[:, k + 1], body[:, k + 2], _THIGH, _CALF, [0.0, 0.0, 1.0]
        )
        for j, segment in ((k, a), (k + 1, b)):
            x, y = -h, -_unit(segment)
            rotations[:, j] = np.stack((x, y, np.cross(x, y)), axis=2)
    pose = _positions(body[:, 0], rotations)
    if not np.allclose(pose[:, [15, 19]], body[:, [15, 19]], atol=1e-5, rtol=0):
        raise ValueError("Ankle moved during club refit")
    # Turn the entire golfer and club about the contact ball. Translating
    # only the head would detach the shaft from the two hand sockets.
    center, basis = video_club_assets._face(club, False)
    face = grip[_HIT] + axes[_HIT] @ center
    tee = ball[1] - swing_axis.RADIUS
    shift = np.array([0.0, tee, 0.0])
    pivot = swing_axis.ball_center(face - shift, axes[_HIT] @ basis[0]) + shift
    turn = Rotation.from_euler("y", -aim, degrees=True).as_matrix()
    return (
        (pose - pivot) @ turn.T + ball,
        turn @ rotations,
        (grip - pivot) @ turn.T + ball,
        turn @ axes,
    )


def _delivery(club, blade, matrices, ball):
    """Express the actual striking mesh in the seven-iron solver's face frame.

    This is just a rigid change of coordinates about the sweet spot. The
    inverse is composed into every sampled grip transform to preserve the
    physical club loft, face shape, length, contact point and velocity.
    """
    center, basis = video_club_assets._face(club, False)
    datum, frame = video_club_assets._face("7i", False)
    transform = np.eye(4)
    transform[:3, :3] = frame.T @ basis
    transform[3, :3] = center - datum @ transform[:3, :3]
    vertices = (blade - center) @ basis.T @ frame + datum
    samples = transform @ matrices
    samples[:, :, :3] = samples[:, :, :3] @ _WORLD
    result = club_delivery.measure(
        vertices, samples, ball @ _WORLD, swing_axis.RADIUS, _FPS
    )
    result.update(effective_mass_kg=_MASS[club], impact_tick=_HIT, fps=_FPS)
    return result


def _check(path, club, ball, vertices):
    from pxr import Usd

    stage = Usd.Stage.Open(str(path))
    if stage.GetCompositionErrors():
        raise ValueError("Incomplete motion package")
    joints, gear = _sample(stage, range(_COUNT))
    wrists = WRISTS_MM * 0.001 @ gear[:, :3, :3] + gear[:, None, 3, :3]
    gap = np.linalg.norm(wrists - joints[:, [8, 12], 3, :3], axis=-1).max()
    sole = gear[:, 3, 1] + (vertices @ gear[:, :3, 1].T).min(axis=0)
    if not np.isfinite([gap, sole.min()]).all() or gap > 0.0004 or sole.min() < 0:
        raise ValueError(f"Check wrist gap {gap} m and sole height {sole.min()} m")
    part = "Face" if club in ("Driver", "3W", "5W") else "Blade"
    blade = np.asarray(stage.GetAttributeAtPath(f"/Equipment/Head/{part}.points").Get())
    delivery = _delivery(club, blade, gear[_HIT - 1 : _HIT + 2], ball)
    return dict(
        delivery=delivery,
        min_sole_mm=float(sole.min() * 1000),
        max_wrist_gap_mm=float(gap * 1000),
    )


def build(root: Path, out: Path):
    """Create a portable sibling of the original Release, leaving it intact."""
    from pxr import Usd

    root, out = Path(root).resolve(), Path(out).resolve()
    if root.parent != out.parent:
        raise ValueError("Place motions next to the checked Release")
    omni_eval.preflight(root)
    out.mkdir()
    rig = root / "Rig"
    ball = np.array(json.loads((rig / "shot.json").read_text())["ball_m"])
    golfer = rig / "assets/blue_R.usdc"
    source = Usd.Stage.Open(str(rig / "animated/Iron.usdc"))
    tools = {"7i": rig / "assets/7i_R.usdc", "PW": out / "PW_R.usdc"}
    _wedge(tools["7i"], tools["PW"])
    rows = []
    for key, club, rate, aim in VARIANTS:
        tool = tools[club]
        vertices = video_club_export.head_vertices(tool)
        pose = _pose(source, club, rate, aim, ball, vertices)
        path = out / (key + ".usdc")
        video_club_export.write(path, golfer, tool, _FPS, *pose)
        rows.append(
            dict(
                id=key,
                club=club,
                phase_rate=rate,
                aim_deg=aim,
                **_check(path, club, ball, vertices),
            )
        )
    return rows
