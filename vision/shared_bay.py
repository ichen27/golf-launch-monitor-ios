"""Physical simulator set for the shared golfer. The caller supplies the hero assets.

Metres in Blender's Z-up convention. The projected course is a packed frame
from this repository's own range. The player, club, active ball and cameras
are entirely external to this module.
"""

import math
from pathlib import Path

from . import room_blender as room

COURSE = Path(__file__).resolve().parents[1] / "examples/range/unity/tour.png"
WIDTH = 4.48
HEIGHT = WIDTH * 780 / 1280
SCREEN_Y = 3.22
CENTER_X = -0.22
FLOOR_Z = 0.0
SCREEN_SILL = 0.105
SPARES = ((0.435, -0.165), (0.491, -0.172), (0.528, -0.222))


def screen_point(u, v):
    """Space a slightly slack impact fabric by normalized screen coordinates."""
    ripple = 0.014 * math.sin(22 * u + v * 2.3) + 0.006 * math.sin(48 * u)
    depth = math.sin(math.pi * v) * (
        0.06 * math.sin(math.pi * u) + ripple * abs(2 * u - 1)
    )
    return CENTER_X + (u - 0.5) * WIDTH, SCREEN_Y + depth, SCREEN_SILL + HEIGHT * v


def _screen(bpy):
    projection = room.material("Woven impact screen", "323438", 0.96)
    tree = projection.node_tree
    surface = tree.nodes.get("Principled BSDF")
    surface.inputs["Specular IOR Level"].default_value = 0.07
    image = bpy.data.images.load(str(COURSE), check_existing=True)
    image.pack()
    texture = tree.nodes.new("ShaderNodeTexImage")
    texture.image = image
    texture.extension = "EXTEND"
    texture.location = (-440, -180)
    tree.links.new(texture.outputs["Color"], surface.inputs["Emission Color"])
    surface.inputs["Emission Strength"].default_value = 3.4

    nx, nz = 96, 24
    uv = [(u / nx, v / nz) for v in range(nz + 1) for u in range(nx + 1)]
    faces = []
    for v in range(nz):
        for u in range(nx):
            i = v * (nx + 1) + u
            faces.append((i, i + 1, i + nx + 2, i + nx + 1))
    sheet = room.mesh(
        "Projected fairway", [screen_point(*p) for p in uv], faces, projection
    )
    coords = sheet.data.uv_layers.new()
    for loop in sheet.data.loops:
        coords.data[loop.index].uv = uv[loop.vertex_index]
    for polygon in sheet.data.polygons:
        polygon.use_smooth = True


def _enclosure():
    foam = room.material(
        "Acoustic fabric",
        "24262b",
        0.9,
        texture=("111319", "373941", (92, 92, 92), 0.43),
    )
    trim = room.material("Screen surround", "13161b", 0.83)
    room.box("Screen backing", (CENTER_X, 3.5, 1.7), (5.6, 0.10, 3.4), trim)
    for z in [0.043, SCREEN_SILL + HEIGHT + 0.072]:
        room.box(
            "Padded hem",
            (CENTER_X, SCREEN_Y - 0.034, z),
            (WIDTH + 0.28, 0.16, 0.14),
            trim,
            0.032,
        )
    for s in (-1, 1):
        x = CENTER_X + s * (WIDTH / 2 + 0.07)
        room.box(
            "Padded jamb", (x, SCREEN_Y - 0.023, 1.46), (0.15, 0.21, 2.96), foam, 0.04
        )
        for j in range(9):
            y = 2.82 - 0.77 * j
            for k in range(3):
                room.box(
                    "Impact wall",
                    (CENTER_X + s * 2.47, y, 0.54 + k * 1.08),
                    (0.20, 0.766, 1.075),
                    foam,
                    0.032,
                )
    for j in range(8):
        room.box(
            "Ceiling baffle",
            (CENTER_X, 2.82 - j * 0.88, 3.23),
            (5.2, 0.87, 0.10),
            foam,
            0.026,
        )
    room.box(
        "Valance", (CENTER_X, SCREEN_Y - 0.03, 3.08), (5.18, 0.22, 0.34), foam, 0.03
    )
    room.box("Rear acoustic wall", (CENTER_X, -3.55, 1.6), (5.2, 0.12, 3.3), foam)


