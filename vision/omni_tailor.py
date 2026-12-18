"""Shape the procedural golfer before cloth panels are laid on the surface.

All landmarks come from the posed surface in stage metres. Section dimensions
are millimetres at the nominal 1.78 m stature. No changes to skeletal motion.
"""

import numpy as np

_ANGLE = np.arange(20) * np.pi / 10
_C = np.cos(_ANGLE)
_S = np.sin(_ANGLE)
_LAT = np.linspace(-1.565, 1.565, 12)[:, None]


def _axis(v):
    length = np.linalg.norm(v)
    if length < 1e-8:
        raise ValueError("Cannot orient degenerate golfer section")
    return v / length


def _basis(oval):
    """Recover the original mirrored side, front and up axes of an oval."""
    return np.stack(
        (
            _axis(oval[5, 0] - oval[5, 10]),
            _axis(oval[5, 5] - oval[5, 15]),
            _axis(oval[-1].mean(0) - oval[0].mean(0)),
        )
    )


def _xyz(x, y, z):
    return np.stack(np.broadcast_arrays(x, y, z), axis=-1)


def _round(v, power):
    return np.sign(v) * abs(v) ** power


def _loft(rows, power=1):
    # Height, half breadth, front edge and back edge from a common datum.
    z, w, front, back = np.array(rows, float).T[:, :, None]
    x = w * _round(_C, power)
    y = (front + back + (front - back) * _round(_S, power)) / 2
    return _xyz(x, y, z)


def _oval(w, d, h):
    return _xyz(w * np.cos(_LAT) * _C, d * np.cos(_LAT) * _S, h * np.sin(_LAT))


def _head(parts, mm):
    center = parts[5].mean((0, 1))
    axes = _basis(parts[5]) * mm

    def place(index, xyz):
        parts[index][:] = center + xyz @ axes

    # Under-chin, chin, mandible, cheekbones, brow and forehead.
    face = _loft(
        [
            (-117, 1, 50, 47),
            (-111, 38, 80, 1),
            (-93, 65, 87, -55),
            (-72, 77, 90, -82),
            (-48, 85, 95, -96),
            (5, 88, 93, -102),
            (24, 86, 96, -103),
            (44, 85, 95, -102),
            (73, 82, 90, -97),
            (98, 67, 78, -84),
            (116, 42, 48, -59),
            (125, 1, 1, -1),
        ],
        0.91,
    )
    # Advance the jaw toward the chin and model the cheek and eye sockets.
    face[2:6, :, 1] += np.array([6, 7, 4, -2])[:, None] * np.maximum(_S, 0) ** 2
    place(5, face)
    nose = _loft(
        [
            (-31, 1, 96, 94),
            (-29, 9, 104, 91),
            (-26, 15, 109, 88),
            (-22, 17, 114, 88),
            (-18, 15, 117, 88),
            (-13, 12, 116, 88),
            (-7, 10, 113, 87),
            (1, 9, 109, 88),
            (9, 9, 105, 88),
            (15, 10, 101, 86),
            (20, 8, 97, 87),
            (24, 1, 93, 91),
        ]
    )
    place(6, nose)
    hair = _oval(90, 79, 91) + [0, -36, 20]
    hair[:, :, 2] += 18 * np.maximum(0, _S)
    place(7, hair)
    for side, sign in ((11, 1), (26, -1)):
        ear = _oval(13, 17, 30)
        ear[:, :, 1] -= ear[:, :, 2] * 0.22
        place(side, ear + [sign * 85, -10, -5])
        eye = _oval(12, 4.5, 3.7)
        eye[:, :, 1] -= sign * eye[:, :, 0] * 0.34
        place(side + 1, eye + [sign * 33, 88, 8])
    # Fitted crown with straight sides, lower sweatband and bowed visor.
    cap = _loft(
        [
            (33, 82, 89, -98),
            (34, 95, 110, -115),
            (36, 98, 112, -117),
            (38, 99, 112, -118),
            (41, 99, 112, -118),
            (48, 99, 112, -118),
            (66, 98, 111, -116),
            (95, 94, 105, -109),
            (116, 83, 96, -98),
            (134, 64, 79, -82),
            (146, 40, 53, -57),
            (151, 2, 3, -3),
        ]
    )
    cap[:, :, 2] += 7 * _S * np.cos(_LAT)
    place(8, cap)
    brim = _oval(96, 66, 4.3)
    brim[:, :, 2] -= 22 * (brim[:, :, 0] / 96) ** 2 + 0.095 * brim[:, :, 1]
    place(9, brim + [0, 121, 52])
    place(10, _oval(11, 11, 5) + [0, 0, 152])


