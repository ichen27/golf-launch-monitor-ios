"""Validate skeletons, club attachments and mesh crossings in a paired OpenUSD export."""

import argparse
import csv
from collections import Counter
from pathlib import Path

import numpy as np
from scipy.spatial.transform import Rotation

# Wrist anchors (lead, trail) in the unreflected hand-mesh build space.
WRIST = np.array([[0.035, -0.034, 0.064], [-0.036, -0.039, -0.019]])
LENGTH = {"Driver": 1.1355609, "3W": 1.0670167, "7i": 0.92627146, "PW": 0.8946988}
GROUPS = ("torso", "head", "arm")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def norm(vector):
    return np.linalg.norm(vector, axis=-1)


def maxabs(a):
    return float(np.abs(a).max())


def rigid(matrix):
    require(np.isfinite(matrix).all(), "non-finite transforms")
    r = matrix[..., :3, :3]
    residual = max(
        maxabs(r @ r.swapaxes(-1, -2) - np.eye(3)),
        maxabs(np.linalg.det(r) - 1),
        maxabs(matrix[..., 3] - np.array([0, 0, 0, 1])),
    )
    require(residual < 6e-6, "scale, shear, reflection or nonrigid transform")
    return residual


def keys(stage, row):
    from pxr import UsdGeom

    n = int(row["frames"])
    fps = float(row["fps"])
    require(np.isfinite(fps) and fps > 0, "invalid rate")
    require(
        UsdGeom.GetStageMetersPerUnit(stage) == 1
        and UsdGeom.GetStageUpAxis(stage) == "Y",
        "coordinates",
    )
    require(
        stage.GetStartTimeCode() == 0 and stage.GetEndTimeCode() == n - 1, "key range"
    )
    require(
        stage.GetFramesPerSecond() == fps == stage.GetTimeCodesPerSecond(),
        "playback rate",
    )
    require(int(row["source_end"]) - int(row["source_start"]) + 1 == n, "frame count")
    require(0 < int(row["top_key"]) < int(row["impact_key"]) < n, "event order")
    return list(range(n))


def check_vt(values):
    require(np.isfinite(values).all(), "non-finite values")
    return values


def fk(stage, root, anim_name, times):
    from pxr import Usd, UsdSkel

    cache = UsdSkel.Cache()
    require(
        cache.Populate(UsdSkel.Root.Get(stage, root), Usd.PrimDefaultPredicate),
        "missing skeleton root",
    )
    anim = UsdSkel.Animation.Get(stage, root + "/" + anim_name)
    skel = UsdSkel.Skeleton.Get(stage, root + "/Skeleton")
    query = cache.GetSkelQuery(skel)
    joints = list(query.GetJointOrder())
    names = list(skel.GetJointNamesAttr().Get())
    require(
        joints
        == list(anim.GetJointsAttr().Get())
        == list(query.GetAnimQuery().GetJointOrder()),
        "animation order",
    )
    require(
        len(set(names)) == 21 and [j.split("/")[-1] for j in joints] == names,
        "joint labels",
    )
    require(query.HasBindPose() and query.HasRestPose(), "missing rest or bind")
    translations, rotations = anim.GetTranslationsAttr(), anim.GetRotationsAttr()
    for attr in (translations, rotations):
        require(attr.GetTimeSamples() == times, "sparse skeleton channel")
    scale = anim.GetScalesAttr()
    require(
        scale.GetTimeSamples() == [] and np.array_equal(scale.Get(), np.ones((21, 3))),
        "animated scale",
    )
    tr = check_vt(np.stack([np.asarray(translations.Get(t)) for t in times]))
    quat = check_vt(np.stack([np.asarray(rotations.Get(t)) for t in times]))
    require(
        tr.shape == (len(times), 21, 3) and quat.shape == (len(times), 21, 4),
        "wrong channels",
    )
    require(
        maxabs(norm(quat) - 1) < 1e-6
        and (np.sum(quat[1:] * quat[:-1], axis=2) >= -1e-7).all(),
        "quaternion length or sign",
    )
    rest = np.asarray(skel.GetRestTransformsAttr().Get())
    bind = np.asarray(skel.GetBindTransformsAttr().Get())
    require(maxabs(tr[:, 1:] - rest[1:, 3, :3]) < 1e-6, "animated bone translation")
    parents = [-1] + [joints.index(j.rsplit("/", 1)[0]) for j in joints[1:]]
    estimates = np.tile(np.eye(4), (len(times), 21, 1, 1))
    estimates[:, :, :3, :3] = (
        Rotation.from_quat(quat.reshape(-1, 4))
        .as_matrix()
        .reshape(len(times), 21, 3, 3)
        .swapaxes(2, 3)
    )
    estimates[:, :, 3, :3] = tr
    for j, p in enumerate(parents[1:], 1):
        require(p < j and maxabs(rest[j] @ bind[p] - bind[j]) < 1e-7, "bind topology")
        estimates[:, j] = estimates[:, j] @ estimates[:, p]
    sampled = np.stack([np.asarray(query.ComputeJointSkelTransforms(t)) for t in times])
    residual = rigid(sampled)
    gap = norm(estimates[:, :, 3, :3] - sampled[:, :, 3, :3]).max()
    require(
        gap < 4e-6 and maxabs(sampled - estimates) < 4e-6,
        "independent joint reconstruction mismatch",
    )
    return names, cache, query, sampled, gap, residual


