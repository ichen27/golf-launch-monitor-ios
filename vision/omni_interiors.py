"""Export just the static practice room and simulator from the shared study.

Run as python -m vision.omni_interiors Indoor.blend Scenes --blender BLENDER.
Blender evaluates its own geometric modifiers. OpenUSD authors all materials,
lights and references on the host. No Blender camera or render is used.
"""

import argparse
import json
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np

SETS = ("Home", "Bay")
CULLED = {"Home ball", "Bay ball"}
ACTOR = "Player and cameras"
SCREEN = "Woven impact screen"


def include_object(name, kind, hidden, collections):
    return (
        kind in ("MESH", "LIGHT")
        and not hidden
        and name not in CULLED
        and ACTOR not in collections
    )


def _describe(mat):
    tree = mat.node_tree
    slots = tree.nodes["Principled BSDF"].inputs
    data = dict(
        color=list(mat.diffuse_color[:3]),
        roughness=slots["Roughness"].default_value,
        metal=slots["Metallic"].default_value,
    )
    ramp = next((n for n in tree.nodes if n.type == "VALTORGB"), None)
    if ramp:
        data["range"] = [list(point.color[:3]) for point in ramp.color_ramp.elements]
    return data


def _values(collection, prop, n, dtype):
    values = np.empty(len(collection) * n, dtype)
    collection.foreach_get(prop, values)
    return values.reshape(-1, n) if n != 1 else values


def extract(folder):
    """Only called in Blender. Preserve the active surface origin in world metres."""
    import bpy

    shared = bpy.data.collections[ACTOR]
    for name in SETS:
        scene = bpy.data.scenes[name]
        bpy.context.window.scene = scene
        scene.frame_set(4)
        if (
            scene.collection.children.get(ACTOR) != shared
            or name + " ball" not in scene.objects
        ):
            raise ValueError("Missing registered actor collection or active ball")
        graph = bpy.context.evaluated_depsgraph_get()
        materials = {}
        objects = []
        lights = []
        for ob in scene.objects:
            if not include_object(
                ob.name, ob.type, ob.hide_render, [c.name for c in ob.users_collection]
            ):
                continue
            evaluated = ob.evaluated_get(graph)
            transform = np.asarray(evaluated.matrix_world)
            if ob.type == "LIGHT":
                lights.append(
                    dict(
                        name=ob.name,
                        transform=transform.tolist(),
                        color=list(ob.data.color),
                    )
                )
                continue
            mesh = evaluated.data
            points = _values(mesh.vertices, "co", 3, np.float32)
            points = points @ transform[:3, :3].T + transform[:3, 3]
            indices = _values(mesh.loops, "vertex_index", 1, np.int32)
            counts = _values(mesh.polygons, "loop_total", 1, np.int32)
            normals = _values(
                mesh.corner_normals, "vector", 3, np.float32
            ) @ np.linalg.inv(transform[:3, :3])
            normals /= np.maximum(1e-8, np.linalg.norm(normals, axis=1, keepdims=True))
            mat = ob.active_material
            if mat.name not in materials:
                materials[mat.name] = _describe(mat)
            uv = np.empty((0, 2))
            if mat.name == SCREEN:
                uv = _values(mesh.uv_layers.active.data, "uv", 2, np.float32)
                image = next(
                    n.image for n in mat.node_tree.nodes if n.type == "TEX_IMAGE"
                )
                (folder / "screen.png").write_bytes(image.packed_file.data)
            key = f"{name}-{len(objects)}.npz"
            np.savez(
                folder / key,
                points=points,
                indices=indices,
                counts=counts,
                normals=normals,
                uv=uv,
            )
            objects.append(dict(name=ob.name, material=mat.name, file=key))
        payload = dict(materials=materials, objects=objects, lights=lights)
        (folder / (name + ".json")).write_text(json.dumps(payload))
        print(name, len(objects), len(lights), flush=True)


# Width, height and renderer intensity. These are exposure settings, not lux.
PANELS = {
    "Ceiling softbox": (0.92, 1.45, 4600),
    "Ceiling softbox.001": (1.28, 1.36, 3150),
    "Ceiling softbox.002": (0.90, 1.35, 2380),
    "Hitting spot": (0.58, 0.58, 34500),
    "Screen bounce": (2.1, 1.5, 560),
    "Camera fill": (1.58, 1.58, 635),
    "Rim.001": (0.77, 1.05, 2540),
}
WOOD = ("Brushed ash", "Wenge veneer", "Desk oak")
CARPET = ("Forest green tufts", "Run-out turf", "Olive hitting carpet")


