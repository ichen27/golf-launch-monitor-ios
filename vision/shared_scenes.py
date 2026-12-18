"""Build two indoor sets with a single imported golfer, equipment and camera rig.

Blender 5.2: run with -b --factory-startup -P vision/shared_scenes.py -- build ROOT.
ROOT/Rig is a checked export from vision.shared_rig. No actor is built by a set.
"""

import argparse
import json
import sys
from pathlib import Path

import numpy as np

if __package__:
    from . import room_blender as room
    from . import shared_bay, shared_rig
else:
    sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
    from vision import room_blender as room
    from vision import shared_bay, shared_rig


PAD = 0.0105
VIEWS = ("Behind", "Trail", "Lead")
SETS = ("Home", "Bay")
COLLECTION = "Player and cameras"


def station_params():
    """Reuse room optics relative to the common hitting surface at z=0."""
    for name, (eye, target, lens, style) in room.stations():

        def lower(v):
            return (v[0], v[1], v[2] - PAD)

        yield name, (lower(eye), lower(target), lens, style)


def flight(shot, tick):
    """Same free-flight segment as the range, clipped before indoor obstacles."""
    if tick > shot["impact"] + 12:
        return None
    vx, vy, vz = shot["velocity_mps"]
    t = max(0, tick - shot["impact"]) / shot["fps"]
    return (vz * t, vx * t, room.BALL_DIAMETER / 2 + vy * t - 4.905 * t * t)


def _clock(scene, info):
    scene.render.fps = info["fps"]
    scene.render.fps_base = 1
    scene.frame_start = 0
    scene.frame_end = info["frames"] - 1
    scene["rig_id"] = info["id"]
    scene.render.resolution_percentage = 100
    scene.render.resolution_x = 960
    scene.render.resolution_y = 540
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGB"
    scene.render.filepath = "//" + scene.name + "-"
    for name, key in [
        ("Setup", 4),
        ("Top", 251),
        ("Impact", info["impact"]),
        ("Finish", 592),
    ]:
        scene.timeline_markers.new(name, frame=key)


def _animate_ball(obj, shot):
    for t in range(shot["impact"], shot["impact"] + 14):
        pos = flight(shot, t)
        if pos is not None:
            obj.location = pos
            obj.keyframe_insert("location", frame=t)
        if t in (shot["impact"], shot["impact"] + 13):
            obj.hide_render = obj.hide_viewport = pos is None
            for prop in ("hide_render", "hide_viewport"):
                obj.keyframe_insert(prop, frame=t)


def _bake_gear(scene, gear, frames):
    """Turn Blender's external USD transform cache into local rigid motion."""
    from mathutils import Quaternion

    if any(c.type != "TRANSFORM_CACHE" for c in gear.constraints):
        raise ValueError("Unexpected equipment constraint")
    matrices = []
    for t in range(frames):
        scene.frame_set(t)
        matrices.append(gear.matrix_local.copy())
    if np.ptp([m.translation.z for m in matrices]) < 0.2:
        raise ValueError("Missing equipment motion")
    gear.constraints.clear()
    gear.animation_data_clear()
    gear.rotation_mode = "QUATERNION"
    last = None
    for t, matrix in enumerate(matrices):
        pos, rot, scale = matrix.decompose()
        if max(abs(s - 1) for s in scale) > 1e-5:
            raise ValueError("Unexpected club scaling")
        if last is not None and last.dot(rot) < 0:
            rot.negate()
        last = Quaternion(rot)
        gear.location = pos
        gear.rotation_quaternion = rot
        gear.keyframe_insert("location", frame=t)
        gear.keyframe_insert("rotation_quaternion", frame=t)
    return np.array([np.array(m) for m in matrices])


def _check_actor(objects):
    if len([o for o in objects.values() if o.type == "MESH"]) != 27:
        raise ValueError("Expected all 27 original meshes")
    for name, parent in [
        ("Hands", "Equipment"),
        ("Lead", "Hands"),
        ("Trail", "Hands"),
        ("Grip", "Shaft"),
        ("Tube", "Shaft"),
        ("Blade", "Head"),
        ("Head", "Equipment"),
        ("Shaft", "Equipment"),
        ("Equipment", "PlayerIron"),
        ("Skeleton", "Golfer"),
    ]:
        if objects[name].parent != objects[parent]:
            raise ValueError("Missing shared attachment: " + name)
    if not objects["Skeleton"].animation_data:
        raise ValueError("Missing rig animation")


