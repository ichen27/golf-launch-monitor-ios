"""Retarget a smoothed MediaPipe sequence to a fixed Y-up humanoid.

Input is anatomical left/right in right-handed screen X, up Y, camera Z,
in metres. BVH uses centimetres. OpenUSD uses metres. No source imagery,
personal proportions, club or finger joints are exported.
"""

import warnings
from pathlib import Path

import numpy as np
from scipy.ndimage import gaussian_filter1d
from scipy.spatial.transform import Rotation

_SIDES = ("Left", "Right")
_UPPER, _LOWER = 0.326, 0.273
_THIGH, _CALF = 0.44, 0.43


def _rig():
    # Ordered depth first, so BVH channel order also matches the USD topology.
    rig = [
        # Absolute root channels avoid the inconsistent handling of a nonzero
        # BVH root offset across importers. Bind space is pelvis-centred.
        ("Hips", -1, (0, 0, 0)),
        ("Spine", 0, (0, 0.22, 0)),
        ("Chest", 1, (0, 0.30, 0)),
        ("Neck", 2, (0, 0.09, 0)),
        ("Head", 3, (0, 0.13, 0)),
    ]
    ends = {"Head": (0, 0.115, 0)}
    for i, side in enumerate(_SIDES):
        s = 1 - 2 * i
        k = len(rig)
        rig.extend(
            [
                (side + "Shoulder", 2, (s * 0.048, 0, 0)),
                (side + "Arm", k, (s * 0.147, 0, 0)),
                (side + "ForeArm", k + 1, (s * _UPPER, 0, 0)),
                (side + "Hand", k + 2, (s * _LOWER, 0, 0)),
            ]
        )
        ends[side + "Hand"] = (s * 0.09, 0, 0)
    for side, s in zip(_SIDES, (1, -1), strict=True):
        k = len(rig)
        rig.extend(
            [
                (side + "UpLeg", 0, (s * 0.098, 0, 0)),
                (side + "Leg", k, (0, -_THIGH, 0)),
                (side + "Foot", k + 1, (0, -_CALF, 0)),
                (side + "ToeBase", k + 2, (0, -0.07, 0.155)),
            ]
        )
        ends[side + "ToeBase"] = (0, 0, 0.04)
    names, parents, offsets = zip(*rig, strict=True)
    return names, np.array(parents), np.array(offsets), ends


_NAMES, _PARENT, _OFFSET, _ENDS = _rig()


def _norm(v):
    return np.linalg.norm(v, axis=-1, keepdims=True)


def _unit(v):
    d = _norm(v)
    if np.any(d < 1e-8):
        raise ValueError("Degenerate pose direction")
    return v / d


def _project(v, axis):
    return v - np.sum(v * axis, axis=-1, keepdims=True) * axis


def _continuous_pole(axis, bend):
    """Smooth inferred twist without smoothing the limb's end-to-end path.

    Transport the previous bend direction by the shortest rotation between
    neighboring limb axes. Filter unwrapped residual roll about that axis,
    so that an elbow passing through extension cannot snap across the shaft.
    """
    v = np.cross(axis[:-1], axis[1:])
    c = np.sum(axis[:-1] * axis[1:], axis=1, keepdims=True)
    before = bend[:-1]
    turn = np.cross(v, before)
    prev = before + turn + np.cross(v, turn) / np.maximum(1 + c, 1e-9)
    signed = np.sum(np.cross(prev, bend[1:]) * axis[1:], axis=1)
    roll = np.r_[0, np.cumsum(np.arctan2(signed, np.sum(prev * bend[1:], axis=1)))]
    correction = gaussian_filter1d(roll, 1.50, mode="nearest") - roll
    return bend * np.cos(correction[:, None]) + np.cross(axis, bend) * np.sin(
        correction[:, None]
    )


def _smooth_orientation(matrix):
    """Filter a free terminal joint, preserving quaternion sign continuity."""
    q = Rotation.from_matrix(matrix).as_quat()
    dot = np.sum(q[1:] * q[:-1], axis=1)
    q[1:] *= np.cumprod(np.where(dot < 0, -1, 1))[:, None]
    return Rotation.from_quat(
        gaussian_filter1d(q, 1.35, axis=0, mode="nearest")
    ).as_matrix()


def _body(left, up):
    y = _unit(up)
    x = _unit(_project(left, y))
    return np.stack((x, y, np.cross(x, y)), axis=-1)


