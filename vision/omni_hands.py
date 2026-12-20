"""A two-handed golf hold in the shaft frame. Requires only NumPy and OpenUSD.

Positive local Z runs from the hosel towards the butt. Positive X is the
projected face normal. Figures for the hand model are in millimetres.
"""

import numpy as np

_MIRROR = np.array([1.0, -1.0, 1.0])
# Left (lead) and right (trail) anatomical wrist centres, NOT grip contact points.
_WRISTS = np.array([[35, -34, 64], [-36, -39, -19]], float)
_SIDES = 16
_ANGLE = np.arange(_SIDES) * (2 * np.pi / _SIDES)
_COS = np.cos(_ANGLE)[None, :, None]
_SIN = np.sin(_ANGLE)[None, :, None]


def _unit(v):
    size = np.linalg.norm(v, axis=-1, keepdims=True)
    if not np.all(np.isfinite(size) & (size > 1e-9)):
        raise ValueError("Degenerate grip direction")
    return v / size


def _frame(pose, length):
    """Grip midpoint and orthonormal row axes in right-handed USD metres."""
    socket = np.asarray(pose["socket"]) * _MIRROR
    shaft = _unit(np.asarray(pose["shaft"]) * _MIRROR)
    normal = np.asarray(pose["face"])[:, 0] * _MIRROR
    side = _unit(np.cross(shaft, normal))
    if not (np.isfinite(socket).all() and 0.25 < length < 2):
        raise ValueError("Invalid shaft length or socket")
    return socket + (length - 0.100) * shaft, np.stack(
        [np.cross(side, shaft), side, shaft]
    )


def wrist_targets(pose, length):
    """Left/right wrist centres in Dimple world metres, e.g. for a trimmed scan."""
    center, axes = _frame(pose, length)
    return (center + 0.001 * _WRISTS @ axes) * _MIRROR


def _sweep(path, radius, reference, width=1.0):
    """Cross sections perpendicular to the moving tangent, with an oval profile."""
    path = np.asarray(path, float)
    line = _unit(np.gradient(path, axis=0))
    a = _unit(np.cross(reference, line))
    b = np.cross(line, a)
    return path[:, None, :] + np.asarray(radius)[:, None, None] * (
        _COS * a[:, None, :] + width * _SIN * b[:, None, :]
    )