def equipment(stage, row, matrices):
    from pxr import Usd, UsdGeom

    meshes = {}
    for prim in Usd.PrimRange(stage.GetPrimAtPath("/Equipment")):
        if str(prim.GetPath()) != "/Equipment":
            geom = UsdGeom.Xformable(prim)
            if geom:
                require(not geom.GetOrderedXformOps(), "nested equipment transform")
        if not prim.IsA(UsdGeom.Mesh):
            continue
        mesh = UsdGeom.Mesh(prim)
        attr = mesh.GetPointsAttr()
        require(not attr.GetTimeSamples(), "animated grip geometry")
        mesh_key = str(prim.GetPath()).split("/Equipment/")[1]
        meshes[mesh_key] = check_vt(np.asarray(attr.Get(), float))
    points = np.vstack([v for name, v in meshes.items() if name.startswith("Head/")])
    zmax = meshes["Shaft/Butt"][:, 2].max()
    zmin = meshes["Shaft/Hosel"][:, 2].min()
    require(
        abs(zmax - 0.100) < 1e-6
        and abs(zmax - zmin - 0.003 - LENGTH[row["model"]]) < 1e-6,
        "shaft dimensions",
    )
    require(abs(meshes["Shaft/Grip"][:, 2].min() + 0.15) < 1e-6, "grip extent")
    sign = 1 if row["hand"] == "R" else -1
    require(sign == int(row["estimated_direction"]), "handed direction")
    face = meshes["Head/Grooves"].mean(axis=0)
    require(face[1] * sign < -0.025, "head mirroring")
    anchors = WRIST * [1, -sign, 1]
    for side, at in zip(("Lead", "Trail"), anchors, strict=True):
        distance = norm(meshes["Hands/" + side] - at)
        require(
            0.010 < distance.min() < 0.022 and distance.max() < 0.115,
            "hand and wrist anchor mismatch",
        )
    wrists = anchors if sign > 0 else anchors[::-1]
    rot = matrices[:, :3, :3]
    pos = matrices[:, 3, :3]
    # Hosel mesh extends 3 mm below its nominal socket. The face witness is the
    # average of the score-line vertices, not a claim about the sweet spot.
    witness = np.array(
        [
            [0, 0, zmax],
            [0, 0, zmin + 0.003],
            face,
            points[points[:, 1].argmin()],
            points[points[:, 1].argmax()],
        ]
    )
    xyz = witness @ rot + pos[:, None]
    errors = []
    for a, b in ((0, 1), (0, 2), (3, 4)):
        errors.append(
            maxabs(norm(xyz[:, a] - xyz[:, b]) - norm(witness[a] - witness[b]))
        )
    require(max(errors) < 2e-6, "length change")
    # Clubhead sole is the minimum transformed Y of all head vertices.
    sole = (rot[:, :, 1] @ points.T).min(1) + pos[:, 1]
    hit = int(row["impact_key"])
    require(
        abs(sole.min() * 1000 - float(row["min_head_height_mm"])) < 0.01
        and abs(sole[hit] * 1000 - float(row["impact_sole_height_mm"])) < 0.01,
        "manifest clearance",
    )
    return (
        wrists @ rot + pos[:, None],
        sole,
        zmin,
        zmax,
        errors,
        norm(witness[0] - witness[2]),
    )