def surface_uv(points, indices, counts, material):
    """Box projection at fixed physical scale for each material, in world axes."""
    period = 1.8 if material.startswith(WOOD) else 1.15 if material in CARPET else 0.53
    corners = points[indices]
    starts = np.cumsum(counts) - counts
    cross = np.cross(
        corners[starts + 1] - corners[starts], corners[starts + 2] - corners[starts]
    )
    axis = np.repeat(np.abs(cross).argmax(axis=1), counts)
    uv = corners[:, [0, 1]]
    uv[axis == 0] = corners[axis == 0, 1:]
    uv[axis == 1, 1] = corners[axis == 1, 2]
    return uv / period


def _maps(name, shades, seed, folder, stem):
    """Replace the Blender-only procedural nodes with tileable physical-scale maps."""
    import cv2

    rng = np.random.default_rng(seed)
    wood = name.startswith(WOOD)
    carpet = name in CARPET
    size = 768 if carpet or wood else 384
    v, u = np.indices((size, size), dtype=np.float32) / size

    def noise(w, h):
        raw = rng.standard_normal((h, w), dtype=np.float32)
        return cv2.remap(raw, u * w, v * h, cv2.INTER_CUBIC, borderMode=cv2.BORDER_WRAP)

    if wood:
        warp = 0.004 * noise(3, 5) + 0.0014 * noise(6, 12)
        v += warp
        grain = 0.11 * noise(7, 92) + 0.09 * noise(17, 405) + 0.046 * noise(61, 674)
        grain += 0.042 * np.cos(np.pi * 2 * (v * 137 + noise(5, 19)))
        strength = 0.54
    elif carpet:
        grain = (
            0.057 * noise(6, 3)
            + 0.076 * noise(56, 36)
            + 0.102 * noise(176, 115)
            + 0.175 * noise(710, 576)
        )
        strength = 1.7
    else:
        grain = (
            0.08 * noise(82, 49)
            + 0.12 * noise(342, 362)
            + 0.046 * np.sin(u * 2 * np.pi * 166) * np.sin(v * 2 * np.pi * 144)
        )
        strength = 0.84
    low, high = np.asarray(shades, dtype=np.float32)
    rgb = low + (high - low) * np.clip(0.5 + grain, 0, 1)[..., None]
    color = np.where(rgb < 0.0031308, 12.92 * rgb, 1.055 * rgb ** (1 / 2.4) - 0.055)
    dy, dx = np.gradient(grain)
    normal = np.stack((-strength * dx, strength * dy, np.ones_like(dx)), axis=-1)
    normal = 0.5 + 0.5 * normal / np.linalg.norm(normal, axis=2, keepdims=True)
    for suffix, values in (("", color), ("_normal", normal)):
        filename = folder / (stem + suffix + ".png")
        image = np.clip(np.rint(values[:, :, ::-1] * 255), 0, 255).astype(np.uint8)
        if not cv2.imwrite(str(filename), image):
            raise OSError(filename)


def _materials(stage, folder, src, mats, gain):
    from pxr import Gf, Sdf, Tf, UsdShade

    from .omni_venue import _texture
    from .video_detail_course import _material

    result = {}
    for i, (name, info) in enumerate(mats.items()):
        stem = Tf.MakeValidIdentifier(name)
        path = "/Set/Looks/" + stem
        result[name] = _material(
            stage, path, info["color"], info["roughness"], info["metal"]
        )
        if "range" in info:
            _maps(name, info["range"], 743 + i, folder, stem)
            _texture(stage, path, stem + ".png")
            _texture(stage, path, stem + "_normal.png", normal=True)
        if name == SCREEN:
            (folder / "screen.png").write_bytes((src / "screen.png").read_bytes())
            _texture(stage, path, "screen.png", projection=True)
            tex = UsdShade.Shader.Get(stage, path + "/Color")
            tex.GetInput("scale").Set(Gf.Vec4f(gain, gain, gain, 1))
            tex.GetInput("sourceColorSpace").Set("sRGB")
        if name == "Diffuser":
            shader = UsdShade.Shader.Get(stage, path + "/Surface")
            shader.CreateInput("emissiveColor", Sdf.ValueTypeNames.Color3f).Set(
                Gf.Vec3f(2.6, 2.4, 2.1)
            )
    return result


