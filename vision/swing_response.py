"""Reduced-order reaction along a captured swing and a damped shaft mode.

The commanded joint path comes from UsdSkel. Only its phase is dynamic.
Individual muscle forces and joint torques are not identifiable from this rig.
"""

import os

import numpy as np

# Approximate adult segment mass fractions, with centre along proximal -> distal.
# Split trunk mass between shoulder and hip rails to retain rotational inertia.
SEGMENTS = (
    ("Hips", "Neck", 0.497, 0.50),
    ("Neck", "Head", 0.081, 0.80),
) + tuple(
    (side + a, side + b, m, f)
    for side in ("Left", "Right")
    for a, b, m, f in [
        ("Arm", "ForeArm", 0.028, 0.436),
        ("ForeArm", "Hand", 0.016, 0.43),
        ("Hand", "Hand", 0.006, 0),
        ("UpLeg", "Leg", 0.100, 0.433),
        ("Leg", "Foot", 0.0465, 0.433),
        ("Foot", "ToeBase", 0.0145, 0.50),
    ]
)


def segment_energy(velocity, kg):
    """Translational COM plus slender segment rotation, in joules."""
    if not np.isfinite(kg) or kg <= 0:
        raise ValueError("Need positive body mass")
    result = {}
    for a, b, m, f in SEGMENTS:
        va, vb = velocity[a], velocity[b]
        dv = vb - va
        v = va + f * dv
        ms = v @ v + (dv @ dv) / 12
        if a == "Hips":
            # A second axis captures trunk twist missing from the midline.
            upper = velocity["LeftArm"] - velocity["RightArm"]
            lower = velocity["LeftUpLeg"] - velocity["RightUpLeg"]
            ms += (upper @ upper + lower @ lower) / 24
        result[a] = float(0.5 * kg * m * ms)
    return result


def inertia(stage, impact, fps, kg):
    from pxr import Usd, UsdSkel

    cache = UsdSkel.Cache()
    cache.Populate(UsdSkel.Root.Get(stage, "/Golfer"), Usd.PrimDefaultPredicate)
    query = cache.GetSkelQuery(UsdSkel.Skeleton.Get(stage, "/Golfer/Skeleton"))
    names = [str(n).split("/")[-1] for n in query.GetJointOrder()]
    p = np.array(
        [
            np.asarray(query.ComputeJointSkelTransforms(impact + i))[:, 3, :3]
            for i in (-1, 1)
        ]
    )
    return segment_energy(dict(zip(names, (p[1] - p[0]) * fps / 2, strict=True)), kg)


def response(
    seconds,
    event,
    body_j,
    work_j=0.0,
    soil_at=0.004,
    coupling_s=0.004,
    recovery_s=0.065,
):
    """Project reaction impulses onto the reference velocities at contact.

    Inertia for a phase rate of one is sum(m |v|²). A critically damped
    tip displacement matches the missing free-head velocity at each impulse.
    The golfer resumes the commanded tempo over recovery_s.
    """
    v = np.array(event["pre_club_velocity_mps"])
    u = np.array(event["post_club_velocity_mps"])
    m = event["effective_mass_kg"]
    if (
        not 0 <= work_j < event["post_club_j"]
        or min(coupling_s, recovery_s, body_j) <= 0
        or not np.isfinite([work_j, body_j, soil_at, coupling_s, recovery_s]).all()
        or soil_at < 0
    ):
        raise ValueError("Invalid post-impact work or inertia")
    strikes = [
        (0.0, u - v),
        (soil_at, u * (np.sqrt(1 - work_j / event["post_club_j"]) - 1)),
    ]
    lag = np.zeros_like(seconds, dtype=float)
    flex = np.zeros(lag.shape + (3,))
    for t, dv in strikes:
        age = np.maximum(0.0, np.asarray(seconds) - t)
        shift = m * (v @ dv) / (2 * body_j + m * (v @ v))
        # There is no instantaneous loss of torso speed. Load reaches the
        # golfer through the shaft over coupling_s, then the drive recovers.
        short = 1 / (1 / coupling_s + 1 / recovery_s)
        lag -= shift * (
            recovery_s * -np.expm1(-age / recovery_s) - short * -np.expm1(-age / short)
        )
        flex += (age * np.exp(-age / coupling_s))[..., None] * dv
    # Return offsets in the original iron's Y-up world, not the RTX Z-up frame.
    return lag, flex[..., [0, 2, 1]]