def skinned(stage, cache, query, names, times, lefty):
    from pxr import Usd, UsdGeom, UsdSkel, Vt

    # Classify each skinned triangle by the primary bone on the rest vertices.
    groups = {"Head": 1}
    groups.update({k: 0 for k in ("Hips", "Spine", "Chest", "Neck")})
    for label in ("Arm", "ForeArm"):
        for side in ("Left", "Right"):
            groups[side + label] = 2
    classes = np.array([groups.get(name, -1) for name in names])
    feet = [names.index("LeftFoot"), names.index("RightFoot")]
    records = []
    offset = 0
    triangles = []
    labels = []
    shoes = []
    glove_checked = False
    for prim in Usd.PrimRange(stage.GetPrimAtPath("/Golfer")):
        if not prim.IsA(UsdGeom.Mesh):
            continue
        require(
            not UsdGeom.Xformable(prim).GetOrderedXformOps(),
            "unexpected body mesh transform",
        )
        mesh = UsdGeom.Mesh(prim)
        weights = UsdSkel.BindingAPI(prim)
        idx = np.asarray(weights.GetJointIndicesPrimvar().Get()).reshape(-1, 2)
        w = np.asarray(weights.GetJointWeightsPrimvar().Get()).reshape(-1, 2)
        require(
            (w >= 0).all()
            and maxabs(w.sum(1) - 1) < 1e-5
            and idx.min() >= 0
            and idx.max() < 21,
            "skin weights",
        )
        points = mesh.GetPointsAttr().Get()
        require(
            len(points) == len(idx) and mesh.GetPointsAttr().GetTimeSamples() == [],
            "skin topology",
        )
        if prim.GetName() == "White":
            glove_checked = True
            cuff = "RightForeArm" if lefty else "LeftForeArm"
            other = "LeftForeArm" if lefty else "RightForeArm"
            require(
                names.index(cuff) in idx and names.index(other) not in idx,
                "wrong glove side",
            )
        if prim.GetName() in ("White", "Rubber", "Canvas"):
            shoes.extend((np.where(np.isin(idx[:, 0], feet))[0] + offset).tolist())
        count = mesh.GetFaceVertexCountsAttr().Get()
        indices = np.asarray(mesh.GetFaceVertexIndicesAttr().Get())
        require(
            indices.min() >= 0
            and indices.max() < len(points)
            and len(indices) == sum(count),
            "skin mesh indices",
        )
        primary = classes[idx[:, 0]]
        base = 0
        for length in count:
            face = indices[base : base + length]
            base += length
            group = primary[face[0]]
            if group < 0:
                continue
            for b, c in zip(face[1:-1], face[2:]):
                triangles.append((offset + face[0], offset + b, offset + c))
                labels.append(group)
        records.append((cache.GetSkinningQuery(prim), points, offset))
        offset += len(points)
    require(
        len(records) >= 8
        and len(shoes) > 0
        and glove_checked
        and set(labels) == {0, 1, 2},
        "body meshes or glove missing",
    )
    vertices = np.empty((len(times), offset, 3), dtype="f")
    for t in times:
        bones = query.ComputeSkinningTransforms(t)
        check_vt(np.asarray(bones))
        for skin, rest, base in records:
            posed = Vt.Vec3fArray(rest)
            require(skin.ComputeSkinnedPoints(bones, posed, t), "skinning")
            vertices[t, base : base + len(posed)] = np.asarray(posed)
    check_vt(vertices)
    return vertices, np.array(triangles), np.array(labels), vertices[:, shoes, 1].min(1)


