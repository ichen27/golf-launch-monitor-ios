"""Import the reviewed Cove stage without Unreal's USD translator.

Outside the editor, run
    python native_geometry.py /path/to/Cove/Cove.usda /path/to/cache

In a fresh editor level with Python, Procedural Mesh Component and Geometry
Scripting enabled, call
    materials = {"ground": turf, "water": pond, "ocean": sea, "color": leaves}
    actors = native_geometry.build(cache, materials, asset_root="/Game/CoveMeshes")

All four materials are Unreal MaterialInterface objects. Ground reads Ground.jpg
via UV0. The foliage shader reads linear vertex color. Use two-sided shading for leaves
and thin flags. Geometry Scripting stores repeated designs as static meshes in a
fresh content folder and uses a single instanced component per design. Omit
asset_root to use only procedural meshes. The latter option uses more memory.
The caller controls sky, lighting, shot graphics, cameras and level saving.
"""

import argparse
import json
import math
import re
import struct
import zipfile
from collections import defaultdict
from pathlib import Path


def _placement(matrix):
    """Map Gf row-vector affine matrices from east/north/up to north/east/up."""
    import numpy as np

    order = [1, 0, 2, 3]
    m = np.asarray(matrix, dtype=float).T[order][:, order]
    scale = np.linalg.norm(m[:3, :3], axis=0)
    angle = math.atan2(m[1, 0], m[0, 0])
    c, s = math.cos(angle), math.sin(angle)
    basis = np.array([[c, -s, 0], [s, c, 0], [0, 0, 1]]) * scale
    if (
        not np.isfinite(m).all()
        or (scale <= 0).any()
        or not np.allclose(m[:3, :3], basis, atol=1e-5)
        or not np.allclose(m[3], [0, 0, 0, 1])
    ):
        raise ValueError("Cove placements require positive scale and yaw only")
    return [m[:3, 3].tolist(), math.degrees(angle), scale.tolist()]


def _buffers(mesh, ground):
    import numpy as np
    from pxr import UsdGeom

    points = np.asarray(mesh.GetPointsAttr().Get(), dtype=np.float32)
    indices = np.asarray(mesh.GetFaceVertexIndicesAttr().Get(), dtype="<i4")
    counts = np.asarray(mesh.GetFaceVertexCountsAttr().Get())
    if (
        not len(counts)
        or not (counts == 3).all()
        or len(indices) != 3 * len(counts)
        or indices.min() < 0
        or indices.max() >= len(points)
    ):
        raise ValueError(f"Invalid triangles at {mesh.GetPath()}")
    if ground:
        normals = np.asarray(mesh.GetNormalsAttr().Get(), dtype=np.float32)
        uv = np.array(
            UsdGeom.PrimvarsAPI(mesh).GetPrimvar("st").Get(), dtype=np.float32
        )
        # JPEG rows progress south while the stage's T axis runs north.
        uv[:, 1] = 1 - uv[:, 1]
        colors = np.ones_like(points)
    else:
        colors = np.asarray(mesh.GetDisplayColorPrimvar().Get(), dtype=np.float32)
        uv = np.zeros((len(points), 2), dtype=np.float32)
        tri = indices.reshape(-1, 3)
        a, b, c = points[tri].transpose(1, 0, 2)
        weighted = np.cross(b - a, c - a)
        normals = np.zeros_like(points)
        for column in tri.T:
            np.add.at(normals, column, weighted)
        normals /= np.maximum(np.linalg.norm(normals, axis=1, keepdims=True), 1e-15)
    # Keep the USD index order. Swapping east and north already converts the
    # counterclockwise USD faces to Unreal's clockwise front faces.
    vertices = np.column_stack(
        (points[:, [1, 0, 2]], normals[:, [1, 0, 2]], uv, colors)
    ).astype("<f4")
    if (
        vertices.shape != (len(points), 11)
        or not np.isfinite(vertices).all()
        or not np.allclose(np.linalg.norm(normals, axis=1), 1, atol=1e-4)
    ):
        raise ValueError(f"Invalid vertex data at {mesh.GetPath()}")
    return vertices.tobytes(), indices.tobytes()


