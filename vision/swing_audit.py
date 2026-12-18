"""Measure the exported right-handed Iron study, independently of solver tracks.

Run python -m vision.swing_audit Study. Geometric findings are reported, never
used to reject a take. All times in the report are relative to ball contact.
"""

import argparse
import json
from pathlib import Path

import numpy as np

from vision.swing_stage import TO_STAGE
from vision.video_club_validate import WRIST, fk, norm, overlaps, require, rigid
from vision.video_detail_phone import TAP, TOLERANCE_MM, contact_screen


def _sample(key, hit, fps):
    return dict(
        key=float(key) if key % 1 else int(key),
        ms=round((float(key) - hit) * 1000 / fps, 4),
    )


def _runs(indices, hit, fps):
    """Inclusive ranges retain the individual failing keys without huge arrays."""
    ids = np.unique(list(indices))
    if not len(ids):
        return []
    return [
        dict(first=_sample(r[0], hit, fps), last=_sample(r[-1], hit, fps), keys=len(r))
        for r in np.split(ids, np.flatnonzero(np.diff(ids) > 1) + 1)
    ]


def _mm(series, hit, fps):
    values = np.asarray(series) * 1000

    def reading(key):
        return dict(**_sample(key, hit, fps), mm=float(values[key]))

    return dict(
        min=reading(values.argmin()),
        max=reading(values.argmax()),
        impact=reading(hit),
        address=reading(0),
        finish=reading(len(values) - 1),
    )


def _region(name):
    if name == "Head":
        return "head"
    if name.endswith(("Foot", "Leg", "ToeBase")):
        return "legs"
    if name.endswith(("Shoulder", "Arm", "Hand")):
        return "lead_arm" if name.startswith("Left") else "trail_arm"
    return "torso"


def _surfaces(stage, cache, names):
    """Collect the actual golfer meshes, including legs and shoes, in skin order."""
    from pxr import Usd, UsdGeom, UsdSkel

    skin = []
    by_region = {}
    shoes = {"lead": [], "trail": []}
    offset = 0
    for prim in Usd.PrimRange(stage.GetPrimAtPath("/Golfer")):
        if not prim.IsA(UsdGeom.Mesh):
            continue
        mesh = UsdGeom.Mesh(prim)
        require(not mesh.GetOrderedXformOps(), "Unexpected body mesh transform")
        points = mesh.GetPointsAttr().Get()
        skin.append((cache.GetSkinningQuery(prim), points, offset))
        indices = UsdSkel.BindingAPI(prim).GetJointIndicesPrimvar()
        joint = np.asarray(indices.Get()).reshape(
            len(points), indices.GetElementSize()
        )[:, 0]
        if prim.GetName() == "Rubber":
            for side, foot in (("lead", "LeftFoot"), ("trail", "RightFoot")):
                ids = np.flatnonzero(joint == names.index(foot))
                shoes[side].extend(
                    (int(i + offset), float(np.asarray(points)[i, 2])) for i in ids
                )
        ids = np.asarray(mesh.GetFaceVertexIndicesAttr().Get())
        start = 0
        for n in mesh.GetFaceVertexCountsAttr().Get():
            face = ids[start : start + n]
            start += n
            region = _region(names[joint[face[0]]])
            a, *rest = face + offset
            by_region.setdefault(region, []).extend(
                (a, b, c) for b, c in zip(rest, rest[1:])
            )
        offset += len(points)
    require(
        len(by_region) == 5 and all(shoes.values()),
        "Missing skinned body or shoe surfaces",
    )
    regions = {}
    for name, faces in by_region.items():
        indices, remap = np.unique(faces, return_inverse=True)
        # Reuse the independent validator's arm-only wrist proximity exception.
        label = 2 if name.endswith("_arm") else 1 if name == "head" else 0
        regions[name] = (indices, remap.reshape(-1, 3), np.full(len(faces), label))
    return skin, offset, regions, shoes


def _head_clearance(vertices, triangles, club, limits, radius):
    """Lower bound for a shaft cylinder and the projected golfer head at each key."""
    local = (vertices - club[:, None, 3, :3]) @ club[:, :3, :3].swapaxes(1, 2)
    z = local[:, :, 2][:, triangles]
    key, face = np.where((z.min(2) <= limits[1]) & (z.max(2) >= limits[0]))
    xy = local[key[:, None], triangles[face], :2]
    neighbor = np.roll(xy, -1, axis=1)
    cross = xy[..., 0] * neighbor[..., 1] - xy[..., 1] * neighbor[..., 0]
    inside = (cross > 0).all(1) | (cross < 0).all(1)
    # Outside the triangle, or on a degenerate projection, use the nearest
    # point on each finite edge. A zero-length edge contributes its endpoint.
    edge = neighbor - xy
    denom = (edge * edge).sum(2)
    u = -(xy * edge).sum(2) / np.where(denom > 0, denom, 1)
    d = norm(xy + np.clip(u, 0, 1)[..., None] * edge).min(1)
    result = np.full(len(vertices), np.inf)
    np.minimum.at(result, key, np.where(inside, 0, d) - radius)
    return result