def overlaps(vertices, triangles, group, matrices, zmin, zmax):
    # Transform the body into club space. A centreline crossing projects
    # to the origin inside a triangle in the club-local X/Y plane. Recover
    # its depth by barycentric interpolation and clip to the physical shaft.
    local = (vertices - matrices[:, None, 3, :3]) @ matrices[:, :3, :3].swapaxes(-1, -2)
    a, b, c = triangles.T
    keep = None
    for axis in (0, 1):
        pos = local[:, :, axis] >= 0
        same = (pos[:, a] == pos[:, b]) & (pos[:, a] == pos[:, c])
        if keep is None:
            keep = ~same
        else:
            keep &= ~same
    frame, tri = np.where(keep)
    A, B, C = (local[frame, ids[tri]] for ids in (a, b, c))

    def cross(p, q):
        return p[:, 0] * q[:, 1] - p[:, 1] * q[:, 0]

    w = np.stack([cross(B, C), cross(C, A), cross(A, B)], axis=1)
    d = w.sum(1)
    weights = w / np.where(abs(d) > 1e-12, d, 1)[:, None]
    z = (weights * np.stack([A[:, 2], B[:, 2], C[:, 2]], axis=1)).sum(1)
    inside = (weights.min(1) >= -1e-7) & (abs(d) > 1e-12) & (z >= zmin) & (z <= zmax)
    cases = {}
    any_overlap = np.zeros(len(vertices), bool)
    for idx, key in enumerate(GROUPS):
        matched = inside & (group[tri] == idx)
        sample = np.unique(frame[matched])
        any_overlap[sample] = True
        cases[key + "_keys"] = len(sample)
        cases[key + "_first"] = int(sample[0]) if len(sample) else ""
        cases[key + "_exposed_keys"] = len(np.unique(frame[matched & (z < -0.150)]))
        cases[key + "_handle_keys"] = len(np.unique(frame[matched & (z >= -0.150)]))
    for category, mask in (("handle", z >= -0.150), ("exposed", z < -0.150)):
        samples = np.unique(frame[inside & mask])
        cases[category + "_keys"] = len(samples)
        cases[category + "_indices"] = " ".join(str(t) for t in samples)
    # Separate wrist-adjacent overlap from a crossing farther along the arm.
    radius = norm(np.column_stack((z * 0, z * 0, z))[:, None, :] - WRIST).min(1)
    outside = inside & ((group[tri] != 2) | (radius > 0.080))
    cases["distal_keys"] = len(np.unique(frame[outside]))
    cases["distal_indices"] = " ".join(str(t) for t in np.unique(frame[outside]))
    cases["handle_distal_keys"] = len(np.unique(frame[outside & (z >= -0.15)]))
    cases["crossing_keys"] = int(any_overlap.sum())
    return cases