def prepare(stage_path, directory):
    """Translate the composed stage once, storing each shared mesh only once."""
    from pxr import Usd, UsdGeom

    stage = Usd.Stage.Open(str(Path(stage_path).resolve()))
    if UsdGeom.GetStageUpAxis(stage) != UsdGeom.Tokens.z or not math.isclose(
        UsdGeom.GetStageMetersPerUnit(stage), 0.01
    ):
        raise ValueError("Expected Z-up Cove stage in centimetres")
    course = stage.GetPrimAtPath("/Cove/Course")
    parts = defaultdict(list)
    for prim in course.GetChildren():
        name = re.fullmatch(r"([a-z0-9_]+)_\d{4}", prim.GetName())
        if not name:
            raise ValueError(f"Unknown Cove placement {prim.GetPath()}")
        parts[name.group(1)].append(prim)
    if len(parts["ground"]) != 1:
        raise ValueError("Missing the reviewed Cove terrain")
    path = Path(directory) / "CoveMeshes.zip"
    path.parent.mkdir(parents=True, exist_ok=True)
    manifest = []
    with zipfile.ZipFile(path, "w") as output:
        for key, group in parts.items():
            base = group[0]
            poses = [
                _placement(UsdGeom.Xformable(p).GetLocalTransformation()) for p in group
            ]
            surface = "water" if key in ("water", "ocean") else "color"
            patches = [base]
            if key == "ground":
                surface = "ground"
                patches = base.GetChildren()
                if len(patches) != 19:
                    raise ValueError("Expected 19 individual terrain sections")
            for patch in patches:
                name = patch.GetName() if key == "ground" else key
                mesh = UsdGeom.Mesh(patch.GetChild("Geometry"))
                vertices, indices = _buffers(mesh, key == "ground")
                output.writestr(name + ".vertices", vertices)
                output.writestr(name + ".indices", indices)
                manifest.append(dict(name=name, surface=surface, poses=poses))
        output.writestr("manifest.json", json.dumps(manifest))
    return path


def _transform(u, pose):
    xyz, yaw, scale = pose
    return u.Transform(u.Vector(*xyz), u.Rotator(yaw=yaw), u.Vector(*scale))


def _add_component(u, actor, cls):
    subsystem = u.get_engine_subsystem(u.SubobjectDataSubsystem)
    root = subsystem.k2_gather_subobject_data_for_instance(actor)[0]
    params = u.AddNewSubobjectParams(parent_handle=root, new_class=cls)
    _, reason = subsystem.add_new_subobject(params)
    component = actor.get_component_by_class(cls)
    if not component:
        raise RuntimeError(f"Could not attach {cls.__name__}: {reason}")
    return component


def _read(u, archive, name):
    xyz, normals, uv, rgba = [], [], [], []
    data = archive.read(name + ".vertices")
    for x, y, z, i, j, k, s, t, r, g, b in struct.iter_unpack("<11f", data):
        xyz.append(u.Vector(x, y, z))
        normals.append(u.Vector(i, j, k))
        uv.append(u.Vector2D(s, t))
        rgba.append(u.LinearColor(r, g, b, 1.0))
    indices = archive.read(name + ".indices")
    if not xyz or not indices or len(indices) % 12:
        raise ValueError(f"Empty or incomplete mesh for {name}")
    if any(i < 0 or i >= len(xyz) for (i,) in struct.iter_unpack("<i", indices)):
        raise ValueError(f"Invalid triangle indices for {name}")
    return xyz, normals, uv, rgba, indices