def _grip(shoulders, wrists):
    """Paired, attainable wrist midpoint with the recorded separation vector.

    Offset each shoulder by its wrist's signed displacement from the midpoint.
    Feasible midpoints lie in the intersection of the two reach balls. If
    neither single-ball projection fits, project onto their common circle.
    """
    mid = wrists.mean(1)
    delta = wrists - mid[:, None]
    a, b = (shoulders - delta).transpose(1, 0, 2)
    reach = _UPPER + _LOWER - 1e-5

    def project(center):
        v = mid - center
        return center + v * np.minimum(1, reach / np.maximum(_norm(v), 1e-9))

    p, q = project(a), project(b)
    result = np.where(_norm(p - b) <= reach, p, q)
    both = _norm(result - a)[:, 0] > reach + 1e-9
    if both.any():
        center = (a[both] + b[both]) / 2
        axis = a[both] - b[both]
        if (_norm(axis) >= 2 * reach).any():
            raise ValueError("Wrist separation exceeds the reach of the rig")
        radial = _project(mid[both] - center, _unit(axis))
        radius = np.sqrt(reach**2 - 0.25 * _norm(axis) ** 2)
        result[both] = center + radius * _unit(radial)
    # The forearm is shorter than the upper arm. At full flexion it
    # cannot reach the shoulder itself. Move BOTH wrists out of either
    # inner sphere, just as we move them together at full extension.
    # A 100 mm clearance keeps a folded hand outside the shoulder and
    # leaves both reaches feasible for a 105 mm hand span. At this scale
    # even small depth errors can reverse the upper arm in a single key.
    inner = 0.10
    for center in (a, b):
        radius = _norm(result - center)
        if np.min(radius) >= 0.30:
            continue
        unit = np.where(
            radius > 1e-8, (result - center) / np.maximum(radius, 1e-8), [0, -1, 0]
        )
        # Geodesic neighboring average regularizes the *direction* near
        # a folded shoulder without shortening the target radius. Taper
        # off completely for normal extension and constant angular speed.
        weight = np.clip((0.30 - radius) / 0.10, 0, 1)
        for _ in range(4):
            cross = np.cross(unit[:-1], unit[1:])
            norm = _norm(cross)
            angle = np.arctan2(
                norm, np.sum(unit[:-1] * unit[1:], axis=1, keepdims=True)
            )
            step = cross * angle / np.maximum(norm, 1e-8)
            turn = np.diff(
                step, axis=0, prepend=np.zeros((1, 3)), append=np.zeros((1, 3))
            )
            # Leave ordinary changes of direction almost untouched.
            confidence = np.clip(_norm(turn) / 0.4, 0, 1)
            unit = Rotation.from_rotvec(0.24 * weight * confidence * turn).apply(unit)
        result = center + radius * unit
    # Reapply the upper bound after local fitting.
    for center in (a, b):
        v = result - center
        result = center + v * np.minimum(1, reach / np.maximum(_norm(v), 1e-9))
    for center in (a, b):
        radius = _norm(result - center)
        close = radius[:, 0] < inner
        if close.any():
            direction = np.where(
                radius[close] > 1e-8,
                (result - center)[close] / np.maximum(radius[close], 1e-8),
                [0, -1, 0],
            )
            result[close] = center[close] + inner * direction
    return result[:, None] + delta


def _limb(start, hint, target, upper, lower, pole):
    """Two-link IK. Use the observed elbow/knee side away from extension."""
    axis = _unit(target - start)
    d = np.clip(_norm(target - start), abs(upper - lower) + 1e-5, upper + lower - 1e-5)
    along = (upper**2 - lower**2 + d * d) / (2 * d)
    height = np.sqrt(np.maximum(0, upper**2 - along**2))
    measured = _project(hint - start, axis)
    # Near extension the bend plane becomes unobservable. Fill only these
    # directions from adjacent strong observations, with a torso fallback.
    valid = _norm(measured)[:, 0] > 0.035
    if valid.any():
        t = np.arange(len(start))
        pole = np.stack([np.interp(t, t[valid], v[valid]) for v in measured.T], axis=1)
    bend = _project(pole, axis)
    fallback = np.eye(3)[np.argmin(abs(axis), axis=1)]
    bend = _unit(np.where(_norm(bend) > 1e-5, bend, _project(fallback, axis)))
    bend = _continuous_pole(axis, bend)
    first = along * axis + height * bend
    return first, d * axis - first, _unit(np.cross(axis, bend))


def _foot_pitch(toe):
    span = np.hypot(toe[..., 0], toe[..., 2])
    pitch = np.arctan2(-toe[..., 1], np.maximum(span, 1e-6))
    return gaussian_filter1d(pitch, 1.0, axis=0, mode="nearest")