def verify(row, folder, base):
    from pxr import Usd, UsdGeom

    key = row["id"]
    stage = Usd.Stage.Open(str(folder / "animated" / (key + ".usdc")))
    video = Usd.Stage.Open(str(base / "motions" / (key + ".usdc")))
    times = keys(stage, row)
    keys(video, row)
    require(
        not UsdGeom.Xformable(stage.GetPrimAtPath("/Golfer")).GetOrderedXformOps(),
        "unexpected golfer transform",
    )
    require(row["hand"] in ("L", "R"), "handedness")
    for name, model in (("Golfer", "variant"), ("Equipment", "model")):
        refs = (
            stage.GetRootLayer().GetPrimAtPath("/" + name).referenceList.prependedItems
        )
        want = f"../assets/{row[model]}_{row['hand']}.usdc"
        require(
            len(refs) == 1
            and refs[0].assetPath == want
            and (folder / "animated" / want).is_file(),
            "reference mismatch",
        )
    names, cache, query, skel, error, residual = fk(
        stage, "/Golfer", "ClubAnimation", times
    )
    bn, _, _, original, err0, rig0 = fk(video, "/Swing", "Animation", times)
    require(names == bn, "base topology")
    require(
        maxabs(skel[:, 0, 3, [0, 2]] - original[:, 0, 3, [0, 2]]) < 1e-6,
        "horizontal root drift",
    )
    require(
        maxabs(skel[:, :5, :3, :3] - original[:, :5, :3, :3]) < 4e-6,
        "trunk or head orientation changed",
    )
    xf = UsdGeom.Xform.Get(stage, "/Equipment")
    ops = xf.GetOrderedXformOps()
    require(
        [op.GetOpName() for op in ops] == ["xformOp:translate", "xformOp:orient"],
        "equipment motion channels",
    )
    for op in ops:
        require(op.GetAttr().GetTimeSamples() == times, "sparse equipment motion")
    matrices = np.stack([np.asarray(xf.ComputeLocalToWorldTransform(t)) for t in times])
    xerr = rigid(matrices)
    expected, sole, zmin, zmax, drift, face = equipment(stage, row, matrices)
    hands = skel[:, [names.index("LeftHand"), names.index("RightHand")]]
    gap = norm(hands[:, :, 3, :3] - expected) * 1000
    wrist_rot = maxabs(hands[:, :, :3, :3] - matrices[:, None, :3, :3])
    require(gap.max() <= 0.1 and wrist_rot < 5e-6, "wrist attachment")
    vertices, tri, labels, shoe = skinned(
        stage, cache, query, names, times, row["hand"] == "L"
    )
    risks = overlaps(vertices, tri, labels, matrices, zmin, zmax)
    impact = int(row["impact_key"])
    flags = [name + "_crossing" for name in GROUPS if risks[name + "_keys"]]
    if sole.min() < -0.001:
        flags.append("head_below_floor")
    if shoe.min() < -0.001:
        flags.append("shoe_below_floor")
    return dict(
        id=key,
        hand=row["hand"],
        model=row["model"],
        frames=len(times),
        fps=float(row["fps"]),
        status="pass",
        left_wrist_mm=float(gap[:, 0].max()),
        right_wrist_mm=float(gap[:, 1].max()),
        wrist_rotation_entry=wrist_rot,
        joint_fk_mm=max(error, err0) * 1000,
        rigid_error=max(residual, rig0, xerr),
        shaft_mm=LENGTH[row["model"]] * 1000,
        butt_to_grooves_mm=face * 1000,
        shaft_drift_mm=drift[0] * 1000,
        head_reach_drift_mm=drift[1] * 1000,
        head_span_drift_mm=drift[2] * 1000,
        min_sole_mm=sole.min() * 1000,
        min_sole_key=int(sole.argmin()),
        impact_sole_mm=sole[impact] * 1000,
        min_shoe_mm=shoe.min() * 1000,
        **risks,
        review="|".join(flags) or "none",
    )


def summary(rows, labels):
    """Describe a completed validation pass without copying the source roster."""

    def col(key):
        return [float(r[key]) for r in rows]

    def qty(key):
        values = col(key)
        clips = sum(v > 0 for v in values)
        frames = int(sum(values))
        return f"{clips} clip{'s' if clips != 1 else ''}, {frames:,} key{'s' if frames != 1 else ''}"

    def hit(key):
        return sum(
            int(labels[r["id"]]["impact_key"])
            in [int(v) for v in r[key + "_indices"].split()]
            for r in rows
        )

    def span(key):
        v = col(key)
        return f"{min(v):.3f} to {max(v):.3f} mm"

    frames = int(sum(col("frames")))
    counts = Counter(r["hand"] for r in rows)
    height = max(rows, key=lambda r: float(r["impact_sole_mm"]))
    return f"""Animated golf clubs | File validation and geometry review

Checked {len(rows)} paired character and club files at all {frames:,} authored keys.
Each file passed the technical checks. Geometry review is separate.

Playback and attachment

- Verified all {len(rows)} IDs, relative asset references, frame ranges, event order,
  sample completeness, rates and manifest handedness ({counts["R"]} right, {counts["L"]} left).
  Checked glove side, mirrored head and lead/trail placement. This tests
  asset selection against the index. Player labels were not reclassified.
- Rebuilt the 21-joint hierarchy from local channels for each base clip and
  fitted animation. Maximum position difference from OpenUSD playback was
  {max(col("joint_fk_mm")):.6f} mm. Horizontal pelvis motion and trunk and head orientation
  agree with the base. All body meshes skinned to finite vertices.
- Compared both wrist joints with independent local anchors transformed by
  the assembled club. Largest gap was {max(col("left_wrist_mm")):.6f} mm on the left and {max(col("right_wrist_mm")):.6f} mm
  on the right across {2 * frames:,} comparisons. Both orientations matched.
- Each club stayed rigid. Checked butt to socket, butt to groove centre and
  a span across the head. Maximum length drift was {max(max(col(k)) for k in ("shaft_drift_mm", "head_reach_drift_mm", "head_span_drift_mm")):.6g} mm.
- Minimum clubhead height was {min(col("min_sole_mm")):.3f} mm relative to Y = 0.
  At the indexed strike, sole heights ranged from {span("impact_sole_mm")}
  (highest in {height["id"]}). Minimum shoe height was {min(col("min_shoe_mm")):z.3f} mm.
  These are geometric heights. No hit or ball contact is verified.

Centreline crossing review

Region                  Handle                         Exposed shaft
Torso and neck          {qty("torso_handle_keys"):<31}{qty("torso_exposed_keys")}
Head and cap            {qty("head_handle_keys"):<31}{qty("head_exposed_keys")}
Arms and cuffs          {qty("arm_handle_keys"):<31}{qty("arm_exposed_keys")}
Any screened region     {qty("handle_keys"):<31}{qty("exposed_keys")}

Across both segments, {qty("crossing_keys")} triggered a review flag. At the
indexed strike, {hit("handle")} clips flagged the handle and {hit("exposed")} the exposed shaft.
Priority review covers {qty("distal_keys")} with a torso or head crossing
or an arm crossing more than 80 mm from both wrist anchors. This distance
is a triage choice. Near-wrist crossings can still be visible.

The check intersects the centreline with triangles of the posed body and
clothing. The handle is the top 250 mm from the butt. The exposed shaft
runs from there through the hosel. Separate hands on the grip are excluded.
Counts overlap. Each key counts at most once per category. In validation.csv,
indices are zero based. The distal columns identify priority review keys.

Surface grazes, the clubhead, hand surfaces, legs and between-key motion are
outside this screen. A flag can reflect clipping in the reference character.
A clear frame does not certify a collision-free pose or real-world accuracy.
"""


