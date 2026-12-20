"""Inspect authored OpenUSD motion, independently from the reconstruction solver."""

import argparse
import csv
from pathlib import Path

import numpy as np
from scipy.spatial.transform import Rotation

from vision.video_club_validate import fk, keys, manifest, norm, require, rigid

POS = ("left", "right", "face")


def inv(r):
    return np.swapaxes(r, -1, -2)


def rotvec(r):
    shape = r.shape[:-2]
    return np.rad2deg(Rotation.from_matrix(r.reshape(-1, 3, 3)).as_rotvec()).reshape(
        *shape, 3
    )


def angle(a, b):
    return np.rad2deg(np.arctan2(norm(np.cross(a, b)), (a * b).sum(-1)))


def read(folder, r):
    from pxr import Usd, UsdGeom, UsdSkel

    file = folder / "animated" / (r["id"] + ".usdc")
    stage = Usd.Stage.Open(str(file))
    t = keys(stage, r)
    names, _, _, world, _, _ = fk(stage, "/Golfer", "ClubAnimation", t)
    attr = UsdSkel.Animation.Get(stage, "/Golfer/ClubAnimation").GetRotationsAttr()
    q = np.stack([np.array(attr.Get(i), dtype=float) for i in t])
    loc = (
        Rotation.from_quat(q.reshape(-1, 4))
        .as_matrix()
        .reshape(len(t), len(names), 3, 3)
    )
    xf = UsdGeom.Xform.Get(stage, "/Equipment")
    mats = np.stack([np.asarray(xf.ComputeLocalToWorldTransform(i)) for i in t])
    rigid(mats)
    grooves = UsdGeom.Mesh.Get(stage, "/Equipment/Head/Grooves")
    face = (
        np.asarray(grooves.GetPointsAttr().Get(), float).mean(0) @ mats[:, :3, :3]
        + mats[:, 3, :3]
    )
    wrists = world[:, [names.index("LeftHand"), names.index("RightHand")], 3, :3]
    return {
        "id": np.full(len(t), r["id"]),
        "key": np.arange(len(t)),
        "top": np.full(len(t), int(r["top_key"])),
        "hit": np.full(len(t), int(r["impact_key"])),
        "fps": np.full(len(t), float(r["fps"])),
        "names": np.array(names),
        "joints": loc,
        "club": inv(mats[:, :3, :3]),
        "pos": np.concatenate((wrists, face[:, None]), axis=1),
    }


def load(folder):
    rows = manifest(folder)
    data = [read(folder, r) for r in sorted(rows, key=lambda r: r["id"])]
    require(
        all(np.array_equal(d["names"], data[0]["names"]) for d in data),
        "skeletons differ",
    )
    return {
        k: np.concatenate([d[k] for d in data]) if k != "names" else data[0]["names"]
        for k in data[0]
    }


def stats(d):
    # Rows of a single track stay contiguous. Mask every boundary.
    valid = d["key"] > 0
    mid = valid & np.r_[valid[1:], False]
    away = abs(d["key"] - d["hit"]) > np.rint(0.100 * d["fps"])
    step = np.where(valid)[0]
    centre = np.where(mid)[0]

    def prev(r):
        return r[step - 1]

    def curr(r):
        return r[step]

    club = d["club"]
    joint = d["joints"]
    shaft = -club[:, :, 2]
    pos = d["pos"]
    n = len(club)

    def pad(v):
        out = np.zeros((n,) + v.shape[1:], dtype=v.dtype)
        out[step] = v
        return out

    def middle(v):
        out = np.zeros((n,) + v.shape[1:], dtype=v.dtype)
        out[centre] = v
        return out

    jv = pad(rotvec(curr(joint) @ inv(prev(joint))))
    cv = pad(rotvec(curr(club) @ inv(prev(club))))
    pv = pad((curr(pos) - prev(pos)) * 1000)
    az = pad(angle(prev(shaft), curr(shaft)))
    # In the previous local frame, project the relative quaternion onto
    # (z, w) for the signed twist that remains after the shortest shaft turn.
    rel = inv(prev(club)) @ curr(club)
    q = Rotation.from_matrix(rel).as_quat()
    require((np.linalg.norm(q[:, 2:], axis=-1) > 1e-7).all(), "antipodal shaft axes")
    roll = pad((np.rad2deg(2 * np.arctan2(q[:, 2], q[:, 3])) + 180) % 360 - 180)

    def head(v):
        return v[centre]

    def tail(v):
        return v[centre + 1]

    def flip(v, limit):
        a, b = head(v), tail(v)
        return middle((angle(a, b) >= 120) & (np.minimum(norm(a), norm(b)) >= limit))

    # Incoming and outgoing great-circle tangents share a tangent plane.
    a, b, c = shaft[centre - 1], shaft[centre], shaft[centre + 1]
    inward = (a * b).sum(1)[:, None] * b - a
    outward = c - (b * c).sum(1)[:, None] * b
    flip_shaft = middle(
        (angle(inward, outward) >= 120) & (np.minimum(head(az), tail(az)) >= 15)
    )
    flip_roll = middle(
        (head(roll) * tail(roll) < 0)
        & (np.minimum(abs(head(roll)), abs(tail(roll))) >= 15)
    )
    jstep = norm(jv)
    jflip = flip(jv, 15)
    pflip = flip(pv, np.array([40, 40, 120]))
    values = {
        "joint": jstep.max(1),
        "equipment": norm(cv),
        "shaft": az,
        "roll": abs(roll),
    }
    values.update(dict(zip(POS, norm(pv).T)))
    flags = {
        "joint60": jstep.max(1) >= 60,
        "equipment75": norm(cv) >= 75,
        "shaft60": az >= 60,
        "roll40": abs(roll) >= 40,
        "joint_flip": jflip.any(1),
        "equipment_flip": flip(cv, 15),
        "shaft_flip": flip_shaft,
        "roll_flip": flip_roll,
        "wrist_flip": pflip[:, :2].any(1),
        "face_flip": pflip[:, 2],
    }
    return {
        "values": values,
        "flags": flags,
        "away": away,
        "step": valid,
        "mid": mid,
        "jstep": jstep,
        "jflip": jflip,
        "roll": roll,
    }