def _trunk_frames(p):
    root = p[:, 23:25].mean(1)
    torso = p[:, 11:13].mean(1) - root
    pelvis = _body(p[:, 23] - p[:, 24], torso)
    chest = _body(p[:, 11] - p[:, 12], torso)
    # The trunk axis is shared. Smooth only twist about this measured
    # line, keeping hip and shoulder midpoints exactly in place.
    for frame in (pelvis, chest):
        x, y = frame[:, :, 0], frame[:, :, 1]
        frame[:, :, 0] = _continuous_pole(y, x)
        frame[:, :, 2] = np.cross(x, y)
    return root, torso, pelvis, chest


def _orientations(p):
    root, torso, pelvis, chest = _trunk_frames(p)
    pos = root + 0.52 * chest[:, :, 1]
    world = np.empty((len(p), len(_NAMES), 3, 3))
    world[:, 0] = pelvis
    # Split the measured trunk turn across the two spine joints.
    relative = pelvis.transpose(0, 2, 1) @ chest
    twist = np.unwrap(np.arctan2(relative[:, 0, 2], relative[:, 0, 0]))
    world[:, 1] = pelvis @ Rotation.from_euler("Y", twist * 0.5).as_matrix()
    world[:, 2] = chest
    ears = p[:, 7:9].mean(1)
    neck = ears - p[:, 11:13].mean(1)
    world[:, 3] = _body(chest[:, :, 0], np.where(_norm(neck) > 0.06, neck, torso))
    face = p[:, 0] - ears
    across = p[:, 7] - p[:, 8]
    up = np.cross(face, across)
    valid = (_norm(up) > 0.001) & (_norm(across) > 0.045)
    world[:, 4] = _body(
        np.where(valid, across, chest[:, :, 0]), np.where(valid, up, torso)
    )

    signs = np.array([1, -1])[None, :, None]
    shoulders = pos[:, None] + 0.195 * signs * chest[:, None, :, 0]
    wrists = _grip(shoulders, p[:, 15:17])
    for i, sign in enumerate((1, -1)):
        k = 5 + 4 * i
        world[:, k] = chest
        a, b, hinge = _limb(
            shoulders[:, i], p[:, 13 + i], wrists[:, i], _UPPER, _LOWER, -chest[:, :, 2]
        )
        # In bind pose the arms run along ±X. Preserve the bend-plane
        # normal through the elbow. No independently measured forearm roll.
        y = sign * hinge
        for j, axis in ((k + 1, a), (k + 2, b)):
            x = sign * _unit(axis)
            world[:, j] = np.stack((x, y, np.cross(x, y)), axis=-1)
        palm = (p[:, 17 + i] + p[:, 19 + i]) * 0.5 - p[:, 15 + i]
        # Swing the hand toward the knuckle midpoint with minimal added
        # roll. A palm pointing back through the elbow is unreliable.
        forward = _unit(b)
        # Damp shortened and backwards estimates smoothly as a knuckle
        # moves behind the wrist during an occlusion.
        aim = palm / np.maximum(_norm(palm), 0.04)
        dot = np.sum(forward * aim, axis=-1, keepdims=True)
        swing = np.column_stack((np.cross(forward, aim), 1 + np.maximum(dot, 0)))
        world[:, k + 3] = Rotation.from_quat(swing).as_matrix() @ world[:, k + 2]

        k = 13 + 4 * i
        hip = root + sign * 0.098 * pelvis[:, :, 0]
        a, b, hinge = _limb(
            hip, p[:, 25 + i], p[:, 27 + i], _THIGH, _CALF, pelvis[:, :, 2]
        )
        for j, axis in ((k, a), (k + 1, b)):
            y = -_unit(axis)
            x = -hinge
            world[:, j] = np.stack((x, y, np.cross(x, y)), axis=-1)
        toe = p[:, 31 + i] - p[:, 29 + i]
        # A raised heel can put the toe directly below the ankle. In
        # that interval infer heading from adjacent reliable headings,
        # retaining the measured pitch instead of flipping the shoe.
        span = np.hypot(toe[:, 0], toe[:, 2])
        valid = span > 0.045
        yaw = np.zeros(len(p))
        if valid.any():
            t = np.arange(len(p))
            measured = np.arctan2(toe[valid, 0], toe[valid, 2])
            yaw = np.interp(t, t[valid], np.unwrap(measured))
        yaw = gaussian_filter1d(yaw, 1.35, mode="nearest")
        pitch = _foot_pitch(toe)
        world[:, k + 2] = world[:, k + 3] = Rotation.from_euler(
            "YX", np.column_stack((yaw, pitch))
        ).as_matrix()
    # Head and hand rotations are inferred from short levers that
    # can reverse in projection. Smooth them in parent space, without
    # changing wrists, ankles, shoulder reach or the underlying root.
    for j in (4, 8, 12):
        parent = world[:, _PARENT[j]]
        world[:, j] = parent @ _smooth_orientation(parent.swapaxes(1, 2) @ world[:, j])
    return root, world