def _static_mesh(u, buffers, path):
    xyz, normals, uv, rgba, indices = buffers
    data = u.GeometryScriptSimpleMeshBuffers()
    data.set_editor_property("vertices", xyz)
    data.set_editor_property("normals", normals)
    data.set_editor_property("uv0", uv)
    data.set_editor_property("vertex_colors", rgba)
    data.set_editor_property(
        "triangles", [u.IntVector(*f) for f in struct.iter_unpack("<3i", indices)]
    )
    dynamic = u.DynamicMesh()
    u.GeometryScript_MeshEdits.append_buffers_to_mesh(dynamic, data)
    options = u.GeometryScriptCreateNewStaticMeshAssetOptions()
    options.set_editor_property("enable_collision", False)
    options.set_editor_property("enable_recompute_tangents", True)
    asset, result = (
        u.GeometryScript_NewAssetUtils.create_new_static_mesh_asset_from_mesh(
            dynamic, path, options
        )
    )
    if not asset:
        raise RuntimeError(f"Failed to create {path}: {result}")
    return asset


def _procedural(u, component, buffers):
    xyz, normals, uv, rgba, indices = buffers
    triangles = list(struct.unpack(f"<{len(indices) // 4}i", indices))
    component.create_mesh_section_linear_color(
        0, xyz, triangles, normals, uv, [], [], [], rgba, [], False, False
    )


def iter_build(directory, materials, *, asset_root=None, only=None):
    """Yield one native actor at a time for tick-based imports into an empty level.

    Optional 'only' accepts individual names such as Tee, Green_02 or cypress.
    Material keys for specific parts override the default surface assignment.
    """
    import unreal as u

    if asset_root is not None and not re.fullmatch(
        r"/Game(?:/[a-zA-Z0-9_]+)+", asset_root
    ):
        raise ValueError("Use a new project content folder such as /Game/CoveMeshes")
    editor = u.get_editor_subsystem(u.EditorActorSubsystem)
    with zipfile.ZipFile(Path(directory) / "CoveMeshes.zip") as archive:
        parts = json.loads(archive.read("manifest.json"))
        if only is not None:
            wanted = {only} if isinstance(only, str) else set(only)
            parts = [p for p in parts if p["name"] in wanted]
            if len(parts) != len(wanted):
                raise ValueError("Requested part does not exist")
        for part in parts:
            name = part["name"]
            if not re.fullmatch(r"[A-Za-z0-9_]+", name) or not part["poses"]:
                raise ValueError(f"Invalid native mesh entry {name}")
            if not materials.get(name, materials.get(part["surface"])):
                raise ValueError(f"Missing material for {name}")
            if asset_root and len(part["poses"]) > 1:
                path = f"{asset_root}/SM_{name}"
                if u.EditorAssetLibrary.does_asset_exist(path):
                    raise FileExistsError(f"{path} exists, choose a new asset root")
        for part in parts:
            name, poses = part["name"], part["poses"]
            material = materials.get(name, materials.get(part["surface"]))
            buffers = _read(u, archive, name)
            instanced = asset_root is not None and len(poses) > 1
            if instanced:
                mesh = _static_mesh(u, buffers, f"{asset_root}/SM_{name}")
            actor = editor.spawn_actor_from_class(u.Actor, u.Vector(), u.Rotator())
            if not actor:
                raise RuntimeError(f"Failed to spawn actor for {name}")
            actor.set_actor_label(f"Cove_{name}")
            if instanced:
                component = _add_component(u, actor, u.InstancedStaticMeshComponent)
                component.set_static_mesh(mesh)
                component.add_instances(
                    [_transform(u, pose) for pose in poses], False, False, False
                )
                if component.get_instance_count() != len(poses):
                    raise RuntimeError(f"Incomplete {name} instances")
            else:
                component = _add_component(u, actor, u.ProceduralMeshComponent)
                _procedural(u, component, buffers)
                actor.set_actor_transform(_transform(u, poses[0]), False, True)
            del buffers
            component.set_material(0, material)
            yield actor
            if not instanced:
                for i, pose in enumerate(poses[1:], start=2):
                    copy = editor.duplicate_actor(actor)
                    if not copy:
                        raise RuntimeError(f"Failed to duplicate {name} {i}")
                    copy.set_actor_label(f"Cove_{name}_{i:04d}")
                    copy.set_actor_transform(_transform(u, pose), False, True)
                    yield copy


def build(directory, materials, **options):
    return list(iter_build(directory, materials, **options))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", type=Path)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    print(prepare(args.stage, args.directory))