def _shoes(parts, side, mm):
    """Heel counter, shaped outsole, sloping vamp and arched cross-laces."""
    sole, shoe, counter, *laces = parts[side + 4 : side + 10]
    axes = _basis(sole)
    origin = sole.mean((0, 1))
    # Separate arch and toe box. Wrap the outsole up at the toe and heel.
    shape = _loft(
        [
            (0, 1, 2, -2),
            (0, 46, 132, -134),
            (1, 52, 141, -141),
            (3, 56, 145, -145),
            (6, 58, 147, -147),
            (9, 59, 148, -148),
            (13, 60, 149, -149),
            (16, 60, 149, -149),
            (19, 59, 148, -148),
            (21, 57, 146, -146),
            (22, 50, 139, -139),
            (23, 1, 1, -1),
        ],
        0.68,
    )
    upper = _loft(
        [
            (14, 4, 3, -3),
            (15, 54, 142, -142),
            (17, 59, 148, -148),
            (20, 60, 149, -149),
            (26, 60, 149, -149),
            (29, 59, 147, -147),
            (36, 58, 144, -146),
            (47, 57, 136, -142),
            (56, 54, 98, -140),
            (69, 52, 59, -136),
            (88, 43, 7, -129),
            (96, 2, -60, -64),
        ],
        0.68,
    )
    for surface in (shape, upper):
        y = surface[:, :, 1]
        surface[:, :, 0] *= (
            1 - 0.14 * np.exp(-(((y + 50) / 50) ** 2)) + 0.062 * np.tanh(y / 45)
        )
        surface[:, :, 2] += 10 * np.maximum(0, (y - 82) / 67) ** 2
    collar = _loft(
        [
            (25, 1, -69, -71),
            (30, 44, -9, -139),
            (41, 51, -4, -143),
            (52, 54, 0, -143),
            (63, 55, 3, -143),
            (77, 56, 4, -143),
            (89, 55, 0, -142),
            (95, 55, -1, -141),
            (101, 54, -3, -140),
            (104, 51, -5, -136),
            (103, 43, -15, -129),
            (89, 1, -69, -71),
        ],
        0.85,
    )
    collar[:, :, 2] -= 10 * np.maximum(_S, 0)
    surfaces = [shape, upper, collar]
    for i in range(3):
        lace = _oval(36, 4, 3.5)
        x = lace[:, :, 0]
        lace[:, :, 2] -= 11 * (x / 36) ** 2
        lace[:, :, 1] += (-1) ** i * 0.22 * x
        surfaces.append(lace + [0, 11 + i * 18, 88 - i * 7])
    # Flex the toe relative to the heel during the trail-foot pivot.
    for strip, local in zip((sole, shoe, counter, *laces), surfaces, strict=True):
        local[:, :, 2] += (
            max(0, -axes[1, 2]) * np.maximum(0, local[:, :, 1] - 77) * 0.62
        )
        strip[:] = origin + mm * (local @ axes)
    offset = sole[:, :, 2].min()
    for strip in (sole, shoe, counter, *laces):
        strip[:, :, 2] -= offset


def _width(surface, factors):
    centers = surface.mean(1, keepdims=True)
    surface[:] = centers + (surface - centers) * np.asarray(factors)[:, None, None]


def _join(parts, side, mm):
    # Roll both trouser segments across the same knee plane. The supporting
    # rings retreat into the other section, instead of ending at the joint.
    thigh, calf = parts[side + 2 : side + 4]
    upper = _axis(thigh[4].mean(0) - thigh[2].mean(0))
    lower = _axis(calf[4].mean(0) - calf[1].mean(0))
    knee = (0.75 * calf[1] + 0.25 * calf[2]).mean(0)
    axis = _axis(upper + lower)
    for section, rows, lengths, widths in (
        (thigh, [-3, -2, -1], [-29, 11, 38], [81, 80, 55]),
        (calf, [0, 1, 2], [-30, 6, 50], [53, 80, 78]),
    ):
        lateral = section[3, 0] - section[3, 10]
        lateral = _axis(lateral - (lateral @ axis) * axis)
        front = np.cross(lateral, axis)
        rim = _C[:, None] * lateral + 1.08 * _S[:, None] * front
        section[rows] = knee + mm * (
            np.array(lengths)[:, None, None] * axis
            + np.array(widths)[:, None, None] * rim
        )

    # Shape the seat and calf. A narrowed cuff closes around the shoe collar.
    thigh[:2] += np.array([0.36, 0.12])[:, None, None] * (
        parts[0][2].mean(0) - thigh[1].mean(0)
    )
    _width(thigh[:4], [1.0, 0.86, 0.98, 0.99])
    _width(calf[3:], [0.97, 0.96, 0.95, 0.97, 1])
    ankle = parts[side + 6][6].mean(0)
    calf[-1] += ankle - calf[-1].mean(0)

    # Draw the end of the short sleeve into the chest. The underlying upper
    # arm can protrude when a raised elbow points toward the camera.
    arm, shirt, forearm = parts[side + 10 : side + 13]
    shoulder = arm[2].mean(0)
    chest = parts[2][6].mean(0)
    end = arm[4].mean(0)
    for row, fraction in enumerate((0.14, 0.23, 0.42, 0.74)):
        arm[row] += shoulder + fraction * (end - shoulder) - arm[row].mean(0)
    shirt[:3] += np.array([0.26, 0.14, 0.03])[:, None, None] * (chest - shoulder)
    _width(shirt, [1.2, 1.18, 1.04, 1, 0.96, 0.96, 1])
    _width(forearm, [1, 1.04, 0.97, 0.95, 1.06, 1, 1])