def _positions(root, world):
    xyz = np.empty(world.shape[:3])
    xyz[:, 0] = root
    for j, parent in enumerate(_PARENT[1:], 1):
        xyz[:, j] = xyz[:, parent] + world[:, parent] @ _OFFSET[j]
    return xyz


def _bvh(path, root, angles, fps):
    lines = ["HIERARCHY"]

    def offset(indent, v):
        lines.append(indent + "OFFSET " + " ".join(f"{100 * x:.5f}" for x in v))

    def visit(i, depth):
        tab = "  " * depth
        name = _NAMES[i]
        lines.extend([tab + ("JOINT " if i else "ROOT ") + name, tab + "{"])
        indent = tab + "  "
        offset(indent, _OFFSET[i])
        channels = "3 " if i else "6 Xposition Yposition Zposition "
        lines.append(indent + "CHANNELS " + channels + "Zrotation Xrotation Yrotation")
        for child in np.flatnonzero(_PARENT == i):
            visit(child, depth + 1)
        if name in _ENDS:
            lines.extend([indent + "End Site", indent + "{"])
            offset(indent + "  ", _ENDS[name])
            lines.append(indent + "}")
        lines.append(tab + "}")

    visit(0, 0)
    lines.extend(["MOTION", f"Frames: {len(root)}", f"Frame Time: {1 / fps:.12f}"])
    with path.open("w", encoding="ascii") as f:
        f.write("\n".join(lines) + "\n")
        np.savetxt(
            f,
            np.column_stack(((root - _OFFSET[0]) * 100, angles.reshape(len(root), -1))),
            fmt="%.6f",
        )


def _usd(path, fps, local, quat, positions, world):
    from pxr import Usd, UsdGeom, UsdSkel, Vt

    stage = Usd.Stage.CreateInMemory()
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.y)
    stage.SetTimeCodesPerSecond(fps)
    stage.SetFramesPerSecond(fps)
    stage.SetStartTimeCode(0)
    stage.SetEndTimeCode(len(quat) - 1)
    root = UsdSkel.Root.Define(stage, "/Swing")
    stage.SetDefaultPrim(root.GetPrim())
    skel = UsdSkel.Skeleton.Define(stage, "/Swing/Skeleton")
    anim = UsdSkel.Animation.Define(stage, "/Swing/Animation")
    joints = []
    rest = np.tile(np.eye(4), (len(_NAMES), 1, 1))
    rest[:, 3, :3] = _OFFSET
    bind = rest.copy()
    for i, (parent, name) in enumerate(zip(_PARENT, _NAMES, strict=True)):
        joints.append(joints[parent] + "/" + name if i else name)
        if i:
            bind[i, 3, :3] += bind[parent, 3, :3]
    skel.CreateJointsAttr(joints)
    skel.CreateJointNamesAttr(_NAMES)
    skel.CreateRestTransformsAttr(Vt.Matrix4dArray.FromNumpy(rest))
    skel.CreateBindTransformsAttr(Vt.Matrix4dArray.FromNumpy(bind))
    UsdSkel.BindingAPI.Apply(skel.GetPrim()).CreateAnimationSourceRel().SetTargets(
        [anim.GetPath()]
    )
    anim.CreateJointsAttr(joints)
    anim.CreateScalesAttr(Vt.Vec3hArray.FromNumpy(np.ones((len(joints), 3), dtype="e")))
    translations = anim.CreateTranslationsAttr()
    rotations = anim.CreateRotationsAttr()

    # Optional display only. Curves can be hidden without touching the skel.
    preview = UsdGeom.BasisCurves.Define(stage, "/Swing/Preview")
    preview.CreateTypeAttr("linear")
    preview.CreateWrapAttr("nonperiodic")
    lines = positions[:, np.stack((_PARENT[1:], np.arange(1, len(_NAMES))), axis=1)]
    tips = []
    for name, offset in _ENDS.items():
        i = _NAMES.index(name)
        tips.append(
            np.stack([positions[:, i], positions[:, i] + world[:, i] @ offset], axis=1)
        )
    pts = np.concatenate([lines, np.stack(tips, axis=1)], axis=1)
    colors = {"Left": (0.085, 0.63, 0.78), "Right": (0.98, 0.36, 0.11)}
    preview.CreateCurveVertexCountsAttr([2] * pts.shape[1])
    preview.CreateWidthsAttr([0.028])
    preview.SetWidthsInterpolation("constant")
    color = preview.CreateDisplayColorPrimvar("uniform")
    color.Set(
        [
            next(
                (c for side, c in colors.items() if n.startswith(side)),
                (0.55, 0.61, 0.68),
            )
            for n in (*_NAMES[1:], *_ENDS)
        ]
    )
    points = preview.CreatePointsAttr()
    for t in range(len(quat)):
        translations.Set(Vt.Vec3fArray.FromNumpy(local[t].astype("f")), t)
        rotations.Set(Vt.QuatfArray.FromNumpy(quat[t].astype("f")), t)
        points.Set(Vt.Vec3fArray.FromNumpy(pts[t].reshape(-1, 3).astype("f")), t)
    if not stage.GetRootLayer().Export(str(path)):
        raise OSError(f"Could not write {path}")