def describe(d, s):
    ids = d["id"]

    def tag(i):
        return f"{ids[i]}/{d['key'][i]}"

    def count(m):
        return f"{len(np.unique(ids[m]))}/{m.sum()}"

    away = s["away"]
    lines = [
        f"OpenUSD motion screen | {len(np.unique(ids))} clips, {len(ids):,} keys, {s['step'].sum():,} adjacent steps",
        "",
        "Step size              p50     p95     p99      max  ID/key           away max  ID/key",
    ]
    for name, v in s["values"].items():
        a, b, c = np.percentile(v[s["step"]], [50, 95, 99])
        i = np.where(s["step"], v, -1).argmax()
        j = np.where(away & s["step"], v, -1).argmax()
        away_info = (
            f"{v[j]:9.1f}  {tag(j)}" if away[j] and s["step"][j] else "      n/a"
        )
        lines.append(
            f"{name:20s}{a:6.1f}{b:8.1f}{c:8.1f}{v[i]:9.1f}  {tag(i):15s}{away_info}"
        )
    lines += [
        "",
        "Review signals        all clips/keys    away clips/keys    examples away (ID/key)",
    ]
    for name, m in {
        **s["flags"],
        "any": np.logical_or.reduce(list(s["flags"].values())),
    }.items():
        lines.append(
            f"{name:22s}{count(m):18s}{count(m & away):19s}"
            + " ".join(tag(i) for i in np.where(m & away)[0][:4])
        )
    lines += [
        "",
        "Local joints with steps >=60 degrees or rotation reversals",
        "Joint                  >=60           reversal        largest step",
    ]
    for j, name in enumerate(d["names"]):
        m = s["jstep"][:, j] >= 60
        f = s["jflip"][:, j]
        if not (m | f).any():
            continue
        i = s["jstep"][:, j].argmax()
        lines.append(
            f"{name:22s}{count(m):15s}{count(f):14s}{s['jstep'][i, j]:6.1f}  {tag(i)}"
        )
    lines += [
        "",
        "Reversal context",
        "Channel                at top    near strike    other keys",
    ]
    top = d["key"] == d["top"]
    for name, m in s["flags"].items():
        if not name.endswith("_flip"):
            continue
        lines.append(
            f"{name:22s}{(m & top).sum():7}{(m & ~top & ~away).sum():15}{(m & ~top & away).sum():14}"
        )
    roll = s["flags"]["roll_flip"]
    if roll.any():
        lines += [
            "",
            "Opposing roll steps, first 12 in degrees (ID/key, strike offset, in and out)",
        ]
        for i in np.where(roll)[0][:12]:
            lines.append(
                f"{tag(i):12s} {d['key'][i] - d['hit'][i]:+3d}   {s['roll'][i]:+7.1f}   {s['roll'][i + 1]:+7.1f}"
            )
    return lines


def save(out, d, s):
    with out.with_suffix(".csv").open("w", newline="") as f:
        w = csv.writer(f)
        w.writerow(
            [
                "id",
                "key",
                "impact_key",
                "top_key",
                "away",
                "flags",
                "peak_joint",
                "flip_joints",
                "signed_roll_deg",
            ]
            + [k + ("_mm" if k in POS else "_deg") for k in s["values"]]
            + [label + "_" + axis + "_m" for label in POS for axis in "xyz"]
            + [name + "_deg" for name in d["names"]]
        )
        for i, key in enumerate(d["key"]):
            w.writerow(
                [
                    d["id"][i],
                    key,
                    d["hit"][i],
                    d["top"][i],
                    int(s["away"][i]),
                    " ".join(k for k, m in s["flags"].items() if m[i]),
                    d["names"][s["jstep"][i].argmax()] if key else "",
                    " ".join(d["names"][s["jflip"][i]]),
                    round(s["roll"][i], 4),
                ]
                + [round(v[i], 4) for v in s["values"].values()]
                + list(np.round(d["pos"][i].ravel(), 7))
                + list(np.round(s["jstep"][i], 4))
            )
    np.savez(out.with_suffix(".npz"), **d)