def _screen(stage, cache, query, names, club, limits, hit, fps, radius):
    from pxr import Vt

    skin, n, regions, shoes = _surfaces(stage, cache, names)
    groups = ("exposed", "handle", "distal")
    crossings = {g: set() for g in groups}
    details = {}
    clearance = []
    floor = {side: [] for side in shoes}
    toe = {side: [] for side in shoes}
    for start in range(0, len(club), 24):
        batch = club[start : start + 24]
        v = np.empty((len(batch), n, 3), dtype="f")
        for j in range(len(batch)):
            time = start + j
            bones = query.ComputeSkinningTransforms(time)
            for sk, rest, base in skin:
                posed = Vt.Vec3fArray(rest)
                require(
                    sk.ComputeSkinnedPoints(bones, posed, time), "USD skinning failed"
                )
                v[j, base : base + len(posed)] = np.asarray(posed)
        require(np.isfinite(v).all(), "Invalid skinned surface")
        for region, (ids, tri, labels) in regions.items():
            if region == "head":
                clearance.extend(_head_clearance(v[:, ids], tri, batch, limits, radius))
            metrics = overlaps(v[:, ids], tri, labels, batch, *limits)
            for g in groups:
                keys = [start + int(i) for i in metrics[g + "_indices"].split()]
                if keys:
                    crossings[g].update(keys)
                    details.setdefault(region, {}).setdefault(g, []).extend(keys)
        for side, verts in shoes.items():
            # Track the same forward outsole vertex throughout, even as the heel rises.
            tip = max(verts, key=lambda pair: pair[1])[0]
            toe[side].extend(v[:, tip][:, [0, 2]])
            floor[side].extend(v[:, [p[0] for p in verts], 1].min(1))
    summary = {
        g: dict(keys=len(ids), runs=_runs(ids, hit, fps))
        for g, ids in crossings.items()
    }
    closest = int(np.argmin(clearance))
    summary["head_clearance"] = {
        "radius_mm": float(radius * 1000),
        "min": dict(**_sample(closest, hit, fps), mm=float(clearance[closest] * 1000))
        if np.isfinite(clearance[closest])
        else None,
        "definition": (
            "Conservative radial margin to golfer head triangles at authored keys. "
            "Uses the widest shaft or grip radius throughout and full XY projections "
            "of triangles overlapping shaft Z. A nonpositive value is a warning, "
            "not proof of contact. Excludes the clubhead and between-key motion."
        ),
    }
    summary["by_region"] = {
        name: {g: _runs(ids, hit, fps) for g, ids in rows.items()}
        for name, rows in details.items()
    }
    summary["definition"] = (
        "Shaft centreline against skinned golfer triangles at every authored key. "
        "Excludes rigid grip hands. Distal excludes arm hits within 80 mm of a wrist "
        "anchor. No shaft radius or between-key sweep."
    )
    return summary, floor, toe


def palm_geometry(frame):
    """Recover both sockets and wrist-to-knuckle directions in club space."""
    xyz = np.asarray(frame["xyz_m"], float)
    names = frame["names"]
    require(
        xyz.shape == (50, 3)
        and np.isfinite(xyz).all()
        and len(set(names)) == len(names) == 50,
        "Expected both hand landmark sets",
    )
    sockets, directions = [], []
    for side in ("Left", "Right"):
        origin = xyz[names.index(side + "Wrist")]
        knuckles = [
            names.index(side + d + "MCP") for d in ("Index", "Middle", "Ring", "Little")
        ]
        sockets.append(origin)
        ray = xyz[knuckles].mean(0) - origin
        require(np.linalg.norm(ray) > 1e-6, "Collapsed palm axis")
        directions.append(ray / np.linalg.norm(ray))
    return np.array(sockets), np.array(directions)


def wrist_bend(forearm, palm, hit, fps):
    """Zero means a straight continuation. Over 90 degrees doubles back."""
    length = np.linalg.norm(forearm, axis=1)
    require(np.all(length > 1e-6), "Collapsed forearm")
    cosine = np.sum(forearm * palm, axis=1) / length
    angle = np.degrees(np.arccos(np.clip(cosine, -1, 1)))
    peak = int(np.argmax(angle))
    return {
        "address_deg": float(angle[0]),
        "impact_deg": float(angle[hit]),
        "finish_deg": float(angle[-1]),
        "max": dict(**_sample(peak, hit, fps), degrees=float(angle[peak])),
        "over_90_keys": int((angle > 90).sum()),
    }


