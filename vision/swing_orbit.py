"""Package a Dimple right-handed iron study as one private, offline 3D animation.

Use the same environment as the paired export. Supply the path to the local
three@0.160.0 npm package. Its script and MIT license are embedded in the file.
For an existing study, run from the repository root using a fresh output name.

    npm install --prefix ./.venv/orbit --ignore-scripts --no-save three@0.160.0
    python -m vision.swing_orbit Study/animated/Iron.usdc Study/events.json ./.venv/orbit/node_modules/three Orbit.html --shot Study/shot.json

The CLI reads hand_frame.json next to events.json when present. Override the
input path with --hands. The hand test only moves the display skeleton and is
excluded from the swing measurements.

Open Orbit.html in a WebGL browser. The info button describes the measurements
and saves the sampled motion to CSV. Treat the file as private. It contains the
render meshes, including full-resolution hands, and all recorded keys.
"""

import argparse
import base64
import hashlib
import json
from pathlib import Path

import numpy as np

from vision.video_club_export import quaternions
from vision.video_club_validate import fk, rigid
from vision.video_swing_rig import _NAMES, _PARENT

SCRIPT = "170c6789f43217c96b3170f4b42fafe135de7f7cd48497a4218f9757ee1d49fa"
LICENSE = "852e0e8699169bf9f6fdc6bda3e682d078dcbc738b5d33e74df594721bff271d"


def phases(events, n):
    """One zero-based key per position. A paused setup and finish are allowed."""
    names = [f"P{i}" for i in range(1, 11)]
    if not isinstance(events, dict) or set(events) != set(names):
        raise ValueError("Expected P1 to P10")
    keys = [events[name] for name in names]
    if any(type(k) is not int or not 0 <= k < n for k in keys) or any(
        a >= b for a, b in zip(keys, keys[1:])
    ):
        raise ValueError("Expected ten increasing integer keys inside the clip")
    return keys


def unit(v):
    length = np.linalg.norm(v, axis=-1, keepdims=True)
    if np.any(length < 1.0e-7):
        raise ValueError("Undefined angle")
    return v / length


def measures(joints, shaft, head, start, impact):
    """Return signed model quantities in Y-up space, with +X toward target."""

    def turn(i, j):
        x, _, z = (joints[:, i] - joints[:, j]).T
        if np.min(np.hypot(x, z)) < 1e-7:
            raise ValueError("Degenerate horizontal span")
        yaw = np.unwrap(np.arctan2(-z, x))
        return np.degrees(yaw - yaw[start])

    def bend(i):
        u = unit(joints[:, i + 1] - joints[:, i])
        v = unit(joints[:, i + 2] - joints[:, i + 1])
        return np.degrees(np.arccos(np.clip((u * v).sum(1), -1, 1)))

    # Shaft points from hosel to butt. Projection discards forward shaft lean.
    _, y, z = shaft[impact]
    if y <= 0 or z >= 0:
        raise ValueError("Expected a right-handed grip above and inside the head")
    angle = np.arctan2(y, -z)
    normal = np.array([0.0, np.cos(angle), np.sin(angle)])
    spine = joints[:, (6, 10)].mean(1) - joints[:, 0]
    return {
        "angle": np.degrees(angle),
        "normal": normal.tolist(),
        "origin": head[impact].tolist(),
        "series": {
            "pelvis_deg": turn(13, 17),
            "shoulders_deg": turn(6, 10),
            "spine_deg": np.degrees(np.arctan2(spine[:, 2], spine[:, 1])),
            "lead_deg": bend(6),
            "trail_deg": bend(10),
            "shaft_deg": np.degrees(np.arcsin(np.clip(abs(unit(shaft)[:, 1]), 0, 1))),
            "plane_cm": 100 * ((head - head[impact]) @ normal),
            "shift_cm": 100 * (joints[:, 0, 0] - joints[start, 0, 0]),
        },
    }