def _grip(parts, mm):
    # Align both fists with the measured wrist axis. The profile narrows
    # between fingers and broadens on the thumb side. Keep each wrist fixed.
    lead, trail = (parts[k].mean((0, 1)) for k in (24, 39))
    shaft = _axis(lead - trail)
    for index, center, sign in ((24, lead, 1), (39, trail, -1)):
        forearm = parts[index - 1][3].mean(0)
        front = center - forearm
        front = _axis(front - (front @ shaft) * shaft)
        lateral = np.cross(shaft, front)
        z = np.array([-45, -43, -36, -28, -20, -10, 10, 20, 28, 36, 43, 45])[:, None]
        width = np.array([3, 24, 37, 40, 43, 44, 44, 43, 40, 37, 24, 3])[:, None]
        x = width * _round(_C, 0.79)
        y = 0.91 * width * _round(_S, 0.85)
        x += sign * 9 * np.maximum(sign * _C, 0) ** 4 * np.exp(-(((z + 9) / 29) ** 2))
        local = _xyz(x, y, z)
        parts[index][:] = center + mm * (local - local.mean((0, 1))) @ np.stack(
            (lateral, front, shaft)
        )


def _reshape(points, ends):
    grid = points.reshape(-1, 20, 3).copy()
    parts = np.split(grid, np.asarray(ends[:-1]) + 1)
    if len(parts) != 41 or ends[-1] + 1 != len(grid) or not np.isfinite(grid).all():
        raise ValueError("Expected the posed 41-strip golfer")
    mm = np.linalg.norm(parts[1][0, 0] - parts[1][0, 10]) / 334
    _head(parts, mm)
    _width(parts[4], [1, 1, 1, 0.94, 0.89, 0.96, 1, 1])
    _width(parts[2], [1.03, 1.01, 1.01, 1.04, 1.04, 1.03, 1.02, 1, 1, 1])
    # Tuck the shirt under a closed waistband and fit the seat to the belt.
    parts[2][0] = 0.72 * parts[1][1] + 0.28 * parts[1][0]
    _width(parts[2][:1], [0.976])
    _width(parts[0], [1, 1.03, 1.02, 1])
    parts[0][-1] = 0.45 * parts[1][1] + 0.55 * parts[1][0]
    _width(parts[0][-1:], [0.97])
    for side in (11, 26):
        _shoes(parts, side, mm)
        _join(parts, side, mm)
    _grip(parts, mm)
    return grid.reshape(-1, 3)


def attach_tailor(stage, plan):
    """Call the updater between attach_golfer and attach_apparel updates.

    Apparel regenerates normals, extents and detail panels for the reshaped
    surface. Reapply the base pose before each call, even at default time.
    """
    from pxr import Usd, UsdGeom, Vt

    mesh = UsdGeom.Mesh.Get(stage, "/World/Golfer")
    if not mesh:
        raise ValueError("Attach the golfer before fitting the clothes")
    ends = plan["frames"][0][0]["golfer"]["ends"]

    def update(pose, time=None):
        if pose["golfer"]["ends"] != ends:
            raise ValueError("Changed golfer topology")
        tick = Usd.TimeCode.Default() if time is None else Usd.TimeCode(float(time))
        points = np.asarray(mesh.GetPointsAttr().Get(tick))
        xyz = _reshape(points, ends)
        mesh.GetPointsAttr().Set(
            Vt.Vec3fArray.FromNumpy(np.ascontiguousarray(xyz, dtype="f")), tick
        )

    return update
