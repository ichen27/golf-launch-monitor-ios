"""Sculpt a clothed, featureless golfer on the seven-iron study's rest skeleton.

Design stations below are millimetres in a Y-up T-pose. All published geometry
is in metres. The wrist openings end at the two existing glove attachments.
"""

import argparse
from pathlib import Path

import numpy as np
from scipy.interpolate import PchipInterpolator

from vision.video_club_assets import _save, _stage
from vision.video_detail_golfer import clothes, publish, rest

CARBON = (0.046, 0.056, 0.071)
GRAPHITE = (0.064, 0.073, 0.089)
SOLE = (0.023, 0.027, 0.035)
PALETTE = {
    "Cap": CARBON,
    "Canvas": CARBON,
    "Cord": (0.085, 0.095, 0.107),
    "Rubber": SOLE,
}


def ramp(t, lo, hi):
    u = np.clip((t - lo) / (hi - lo), 0, 1)
    return u * u * (3 - 2 * u)


def rings(stations, spacing=12, sides=40):
    """Smooth asymmetric sections. Column order is height, width and depth
    radii, forward offset and lateral offset. Include narrow tailoring details.
    """
    h, *profile = np.array(stations, float).T
    y = np.unique(np.r_[h, np.arange(h[0], h[-1], spacing)])
    width, depth, front, side = PchipInterpolator(h, profile, axis=1)(y)
    a = np.arange(sides) * 2 * np.pi / sides
    x = side[:, None] + width[:, None] * np.cos(a)
    z = front[:, None] + depth[:, None] * np.sin(a)
    return np.stack((x, np.broadcast_to(y[:, None], x.shape), z), axis=2)


def loft(stage, name, shape, joints, weight, color, flip=False):
    rows, cols, _ = shape.shape
    i = np.arange(rows * cols).reshape(rows, cols)
    j = np.roll(i, -1, 1)
    faces = np.stack([i[:-1], i[1:], j[1:], j[:-1]], axis=-1).reshape(-1, 4)
    points = shape.reshape(-1, 3) * 0.001
    ids = np.broadcast_to(joints, (len(points), 2))
    mix = np.broadcast_to(weight, (len(points),))
    publish(stage, name, points, faces[:, ::-1] if flip else faces, ids, mix, color)


def head_and_neck(stage):
    neck = rings(
        [
            (1487, 65, 55, -10, 0),
            (1532, 56, 54, -13, 0),
            (1577, 51, 52, -12, 0),
            (1630, 56, 59, -9, 0),
        ]
    )
    h = neck.reshape(-1, 3)[:, 1]
    loft(stage, "Neck", neck, [2, 3], ramp(h, 1490, 1570), CARBON)
    # A continuous mask, with a rounded chin and a flat front below the visor.
    face = rings(
        [
            (1559, 2, 4, 51, 0),
            (1566, 30, 39, 43, 0),
            (1580, 50, 65, 23, 0),
            (1598, 63, 84, 6, 0),
            (1626, 72, 96, -8, 0),
            (1660, 78, 102, -8, 0),
            (1690, 79, 103, -12, 0),
            (1721, 79, 104, -14, 0),
            (1764, 67, 84, -16, 0),
            (1793, 1, 1, -17, 0),
        ],
        spacing=6,
        sides=48,
    )
    loft(stage, "Mask", face, [4, 4], 0, GRAPHITE)
    for s, name in ((1, "Left"), (-1, "Right")):
        ear = rings(
            [
                (1629, 1, 2, -12, 73),
                (1635, 7, 9, -12, 75),
                (1660, 9, 16, -15, 77),
                (1679, 7, 13, -15, 77),
                (1684, 2, 3, -14, 75),
            ],
            spacing=4,
            sides=18,
        )
        ear[:, :, 0] *= s
        loft(stage, name + "Ear", ear, [4, 4], 0, GRAPHITE, s < 0)


def distance(rows, level, lateral, depth):
    """Implicit surface of a garment from its tailored cross sections."""
    h, rx, rz, forward, side = np.array(rows).T
    u = PchipInterpolator(h, [rx, rz, forward, side], axis=1)(level.clip(h[0], h[-1]))
    a, b, c, d = u
    radial = (np.hypot((lateral - d) / a, (depth - c) / b) - 1) * np.minimum(a, b)
    return np.maximum(radial, np.maximum(h[0] - level, level - h[-1]))


def join(a, b, r):
    return np.minimum(a, b) - np.maximum(r - abs(a - b), 0) ** 2 / (4 * r)


def surface(v, step, origin):
    from scipy.ndimage import gaussian_filter
    from skimage.measure import marching_cubes

    pos, tri, _, _ = marching_cubes(
        gaussian_filter(v, 0.78),
        0,
        spacing=(step,) * 3,
        gradient_direction="descent",
        allow_degenerate=False,
    )
    return pos + origin, tri


