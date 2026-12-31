"""Build the orange-ball study room from metric primitives and procedural shaders.

Run inside Blender 5.x with --background --factory-startup --python-exit-code 1
--python vision/room_blender.py -- OUTPUT --mode bank to render empty plates.
Use --mode scene to create room.blend, three ball views and projection metadata.
Use --mode review with ffmpeg on PATH to render a short camera move.
The room is a visual approximation of the development set. Its geometry is
estimated, and all meshes and shaders are built without reading source frames.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import math
import random
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

BALL_DIAMETER = 0.04267
# Eye, look-at point, horizontal focal length in pixels, floor covering.
# X right, Y downrange, Z up, in metres. The ball sits above the origin.
TRAIL = (
    ((0.31, -1.57, 0.808), (-0.02, 0.0, 0.46), 710, "wood"),
    ((0.38, -1.78, 0.80), (-0.09, 0.0, 0.38), 725, "green"),
    ((0.46, -1.82, 0.85), (-0.17, 0.0, 0.355), 720, "cream"),
    ((0.46, -1.63, 0.64), (-0.10, 0.0, 0.384), 696, "wood"),
    ((0.32, -1.68, 0.78), (-0.037, 0.0, 0.433), 720, "green"),
    ((0.55, -1.92, 0.91), (-0.15, 0.0, 0.39), 755, "cream"),
    ((0.42, -1.47, 0.70), (-0.09, 0.0, 0.431), 680, "wood"),
    ((0.49, -1.83, 0.79), (-0.16, 0.0, 0.415), 755, "green"),
)


def stations():
    """Match Dimple's range poses with X and Y swapped into Blender axes.

    Nominal range focal lengths are specified for 960 landscape pixels or
    540 portrait pixels. Blender uses horizontal sensor fit at either aspect.
    """
    inclination = math.radians(58)
    poses = (
        ("Behind", (-0.36, -2.65, 0.94), 2, -5, 689, 540),
        (
            "Lead",
            (1.9 * math.cos(inclination), 0.4, 1.9 * math.sin(inclination)),
            -90,
            -58,
            740,
            960,
        ),
        ("Trail", (0.57, -1.77, 0.86), -22, -16, 700, 960),
    )
    for name, (x, y, z), yaw, pitch, lens, w in poses:
        yaw = math.radians(yaw)
        z += 0.0105  # relative to the top of the mat
        target = (
            x + math.sin(yaw),
            y + math.cos(yaw),
            z + math.tan(math.radians(pitch)),
        )
        yield name, ((x, y, z), target, lens * 960 / w, "green")


def linear(hex_value):
    rgb = [int(hex_value[i : i + 2], 16) / 255 for i in range(0, 6, 2)]
    return tuple(
        x / 12.92 if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4 for x in rgb
    ) + (1.0,)


def material(name, base, rough=0.55, metal=0.0, texture=None):
    m = bpy.data.materials.new(name)
    if not m.node_tree:
        m.use_nodes = True
    nodes = m.node_tree.nodes
    links = m.node_tree.links
    p = nodes.get("Principled BSDF")
    p.inputs["Base Color"].default_value = linear(base)
    m.diffuse_color = linear(base)
    p.inputs["Metallic"].default_value = metal
    p.inputs["Roughness"].default_value = rough
    if texture is not None:
        dark, light, scale, amount = texture
        tex = nodes.new("ShaderNodeTexCoord")
        tex.location = (-1080, 0)
        mul = nodes.new("ShaderNodeVectorMath")
        mul.location = (-860, 0)
        mul.operation = "MULTIPLY"
        links.new(tex.outputs["Object"], mul.inputs[0])
        mul.inputs[1].default_value = scale
        noise = nodes.new("ShaderNodeTexNoise")
        noise.location = (-640, 0)
        links.new(mul.outputs[0], noise.inputs[0])
        noise.inputs["Scale"].default_value = 1
        noise.inputs["Detail"].default_value = 4
        noise.inputs["Roughness"].default_value = 0.68
        ramp = nodes.new("ShaderNodeValToRGB")
        ramp.location = (-340, 220)
        ramp.color_ramp.elements[0].position = 0.245
        ramp.color_ramp.elements[0].color = linear(dark)
        ramp.color_ramp.elements[1].position = 0.75
        ramp.color_ramp.elements[1].color = linear(light)
        links.new(noise.outputs["Fac"], ramp.inputs[0])
        links.new(ramp.outputs[0], p.inputs["Base Color"])
        bump = nodes.new("ShaderNodeBump")
        bump.location = (-240, -105)
        bump.inputs["Strength"].default_value = amount
        bump.inputs["Distance"].default_value = 0.00062
        links.new(noise.outputs["Fac"], bump.inputs["Height"])
        links.new(bump.outputs[0], p.inputs["Normal"])
    return m


def mesh(name, verts, faces, mat):
    data = bpy.data.meshes.new(name)
    data.from_pydata(verts, [], faces)
    ob = bpy.data.objects.new(name, data)
    bpy.context.collection.objects.link(ob)
    ob.data.materials.append(mat)
    return ob


def box(name, loc, dims, mat, bevel=0, rot=0):
    x, y, z = [a / 2 for a in dims]
    ob = mesh(
        name,
        [
            (i * x, j * y, k * z)
            for k in (-1, 1)
            for i, j in ((-1, -1), (1, -1), (1, 1), (-1, 1))
        ],
        [
            (0, 3, 2, 1),
            (4, 5, 6, 7),
            (0, 1, 5, 4),
            (1, 2, 6, 5),
            (2, 3, 7, 6),
            (3, 0, 4, 7),
        ],
        mat,
    )
    ob.location = loc
    ob.rotation_euler.z = rot
    if bevel:
        mod = ob.modifiers.new("Rounded edge", "BEVEL")
        mod.width = min(bevel, min(dims) * 0.49)
        mod.segments = 5 if bevel > 0.015 else 2
        mod.harden_normals = True
    return ob


def rod(name, a, b, r, mat, sides=16):
    a, b = Vector(a), Vector(b)
    length = (b - a).length
    verts = [
        (r * math.cos(i * math.tau / sides), r * math.sin(i * math.tau / sides), z)
        for z in (-length / 2, length / 2)
        for i in range(sides)
    ]
    faces = [
        (i, (i + 1) % sides, (i + 1) % sides + sides, i + sides) for i in range(sides)
    ]
    ob = mesh(
        name,
        verts,
        faces + [tuple(reversed(range(sides))), tuple(range(sides, 2 * sides))],
        mat,
    )
    ob.rotation_mode = "QUATERNION"
    ob.rotation_quaternion = (b - a).to_track_quat("Z", "Y")
    ob.location = (a + b) / 2
    for p in ob.data.polygons[:sides]:
        p.use_smooth = True
    return ob


def fabric(name, point, mat, steps=36):
    coords = [
        point(i / steps, j / steps) for i in range(steps + 1) for j in range(steps + 1)
    ]
    faces = [
        (n, n + steps + 1, n + steps + 2, n + 1)
        for i in range(steps)
        for j in range(steps)
        for n in [i * (steps + 1) + j]
    ]
    ob = mesh(name, coords, faces, mat)
    for p in ob.data.polygons:
        p.use_smooth = True
    solid = ob.modifiers.new("Hem", "SOLIDIFY")
    solid.thickness = 0.005
    return ob


def shell():
    wall = material("Warm ivory plaster", "e9e4db", 0.85)
    trim = material("Eggshell enamel", "faf7ed", 0.39)
    joint = material("Grooves", "62594e")
    box("Underlay", (0, 0, -0.026), (6, 9, 0.02), joint)
    # One elongated noise domain per plank. Stagger the butt joints.
    shades = [
        ("685e54", "bdb6ac"),
        ("635944", "c2b29e"),
        ("584b42", "b9a894"),
        ("786959", "c6b8a7"),
        ("695945", "aba191"),
        ("635644", "948877"),
    ]
    woods = [
        material("Brushed ash", b, 0.22, texture=(a, b, (6, 91, 9), 0.96))
        for a, b in shades
    ]
    rng = random.Random(170)
    for row in range(-21, 22):
        x = -4 + rng.uniform(0, 1.34)
        while x < 2.55:
            width = rng.uniform(1.2, 1.7)
            box(
                "Ash plank",
                (x + width / 2, row * 0.19, -0.008),
                (width - 0.00077, 0.18914, 0.016),
                rng.choice(woods),
                0.00051,
            )
            x += width
    for x in [-2.46, 2.46]:
        box("Wall", (x, 0, 1.38), (0.08, 8.2, 2.8), wall)
        box(
            "Skirting",
            (x - math.copysign(0.05, x), 0, 0.052),
            (0.024, 8.1, 0.104),
            trim,
            0.005,
        )
    for y in [-4.0, 4.0]:
        box("Wall", (0, y, 1.38), (5, 0.08, 2.8), wall)
        box(
            "Skirting",
            (0, y - math.copysign(0.05, y), 0.052),
            (5, 0.024, 0.104),
            trim,
            0.005,
        )
    box("Ceiling", (0, 0, 2.78), (5, 8, 0.08), trim)
    for x in [-1.99, -0.73]:
        box("Laundry casing", (x, 3.82, 1.11), (0.75, 0.07, 2.22), trim, 0.008)
        box("Shutter recess", (x, 3.77, 1.15), (0.58, 0.043, 1.98), joint)
        for k in range(48):
            flap = box(
                "Shutter slat",
                (x, 3.726, 0.2 + 0.0397 * k),
                (0.571, 0.024, 0.038),
                trim,
                0.003,
            )
            flap.rotation_euler.x = 0.28
    box("Laundry niche", (-1.34, 3.87, 1.15), (0.64, 0.08, 2.28), joint)
    box("Washer", (-1.36, 3.45, 0.5), (0.62, 0.65, 1.0), trim, 0.022)
    rod("Washer rim", (-1.36, 3.06, 0.535), (-1.36, 3.14, 0.535), 0.245, steel, 48)
    rod("Washer glass", (-1.36, 3.05, 0.535), (-1.36, 3.06, 0.535), 0.216, black, 48)
    box("Wash selector", (-1.3, 3.112, 0.903), (0.252, 0.03, 0.065), black, 0.007)
    basket = material(
        "Basket", "413d37", texture=("292723", "4d4b48", (60, 60, 95), 0.42)
    )
    box("Woven bin", (-1.32, 2.67, 0.243), (0.4, 0.36, 0.486), basket, 0.029)
    box("Bin lip", (-1.32, 2.67, 0.488), (0.42, 0.381, 0.026), black, 0.012)


def furniture():
    dark = material(
        "Wenge veneer", "31282a", 0.39, texture=("13101a", "281f23", (7, 23, 38), 0.22)
    )
    cloth = material("Billiard felt", "284b44", 0.8)
    felt = material(
        "Charcoal weave",
        "403f41",
        0.85,
        texture=("221d21", "514a48", (125, 130, 140), 0.7),
    )
    cream = material(
        "Soft cotton",
        "c9bfb7",
        0.9,
        texture=("aba397", "e6e0d2", (210, 190, 230), 0.48),
    )
    pink = material(
        "Rose cotton",
        "d58e9e",
        0.83,
        texture=("b57387", "e6aaba", (110, 150, 180), 0.35),
    )
    oak = material(
        "Desk oak", "bc9772", texture=("ad8969", "e1c19d", (5, 85, 30), 0.35)
    )
    box("Billiards cabinet", (0.38, 2.74, 0.565), (2.17, 1.09, 0.315), dark, 0.05)
    box("Playing surface", (0.38, 2.74, 0.735), (2.04, 0.98, 0.052), cloth, 0.012)
    for x in [-0.655, 1.415]:
        box("End rail", (x, 2.74, 0.75), (0.12, 1.128, 0.107), dark, 0.011)
        for y in [2.28, 3.2]:
            box(
                "Billiards leg",
                (0.38 + (x - 0.38) * 0.896, y, 0.23),
                (0.159, 0.172, 0.462),
                dark,
                0.019,
            )
    for y in [2.23, 3.25]:
        box("Side rail", (0.38, y, 0.75), (2.185, 0.126, 0.112), dark, 0.011)
        for x in [-0.64, 0.38, 1.40]:
            rod("Pocket", (x, y, 0.607), (x, y, 0.791), 0.078, black)
            rod("Pocket rim", (x, y, 0.756), (x, y, 0.807), 0.091, black)
    wine = material("Corrugated ink", "933149")
    box(
        "Storage carton",
        (0.32, 2.56, 0.147),
        (0.86, 0.493, 0.294),
        cream,
        0.005,
        -0.092,
    )
    box("Carton band", (0.04, 2.281, 0.16), (0.2, 0.009, 0.134), wine, 0.002, -0.092)
    for j in range(8):
        box(
            "Packing label",
            (0.64 + j * 0.007, 2.286, 0.13),
            (0.004, 0.019, 0.051),
            black,
        )
    for j in range(3):
        box(
            "Folded cloth",
            (-0.203 + 0.086 * j, 2.51, 0.804 + 0.027 * j),
            (0.36, 0.42, 0.079),
            felt if j == 0 else pink,
            0.041,
            j * 0.12,
        )
    for j in range(2):
        x = 1.28 + 0.775 * j
        box("Sofa seat", (x, 0.78, 0.389), (0.785, 0.724, 0.224), felt, 0.078)
        cushion = box(
            "Back cushion", (x, 1.116, 0.658), (0.784, 0.266, 0.687), felt, 0.103
        )
        cushion.rotation_euler.x = -0.103
        for dx in [-0.27, 0.27]:
            box("Dark feet", (x + dx, 0.546, 0.064), (0.092, 0.106, 0.127), dark, 0.014)
    box("Sofa base", (1.51, 0.83, 0.197), (1.86, 0.872, 0.191), felt, 0.052)
    box("Sofa arm", (0.701, 0.8, 0.438), (0.228, 0.878, 0.686), felt, 0.063)
    box("Back frame", (1.512, 1.245, 0.536), (1.80, 0.205, 0.85), felt, 0.06)

    def throw(u, v):
        x = 0.861 + 0.63 * u + 0.049 * math.sin(v * 10)
        y = 0.494 + 0.431 * v + 0.034 * math.sin(13 * u)
        z = (
            0.515
            + 0.062 * math.sin(4 * u + 8 * v)
            + 0.143 * v
            + 0.041 * math.cos(28 * u - 9 * v)
            + 0.023 * math.sin(43 * v + 5 * u)
        )
        return x, y, z

    fabric("Throw blanket", throw, cream)
    box("Side table top", (1.21, -0.256, 0.423), (0.73, 0.66, 0.035), oak, 0.007)
    for x in [0.885, 1.535]:
        for y in [-0.547, 0.036]:
            box("Table leg", (x, y, 0.203), (0.036, 0.036, 0.405), black, 0.004)
    bottle = material("Orange flask", "eb5510", 0.24)
    for z, h, r, mat in [
        (0.44, 0.019, 0.048, steel),
        (0.459, 0.215, 0.048, bottle),
        (0.674, 0.018, 0.039, bottle),
        (0.692, 0.026, 0.026, steel),
    ]:
        rod("Bottle", (0.908, -0.064, z), (0.908, -0.064, z + h), r, mat, 36)
    box("Study desk", (-1.874, 0.76, 0.755), (1.052, 1.156, 0.057), oak, 0.01)
    for x in [-2.30, -1.409]:
        for y in [0.227, 1.245]:
            box("Square frame", (x, y, 0.366), (0.046, 0.046, 0.735), black, 0.004)
    box("Notebook base", (-1.725, 0.513, 0.791), (0.329, 0.288, 0.017), steel, 0.008)
    laptop = box(
        "Notebook lid", (-1.738, 0.348, 0.905), (0.328, 0.017, 0.229), steel, 0.006
    )
    laptop.rotation_euler.x = 0.244
    box("Chair seat", (-1.038, 0.6, 0.446), (0.435, 0.45, 0.054), felt, 0.025)
    for x in [-1.248, -0.828]:
        rod("Chair frame", (x, 0.227, 0.013), (x, 0.762, 0.013), 0.013, black)
        rod("Chair frame", (x, 0.227, 0.013), (x, 0.788, 0.962), 0.013, black)
        rod("Chair frame", (x, 0.762, 0.013), (x, 0.744, 0.451), 0.013, black)
    box("Seat back", (-1.038, 0.79, 0.804), (0.461, 0.092, 0.317), felt, 0.045)

    def drape(u, v):
        x = -1.346 + 0.536 * u + 0.044 * math.sin(v * 5 + u * 4)
        y = 0.736 - 0.15 * math.sin(1.63 * v) + 0.029 * math.sin(20 * u + v * 6)
        z = (
            0.997
            - v * (0.754 + 0.032 * math.sin(u * 10))
            + 0.021 * math.cos(17 * u + v * 8)
        )
        return x, y, z

    rose = fabric("Rose blanket", drape, pink)
    for obj in bpy.context.collection.objects:
        if obj.name.startswith(
            ("Chair frame", "Chair seat", "Seat back", "Rose blanket")
        ):
            obj.location.x -= 0.26
            obj.location.y -= 0.20
        elif obj.name.startswith(("Study desk", "Square frame", "Notebook")):
            obj.location.x -= 0.075
            obj.location.y += 0.40
    return rose


MAT = (-0.264, 0.264, -0.264, 0.70)


def pad():
    green = material(
        "Forest green tufts",
        "12503e",
        0.9,
        texture=("062619", "49745b", (226, 119, 142), 0.84),
    )
    sand = material(
        "Sand loop pile",
        "d4c3b6",
        0.88,
        texture=("ab9181", "ece0d7", (145, 174, 110), 0.71),
    )
    edge = material("Linen border", "f8ebe3", 0.91)
    rubber = material("Rubber border", "1f362e", 0.8)
    x0, x1, y0, y1 = MAT
    mats = {}
    for style, trim, pile in [("green", rubber, green), ("cream", edge, sand)]:
        mats[style] = [
            box(
                style + " edge",
                (0, (y0 + y1) / 2, 0.003),
                (x1 - x0, y1 - y0, 0.006),
                trim,
                0.003,
            ),
            box(
                style + " pad",
                (0, (y0 + y1) / 2, 0.008),
                (x1 - x0 - 0.025, y1 - y0 - 0.025, 0.005),
                pile,
                0.002,
            ),
        ]
    for j in range(8):
        for k in range(5):
            x = -0.192 + k * 0.096
            y = -0.191 + j * 0.111
            mats["cream"].append(
                rod("Tuft", (x, y, 0.0104), (x, y, 0.0111), 0.016, sand)
            )
    mats["green"].append(
        box(
            "Cotton label", (x0 + 0.017, y0 + 0.35, 0.0115), (0.057, 0.069, 0.002), edge
        )
    )
    mats["green"].append(
        box(
            "Label stripe",
            (x0 + 0.017, y0 + 0.35, 0.013),
            (0.047, 0.041, 0.001),
            material("Tag", "5187a9"),
        )
    )
    return mats


def camera(name, params):
    eye, look, focal, _ = params
    data = bpy.data.cameras.new(name)
    ob = bpy.data.objects.new(name, data)
    bpy.context.collection.objects.link(ob)
    ob.location = eye
    ob.rotation_euler = (Vector(look) - Vector(eye)).to_track_quat("-Z", "Y").to_euler()
    data.sensor_fit = "HORIZONTAL"
    data.lens = focal * 36 / 960
    data.sensor_width = 36
    data.clip_start = 0.01
    data.clip_end = 50
    return ob


def dimples(mesh):
    """Round shallow depressions in the ball using an even spherical pattern.

    This is a generic cover for appearance, not a measured dimple layout.
    """
    from mathutils.kdtree import KDTree

    count = 332
    centers = KDTree(count)
    for i in range(count):
        z = 1 - (2 * i + 1) / count
        theta = math.pi * (3 - math.sqrt(5)) * i
        r = math.sqrt(1 - z * z)
        centers.insert(
            Vector((r * math.cos(theta), r * math.sin(theta), z)) * BALL_DIAMETER / 2, i
        )
    centers.balance()
    for vertex in mesh.vertices:
        distance = centers.find(vertex.co)[2]
        if distance < 0.00174:
            recess = 0.00018 * (1 - (distance / 0.00174) ** 2) ** 2
            vertex.co *= 1 - 2 * recess / BALL_DIAMETER
    mesh.update()


def setup(scene):
    global black, steel
    black = material("Powder coat", "161719", 0.36, 0.14)
    steel = material("Brushed silver", "a6abb6", 0.26, 0.76)
    shell()
    rose = furniture()
    mats = pad()
    orange = material("Orange urethane", "ff5003", 0.245)
    bpy.ops.mesh.primitive_ico_sphere_add(subdivisions=7, radius=BALL_DIAMETER / 2)
    ball = bpy.context.object
    dimples(ball.data)
    ball.name = "Orange ball 42.67 mm"
    ball.data.materials.append(orange)
    for p in ball.data.polygons:
        p.use_smooth = True
    p = orange.node_tree.nodes.get("Principled BSDF")
    p.inputs["Coat Weight"].default_value = 0.24
    p.inputs["Coat Roughness"].default_value = 0.18
    lights = []
    for pos, size, power, color in [
        ((0.51, 2.04, 2.685), 0.41, 365, (1, 0.951, 0.87)),
        ((-0.324, -1.35, 2.65), 0.97, 60, (1, 0.963, 0.911)),
        ((-1.71, 0.10, 2.44), 0.83, 49, (0.85, 0.915, 1)),
    ]:
        lamp = bpy.data.lights.new("Ceiling softbox", "AREA")
        lamp.shape = "DISK"
        lamp.energy = power
        lamp.color = color
        lamp.size = size
        ob = bpy.data.objects.new(lamp.name, lamp)
        ob.location = pos
        bpy.context.collection.objects.link(ob)
        lights.append(lamp)
    scene.world.color = (0.18, 0.18, 0.18)
    scene.render.engine = "CYCLES"
    scene.cycles.use_denoising = True
    scene.cycles.max_bounces = 4
    scene.cycles.diffuse_bounces = 3
    scene.cycles.glossy_bounces = 2
    scene.cycles.sample_clamp_indirect = 5
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    scene.render.image_settings.color_mode = "RGB"
    scene.view_settings.view_transform = "AgX"
    scene.view_settings.look = "AgX - Medium High Contrast"
    scene.view_settings.exposure = -1.12
    return mats, ball, lights, rose


def use_view(scene, cam, params, show_ball, features, width=960, height=540):
    mats, ball, lamps, rose = features
    eye, look, focal, style = params
    rose.hide_render = rose.hide_viewport = style != "wood"
    for ob in bpy.context.collection.objects:
        if ob.name.startswith("Bottle"):
            ob.hide_render = ob.hide_viewport = style != "wood"
    # Keep lighting identical between review cameras. Training views vary it.
    if not show_ball:
        lamps[0].energy = 357 + (focal % 7 - 3) * 10.0
        lamps[1].energy = 41 + (focal % 5) * 7.0
        scene.view_settings.exposure = -1.09 + (focal % 6 - 2) * 0.051
    scene.camera = cam
    scene.render.resolution_x = width
    scene.render.resolution_y = height
    ball.hide_render = not show_ball
    ball.hide_viewport = not show_ball
    for key, items in mats.items():
        for ob in items:
            ob.hide_render = ob.hide_viewport = key != style
    base = 0.0105 if style != "wood" else 0.0
    ball.location = (0, 0, BALL_DIAMETER / 2 + base)
    bpy.context.view_layer.update()

    def project(xyz):
        p = cam.matrix_world.inverted() @ Vector(xyz)
        f = focal * width / 960
        return [width / 2 - 0.5 - f * p.x / p.z, height / 2 - 0.5 + f * p.y / p.z]

    center = project(ball.location)
    position = cam.matrix_world.inverted() @ ball.location
    diameter = -BALL_DIAMETER * focal * width / 960 / position.z
    left, right, near, far = MAT
    corners = (
        [
            project((x, y, base))
            for x, y in [(left, near), (right, near), (right, far), (left, far)]
        ]
        if style != "wood"
        else None
    )
    return dict(
        width=width,
        height=height,
        center=center,
        diameter_px=diameter,
        mat=style != "wood",
        surface=style,
        mat_polygon=corners,
        camera=dict(
            eye=eye,
            target=look,
            focal_px=focal * width / 960,
            world_to_blender_camera=[list(row) for row in cam.matrix_world.inverted()],
        ),
    )


def render(scene, out, samples):
    scene.render.filepath = str(out)
    scene.cycles.samples = samples
    bpy.ops.render.render(write_still=True)


REVIEW_FPS = 18
REVIEW_FRAMES = 3 * REVIEW_FPS


def approach(t):
    """Orbit while closing the distance at a smooth apparent growth rate."""
    if not 0 <= t <= 1:
        raise ValueError("Expected normalized time in [0,1]")
    s = t * t * (3 - 2 * t)
    distance = 2.48 * (0.185 / 2.48) ** s
    azimuth = math.radians(23 - 48 * s)
    elevation = math.radians(23 - 12 * s)
    flat = distance * math.cos(elevation)
    z = 0.0105 + BALL_DIAMETER / 2
    eye = (
        flat * math.sin(azimuth),
        -flat * math.cos(azimuth),
        z + distance * math.sin(elevation),
    )
    aim = (0, 0, z + distance * (0.011 + 0.16 * (1 - s) ** 1.5))
    return eye, aim, 725, "green"


def review(scene, features, out):
    """Trace every frame in the same room, focusing on the ball throughout."""
    ffmpeg = shutil.which("ffmpeg")
    if not ffmpeg:
        raise RuntimeError("The review movie requires ffmpeg on PATH")
    cam = camera("Approach", approach(0))
    cam.data.dof.use_dof = True
    cam.data.dof.focus_object = features[1]
    cam.data.dof.aperture_fstop = 6.3
    scene.render.use_persistent_data = True
    with tempfile.TemporaryDirectory(dir=out) as scratch:
        root = Path(scratch)
        for i in range(REVIEW_FRAMES):
            params = approach(i / (REVIEW_FRAMES - 1))
            eye, target, _, _ = params
            cam.location = eye
            cam.rotation_euler = (
                (Vector(target) - Vector(eye)).to_track_quat("-Z", "Y").to_euler()
            )
            use_view(scene, cam, params, True, features, 832, 468)
            render(scene, root / f"{i:03}.png", 4)
        subprocess.run(
            [
                ffmpeg,
                "-loglevel",
                "error",
                "-framerate",
                str(REVIEW_FPS),
                "-i",
                str(root / "%03d.png"),
                "-an",
                "-c:v",
                "libx264",
                "-crf",
                "15",
                "-pix_fmt",
                "yuv420p",
                "-threads",
                "3",
                "-movflags",
                "+faststart",
                str(root / "Room.mp4"),
            ],
            check=True,
        )
        (root / "Room.mp4").replace(out / "Room.mp4")
    scene.render.image_settings.file_format = "JPEG"
    scene.render.image_settings.quality = 96
    scene.render.resolution_x = 1440
    scene.render.resolution_y = 810
    render(scene, out / "Room.jpg", 12)


def build(out, mode):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.world = bpy.data.worlds.new("Room")
    features = setup(scene)
    out = out.resolve()
    out.mkdir(exist_ok=True, parents=True)
    if mode == "review":
        review(scene, features, out)
    if mode in ("bank", "probe"):
        rows = []
        for j, params in enumerate(TRAIL):
            cam = camera("Trail-" + str(j), params)
            record = use_view(scene, cam, params, False, features)
            filename = f"trail-{j:02}.png"
            print("View", record["center"], record["diameter_px"], flush=True)
            render(scene, out / filename, 4 if mode == "probe" else 8)
            rows.append(dict(file=filename, view="trail", **record))
            if mode == "probe":
                break
        (out / "bank.json").write_text(json.dumps(rows, indent=2))
    if mode == "scene":
        rows = []
        for name, params in stations():
            cam = camera(name, params)
            cam.data.display_size = 0.16
            w, h = (810, 1440) if name == "Behind" else (1440, 810)
            cam["render_width"], cam["render_height"] = w, h
            record = use_view(scene, cam, params, True, features, w, h)
            filename = name + ".png"
            render(scene, out / filename, 14)
            rows.append(dict(file=filename, view=name.lower(), **record))
        (out / "views.json").write_text(json.dumps(rows, indent=2))
        scene.render.filepath = "//Trail.png"
        # Open the file in the Trail camera with the suggested render sizes on the cameras.
        for screen in bpy.data.screens:
            for area in screen.areas:
                if area.type == "VIEW_3D":
                    area.spaces.active.region_3d.view_perspective = "CAMERA"
                    area.spaces.active.overlay.show_overlays = False
                    area.spaces.active.shading.color_type = "MATERIAL"
        bpy.ops.file.pack_all()
        bpy.ops.wm.save_as_mainfile(filepath=str(out / "room.blend"))


if __name__ == "__main__":
    import bpy
    from mathutils import Vector

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument(
        "--mode", choices=["bank", "scene", "probe", "review"], required=True
    )
    build(**vars(parser.parse_args(sys.argv[sys.argv.index("--") + 1 :])))