def _hold():
    """Build the two palms, ten curled digits and glove seams once per stage."""
    parts = {}

    def nail(path, normal, widths):
        # A shallow convex nail plate embedded into each bare fingertip.
        return _sweep(path, widths, normal, width=0.17)

    # z, central radius, lateral thickness, depth, fore-aft offset.
    rows = np.array(
        [
            [-42, 28, 1, 2, 2],
            [-39, 29, 8, 15, 1],
            [-32, 30, 13, 23, 2],
            [-20, 32, 16, 28, 0],
            [-5, 34, 18, 31, -2],
            [9, 36, 20, 34, -6],
            [21, 37, 21, 33, -10],
            [30, 37, 20, 30, -14],
            [37, 36, 16, 25, -15],
            [42, 36, 8, 14, -18],
            [44, 36, 1, 1, -18],
        ],
        float,
    )
    for sign, side, material in ((1, "Lead", "Glove"), (-1, "Trail", "Skin")):
        z0 = 39 if sign == 1 else -32

        def add(name, points, mat=material):
            parts[side + name] = (mat, points)

        z, x, rx, ry, y = rows.T
        palm = np.stack((sign * x, y, z + z0), axis=1)[:, None, :]
        palm = palm + _COS * np.column_stack((rx, rx * 0.12 * sign, rx * 0))[:, None, :]
        palm += _SIN * np.column_stack((ry * 0, ry, ry * 0))[:, None, :]
        add("Palm", palm)

        # Each finger bends from its metacarpal knuckle around the underside
        # of the grip. Slightly narrower tips and two creases break up the arc.
        for digit, level, radius, arc in (
            ("Little", 29, 8.6, 166),
            ("Ring", 10, 9.7, 185),
            ("Middle", -10, 10.1, 192),
            ("Index", -30, 9.5, 187),
        ):
            angle = np.deg2rad(np.linspace(32, arc, 19))
            widths = (
                np.array(
                    [
                        1.04,
                        1.06,
                        1.04,
                        1.01,
                        1,
                        0.98,
                        0.94,
                        0.99,
                        1.01,
                        0.98,
                        0.95,
                        0.92,
                        0.94,
                        0.95,
                        0.92,
                        0.89,
                        0.81,
                        0.58,
                        0.12,
                    ]
                )
                * radius
            )
            r = 14.65 + widths
            # Raised proximal knuckle, then progressively flexed middle
            # and distal segments. The heel pad draws the little finger
            # closer than the trigger finger on the lower hand.
            r[:6] += [14, 11.7, 8.9, 5.1, 2.4, 0.95]
            r[:5] += (level / 30) * np.array([-1.3, -1.0, -0.8, -0.5, -0.2])
            r[-3:] = r[-4]
            z = z0 + level - 3 * np.sin(angle) - 4 * angle / np.pi
            if sign == -1:
                z += 5 + 4 * np.sin(angle)
                if digit == "Index":
                    # Open a small gap from the middle finger, returning
                    # the pad towards the opposing thumb on the far side.
                    z -= 5 * np.sin(angle) + 2
            path = np.column_stack([sign * r * np.cos(angle), r * np.sin(angle), z])
            if digit == "Little" and sign < 0:
                # Settle over the groove between lead index and middle.
                path = np.array(
                    [
                        [-33, 11, -10],
                        [-32, 17, -9],
                        [-30, 22, -7],
                        [-26, 28, -6],
                        [-21, 33, -1],
                        [-15, 36, 4],
                        [-8, 38, 8],
                        [0, 38.5, 11],
                        [8, 37, 13],
                        [14, 35, 14],
                        [18, 33, 15],
                        [20, 31, 15],
                    ],
                    float,
                )
                widths = np.array([8, 9, 9, 8.5, 8.3, 8.7, 8.5, 8.1, 7.9, 7.4, 5.7, 1])
            add(digit, _sweep(path, widths, [0, 0, 1], width=1.04))
            if sign < 0:
                segment = path[-6:-1]
                normal = _unit(segment * [1, 1, 0])
                top = segment + normal * (widths[-6:-1, None] - 0.55)
                add(digit + "Nail", nail(top, normal, [1, 4.7, 5.5, 4.9, 1]), "Nail")

        # The lead thumb lies along the handle, under the trail thenar pad.
        # The trail thumb wraps diagonally down over the bare part of the grip.
        if sign == 1:
            path = [
                [43, -21, 56],
                [39, -25, 44],
                [32, -28, 34],
                [24, -29, 26],
                [15, -28, 17],
                [7, -25, 8],
                [2, -24.4, -2],
                [-2, -24, -14],
                [-4, -23.5, -24],
                [-4, -23.3, -30],
                [-4, -23.3, -33],
            ]
        else:
            path = [
                [-48, -25, -12],
                [-39, -35, -17],
                [-29, -41, -23],
                [-19, -44, -31],
                [-10, -41, -39],
                [-5, -33, -46],
                [0, -28, -54],
                [5, -23.9, -60],
                [9, -21.9, -67],
                [11, -21, -71],
                [11, -21, -74],
            ]
        add(
            "Thumb",
            _sweep(
                path, [9, 16, 18, 16, 14, 12, 10.7, 10.5, 10, 7.5, 1], [0, 1, 0], 0.90
            ),
        )
        if sign < 0:
            add(
                "ThumbNail",
                nail(
                    [
                        [6, -31.6, -58],
                        [7, -31.3, -61],
                        [9, -30.3, -65],
                        [11, -28.7, -68],
                        [12, -26.2, -71],
                    ],
                    [0, -1, 0],
                    [1, 5.3, 6.7, 5.9, 1],
                ),
                "Nail",
            )
        else:
            # A sewn leather tab on the back of the glove.
            add(
                "Tab",
                _sweep(
                    [
                        [48, -15, 51],
                        [52, -12, 51],
                        [54, -7, 51],
                        [54, 0, 51],
                        [52, 6, 51],
                        [48, 12, 51],
                    ],
                    [6, 14, 15, 15, 14, 6],
                    [1, 0, 0],
                    0.24,
                ),
                "Thread",
            )
            add(
                "Patch",
                _sweep(
                    [
                        [52, -15, 51],
                        [55, -11, 51],
                        [56, -7, 51],
                        [56, 0, 51],
                        [54, 6, 51],
                        [50, 10, 51],
                    ],
                    [6, 12, 13, 13, 12, 6],
                    [1, 0, 0],
                    0.22,
                ),
            )
    return parts