def jersey(stage):
    body = [
        (946, 127, 84, -3, 0),
        (976, 147, 101, -3, 0),
        (1020, 151, 103, 1, 0),
        (1060, 149, 107, 1, 0),
        (1118, 144, 106, 3, 0),
        (1170, 147, 106, 4, 0),
        (1240, 164, 114, 3, 0),
        (1308, 182, 123, 4, 0),
        (1354, 190, 126, 5, 0),
        (1390, 194, 119, 3, 0),
        (1428, 205, 104, -4, 0),
        (1461, 204, 90, -9, 0),
        (1481, 202, 82, -12, 0),
        (1503, 159, 73, -14, 0),
        (1524, 98, 65, -14, 0),
        (1543, 60, 54, -12, 0),
        (1546, 48, 45, -12, 0),
    ]
    sleeve = [
        (125, 3, 3, -1, 0),
        (142, 48, 53, 0, 0),
        (180, 74, 79, -2, 0),
        (209, 79, 83, -3, 0),
        (238, 72, 74, -2, 0),
        (289, 63, 62, 0, 1),
        (335, 58, 57, 1, 3),
        (389, 55, 54, 2, 3),
        (442, 49, 47, 0, 0),
        (489, 43, 44, -2, -1),
        (520, 43, 41, -2, 0),
        (541, 43, 43, -1, 0),
        (585, 44, 45, 0, 0),
        (625, 42, 41, 1, 1),
        (691, 35, 34, 0, 0),
        (745, 30, 29, 0, 0),
        (772, 29, 28, 0, 0),
        (784, 29, 27, 0, 0),
        (794, 25, 24, 0, 0),
        (805, 10, 10, 0, 0),
    ]
    # Fuse the sleeves into the torso before skinning. This keeps a
    # continuous surface over both deltoids in the cross-body position.
    step = 8
    x, y, z = np.ogrid[-824:825:step, 928:1577:step, -160:161:step]
    panel = distance(body, y, x, z)
    arm = distance(sleeve, abs(x), 1460 - y, z)
    pos, tri = surface(join(panel, arm, 38), step, (-824, 928, -160))
    x, y, z = pos.T
    z -= (
        np.maximum(0, z / 125)
        * np.exp(-(((y - 1358) / 65) ** 2))
        * 5
        * np.exp(-((x / 21) ** 2))
    )
    k = np.zeros(len(x), dtype=int)
    secondary = np.full(len(x), 2, dtype=int)
    w = ramp(y, 964, 1380)
    # Offset the armpit crease toward the inner arm and keep the
    # shoulder ridge attached to the upper edge of the shirt.
    reach = abs(x) + np.clip((y - 1460) * 0.23, -80, 26)
    underarm = reach > 128
    k[underarm] = np.where(x[underarm] > 0, 5, 9)
    w[underarm] = ramp(reach[underarm], 128, 240)
    elbow = abs(x) > 356
    k[elbow] += 1
    w[elbow] = ramp(abs(x[elbow]), 469, 571)
    secondary[underarm] = k[underarm] + 1
    publish(stage, "Jersey", pos * 0.001, tri, np.c_[k, secondary], w, GRAPHITE)


def trousers(stage):
    step = 7
    x, y, z = np.ogrid[-224:225:step, 42:1086:step, -175:176:step]
    thigh = [
        (65, 33, 35, -2, 0),
        (126, 38, 39, -5, 0),
        (211, 41, 46, -5, 0),
        (304, 51, 57, -9, 1),
        (353, 54, 60, -6, 1),
        (420, 49, 54, 0, 0),
        (469, 52, 55, 4, 0),
        (504, 56, 61, 5, 0),
        (535, 54, 59, 3, 0),
        (595, 64, 72, 2, -2),
        (689, 74, 86, 2, -4),
        (789, 83, 98, -2, -6),
        (847, 87, 106, -6, -6),
        (908, 93, 110, -11, -13),
        (950, 78, 92, -7, -13),
        (980, 66, 72, -3, -12),
    ]
    seat = [
        (804, 5, 5, -16, 0),
        (838, 102, 72, -21, 0),
        (868, 148, 100, -17, 0),
        (917, 168, 117, -11, 0),
        (970, 156, 108, -4, 0),
        (1010, 148, 100, -3, 0),
        (1028, 140, 95, -3, 0),
    ]
    v = join(distance(thigh, y, -x - 98, z), distance(thigh, y, x - 98, z), 14)
    v = join(v, distance(seat, y, x, z), 32)
    pos, tri = surface(v, step, (-224, 42, -175))
    x, y, _ = pos.T
    leg = np.where(x > 0, 13, 17)
    low = y < 680
    main = np.where(low, leg, 0)
    second = np.where(low, leg + 1, leg)
    ankle = y < 245
    main[ankle] = leg[ankle] + 1
    second[ankle] = leg[ankle] + 2
    w = np.where(
        low,
        1 - ramp(y, 430, 569),
        (1 - ramp(y, 766, 988)) * (1 - ramp(y, 704, 824) * (1 - ramp(abs(x), 0, 46))),
    )
    w[ankle] = 1 - ramp(y[ankle], 70, 149)
    publish(stage, "Trousers", pos * 0.001, tri, np.c_[main, second], w, CARBON)


def build(output):
    from pxr import Gf, UsdGeom, UsdSkel

    stage = _stage(lambda s: UsdSkel.Root.Define(s, "/Golfer"))
    rest(stage)
    # Reuse the fitted visor and footwear without any human texture assets.
    clothes(stage, "blue", False)
    for child in list(stage.GetDefaultPrim().GetChildren()):
        if not child.IsA(UsdGeom.Mesh):
            continue
        name = child.GetName()
        path = "/Golfer/Looks/" + name
        if name not in PALETTE:
            stage.RemovePrim(child.GetPath())
            stage.RemovePrim(path)
            continue
        color = Gf.Vec3f(*PALETTE[name])
        UsdGeom.Mesh(child).GetDisplayColorAttr().Set([color])
        stage.GetPrimAtPath(path + "/Surface").GetAttribute("inputs:diffuseColor").Set(
            color
        )
    head_and_neck(stage)
    jersey(stage)
    trousers(stage)
    _save(stage, output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    build(args.output)