def _import(scene, root, info):
    import bpy

    before = set(scene.objects)
    bpy.ops.wm.usd_import(
        filepath=str(root / "Rig/Actor.usda"),
        import_visible_only=False,
        set_frame_range=True,
    )
    actor = set(scene.objects) - before
    objects = {o.name: o for o in actor}
    _check_actor(objects)
    matrices = _bake_gear(scene, objects["Equipment"], info["frames"])
    group = bpy.data.collections.new(COLLECTION)
    group["rig_id"] = info["id"]
    scene.collection.children.link(group)
    for name, params in station_params():
        actor.add(room.camera("View " + name, params))
    for ob in actor:
        for coll in list(ob.users_collection):
            coll.objects.unlink(ob)
        group.objects.link(ob)
    for cache in list(bpy.data.cache_files):
        if cache.users == 0:
            bpy.data.batch_remove(ids=(cache,))
    scene.frame_set(4)
    scene.camera = group.objects["View Trail"]
    return group, matrices


def _home(scene):
    import bpy

    mats, ball, _, rose = room.setup(scene)
    rose.hide_render = rose.hide_viewport = True
    for ob in scene.objects:
        if ob.name.startswith("Bottle") or ob in mats["cream"]:
            ob.hide_render = ob.hide_viewport = True
    # Bring the mat to z=0. The stance pad compensates for the raised mat
    # without changing club reach, limb lengths or the ball's apparent size.
    room.box(
        "Stance pad",
        (-0.75, -0.06, PAD / 2),
        (0.64, 0.94, PAD),
        mats["green"][1].active_material,
        0.004,
    )
    for ob in scene.objects:
        if ob.parent is None:
            ob.location.z -= PAD
    ball.name = "Home ball"
    ball.location = (0, 0, room.BALL_DIAMETER / 2)
    bpy.context.view_layer.update()
    return ball


def build(root):
    import bpy
    from mathutils import Vector

    info = shared_rig.verify(root / "Rig")
    shot = json.loads((root / "Rig/shot.json").read_text())
    room.bpy = bpy
    room.Vector = Vector
    bpy.ops.wm.read_factory_settings(use_empty=True)
    home = bpy.context.scene
    home.name = "Home"
    home.world = bpy.data.worlds.new("Room")
    ball = _home(home)
    _clock(home, info)
    group, expected = _import(home, root, info)
    bay = bpy.data.scenes.new("Bay")
    bpy.context.window.scene = bay
    bay.world = bpy.data.worlds.new("Simulator")
    _clock(bay, info)
    bay.render.engine = "CYCLES"
    bay.cycles.use_denoising = True
    bay.cycles.max_bounces = 4
    bay.cycles.diffuse_bounces = 3
    bay.cycles.glossy_bounces = 2
    bay.cycles.sample_clamp_indirect = 5
    bay.view_settings.view_transform = "AgX"
    bay.view_settings.look = "AgX - Medium High Contrast"
    shared_bay.build(bay)
    yellow = bpy.data.objects.new("Bay ball", ball.data)
    bay.collection.objects.link(yellow)
    yellow.material_slots[0].link = "OBJECT"
    yellow.material_slots[0].material = room.material(
        "Yellow urethane", "ffdc18", 0.245
    )
    bay.collection.children.link(group)
    bay.camera = home.camera
    _animate_ball(ball, shot)
    _animate_ball(yellow, shot)
    for scene in (bay, home):
        bpy.context.window.scene = scene
        scene.frame_set(4)
        scene.cycles.samples = 16
    bpy.ops.file.pack_all()
    bpy.ops.wm.save_as_mainfile(filepath=str(root / "Indoor.blend"), compress=True)
    np.save(root / "equipment.npy", expected)
    print("Shared rig", info["id"], flush=True)


def _bounds(group):
    """Read deformed world-space geometry, including both hands and the club."""
    import bpy

    graph = bpy.context.evaluated_depsgraph_get()
    result = {}
    for ob in group.objects:
        if ob.type != "MESH":
            continue
        obj = ob.evaluated_get(graph)
        xyz = np.empty(len(obj.data.vertices) * 3, np.float32)
        obj.data.vertices.foreach_get("co", xyz)
        matrix = np.array(obj.matrix_world)
        points = xyz.reshape(-1, 3) @ matrix[:3, :3].T + matrix[:3, 3]
        result[ob.name] = [points.min(0).tolist(), points.max(0).tolist()]
    return result