def manifest(folder):
    """Reject missing, duplicate or unindexed takes before opening any stages."""
    with (folder / "index.csv").open(newline="", encoding="utf-8") as f:
        rows = list(csv.DictReader(f))
    ids = {r["id"] for r in rows}
    require(
        bool(rows)
        and len(rows) == len(ids)
        and ids == {p.stem for p in (folder / "animated").glob("*.usdc")},
        "animated ID set",
    )
    return rows


def validate(folder, base, out):
    """Validate a club export against every real-time take in the base shortlist."""
    rows = manifest(folder)
    with (base / "shortlist.csv").open(newline="", encoding="utf-8") as f:
        real = [r for r in csv.DictReader(f) if r["speed"] == "Real-time"]
    entries = {r["id"]: r for r in real}
    require(
        len(real) == len(entries) and set(entries) == {r["id"] for r in rows},
        "real-time ID set",
    )
    checks = []
    for r in rows:
        key = r["id"]
        try:
            require(
                all(
                    r[name] == entries[key][name]
                    for name in (
                        "frames",
                        "source_start",
                        "source_end",
                        "impact_key",
                        "top_key",
                    )
                ),
                "base manifest mismatch",
            )
            checks.append(verify(r, folder, base))
        except Exception as exc:
            exc.add_note("Animation ID " + key)
            raise
    text = summary(checks, entries)
    out.mkdir(parents=True, exist_ok=True)
    with (out / "validation.csv").open("w", newline="", encoding="utf-8") as f:
        writer = csv.DictWriter(f, checks[0].keys())
        writer.writeheader()
        for r in checks:
            writer.writerow(
                {
                    k: round(float(v), 8) + 0.0
                    if isinstance(v, (float, np.floating))
                    else v
                    for k, v in r.items()
                }
            )
    (out / "validation.txt").write_text(text, encoding="utf-8")
    return text


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument(
        "--folder",
        type=Path,
        required=True,
        help="Club package containing index.csv, assets and animated",
    )
    p.add_argument(
        "--base",
        type=Path,
        required=True,
        help="Original Motion folder containing shortlist.csv and motions",
    )
    p.add_argument(
        "--out",
        type=Path,
        required=True,
        help="Write validation.csv and validation.txt here",
    )
    args = p.parse_args()
    print(validate(args.folder, args.base, args.out))


if __name__ == "__main__":
    main()