def packed(data, dtype="<f4"):
    return base64.b64encode(np.ascontiguousarray(data, dtype=dtype).tobytes()).decode(
        "ascii"
    )


def triangles(counts, indices):
    """Fan triangulation for the authored convex faces, also used in the body checks."""
    counts = np.asarray(counts, dtype=int)
    if len(counts) == 0 or counts.min() < 3 or counts.sum() != len(indices):
        raise ValueError("Invalid polygon counts")
    first = np.repeat(np.cumsum(counts) - counts, counts - 2)
    second = (
        np.arange(len(first)) + 2 * np.repeat(np.arange(len(counts)), counts - 2) + 1
    )
    return indices[np.stack((first, second, second + 1), axis=1)]


def meshes(stage):
    from pxr import UsdGeom, UsdSkel

    result = []
    for prim in stage.Traverse():
        if not prim.IsA(UsdGeom.Mesh):
            continue
        if UsdGeom.Xformable(prim).GetOrderedXformOps():
            raise ValueError("Expected geometry in root coordinates")
        m = UsdGeom.Mesh(prim)
        if m.GetPointsAttr().GetTimeSamples():
            raise ValueError("Expected static mesh data")
        pos = np.asarray(m.GetPointsAttr().Get())
        faces = triangles(
            m.GetFaceVertexCountsAttr().Get(),
            np.asarray(m.GetFaceVertexIndicesAttr().Get()),
        )
        if faces.min() < 0 or faces.max() >= len(pos) or not np.isfinite(pos).all():
            raise ValueError("Invalid mesh")
        path = str(prim.GetPath())
        row = {"name": path}
        if path.startswith("/Golfer/"):
            sk = UsdSkel.BindingAPI(prim)
            bind = np.asarray(sk.GetGeomBindTransformAttr().Get())
            ids = np.asarray(sk.GetJointIndicesPrimvar().Get()).reshape(-1, 2)
            weights = np.asarray(sk.GetJointWeightsPrimvar().Get()).reshape(-1, 2)
            if (
                len(ids) != len(pos)
                or ids.shape != weights.shape
                or ids.min() < 0
                or ids.max() >= len(_NAMES)
                or not np.allclose(bind, np.eye(4))
                or not np.allclose(weights.sum(1), 1)
                or weights.min() < 0
            ):
                raise ValueError("Incompatible skin or bind transform")
            row.update(joints=packed(ids, "u1"), weights=packed(weights))
        elif path.startswith("/Equipment/Hands/"):
            normals = np.asarray(m.GetNormalsAttr().Get())
            if normals.shape == pos.shape and m.GetNormalsInterpolation() == "vertex":
                row["normals"] = packed(normals)
        elif not path.startswith("/Equipment/"):
            raise ValueError("Unexpected mesh outside paired animation")
        row.update(
            points=packed(pos),
            faces=packed(faces, "<u4" if len(pos) > 65535 else "<u2"),
        )
        result.append(row)
    return result


