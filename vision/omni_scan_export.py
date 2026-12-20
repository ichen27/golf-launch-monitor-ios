"""Extract a privately obtained, metered 3DPEOPLE rest mesh in Blender."""

import sys
from pathlib import Path

import numpy as np


def export(fbx, output):
    import bpy

    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.fbx(filepath=str(fbx.resolve()), use_anim=False)
    objects = bpy.context.scene.objects
    (armature,) = [o for o in objects if o.type == "ARMATURE"]
    bones = armature.data.bones
    names = ["Pelvis", "Spine", "Spine1", "Spine2", "Neck", "Head"]
    for prefix in ("L_", "R_"):
        names.extend(
            prefix + s
            for s in (
                "Clavicle",
                "UpperArm",
                "Forearm",
                "Hand",
                "Thigh",
                "Calf",
                "Foot",
            )
        )
    joints = np.array([armature.matrix_world @ bones[k].head_local for k in names])
    if not 1.45 < joints[names.index("Head"), 2] < 1.85:
        raise ValueError("Expected a standing, Z-up rest pose in metres")
    rest, weights, faces, st = [], [], [], []
    for obj in objects:
        if obj.type != "MESH":
            continue
        mesh = obj.data
        mesh.calc_loop_triangles()
        offset = len(rest)
        for vertex in mesh.vertices:
            rest.append(obj.matrix_world @ vertex.co)
            w = np.zeros(len(names))
            for item in vertex.groups:
                name = obj.vertex_groups[item.group].name
                if name.startswith(("Bn_", "Be_", "PtCns_")):
                    name = "Head"
                if name[2:].startswith(("Thumb", "Index", "Middle", "Ring", "Pinky")):
                    name = name[:2] + "Hand"
                name = name.replace("Toe0", "Foot")
                w[names.index(name)] += item.weight
            if w.sum() <= 0:
                raise ValueError(f"Missing skin weights on {obj.name}")
            weights.append(w / w.sum())
        uv = mesh.uv_layers.active.data
        for face in mesh.loop_triangles:
            faces.append([offset + i for i in face.vertices])
            st.append([tuple(uv[i].uv) for i in face.loops])

    xyz, faces, weights = np.array(rest), np.array(faces), np.array(weights)
    # Trim at the wrist. Cuffs on the gripping hands overlap the cut.
    keep = np.ones(len(xyz), bool)
    for side in ("L_", "R_"):
        h, a = names.index(side + "Hand"), names.index(side + "Forearm")
        axis = joints[h] - joints[a]
        distal = (xyz - joints[h]) @ axis > -0.003 * np.linalg.norm(axis)
        keep &= ~(distal & (weights[:, h] + weights[:, a] > 0.5))
        weights[:, a] += weights[:, h]
        weights[:, h] = 0
    complete = keep[faces].all(axis=1)
    used, new = np.unique(faces[complete].ravel(), return_inverse=True)
    with output.open("xb") as stream:
        np.savez_compressed(
            stream,
            rest=xyz[used],
            triangles=new.reshape(-1, 3).astype("i"),
            st=np.array(st, dtype="f")[complete].reshape(-1, 2),
            joints=joints,
            names=names,
            weights=weights[used].astype("f"),
        )
    print(f"Exported {len(used)} vertices and {len(new) // 3} faces")


if __name__ == "__main__":
    export(*map(Path, sys.argv[sys.argv.index("--") + 1 :]))