def check(root):
    """Reopen the packed file, check the shared collection and replay the bake."""
    import bpy

    info = shared_rig.verify(root / "Rig")
    shot = json.loads((root / "Rig/shot.json").read_text())
    expected = np.load(root / "equipment.npy", allow_pickle=False)
    if expected.shape != (info["frames"], 4, 4) or not np.isfinite(expected).all():
        raise ValueError("Invalid reference matrices")
    group = bpy.data.collections[COLLECTION]
    if group["rig_id"] != info["id"] or bpy.utils.blend_paths(
        absolute=True, packed=False
    ):
        raise ValueError("Changed rig identity or external dependencies")
    _check_actor(group.objects)
    gear = group.objects["Equipment"]
    if gear.constraints or not gear.animation_data:
        raise ValueError("Expected a baked club and hands")
    for name, (eye, target, focal, _) in station_params():
        ob = group.objects["View " + name]
        direction = np.subtract(target, eye)
        np.testing.assert_allclose(np.array(ob.matrix_world)[:3, 3], eye, atol=1e-6)
        np.testing.assert_allclose(
            -np.array(ob.matrix_world)[:3, 2],
            direction / np.linalg.norm(direction),
            atol=1e-6,
        )
        np.testing.assert_allclose(
            ob.data.lens * 960 / ob.data.sensor_width, focal, atol=1e-4
        )
    reference = {}
    errors = {}
    for name in SETS:
        scene = bpy.data.scenes[name]
        if (
            scene.collection.children.get(COLLECTION) != group
            or scene["rig_id"] != info["id"]
            or scene.render.fps / scene.render.fps_base != info["fps"]
            or (scene.frame_start, scene.frame_end) != (0, info["frames"] - 1)
        ):
            raise ValueError("Changed actor collection or clock in " + name)
        ball = scene.objects[name + " ball"]
        if ball.data != bpy.data.objects["Home ball"].data:
            raise ValueError("Different indoor ball geometry")
        bpy.context.window.scene = scene
        errors[name] = 0.0
        for t, matrix in enumerate(expected):
            scene.frame_set(t)
            actual = np.array(gear.matrix_local)
            np.testing.assert_allclose(actual, matrix, rtol=0, atol=1e-5)
            errors[name] = max(errors[name], float(np.abs(actual - matrix).max()))
            target = flight(shot, t)
            if ball.hide_render != (target is None):
                raise ValueError(f"Unexpected ball visibility at {t}")
            if target is not None:
                np.testing.assert_allclose(ball.location, target, atol=1e-6)
            if t in (4, shot["top"], shot["impact"], 450, info["frames"] - 1):
                values = _bounds(group)
                baseline = reference.setdefault(t, values)
                for mesh, box in values.items():
                    np.testing.assert_allclose(box, baseline[mesh], rtol=0, atol=1e-6)
    report = dict(
        rig_id=info["id"],
        frames_per_set=info["frames"],
        max_equipment_matrix_error=errors,
        bounds=reference,
    )
    (root / "check.json").write_text(json.dumps(report, indent=2))
    print("Verified shared actor", errors)
    return info


def _activate(scene, view, width):
    import bpy

    bpy.context.window.scene = scene
    scene.camera = scene.objects["View " + view]
    h = width * 9 // 16
    if view == "Behind":
        scene.render.resolution_x, scene.render.resolution_y = h, width
    else:
        scene.render.resolution_x, scene.render.resolution_y = width, h


def render(root, out, views, keys, width, samples):
    import bpy

    if width < 128 or width % 16 or not 1 <= samples <= 1024:
        raise ValueError("Invalid resolution or sample count")
    if not keys or any(t < 0 or t > 592 for t in keys):
        raise ValueError("Invalid swing ticks")
    info = check(root)
    out.mkdir(parents=True, exist_ok=False)
    for name in SETS:
        scene = bpy.data.scenes[name]
        for view in views:
            _activate(scene, view, width)
            scene.render.use_persistent_data = len(keys) > 1
            scene.cycles.samples = samples
            for t in keys:
                scene.frame_set(t)
                scene.render.filepath = str(out / f"{name}-{view}-{t:03d}.png")
                bpy.ops.render.render(write_still=True, scene=name)
    (out / "capture.json").write_text(
        json.dumps(
            dict(
                sets=SETS,
                views=views,
                keys=keys,
                width=width,
                samples=samples,
                rig_id=info["id"],
            ),
            indent=2,
        )
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("build", "render", "check"))
    parser.add_argument("root", type=Path)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--views", nargs="+", choices=VIEWS, default=VIEWS)
    parser.add_argument("--keys", nargs="+", type=int, default=[4])
    parser.add_argument("--width", type=int, default=960, help="Long edge in pixels")
    parser.add_argument("--samples", type=int, default=12)
    args = parser.parse_args(sys.argv[sys.argv.index("--") + 1 :])
    root = args.root.resolve()
    if args.mode == "build":
        build(root)
    elif args.mode == "render":
        if not args.out:
            parser.error("--out is required for rendering")
        render(
            root, args.out.resolve(), args.views, args.keys, args.width, args.samples
        )
    else:
        check(root)