def _contact_tangents(equipment, ticks, times, flex, arc, club="7i"):
    """Remove the piecewise USD interpolation kink either side of the strike.

    Keep every integer pose and set each one-sided contact velocity. A cubic
    correction goes to zero with zero slope one input tick from the impact.
    """
    from .video_club_assets import _face

    delivery = arc["delivery"]
    center, (_, heel, up) = _face(club, False)
    point = center + (up * delivery["high_mm"] - heel * delivery["toe_mm"]) / 1000.0
    k = np.searchsorted(ticks, arc["impact"])

    def at(i):
        m = np.asarray(equipment.GetLocalTransformation(times[i]))
        return point @ m[:3, :3] + m[3, :3] + flex[i]

    for side, key in ((-1, "pre_club_velocity_mps"), (1, "post_club_velocity_mps")):
        target = np.array(arc["impact_result"][key])[[0, 2, 1]]
        desired = at(k) + target * side / (128 * arc["fps"])
        delta = desired - at(k + side)
        u = (ticks - ticks[k]) * side
        window = np.clip(u, 0, 1)
        w = window * (1 - window) ** 2
        flex += (w / w[k + side])[:, None] * delta


def write_swing(
    original, path, arc, *, kg=78.0, work=0.0, soil_at=0.004, variant_club=None
):
    """Retain the asset and finger contacts. Author a sparse USD override."""
    from pxr import Gf, Usd, UsdGeom, UsdSkel, Vt

    src = Usd.Stage.Open(str(original))
    s = Usd.Stage.CreateNew(str(path))
    layer = s.GetRootLayer()
    layer.subLayerPaths = [
        "../Rig/animated/Iron.usdc"
        if variant_club is None
        else os.path.relpath(original, os.path.dirname(path))
    ]
    coupling = 0.004
    detail = np.arange(-1, 10, 1 / 32)
    if variant_club is not None:
        # Review-only variants have much less sole clearance on the mat.
        # Shorter assumed decay, with dense keys around contact only.
        layer.customLayerData = {"reviewOnly": True}
        coupling = 0.001
        detail = np.r_[
            np.arange(-1, 1, 1 / 16), np.arange(1, 5, 1 / 8), np.arange(5, 10, 1 / 2)
        ]
    impact, fps = arc["impact"], arc["fps"]
    s.SetTimeCodesPerSecond(fps)
    s.SetFramesPerSecond(fps)
    s.SetStartTimeCode(0)
    s.SetEndTimeCode(592)
    UsdGeom.SetStageUpAxis(s, UsdGeom.Tokens.y)
    UsdGeom.SetStageMetersPerUnit(s, 1.0)
    parts = inertia(src, impact, fps, kg)
    ticks = np.unique(
        np.r_[
            np.arange(593),
            impact + detail,
            impact + np.array([-1, 1]) / 128,
        ]
    )
    lag, flex = response(
        (ticks - impact) / fps,
        arc["impact_result"],
        sum(parts.values()),
        work,
        soil_at,
        coupling_s=coupling,
    )
    times = ticks - lag * fps
    if not np.all(np.diff(times) > 0):
        raise ValueError("Non-monotone swing response")
    for name in ["/Golfer/ClubAnimation", "/Equipment"]:
        for a in src.GetPrimAtPath(name).GetAttributes():
            if a.GetNumTimeSamples():
                target = s.GetAttributeAtPath(a.GetPath())
                for tick, key in zip(ticks, times, strict=True):
                    if tick == int(tick) or tick >= impact - 1:
                        target.Set(a.Get(key), tick)
    equipment = UsdGeom.Xformable(src.GetPrimAtPath("/Equipment"))
    _contact_tangents(equipment, ticks, times, flex, arc, variant_club or "7i")
    # Carry the axial part with the grip and shoulder girdle. A smoothstep
    # centreline of length L has excess arc length ~0.6*deflection^2/L.
    # Shorten its projection by this amount, avoiding axial shaft stretch.
    cache = UsdSkel.Cache()
    cache.Populate(UsdSkel.Root.Get(src, "/Golfer"), Usd.PrimDefaultPredicate)
    skel = cache.GetSkelQuery(UsdSkel.Skeleton.Get(src, "/Golfer/Skeleton"))
    names = [str(n).split("/")[-1] for n in skel.GetJointOrder()]
    anim = UsdSkel.Animation.Get(s, "/Golfer/ClubAnimation")
    if skel.GetJointOrder() != anim.GetJointsAttr().Get():
        raise ValueError("Expected the shared iron joint order")
    shoulders = [names.index(side + "Shoulder") for side in ("Left", "Right")]
    parent = skel.GetTopology().GetParentIndices()
    translate = s.GetAttributeAtPath("/Equipment.xformOp:translate")
    shaft = UsdGeom.Mesh.Get(src, "/Equipment/Shaft/Tube")
    span = -np.asarray(shaft.GetPointsAttr().Get())[:, 2].min() - 0.18
    local = []
    handle = []
    for t, d, key in zip(ticks, flex, times, strict=True):
        if not impact - 1 <= t <= impact + 19:
            continue
        mat = np.asarray(equipment.GetLocalTransformation(key))
        offset = d @ mat[:3, :3].T
        shorten = 0.6 * (offset[:2] @ offset[:2]) / span
        move = mat[2, :3] * (offset[2] - shorten)
        handle.append(float(np.linalg.norm(move)))
        translate.Set(Gf.Vec3d(*(mat[3, :3] + move)), t)
        pose = np.asarray(skel.ComputeJointSkelTransforms(key))
        shifts = anim.GetTranslationsAttr().Get(t)
        for i in shoulders:
            shifts[i] = Gf.Vec3f(
                *(np.asarray(shifts[i]) + move @ pose[parent[i], :3, :3].T)
            )
        anim.GetTranslationsAttr().Set(shifts, t)
        offset[2] = shorten
        local.append((t, offset))
    for p in src.Traverse():
        name = str(p.GetPath())
        if not p.IsA(UsdGeom.Mesh) or not (
            name.startswith("/Equipment/Head/")
            or name.rsplit("/", 1)[-1] in {"Tube", "Ferrule", "Hosel", "Band"}
        ):
            continue
        mesh = UsdGeom.Mesh.Get(s, p.GetPath())
        base = np.asarray(UsdGeom.Mesh(p).GetPointsAttr().Get())
        weight = np.ones((len(base), 1))
        if p.GetName() == "Tube":
            # Zero displacement and slope at the grip. The hosel and head stay rigid.
            q = np.clip((-base[:, 2] - 0.141) / (-base[:, 2].min() - 0.18), 0, 1)
            weight = (q * q * (3 - 2 * q))[:, None]
        for tick, delta in local:
            pts = Vt.Vec3fArray.FromNumpy(
                np.ascontiguousarray(base + weight * delta, dtype="f")
            )
            mesh.GetPointsAttr().Set(pts, tick)
            mesh.GetExtentAttr().Set(UsdGeom.PointBased.ComputeExtent(pts), tick)
    s.GetRootLayer().Save()
    return dict(
        body_mass_kg=kg,
        body_segments_j=parts,
        body_kinetic_j=sum(parts.values()),
        phase_lag_ms=1000 * lag[-1],
        peak_tip_mm=np.linalg.norm([d for _, d in local], axis=1).max() * 1000,
        peak_handle_mm=max(handle) * 1000,
        coupling_ms=round(coupling * 1000),
        recovery_ms=65,
        soil_at_ms=soil_at * 1000,
        soil_work_j=work,
        head_after_cut_j=arc["impact_result"]["post_club_j"] - work,
    )