def hand_frame(frame, matrices, wrists):
    """Validate the grip-local landmark tree against the USD wrists at every key."""
    names = frame["names"]
    parents = frame["parents"]
    roles = frame["role"]
    radii = np.asarray(frame["radius_m"], dtype=float)
    xyz = np.asarray(frame["xyz_m"], dtype=float)
    if (
        len(names) != 50
        or not all(isinstance(n, str) and n for n in names)
        or len(set(names)) != 50
        or len(parents) != 50
        or len(roles) != 50
        or xyz.shape != (50, 3)
        or radii.shape != (50,)
        or not np.isfinite(xyz).all()
        or not np.isfinite(radii).all()
        or np.any(radii <= 0)
    ):
        raise ValueError("Expected two complete hand frames with 25 landmarks each")
    roots = [0, 25]
    for i, parent in enumerate(parents):
        base = (i // 25) * 25
        if type(parent) is not int or (
            (parent != -1 or roles[i] != "wrist")
            if i in roots
            else not base <= parent < i
        ):
            raise ValueError("Invalid hand hierarchy")
    for i in roots:
        if roles[i : i + 25].count("tip") != 5:
            raise ValueError("Expected five fingertips per hand")
    world = xyz[roots] @ matrices[:, :3, :3] + matrices[:, None, 3, :3]
    if np.max(np.linalg.norm(world - wrists, axis=2)) > 5e-5:
        raise ValueError("Hand roots do not match the animated wrist sockets")
    children = np.flatnonzero(np.asarray(parents) >= 0)
    sources = np.asarray(parents)[children]
    links = xyz[children] - xyz[sources]
    lengths = np.linalg.norm(links, axis=-1)
    if np.any(lengths < 1e-6):
        raise ValueError("Coincident hand landmarks have no direction")
    result = dict(
        child=children.tolist(),
        length_m=lengths.tolist(),
        unit_vector=unit(links).tolist(),
        names=names,
        parents=parents,
        role=roles,
        xyz_m=xyz.tolist(),
        radius_m=radii.tolist(),
    )
    if "open_xyz_m" in frame:
        trial = np.asarray(frame["open_xyz_m"], dtype=float)
        if (
            trial.shape != (31, 50, 3)
            or not np.isfinite(trial).all()
            or not np.allclose(trial[0], xyz, rtol=0, atol=1e-6)
            or not np.allclose(trial[:, roots], xyz[roots], rtol=0, atol=1e-6)
        ):
            raise ValueError(
                "The finger test must start closed and keep both wrist origins fixed"
            )
        opened_lengths = np.linalg.norm(trial[:, children] - trial[:, sources], axis=-1)
        if not np.allclose(opened_lengths, lengths, rtol=0, atol=1e-5):
            raise ValueError("The finger test changes a link length")
        result["open_xyz_m"] = trial.tolist()
    return result


def sample(path, events, shot=None, hands=None):
    from pxr import Usd, UsdGeom, UsdSkel

    stage = Usd.Stage.Open(str(path))
    fps = stage.GetTimeCodesPerSecond()
    n = int(stage.GetEndTimeCode()) + 1
    if (
        stage.GetStartTimeCode() != 0
        or stage.GetEndTimeCode() != n - 1
        or stage.GetFramesPerSecond() != fps
        or not 0 < fps <= 2000
        or not 10 <= n <= 5000
        or UsdGeom.GetStageMetersPerUnit(stage) != 1
        or UsdGeom.GetStageUpAxis(stage) != "Y"
    ):
        raise ValueError("Expected a Y-up, metre-scale swing starting at key 0")
    keys = phases(events, n)
    times = list(range(n))
    names, _, _, body, _, _ = fk(stage, "/Golfer", "ClubAnimation", times)
    if tuple(names) != tuple(_NAMES):
        raise ValueError("Unexpected joint order")
    sk = UsdSkel.Skeleton.Get(stage, "/Golfer/Skeleton")
    hierarchy = list(sk.GetJointsAttr().Get())
    actual_parents = [-1] + [
        hierarchy.index(j.rsplit("/", 1)[0]) for j in hierarchy[1:]
    ]
    if not np.array_equal(actual_parents, _PARENT):
        raise ValueError("Unexpected joint hierarchy")
    animation = UsdSkel.Animation.Get(stage, "/Golfer/ClubAnimation")
    q = animation.GetRotationsAttr()
    bind = np.asarray(sk.GetBindTransformsAttr().Get())
    rests = np.asarray(animation.GetTranslationsAttr().Get(0))
    equipment = UsdGeom.Xformable(stage.GetPrimAtPath("/Equipment"))
    if equipment.GetTimeSamples() != times:
        raise ValueError("Expected equipment keys on the body clock")
    matrices = np.array([equipment.GetLocalTransformation(k) for k in times])
    rigid(matrices)
    centers = matrices[:, 3, :3]
    grooves = UsdGeom.Mesh.Get(stage, "/Equipment/Head/Grooves")
    spot = np.asarray(grooves.GetPointsAttr().Get(), dtype=float).mean(0)
    butt = UsdGeom.Mesh.Get(stage, "/Equipment/Shaft/Butt")
    hosel = UsdGeom.Mesh.Get(stage, "/Equipment/Shaft/Hosel")
    limits = [
        float(np.asarray(butt.GetPointsAttr().Get())[:, 2].max()),
        float(np.asarray(hosel.GetPointsAttr().Get())[:, 2].min()),
    ]
    head = spot @ matrices[:, :3, :3] + centers
    xyz = body[:, :, 3, :3]
    guide = measures(xyz, matrices[:, 2, :3], head, keys[0], keys[6])
    series = guide.pop("series")
    for name, points in zip(
        [*_NAMES, "Clubhead", "Grip"],
        [*xyz.transpose(1, 0, 2), head, centers],
        strict=True,
    ):
        series.update(
            {f"{name}_{axis}_m": points[:, j] for j, axis in enumerate("xyz")}
        )
    tracks = np.column_stack(list(series.values()))
    if not np.isfinite(tracks).all():
        raise ValueError("Nonfinite motion")
    ball = None
    if shot is not None:
        if shot.get("impact", keys[6]) != keys[6] or shot.get("fps", fps) != fps:
            raise ValueError("Ball timing disagrees with the paired swing")
        params = np.array([shot["ball_m"], shot["velocity_mps"]], dtype=float)
        if params.shape != (2, 3) or not np.isfinite(params).all():
            raise ValueError("Expected a three-dimensional origin and velocity")
        ball = params.tolist()
    return dict(
        events=keys,
        n=n,
        fps=fps,
        parents=_PARENT.tolist(),
        joints=list(_NAMES),
        hands=hand_frame(hands, matrices, xyz[:, [8, 12]])
        if hands is not None
        else None,
        rests=rests.tolist(),
        inverseBind=packed(np.linalg.inv(bind)),
        roots=packed(xyz[:, 0]),
        poses=packed(np.array([q.Get(k) for k in times])),
        grip=packed(centers),
        rotation=packed(quaternions(matrices[:, :3, :3].transpose(0, 2, 1))),
        face=spot.tolist(),
        limits=limits,
        head=packed(head),
        guide=guide,
        ball=ball,
        columns=list(series),
        data=packed(tracks),
        meshes=meshes(stage),
    )


def verified(path, digest):
    data = path.read_bytes()
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError("Expected unmodified npm package three@0.160.0")
    return data.decode("utf-8")


def export(source, events, three, output, shot=None, hands=None):
    script = verified(three / "build/three.min.js", SCRIPT)
    license_text = verified(three / "LICENSE", LICENSE)
    report = sample(source, events, shot, hands)
    payload = json.dumps(report, allow_nan=False, separators=(",", ":")).replace(
        "<", r"\u003c"
    )
    html = (
        Path(__file__)
        .with_suffix(".html")
        .read_text()
        .replace("/*LIBRARY*/", script)
        .replace("/*NOTICE*/", license_text)
        .replace("/*MOTION*/", payload)
    )
    with output.open("x", encoding="utf-8") as f:
        f.write(html)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for k in ["source", "events", "three", "output"]:
        p.add_argument(k, type=Path)
    p.add_argument("--shot", type=Path)
    p.add_argument("--hands", type=Path)
    args = p.parse_args()
    frame_path = args.hands or args.events.with_name("hand_frame.json")
    export(
        args.source,
        json.loads(args.events.read_text()),
        args.three,
        args.output,
        json.loads(args.shot.read_text()) if args.shot else None,
        json.loads(frame_path.read_text())
        if args.hands or frame_path.exists()
        else None,
    )