def _pile(turf):
    """Modulate groups of tufts and the broader direction of brushed fibres."""
    tree = turf.node_tree
    nodes, links = tree.nodes, tree.links
    base = nodes.get("Principled BSDF").inputs["Base Color"]
    tex = nodes.get("Texture Coordinate")
    color = base.links[0].from_socket
    for i, (scale, strength) in enumerate([((39, 25, 33), 0.64), ((4, 1.6, 4), 0.35)]):
        scale_node = nodes.new("ShaderNodeVectorMath")
        scale_node.operation = "MULTIPLY"
        scale_node.location = (-1000, -500 - 380 * i)
        links.new(tex.outputs["Object"], scale_node.inputs[0])
        scale_node.inputs[1].default_value = scale
        noise = nodes.new("ShaderNodeTexNoise")
        noise.location = (-770, -500 - 380 * i)
        links.new(scale_node.outputs[0], noise.inputs[0])
        noise.inputs["Scale"].default_value = 1.0
        noise.inputs["Detail"].default_value = 3.0
        noise.inputs["Roughness"].default_value = 0.64
        mult = nodes.new("ShaderNodeMixRGB")
        mult.blend_type = "OVERLAY"
        mult.location = (-490, -500 - 380 * i)
        mult.inputs[0].default_value = strength
        links.new(color, mult.inputs[1])
        links.new(noise.outputs["Fac"], mult.inputs[2])
        color = mult.outputs[0]
    links.new(color, base)


def _floor(bpy):
    field = room.material(
        "Run-out turf",
        "586339",
        0.9,
        texture=("364126", "a1a870", (187, 133, 250), 0.86),
    )
    mat = room.material(
        "Olive hitting carpet",
        "76784a",
        0.91,
        texture=("26361c", "9da854", (175, 121, 215), 0.92),
    )
    for turf in (field, mat):
        _pile(turf)
    black = room.material("Recess", "1c2318", 0.88)
    room.box("Run-out", (CENTER_X, 0, -0.06), (5.25, 7.1, 0.116), field)
    room.box("Mat backing", (-0.33, 0, -0.007), (2.68, 1.426, 0.011), black, 0.003)
    room.box(
        "Hitting area", (-0.33, 0, FLOOR_Z - 0.008), (2.676, 1.422, 0.016), mat, 0.0025
    )
    ivory = room.material("Spare ball cover", "eeeae3", 0.24)
    radius = room.BALL_DIAMETER * 0.5
    for x, y in SPARES:
        bpy.ops.mesh.primitive_ico_sphere_add(
            subdivisions=5, radius=radius, location=(x, y, FLOOR_Z + radius)
        )
        ball = bpy.context.object
        ball.name = "Spare white ball"
        room.dimples(ball.data)
        ball.data.materials.append(ivory)
        for p in ball.data.polygons:
            p.use_smooth = True


def _lighting(bpy, scene):
    def lamp(name, kind, position, target, power, color, diameter):
        data = bpy.data.lights.new(name, kind)
        data.energy = power
        data.color = color
        if kind == "SPOT":
            data.shadow_soft_size = diameter * 0.5
            data.spot_size = math.radians(41)
            data.spot_blend = 0.96
        else:
            data.shape = "DISK"
            data.size = diameter
        ob = bpy.data.objects.new(name, data)
        bpy.context.collection.objects.link(ob)
        ob.location = position
        ob.rotation_euler = (
            (room.Vector(target) - ob.location).to_track_quat("-Z", "Y").to_euler()
        )

    scene.world.color = (0.01, 0.01, 0.01)
    scene.view_settings.exposure = -1.12
    lamp(
        "Hitting spot",
        "SPOT",
        (1.36, -1.12, 3.02),
        (-0.24, 0, 0.0),
        2130,
        (1, 0.94, 0.85),
        0.132,
    )
    lamp(
        "Screen bounce",
        "AREA",
        (-0.33, 2.76, 1.8),
        (-0.4, 0, 0.82),
        42,
        (0.72, 0.91, 1),
        2.4,
    )
    lamp(
        "Camera fill",
        "AREA",
        (-0.8, -2.3, 2.55),
        (-0.3, 0, 0.6),
        36,
        (0.79, 0.87, 1),
        1.76,
    )
    lamp(
        "Rim", "AREA", (-1.9, 0.84, 2.72), (-0.78, 0, 1.12), 112, (0.84, 0.88, 1), 0.76
    )
    housing = room.material("Black anodized housing", "25262b", 0.37, 0.65)
    diffuser = room.material("Diffuser", "fff8e5", 0.4)
    p = diffuser.node_tree.nodes.get("Principled BSDF")
    p.inputs["Emission Color"].default_value = (1, 0.91, 0.78, 1)
    p.inputs["Emission Strength"].default_value = 3.2
    for x in (-1.78, 1.34):
        room.box("Track", (x, 0.53, 3.13), (0.075, 4.41, 0.12), housing, 0.009)
        for y in (-0.93, 0.42, 1.78):
            room.rod("Downlight", (x, y, 3.13), (x, y, 3.032), 0.079, housing)
            room.rod("Diffuser", (x, y, 3.03), (x, y, 3.035), 0.064, diffuser)


def build(scene):
    """Install the simulator in an empty scene with a world and Cycles settings."""
    import bpy
    from mathutils import Vector

    room.bpy = bpy
    room.Vector = Vector
    _enclosure()
    _floor(bpy)
    _screen(bpy)
    _lighting(bpy, scene)