_ARM_FRACTION = np.array([0, 0.09, 0.25, 0.56, 1.0])


def _fit_nails(parts, points, normals):
    """Seat each nail on a small quadratic patch of the baked fingertip."""
    for name, (mat, rings) in parts.items():
        if mat != "Nail":
            continue
        centers = rings.mean(1)
        center = centers[2]
        along = _unit(centers[-1] - centers[0])
        out = np.array([0, -1, 0]) if name == "TrailThumbNail" else center * [1, 1, 0]
        across = _unit(np.cross(out, along))
        outward = np.cross(along, across)
        basis = np.stack([along, across, outward])
        # Use only the exposed side of this digit. A single fitted arch
        # follows the skin without copying individual voxel ripples.
        x, y, z = (points - center).T
        near = (x * x + y * y + z * z < 100) & (normals @ outward > 0.42)
        x, y, z = ((points[near] - center) @ basis.T).T

        def quad(u, v):
            return np.stack([np.ones_like(u), u, v, u * u, v * v, u * v], axis=-1)

        coeff = np.linalg.lstsq(quad(x, y), z, rcond=None)[0]
        length, width = (5.5, 4.1) if "Little" in name else (6.25, 4.55)
        if "Thumb" in name:
            length, width = 6.6, 5.1
        # Rounded free edge and cuticle. Embed the underside in the pad.
        angle = np.linspace(-1.51, 1.51, 17)[:, None, None]
        x = np.broadcast_to(length * np.sin(angle), (17, _SIDES, 1))
        span = np.cos(angle) ** 0.7
        y = width * span * _COS
        z = quad(x, y) @ coeff - 0.24 + 0.9 * span * _SIN
        parts[name] = (mat, center + np.concatenate([x, y, z], axis=-1) @ basis)


def _arm_path(root, elbow):
    """Guide the near end of the forearm around the butt during a hinge."""
    q = _ARM_FRACTION[:, None]
    centers = root + q * (elbow - root)
    # When the elbow crosses behind the shaft, give the hand room to flex
    # on the thumb side. Leave the elbow and on-grip anchors fixed.
    x, _, z = centers.T
    fade = np.clip((203 - z) / 50, 0, 1) * np.clip((128 - abs(x)) / 46, 0, 1)
    fade *= np.clip((85 - np.sign(root[0]) * elbow[0]) / 55, 0, 1)
    floor = -np.sqrt(np.maximum(0, 72**2 - 0.58 * x * x))
    centers[1:4, 1] += (fade * np.minimum(0, floor - centers[:, 1]))[1:4]
    return centers


def forearm_offsets(pose, length, side, fraction):
    """Carry a skinned forearm along the same path as its cuff in USD metres."""
    center, axes = _frame(pose, length)
    elbow = 1000 * (np.asarray(pose["elbows"][side]) * _MIRROR - center) @ axes.T
    wrist = _WRISTS[side]
    straight = wrist[1] + _ARM_FRACTION * (elbow[1] - wrist[1])
    correction = _arm_path(wrist, elbow)[:, 1] - straight
    return 0.001 * np.interp(fraction, _ARM_FRACTION, correction)[:, None] * axes[1]


