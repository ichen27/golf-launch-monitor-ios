"""Blender 5.2 camera review for Dimple OpenUSD. Execute in background mode."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import json
import math
import sys
from pathlib import Path

import bpy


def review(folder, mode, numbers):
    plan = json.loads((folder / "plan.json").read_text())
    info = plan["scene"]
    bpy.ops.wm.read_factory_settings(use_empty=True)
    fn = folder / ("motion.usdc" if mode == "motion" else "impact.usdc")
    bpy.ops.wm.usd_import(
        filepath=str(fn),
        import_cameras=True,
        import_lights=True,
        import_visible_only=False,
    )
    sc = bpy.context.scene
    sc.camera = next(ob for ob in sc.objects if ob.type == "CAMERA")
    for key, (name, color, metal, rough) in json.loads(
        (folder / "materials.json").read_text()
    ).items():
        ob = bpy.data.objects.get(key)
        if not ob or not hasattr(ob.data, "materials") or len(ob.data.materials):
            continue
        m = bpy.data.materials.get(name)
        if m is None:
            m = bpy.data.materials.new(name)
            m.use_nodes = True
            n = m.node_tree.nodes.get("Principled BSDF")
            n.inputs["Base Color"].default_value = (*color, 1)
            n.inputs["Metallic"].default_value = metal
            n.inputs["Roughness"].default_value = rough
        ob.data.materials.append(m)
    sc.render.engine = "CYCLES"
    sc.render.resolution_x = 960
    sc.render.resolution_y = 540
    sc.render.resolution_percentage = 100
    sc.render.image_settings.file_format = "PNG"
    sc.render.image_settings.color_mode = "RGB"
    sc.cycles.samples = 2 if mode == "sharp" else 4
    sc.cycles.max_bounces = 3
    sc.cycles.use_denoising = True
    sc.render.threads_mode = "FIXED"
    sc.render.threads = 2
    sc.cycles.use_animated_seed = False
    sc.render.use_persistent_data = True
    sc.render.use_motion_blur = False
    sky = bpy.data.worlds.new("Sky")
    sky.use_nodes = True
    sc.world = sky
    bg = sky.node_tree.nodes.get("Background")
    indoor = info["environment"] == "simulator"
    late = info["lighting"] == "low-sun"
    sunny = info["lighting"] == "sun"
    if indoor:
        bg.inputs["Color"].default_value = (1, 1, 1, 1)
        bg.inputs["Strength"].default_value = 220.0
        sc.view_settings.exposure = -7.1
        material = bpy.data.materials.get("ScreenLight")
        shader = material.node_tree.nodes.get("Principled BSDF")
        tex = material.node_tree.nodes.new("ShaderNodeTexImage")
        tex.image = bpy.data.images.load(
            str(folder / "maps/limpopo_golf_course_2k.hdr"), check_existing=True
        )
        material.node_tree.links.new(tex.outputs[0], shader.inputs["Emission Color"])
        shader.inputs["Emission Strength"].default_value = 175
    else:
        tree = sky.node_tree
        world = tree.nodes.new("ShaderNodeTexEnvironment")
        path = "sunset_fairway_2k.hdr" if late else "limpopo_golf_course_2k.hdr"
        world.image = bpy.data.images.load(
            str(folder / "maps" / path), check_existing=True
        )
        coords = tree.nodes.new("ShaderNodeTexCoord")
        mapping = tree.nodes.new("ShaderNodeMapping")
        mapping.inputs["Rotation"].default_value[2] = math.radians(
            -72 if late else (33 if sunny else 63)
        )
        tree.links.new(coords.outputs["Generated"], mapping.inputs[0])
        tree.links.new(mapping.outputs[0], world.inputs[0])
        tree.links.new(world.outputs[0], bg.inputs[0])
        bg.inputs["Strength"].default_value = (
            1.08 if late else (1.12 if sunny else 0.85)
        )
        sc.view_settings.exposure = 0.6
    print("CAPTURE", folder.name, mode, [im.name for im in bpy.data.images], flush=True)
    for f in numbers:
        times = plan["frames"][f] if mode == "sharp" else [None]
        for j, v in enumerate(times):
            x = 6 + 240 * v["seconds"] if v is not None else f
            sc.frame_set(math.floor(x), subframe=x - math.floor(x))
            name = f"sharp-{f:03}-{j:02}" if v is not None else f"{mode}-{f:03}"
            print(
                "FRAME",
                name,
                x,
                tuple(sc.objects["Head"].matrix_world.translation),
                flush=True,
            )
            sc.render.filepath = str(folder / (name + ".png"))
            bpy.ops.render.render(write_still=True)


def main():
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("mode", choices=("motion", "sharp", "look"))
    parser.add_argument("frames", type=int, nargs="*")
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :])
    indices = args.frames or (
        [0, 240, 350, 432, 560] if args.mode == "motion" else range(16)
    )
    if min(indices) < 0 or max(indices) > (720 if args.mode == "motion" else 15):
        parser.error("Frame outside stage range")
    review(args.folder.resolve(), args.mode, indices)


if __name__ == "__main__":
    main()