def _mesh(stage, item, attrs, mat, textured):
    from pxr import Sdf, Tf, UsdGeom, UsdShade, Vt

    points, indices, counts, normals, uv = (
        attrs[k] for k in ("points", "indices", "counts", "normals", "uv")
    )
    mesh = UsdGeom.Mesh.Define(
        stage, "/Set/Objects/" + Tf.MakeValidIdentifier(item["name"])
    )
    mesh.CreatePointsAttr(
        Vt.Vec3fArray.FromNumpy(np.ascontiguousarray(points, dtype="f"))
    )
    mesh.CreateExtentAttr(
        Vt.Vec3fArray.FromNumpy(np.array([points.min(0), points.max(0)], dtype="f"))
    )
    mesh.CreateFaceVertexIndicesAttr(Vt.IntArray.FromNumpy(indices))
    mesh.CreateFaceVertexCountsAttr(Vt.IntArray.FromNumpy(counts))
    mesh.CreateSubdivisionSchemeAttr("none")
    mesh.CreateDoubleSidedAttr(True)
    mesh.CreateNormalsAttr(
        Vt.Vec3fArray.FromNumpy(np.ascontiguousarray(normals, dtype="f"))
    )
    mesh.SetNormalsInterpolation("faceVarying")
    if textured:
        uv = surface_uv(points, indices, counts, item["material"])
    if len(uv):
        st = UsdGeom.PrimvarsAPI(mesh).CreatePrimvar(
            "st", Sdf.ValueTypeNames.TexCoord2fArray, "faceVarying"
        )
        st.Set(Vt.Vec2fArray.FromNumpy(np.ascontiguousarray(uv, dtype="f")))
    UsdShade.MaterialBindingAPI.Apply(mesh.GetPrim()).Bind(mat)


def author(src, dest, name, panel_gain=1.0, projector=1.4):
    from pxr import Gf, Tf, Usd, UsdGeom, UsdLux, UsdUtils

    if name not in SETS or not all(
        np.isfinite(n) and n > 0 for n in (panel_gain, projector)
    ):
        raise ValueError("Invalid set or gain")
    scene = json.loads((src / f"{name}.json").read_text())
    maps = dest / name / "maps"
    maps.mkdir(parents=True, exist_ok=False)
    file = maps.parent / "Set.usdc"
    stage = Usd.Stage.CreateNew(str(file))
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    stage.SetDefaultPrim(UsdGeom.Xform.Define(stage, "/Set").GetPrim())
    for scope in ("Looks", "Lights", "Objects"):
        UsdGeom.Scope.Define(stage, "/Set/" + scope)
    mats = _materials(stage, maps, src, scene["materials"], projector)
    for ob in scene["objects"]:
        with np.load(src / ob["file"], allow_pickle=False) as attrs:
            mat = ob["material"]
            _mesh(stage, ob, attrs, mats[mat], "range" in scene["materials"][mat])
    for light in scene["lights"]:
        w, h, level = PANELS[light["name"]]
        lamp = UsdLux.RectLight.Define(
            stage, "/Set/Lights/" + Tf.MakeValidIdentifier(light["name"])
        )
        lamp.AddTransformOp().Set(Gf.Matrix4d(np.array(light["transform"]).T.tolist()))
        lamp.CreateWidthAttr(w)
        lamp.CreateHeightAttr(h)
        lamp.CreateColorAttr(Gf.Vec3f(*light["color"]))
        lamp.CreateIntensityAttr(level * panel_gain)
    stage.GetRootLayer().Save()
    layers, files, missing = UsdUtils.ComputeAllDependencies(str(file))
    expected = set(maps.iterdir())
    if missing or len(layers) != 1 or set(map(Path, files)) != expected:
        raise ValueError("Unresolved or unexpected set assets")
    meshes = [p for p in stage.Traverse() if p.IsA(UsdGeom.Mesh)]
    if len(meshes) != len(scene["objects"]):
        raise ValueError("Missing static mesh")
    print(file, len(meshes), "meshes", len(files), "maps", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--blender", default="blender")
    parser.add_argument("--home-gain", type=float, default=1.0)
    parser.add_argument("--bay-gain", type=float, default=1.0)
    parser.add_argument("--projector", type=float, default=1.4)
    args = parser.parse_args()
    args.out.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(dir=args.out) as tmp:
        subprocess.run(
            [
                args.blender,
                "-b",
                str(args.source.resolve()),
                "-t",
                "2",
                "--python-exit-code",
                "1",
                "-P",
                str(Path(__file__).resolve()),
                "--",
                "extract",
                str(Path(tmp).resolve()),
            ],
            check=True,
        )
        for name, gain in zip(SETS, (args.home_gain, args.bay_gain)):
            author(Path(tmp), args.out.resolve(), name, gain, args.projector)


if __name__ == "__main__":
    if "--" in sys.argv and sys.argv[sys.argv.index("--") + 1 :][:1] == ["extract"]:
        extract(Path(sys.argv[-1]))
    else:
        main()