def _cuffs(paths, smooth=False):
    """Bridge the palm heel to the incoming arm at each pose."""
    parts = {}
    theta = np.linspace(0, 2 * np.pi, 48 if smooth else _SIDES, endpoint=False)[:, None]
    for i, (side, mat) in enumerate((("Lead", "Glove"), ("Trail", "Skin"))):
        root = _WRISTS[i]
        direction = _unit(paths[i][1] - root)
        radial = _unit(root * [1, 1, 0])
        axis = np.cross(direction, radial)
        if np.linalg.norm(axis) < 1e-4:
            axis = np.cross(direction, [0, 0, 1])
        a = _unit(axis)
        b = np.cross(direction, a)

        # The oval wrist covers the cut end of either forearm. Flatten
        # the inner edge against the palm to leave space for the handle.
        def band(name, offsets, widths, material):
            centers = root + np.asarray(offsets)[:, None] * direction
            xyz = centers[:, None, :] + np.array(widths)[:, None, None] * (
                np.cos(theta) * a + 0.86 * np.sin(theta) * b
            )
            dist = np.linalg.norm(xyz[:, :, :2], axis=2, keepdims=True)
            xyz[:, :, :2] *= np.maximum(1, 16 / np.maximum(dist, 1e-6))
            parts[side + name] = (material, xyz)

        if smooth:
            band("Wrist", [-10, 0, 11, 24, 34], [16, 23, 26, 27, 14], mat)
            cloth = "Glove" if i == 0 else "Band"
            # Turn both cuff rims inwards, with narrow inset piping.
            band(
                "Edge",
                [0, 0.4, 1, 2.5, 4, 6, 14, 24, 26, 27.5, 29, 29.6, 30],
                [24, 28, 31, 32.6, 33, 32.6, 32.2, 32.6, 33, 32.6, 31, 28, 24],
                cloth,
            )
            for n in (5.5, 24.5):
                band(
                    "Stitch" + str(int(n)),
                    [n - 0.48, n - 0.25, n, n + 0.25, n + 0.48],
                    [32.5, 32.88, 32.98, 32.88, 32.5],
                    "Thread",
                )
            continue
        band(
            "Wrist",
            [-26, -21, -12, 0, 12, 22, 29, 32],
            [1, 20, 28, 31, 32, 31, 28, 1],
            mat,
        )
        if i == 0:
            band("Edge", [10, 12, 23, 25], [31, 33, 33, 30], "Thread")
            band("Binding", [14, 15, 20, 21], [33, 33.6, 33.6, 33], "Glove")
    return parts


def _remove_faces(mesh, remove):
    """Drop obsolete faces and remap material partitions, retaining vertex IDs."""
    from pxr import UsdShade

    ids = np.array(mesh.GetFaceVertexIndicesAttr().Get()).reshape(-1, 4)
    keep = ~remove
    mapped = np.cumsum(keep) - 1
    for subset in UsdShade.MaterialBindingAPI(mesh).GetMaterialBindSubsets():
        attr = subset.GetIndicesAttr()
        old = np.asarray(attr.Get())
        attr.Set(mapped[old[keep[old]]].tolist())
    mesh.GetFaceVertexIndicesAttr().Set(ids[keep].ravel().tolist())
    mesh.GetFaceVertexCountsAttr().Set([4] * int(keep.sum()))