def export_clip(points, fps, output_stem):
    """Export right-handed Y-up landmarks as BVH (cm) and skeletal USD (m)."""
    p = np.asarray(points, dtype=float)
    fps = float(fps)
    if p.ndim != 3 or p.shape[1:] != (33, 3) or len(p) < 2 or not np.isfinite(p).all():
        raise ValueError("Expected at least two finite frames of 33 XYZ points")
    if not np.isfinite(fps) or fps <= 0:
        raise ValueError("Frame rate must be positive and finite")
    root, world = _orientations(p)
    xyz = _positions(root, world)
    local = np.broadcast_to(_OFFSET, xyz.shape).copy()
    local[:, 0] = root
    rot = world.copy()
    rot[:, 1:] = world[:, _PARENT[1:]].swapaxes(-1, -2) @ world[:, 1:]
    rotations = Rotation.from_matrix(rot.reshape(-1, 3, 3))
    quats = rotations.as_quat().reshape(len(p), -1, 4)
    dots = np.sum(quats[:-1] * quats[1:], axis=-1)
    quats[1:] *= np.cumprod(np.where(dots < 0, -1, 1), axis=0)[:, :, None]
    with warnings.catch_warnings():
        warnings.filterwarnings("ignore", message="Gimbal lock detected.*")
        angles = rotations.as_euler("ZXY").reshape(len(p), -1, 3)
    # Near ZXY gimbal lock the same frame admits two Euler descriptions.
    # Use the nearest one before unwrapping individual angle channels.
    alternate = angles * [1, -1, 1] + np.pi
    for t in range(1, len(angles)):
        choices = np.stack((angles[t], alternate[t]))
        delta = (choices - angles[t - 1] + np.pi) % (2 * np.pi) - np.pi
        use_alt = _norm(delta[1]) < _norm(delta[0])
        angles[t] = angles[t - 1] + np.where(use_alt, delta[1], delta[0])
    angles = np.rad2deg(angles)
    stem = Path(output_stem)
    stem.parent.mkdir(parents=True, exist_ok=True)
    _usd(Path(str(stem) + ".usdc"), fps, local, quats, xyz, world)
    _bvh(Path(str(stem) + ".bvh"), root, angles, fps)
    wrist = xyz[:, [8, 12]]

    def rmse(diff):
        return float(np.sqrt(np.mean(np.sum(diff**2, axis=-1))))

    lengths = _norm(xyz[:, 1:] - xyz[:, _PARENT[1:]])
    return dict(
        frames=len(p),
        joints=len(_NAMES),
        fps=fps,
        duration_s=(len(p) - 1) / fps,
        max_bone_error_m=float(abs(lengths - _norm(_OFFSET[1:])).max()),
        wrist_rmse_m=rmse(wrist - p[:, 15:17]),
        ankle_rmse_m=rmse(xyz[:, [15, 19]] - p[:, 27:29]),
        wrist_pair_error_m=float(
            _norm(wrist[:, 0] - wrist[:, 1] - p[:, 15] + p[:, 16]).max()
        ),
        wrist_travel_m=float(_norm(np.diff(wrist.mean(1), axis=0)).sum()),
        root_travel_m=float(_norm(np.diff(root, axis=0)).sum()),
        max_joint_step_deg=float(
            np.rad2deg(2 * np.arccos(np.clip(abs(dots), 0, 1))).max()
        ),
    )