def compare(d, s, prior):
    if prior.is_dir():
        old = load(prior)
    else:
        with np.load(prior, allow_pickle=False) as archive:
            old = dict(archive)
    for name in ["id", "key", "hit", "top", "fps", "names"]:
        require(np.array_equal(d[name], old[name]), "comparison mismatch: " + name)
    b = stats(old)
    lines = [
        "",
        "Compared with previous solution at matched IDs and keys",
        "Step or reversal      previous  current     added  resolved  added away",
    ]
    for name, m in s["flags"].items():
        prev = b["flags"][name]
        lines.append(
            f"{name:22s}{prev.sum():8}{m.sum():9}{(m & ~prev).sum():10}{(prev & ~m).sum():10}{(m & ~prev & s['away']).sum():12}"
        )
    diffs = {
        "joint": norm(rotvec(d["joints"] @ inv(old["joints"]))).max(1),
        "equipment": norm(rotvec(d["club"] @ inv(old["club"]))),
        "shaft": angle(old["club"][:, :, 2], d["club"][:, :, 2]),
    }
    diffs.update(dict(zip(POS, norm(d["pos"] - old["pos"]).T * 1000)))
    lines += [
        "",
        "Change in pose      >0.01   p95 changed     worst   strike max    ID/key",
    ]
    for name, v in diffs.items():
        i = v.argmax()
        m = v > 0.01
        pct = np.percentile(v[m], 95) if m.any() else 0
        lines.append(
            f"{name:18s}{m.sum():7}{pct:14.3f}{v[i]:10.3f}{v[d['key'] == d['hit']].max():13.3f}    {d['id'][i]}/{d['key'][i]}"
        )
    lines += ["", "New review flags away from strike, up to ten examples per category"]
    for name, m in s["flags"].items():
        new = np.flatnonzero(m & ~b["flags"][name] & s["away"])
        if len(new):
            lines.append(
                f"{name:22s}"
                + " ".join(f"{d['id'][i]}/{d['key'][i]}" for i in new[:10])
            )
    return lines


NOTES = """
Steps are degrees for rotations and millimetres for positions, measured at
authored keys. Joint is the largest of 21 parent-relative rotation steps.
Equipment is the full world rotation. Shaft is the change in shaft direction.
Roll is absolute twist about local +Z after removing the shortest shaft turn.
Left and right are wrist joints. Face is the mean of the club's groove vertices.
A step is assigned to its ending key. A reversal is assigned to its centre.
Away excludes the indexed strike plus or minus 0.10 s rounded to whole keys.
Reversal context separates the exact top key, this strike window and other keys.

Suffix numbers are inclusive step thresholds in degrees. A flip is a turn of
at least 120 degrees between successive angular or displacement vectors with
both magnitudes at least 15 degrees, 40 mm for either wrist or 120 mm for the
face. Shaft turns use great-circle tangents and roll flips use signed twist.
These are review thresholds. Legitimate rapid release and changes of direction
can trigger them. They do not establish tracking accuracy, contact or smooth
playback between keys. One key may appear in multiple categories.
"""


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument(
        "--out",
        type=Path,
        required=True,
        help="Write reports and the motion archive here",
    )
    p.add_argument(
        "--folder",
        type=Path,
        required=True,
        help="Club package containing index.csv, assets and animated",
    )
    p.add_argument(
        "--name",
        default="rotation",
        help="Filename stem for .csv, .txt and .npz outputs",
    )
    p.add_argument("--compare", type=Path, help="Prior .npz archive or club package")
    args = p.parse_args()
    require(
        args.name.replace("-", "").replace("_", "").isalnum()
        and args.name != "validation",
        "invalid name",
    )
    out = args.out / args.name
    if args.compare:
        require(
            args.compare.resolve() != out.with_suffix(".npz").resolve(),
            "choose a new name to preserve the baseline",
        )
    d = load(args.folder)
    s = stats(d)
    lines = describe(d, s)
    if args.compare:
        lines += compare(d, s, args.compare)
    text = "\n".join(lines) + "\n" + NOTES
    args.out.mkdir(parents=True, exist_ok=True)
    save(out, d, s)
    out.with_suffix(".txt").write_text(text)
    print(text)


if __name__ == "__main__":
    main()