def _replace_blobs(body, panels, ends):
    from pxr import UsdShade

    first = np.asarray(body.GetFaceVertexIndicesAttr().Get()).reshape(-1, 4)[:, 0]
    strip = np.searchsorted(ends, first // 20)
    _remove_faces(body, np.isin(strip, [24, 25, 39, 40]))
    if panels:
        # The old extra knuckle strips are the only Skin / Glove panels.
        remove = np.zeros(len(panels.GetFaceVertexCountsAttr().Get()), bool)
        for subset in UsdShade.MaterialBindingAPI(panels).GetMaterialBindSubsets():
            if subset.GetPrim().GetName() in ("Skin", "Glove"):
                remove[np.asarray(subset.GetIndicesAttr().Get())] = True
        _remove_faces(panels, remove)


def _array(values):
    from pxr import Vt

    return Vt.Vec3fArray.FromNumpy(np.ascontiguousarray(values, dtype=np.float32))


def _geometry(stage, path, parts, materials):
    """One material-partitioned mesh. Caps close both ends of every strip."""
    from pxr import UsdGeom, UsdShade

    mesh = UsdGeom.Mesh.Define(stage, path)
    mesh.CreateSubdivisionSchemeAttr("none")
    mesh.SetNormalsInterpolation("vertex")
    counts, ids, names = [], [], []
    start = 0
    for mat, xyz in parts.values():
        n, sides, _ = xyz.shape
        first = np.arange((n - 1) * sides)
        nxt = first + 1 - (first % sides == sides - 1) * sides
        quads = np.stack([first, nxt, nxt + sides, first + sides], axis=1)
        ids.extend((start + quads.ravel()).tolist())
        cap = start + np.arange(sides)
        ids.extend(cap[::-1].tolist())
        ids.extend((cap + (n - 1) * sides).tolist())
        counts.extend([4] * len(first) + [sides, sides])
        names.extend([mat] * (len(first) + 2))
        start += n * sides
    mesh.CreateFaceVertexCountsAttr(counts)
    mesh.CreateFaceVertexIndicesAttr(ids)
    binding = UsdShade.MaterialBindingAPI.Apply(mesh.GetPrim())
    for name in sorted(set(names)):
        subset = binding.CreateMaterialBindSubset(
            name, np.flatnonzero(np.asarray(names) == name).tolist()
        )
        UsdShade.MaterialBindingAPI.Apply(subset.GetPrim()).Bind(materials[name])
    binding.SetMaterialBindSubsetsFamilyType(UsdGeom.Tokens.partition)

    def write(parts, tick):
        positions, normals = [], []
        for _, xyz in parts.values():
            around = np.roll(xyz, -1, 1) - np.roll(xyz, 1, 1)
            normals.append(_unit(np.cross(around, np.gradient(xyz, axis=0))))
            positions.append(xyz)
        points = np.concatenate(positions).reshape(-1, 3) * 0.001
        mesh.GetPointsAttr().Set(_array(points), tick)
        mesh.GetNormalsAttr().Set(_array(np.concatenate(normals).reshape(-1, 3)), tick)
        mesh.GetExtentAttr().Set(_array([points.min(0), points.max(0)]), tick)

    return write


def _forearms(body, ends, tick, center, axes, paths):
    """Preserve both elbow ends. Refit only the four wrist-side rings."""
    xyz = np.array(body.GetPointsAttr().Get(tick))
    normals = np.array(body.GetNormalsAttr().Get(tick))
    for k, line in zip((23, 38), paths, strict=True):
        sl = slice((ends[k - 1] + 1) * 20, (ends[k] + 1) * 20)
        strip = xyz[sl].reshape(-1, 20, 3)
        centers = strip.mean(1)
        offsets = strip - centers[:, None, :]
        # Pull the terminal wrist ring inside its cuff.
        offsets[4] *= 0.93
        offsets[5] *= 0.85
        strip[3:] = offsets[3:] + (center + 0.001 * line[3::-1] @ axes)[:, None, :]
        around = np.roll(strip, -1, 1) - np.roll(strip, 1, 1)
        nv = _unit(np.cross(np.gradient(strip, axis=0), around))
        normals[sl] = nv.reshape(-1, 3)
    body.GetPointsAttr().Set(_array(xyz), tick)
    body.GetNormalsAttr().Set(_array(normals), tick)
    body.GetExtentAttr().Set(_array([xyz.min(0), xyz.max(0)]), tick)


def attach_hands(stage, plan):
    """Call after all body and apparel updates. Also works without a body mesh."""
    from pxr import Gf, Sdf, Usd, UsdGeom, UsdShade

    length = plan["length"]
    skin = plan.get("scene", {}).get("golfer", {}).get("skin", [0.46, 0.22, 0.13])
    root = UsdGeom.Xform.Define(stage, "/World/Hands")
    op = root.AddTransformOp()
    materials = {}
    for name, color in (
        ("Skin", skin),
        ("Glove", [0.82, 0.80, 0.74]),
        ("Nail", 0.8 * np.asarray(skin) + [0.18, 0.12, 0.115]),
        ("Thread", [0.21, 0.23, 0.25]),
        ("Band", [0.022, 0.029, 0.037]),
    ):
        path = "/World/Looks/Hands" + name
        mat = UsdShade.Material.Define(stage, path)
        shader = UsdShade.Shader.Define(stage, path + "/Surface")
        shader.CreateIdAttr("UsdPreviewSurface")
        shader.CreateInput("diffuseColor", Sdf.ValueTypeNames.Color3f).Set(
            Gf.Vec3f(*color)
        )
        shader.CreateInput("roughness", Sdf.ValueTypeNames.Float).Set(
            0.56 if name == "Skin" else 0.73
        )
        mat.CreateSurfaceOutput().ConnectToSource(shader.ConnectableAPI(), "surface")
        materials[name] = mat
    hold = _hold()
    if plan.get("smooth_grip"):
        if __package__:
            from .omni_grasp import attach
        else:
            from omni_grasp import attach
        points, normals = attach(stage, materials)
        _fit_nails(hold, points, normals)
        hold = {k: v for k, v in hold.items() if k.endswith(("Nail", "Patch", "Tab"))}
    _geometry(stage, "/World/Hands/Hold", hold, materials)(hold, Usd.TimeCode.Default())
    wrists = None
    body = UsdGeom.Mesh.Get(stage, "/World/Golfer")
    panels = UsdGeom.Mesh.Get(stage, "/World/Apparel")

    def update(pose, time=None):
        nonlocal wrists
        tick = Usd.TimeCode.Default() if time is None else Usd.TimeCode(float(time))
        center, axes = _frame(pose, length)
        matrix = np.eye(4)
        matrix[:3, :3] = axes
        matrix[3, :3] = center
        op.Set(Gf.Matrix4d(*matrix.ravel()), tick)
        sample = pose.get("golfer")
        if "elbows" in pose:
            elbows = np.asarray(pose["elbows"]) * _MIRROR
        elif sample is not None:
            # Ring centres at 3% and 26% along both forearms, 10 um units.
            ids = np.asarray(sample["ends"])[[22, 37]] + 1
            rings = np.asarray(sample["rings"], float)
            elbows = (
                (26 * rings[ids + 2, :3] - 3 * rings[ids + 3, :3]) * _MIRROR / 2_300_000
            )
        else:
            elbows = (
                center + 0.001 * np.array([[120, -90, 310], [-120, -90, 310]]) @ axes
            )
        local = 1000 * (elbows - center) @ axes.T
        paths = [_arm_path(w, e) for w, e in zip(_WRISTS, local, strict=True)]
        cuffs = _cuffs(paths, plan.get("smooth_grip", False))
        procedural = (
            body
            and sample is not None
            and len(sample["ends"]) == 41
            and len(body.GetPointsAttr().Get(tick) or []) == 8100
        )
        if wrists is None:
            wrists = _geometry(stage, "/World/Hands/Cuffs", cuffs, materials)
            if procedural:
                _replace_blobs(body, panels, sample["ends"])
        if procedural:
            _forearms(body, sample["ends"], tick, center, axes, paths)
        wrists(cuffs, tick)

    return update