def audit(folder):
    from pxr import Usd, UsdGeom

    folder = Path(folder)
    shot = json.loads((folder / "shot.json").read_text())
    stage = Usd.Stage.Open(str(folder / "animated/Iron.usdc"))
    end = stage.GetEndTimeCode()
    fps = stage.GetTimeCodesPerSecond()
    hit = shot["impact"]
    require(
        UsdGeom.GetStageMetersPerUnit(stage) == 1
        and UsdGeom.GetStageUpAxis(stage) == "Y",
        "Expected a Y-up metre stage",
    )
    require(
        stage.GetStartTimeCode() == 0
        and end == int(end)
        and fps > 0
        and np.isclose(shot["fps"], fps, rtol=0, atol=1e-5)
        and isinstance(hit, int)
        and 0 < hit <= end - 2,
        "Invalid shot timing",
    )
    times = list(range(int(end) + 1))
    require(
        not UsdGeom.Xformable(stage.GetPrimAtPath("/Golfer")).GetOrderedXformOps(),
        "Expected world-space skeleton",
    )
    names, cache, query, joints, *_ = fk(stage, "/Golfer", "ClubAnimation", times)
    gear = UsdGeom.Xformable(stage.GetPrimAtPath("/Equipment"))
    club = np.array([np.asarray(gear.GetLocalTransformation(k)) for k in times])
    rigid(club)
    rot = club[:, :3, :3]
    translation = club[:, 3, :3]

    def points(path):
        return np.asarray(UsdGeom.Mesh.Get(stage, path).GetPointsAttr().Get(), float)

    limits = (
        points("/Equipment/Shaft/Hosel")[:, 2].min(),
        points("/Equipment/Shaft/Butt")[:, 2].max(),
    )
    head = np.vstack(
        [
            points(p.GetPath())
            for p in Usd.PrimRange(stage.GetPrimAtPath("/Equipment/Head"))
            if p.IsA(UsdGeom.Mesh)
        ]
    )
    sole = (rot[:, :, 1] @ head.T).min(1) + translation[:, 1]
    radius = max(
        norm(points(p.GetPath())[:, :2]).max()
        for p in Usd.PrimRange(stage.GetPrimAtPath("/Equipment/Shaft"))
        if p.IsA(UsdGeom.Mesh)
    )
    body_hits, floor, toe = _screen(
        stage, cache, query, names, club, limits, hit, fps, radius
    )
    # Older paired exports have fixed sockets and no individual landmarks.
    frame = folder / "hand_frame.json"
    palms = None
    sockets = WRIST * [1, -1, 1]
    if frame.is_file():
        sockets, palms = palm_geometry(json.loads(frame.read_text()))
    anchors = sockets @ rot + translation[:, None]
    bend = {}
    wrists = {}
    feet = {}
    for i, (side, limb) in enumerate([("lead", "Left"), ("trail", "Right")]):
        hand = joints[:, names.index(limb + "Hand")]
        ankle = joints[:, names.index(limb + "Foot"), 3, :3]
        wrists[side] = _mm(norm(hand[:, 3, :3] - anchors[:, i]), hit, fps)
        if palms is not None:
            elbow = joints[:, names.index(limb + "ForeArm"), 3, :3]
            bend[side] = wrist_bend(hand[:, 3, :3] - elbow, palms[i] @ rot, hit, fps)
        feet[side] = dict(
            outsole_floor=_mm(floor[side], hit, fps),
            toe_tip_horizontal_drift=_mm(
                norm(np.asarray(toe[side]) - toe[side][0]), hit, fps
            ),
            ankle_drift=_mm(norm(ankle - ankle[0]), hit, fps),
        )
    # contact_screen expects Z up. Convert both position and launch velocity.
    contact = contact_screen(
        stage,
        hit,
        np.asarray(shot["ball_m"]) @ TO_STAGE,
        np.asarray(shot["velocity_mps"]) @ TO_STAGE,
    )
    contact.update(
        tolerance_mm=TOLERANCE_MM,
        tangent_at_strike=abs(contact["strike_gap_mm"]) <= TOLERANCE_MM,
        closest=_sample(contact["closest_key"], hit, fps),
        nearest_tap_ms=TAP * 1000 / fps,
        quarter_step_ms=250 / fps,
        last_sample=_sample(hit + 2, hit, fps),
        overlap_ms=[_sample(k, hit, fps)["ms"] for k in contact["overlaps"]],
    )
    return dict(
        animation="animated/Iron.usdc",
        keys=len(times),
        fps=fps,
        timing="Milliseconds relative to designated impact. Keys start at zero.",
        impact=_sample(hit, hit, fps),
        shaft=body_hits,
        wrist_offset=wrists,
        forearm_to_palm=bend,
        club_sole_floor=_mm(sole, hit, fps),
        feet=feet,
        contact=contact,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("study", type=Path)
    folder = parser.parse_args().study
    report = audit(folder)
    text = json.dumps(report, indent=2, allow_nan=False) + "\n"
    (folder / "audit.json").write_text(text)
    print(text, end="")


if __name__ == "__main__":
    main()
