"""Fit pinned CC0 MakeHuman graphic assets to the metre-scale reference rig."""

import argparse
import hashlib
import json
from pathlib import Path
from zipfile import ZipFile

import numpy as np
from scipy.spatial.transform import Rotation

from vision.video_club_assets import _material, _mesh, _save, _stage
from vision.video_swing_rig import _NAMES, _OFFSET, _PARENT

PACK_SHA256 = "b542127a8e25547c7c29c19f2d1d2adb9a664c80396ecd694095dbc8028a0107"
# Only these official graphic files contribute to the output. Reject a
# substituted file before parsing geometry or creating a new asset folder.
SOURCE_SHA256 = {
    "3dobjs/base.obj": "8e761e6624b8f54536409135d1636da63b32486a90d4897f84e121d144f6fb4c",
    "eyes/high-poly/high-poly.mhclo": "b183cfe37120ab726f9b3f2ea6cd3a64c44ce7b4bd91a77c841cf70c04f83a0d",
    "eyes/high-poly/high-poly.obj": "da2493215b708a344c33dc72f2a9a5b8fa985dcc5a70ad3b208995cf871da8e1",
    "eyes/materials/brown_eye.png": "4659691c7295ad6206c78b003e5fd0e5f91dcd53032fa914a229bb48cabe424b",
    "rigs/default_weights.mhw": "0f3641d651ae3d00ad6b4ccee43142edb109d3bd909d27d9e4139ef1beed8625",
    "targets/macrodetails/african-male-young.target": "894abc1fbb3d28543a51fef16f89d5d4bdf9aa2e1534413339811a3d47818b7d",
    "targets/macrodetails/asian-female-young.target": "095fe79694fa19e1fe98d93009ec116199bd524e081c640351a10eccf2cca1eb",
    "targets/macrodetails/asian-male-young.target": "ed2e8c191cb6b87b4a2d97c80486acb2604fa549316c7aa2a738a5d5a14334dc",
    "targets/macrodetails/caucasian-female-young.target": "118379f6e8ba9266247fdb8788a20e1df40a239f97ced0b9905bcbcc74f6e820",
    "targets/macrodetails/caucasian-male-young.target": "70e228ba7164737dae664454394536fc5935fa48d333c1a97d77e2dc6eacc5f5",
    "targets/macrodetails/universal-female-young-maxmuscle-averageweight.target": "2e56b09b44a8497b927585447fdaac5ea7293521d1f3a3df1059495873c53f4e",
    "targets/macrodetails/universal-male-young-maxmuscle-averageweight.target": "c171ff9cc95e96273beb3e3b1969a01988c2d4982ebc6fe04bf81cf72ee3b295",
}
MAP_SHA256 = {
    "blue": "f50016a5507fc687dc8df06599c8ea48de950cd185de33a71cafc1319ddab4d5",
    "coral": "ced478cfdd2b86391f0f92a4408b287ad70adb0dd0e9271ba606d0b028b47c6b",
    "pine": "b2a6ac8cd4f9febdb447368e29c76cd68410bb66e46d9dcfa2d5f75126eea8fc",
}
LOOKS = {
    "coral": ("middleage_african_male", {"african-male": 0.55, "caucasian-male": 0.45}),
    "blue": ("young_asian_male", {"asian-male": 0.85, "caucasian-male": 0.15}),
    "pine": (
        "young_caucasian_female",
        {"caucasian-female": 0.85, "asian-female": 0.15},
    ),
}


def obj(path):
    xyz = []
    uv = []
    faces = []
    uvs = []
    guide = {}
    group = "body"
    for line in path.read_text().splitlines():
        f = line.split()
        if not f:
            continue
        if f[0] == "g":
            group = f[1]
        if f[0] == "v":
            xyz.append([float(x) for x in f[1:4]])
        if f[0] == "vt":
            uv.append([float(x) for x in f[1:3]])
        if f[0] == "f":
            a = np.array([x.split("/")[:2] for x in f[1:]], int) - 1
            if group == "body" or path.stem != "base":
                faces.append(a[:, 0])
                uvs.append(a[:, 1])
            if group.startswith("joint-"):
                guide.setdefault(group[6:], []).extend(a[:, 0])
    return np.array(xyz), np.array(faces), np.array(uv)[np.array(uvs)], guide


def rest(stage):
    from pxr import UsdSkel, Vt

    s = UsdSkel.Skeleton.Define(stage, "/Golfer/Skeleton")
    t = np.tile(np.eye(4), (len(_PARENT), 1, 1))
    t[:, 3, :3] = _OFFSET
    t[0, 3, 1] = 0.94
    bind = t.copy()
    paths = []
    for i, name in enumerate(_NAMES):
        parent = _PARENT[i]
        paths.append((paths[parent] + "/" if i else "") + name)
        if i:
            bind[i] = t[i] @ bind[parent]
    s.CreateJointsAttr(paths)
    s.CreateJointNamesAttr(_NAMES)
    s.CreateRestTransformsAttr(Vt.Matrix4dArray.FromNumpy(t))
    s.CreateBindTransformsAttr(Vt.Matrix4dArray.FromNumpy(bind))
    return s


def texture(stage, mat, filename, multiplier):
    from pxr import Gf, Sdf, UsdShade

    path = mat.GetPath()
    uv = UsdShade.Shader.Define(stage, path.AppendChild("UV"))
    uv.CreateIdAttr("UsdPrimvarReader_float2")
    uv.CreateInput("varname", Sdf.ValueTypeNames.String).Set("st")
    tex = UsdShade.Shader.Define(stage, path.AppendChild("Map"))
    tex.CreateIdAttr("UsdUVTexture")
    tex.CreateInput("st", Sdf.ValueTypeNames.Float2).ConnectToSource(
        uv.CreateOutput("result", Sdf.ValueTypeNames.Float2)
    )
    tex.CreateInput("file", Sdf.ValueTypeNames.Asset).Set(
        Sdf.AssetPath("./" + filename)
    )
    tex.CreateInput("sourceColorSpace", Sdf.ValueTypeNames.Token).Set("sRGB")
    tex.CreateInput("scale", Sdf.ValueTypeNames.Float4).Set(Gf.Vec4f(*multiplier, 1))
    mat.ComputeSurfaceSource()[0].GetInput("diffuseColor").ConnectToSource(
        tex.CreateOutput("rgb", Sdf.ValueTypeNames.Float3)
    )


def publish(stage, name, v, f, j, w, color, uv=None, tex=None, scale=(1.0, 1.0, 1.0)):
    from pxr import Gf, Sdf, UsdGeom, UsdSkel, Vt

    f = np.asarray(f)
    ids, indices = np.unique(f.ravel(), return_inverse=True)
    f = indices.reshape(f.shape)
    v = np.asarray(v)[ids]
    normals = np.zeros_like(v)
    for i in range(1, f.shape[1] - 1):
        a, b, c = v[f[:, [0, i, i + 1]]].transpose(1, 0, 2)
        n = np.cross(b - a, c - a)
        for t in f[:, [0, i, i + 1]].T:
            np.add.at(normals, t, n)
    normals /= np.maximum(1e-10, np.linalg.norm(normals, axis=1, keepdims=True))
    mat = _material(stage, name, color)
    mesh = _mesh(stage, name, v, f, mat, normals)
    if tex:
        texture(stage, mat, tex, scale)
        UsdGeom.PrimvarsAPI(mesh).CreatePrimvar(
            "st", Sdf.ValueTypeNames.TexCoord2fArray, UsdGeom.Tokens.faceVarying
        ).Set(
            Vt.Vec2fArray.FromNumpy(np.ascontiguousarray(uv, dtype="f").reshape(-1, 2))
        )
    b = UsdSkel.BindingAPI.Apply(mesh.GetPrim())
    b.CreateSkeletonRel().SetTargets(["/Golfer/Skeleton"])
    b.CreateGeomBindTransformAttr(Gf.Matrix4d(1))
    mix = np.asarray(w)[ids]
    bones = np.asarray(j)[ids]
    reverse = mix > 0.5
    bones[reverse] = bones[reverse, ::-1]
    mix[reverse] = 1 - mix[reverse]
    b.CreateJointIndicesPrimvar(False, 2).Set(
        Vt.IntArray.FromNumpy(bones.astype("i").ravel())
    )
    b.CreateJointWeightsPrimvar(False, 2).Set(
        Vt.FloatArray.FromNumpy(np.c_[1 - mix, mix].astype("f").ravel())
    )


def straighten(points, a, b, ref, dest, radius):
    """Place joint endpoints exactly, scaling bone length independently of girth."""
    v = b - a
    d = np.array(dest) - ref
    if np.linalg.norm(v) < 1e-8 or np.linalg.norm(d) < 1e-8:
        raise ValueError("A rig bone needs distinct endpoints")
    src = v / np.linalg.norm(v)
    direction = d / np.linalg.norm(d)
    axis = np.cross(src, direction)
    if np.linalg.norm(axis) < 1e-9:
        axis = np.cross(src, np.eye(3)[np.argmin(abs(src))])
    r = Rotation.from_rotvec(
        axis / np.linalg.norm(axis) * np.arccos(np.clip(src @ direction, -1.0, 1.0))
    )
    u = (points - a) @ v / (v @ v)
    radial = r.apply(points - a - u[:, None] * v)
    return ref + u[:, None] * d + radius * radial


def anatomy(stage, source, variant):
    _, blends = LOOKS[variant]
    female = variant == "pine"
    v, f, uv, ids = obj(source / "3dobjs/base.obj")
    morphs = {n + "-young": w for n, w in blends.items()}
    sex = "female" if female else "male"
    morphs[f"universal-{sex}-young-maxmuscle-averageweight"] = 0.18 if female else 0.35
    for target, weight in morphs.items():
        a = np.loadtxt(source / ("targets/macrodetails/" + target + ".target"))
        v[a[:, 0].astype(int)] += weight * a[:, 1:]
    joints = {n: v[i].mean(0) for n, i in ids.items()}
    weights = json.loads((source / "rigs/default_weights.mhw").read_text())["weights"]

    def score(*names):
        m = np.zeros(len(v))
        for key in names:
            r = np.array(weights[key])
            m[r[:, 0].astype(int)] += r[:, 1]
        return m

    # The proxy head shape and the texture are generic. Use the two eye
    # centres to keep the face aligned across the three adult targets.
    eyes = (joints["l-eye"] + joints["r-eye"]) / 2

    def forehead(points):
        return (points - eyes) * (0.099 if female else 0.104) + [0, 1.676, 0.066]

    x = forehead(v)
    keep = (x[:, 1] > 1.496) & (abs(x[:, 0]) < 0.116)
    # The anatomical neck continues into the hidden shoulders. Taper the
    # cut below the collar so the shoulder border cannot flare out when posed.
    lower = np.clip((1.578 - x[:, 1]) / 0.064, 0, 1)
    radius = np.linalg.norm(x[:, [0, 2]], axis=1)
    x[:, [0, 2]] *= (1 - lower * np.maximum(0, 1 - 0.05 / np.maximum(radius, 1e-6)))[
        :, None
    ]
    j = np.tile([3, 4], (len(v), 1))
    w = np.clip((x[:, 1] - 1.541) / 0.067, 0, 1)
    low = x[:, 1] < 1.547
    j[low] = [2, 3]
    w[low] = np.clip((x[low, 1] - 1.497) / 0.05, 0, 1)
    for a, s in enumerate((1, -1)):
        label = "L" if a == 0 else "R"
        side = label.lower() + "-"
        for arm in [True, False]:
            if not arm and variant == "coral":
                continue
            bone = "arm" if arm else "leg"
            prox = score("upper" + bone + "01." + label, "upper" + bone + "02." + label)
            distal = score(
                "lower" + bone + "01." + label, "lower" + bone + "02." + label
            )
            a0, a1, a2 = (
                [joints[side + i] for i in ("shoulder", "elbow", "hand")]
                if arm
                else [joints[side + i] for i in ("upper-leg", "knee", "ankle")]
            )
            targets = (
                [np.array([s * d, 1.46, 0]) for d in (0.195, 0.521, 0.794)]
                if arm
                else [np.array([s * 0.098, y, 0.0]) for y in (0.94, 0.50, 0.07)]
            )
            radius = 0.102 if female else 0.106
            up = straighten(v, a0, a1, *targets[:2], radius)
            lo = straighten(v, a1, a2, *targets[1:], radius)
            mix = np.clip(distal / np.maximum(prox + distal, 1e-7), 0, 1)
            pts = up * (1 - mix[:, None]) + lo * mix[:, None]
            use = (prox + distal) > 0.20
            if arm:
                use &= (s * pts[:, 0] > 0.288) & (s * pts[:, 0] < 0.791)
                k = 6 + a * 4
            else:
                use &= (pts[:, 1] > 0.065) & (pts[:, 1] < (0.748 if female else 0.654))
                k = 13 + a * 4
            x[use] = pts[use]
            w[use] = mix[use]
            j[use] = [k, k + 1]
            keep |= use
    selected = keep[f].all(1)
    tone = (0.39, 0.18, 0.08) if variant == "coral" else (0.61, 0.34, 0.23)
    publish(
        stage,
        "Skin",
        x,
        f[selected],
        j,
        w,
        tone,
        uv[selected],
        variant + ".png",
        (1.24, 1.18, 1.10) if variant == "coral" else (1.0, 0.93, 0.83),
    )
    eyedir = source / "eyes/high-poly"
    _, q, uv, _ = obj(eyedir / "high-poly.obj")
    links = np.loadtxt(
        (eyedir / "high-poly.mhclo").read_text().split("verts 0\n")[1].splitlines()
    )
    points = (
        np.einsum("ijk,ij->ik", v[links[:, :3].astype(int)], links[:, 3:6])
        + links[:, 6:]
    )
    publish(
        stage,
        "Iris",
        forehead(points),
        q,
        np.full((len(points), 2), 4),
        np.zeros(len(points)),
        (0.28, 0.22, 0.16),
        uv,
        "eyes.png",
    )


def blend(a, b, lo, hi):
    def func(y):
        t = np.clip((y - lo) / (hi - lo), 0, 1)
        return a, b, t * t * (3 - 2 * t)

    return func


def clothes(stage, variant, lefty):
    """Pattern the garments to the common T pose. Each piece deforms on the rig."""
    pine = variant == "pine"
    blue = variant == "blue"
    dark = (0.010, 0.013, 0.020)
    white = (0.82, 0.83, 0.80)
    polo = (
        (0.016, 0.037, 0.09)
        if blue
        else ((0.61, 0.019, 0.012) if pine else (0.42, 0.007, 0.012))
    )
    pants = (0.50, 0.43, 0.34) if blue else (0.016, 0.019, 0.026)
    paints = dict(
        Polo=polo,
        Trim=np.array(polo) * 0.62,
        Slacks=pants,
        White=white,
        Rubber=dark,
        Canvas=white if variant != "coral" else (0.019, 0.023, 0.029),
        Cord=(0.51, 0.53, 0.57),
        Nickel=(0.44, 0.47, 0.49),
        Hair=(0.30, 0.133, 0.034) if pine else (0.013, 0.008, 0.006),
        Cap=white if variant != "coral" else dark,
        Stripe=(0.53, 0.59, 0.68),
        Band=(0.067, 0.042, 0.025) if blue else dark,
        Thread=(0.88, 0.78, 0.56) if pine else (0.083, 0.04, 0.023),
    )
    parts = {}

    def surface(name, points, bind, swap=False, wrap=True):
        v, f, js, ws = parts.setdefault(name, ([], [], [], []))
        n, k, _ = points.shape
        offset = sum(len(a) for a in v)
        pts = points.reshape(-1, 3)
        base = np.arange((n - 1) * k)
        if not wrap:
            base = base[(base + 1) % k != 0]
        nxt = np.where((base + 1) % k == 0, base + 1 - k, base + 1)
        faces = np.stack([base, base + k, nxt + k, nxt], 1) + offset
        v.append(pts)
        f.append(faces[:, ::-1] if swap else faces)
        indices = np.asarray(bind)
        js.append(np.repeat(indices[:, :2], k, 0).astype(int))
        ws.append(np.repeat(indices[:, 2], k))

    def loft(name, profile, bone, centre=(0.0, 0.0, 0.0), side=0, fold=0.0, n=36):
        theta = np.arange(n) * 2 * np.pi / n
        rings = []
        bones = []
        for y, rx, rz, z in profile:
            # Diffuse, asymmetrical fabric folds with a lighter edge seam.
            pleat = 1 + fold * (
                0.52 * np.cos(7 * theta + 8 * y)
                + 0.34 * np.sin(11 * theta - 15 * y)
                + 0.45 * np.sin(86 * y + 5 * np.cos(theta))
            )
            u = rx * np.cos(theta) * pleat
            w = rz * np.sin(theta) * pleat + z
            row = np.full_like(w, y)
            rings.append(
                np.stack((side * row, u, w) if side else (u, row, w), axis=1) + centre
            )
            bones.append(bone(y) if callable(bone) else (bone, bone, 0.0))
        surface(name, np.stack(rings), bones, side == 1)

    def oval(name, bone, centre, radii, n=18):
        a, h, b = radii
        loft(
            name,
            [
                (h * np.sin(t), a * np.cos(t), b * np.cos(t), 0.0)
                for t in np.linspace(-1.56, 1.56, 10)
            ],
            bone,
            centre,
            n=n,
        )

    # Polo cut. The ring spacing is fine enough to drape through the spine.
    def torso(y):
        return blend(0, 1, 0.98, 1.18)(y) if y < 1.18 else blend(1, 2, 1.18, 1.435)(y)

    pattern = np.array(
        [
            [0.969, 0.144, 0.101, 0.000],
            [1.01, 0.157, 0.110, 0.000],
            [1.046, 0.158, 0.111, 0.004],
            [1.106, 0.149, 0.102, 0.003],
            [1.2, 0.157, 0.109, 0.007],
            [1.275, 0.176, 0.116, 0.007],
            [1.342, 0.184, 0.125, 0.014],
            [1.382, 0.189, 0.119, 0.011],
            [1.432, 0.199, 0.107, -0.002],
            [1.463, 0.207, 0.096, -0.007],
            [1.496, 0.184, 0.082, -0.014],
            [1.512, 0.135, 0.079, -0.014],
            [1.530, 0.089, 0.067, -0.012],
            [1.541, 0.057, 0.052, -0.014],
        ]
    )
    if pine:
        pattern[:, 1] *= np.array(
            [
                0.978,
                0.95,
                0.898,
                0.85,
                0.87,
                0.88,
                0.88,
                0.90,
                0.91,
                0.92,
                0.91,
                0.90,
                0.90,
                0.92,
            ]
        )
        pattern[:, 2] *= 0.92
        pattern[:, 3] += np.exp(-(((pattern[:, 0] - 1.345) / 0.052) ** 2)) * 0.019

    def rows(ys):
        return [
            (y, *[np.interp(y, pattern[:, 0], col) for col in pattern.T[1:]])
            for y in ys
        ]

    loft("Polo", rows(np.linspace(0.969, 1.541, 49)), torso, fold=0.043, n=52)
    if blue:
        for y in np.arange(1.047, 1.475, 0.032):
            loft(
                "Stripe",
                [
                    (h, a + 0.002, b + 0.002, d)
                    for h, a, b, d in rows([y, y + 0.003, y + 0.006])
                ],
                torso,
                fold=0.043,
                n=52,
            )
    loft(
        "Trim",
        [
            (1.49, 0.084, 0.079, -0.017),
            (1.515, 0.103, 0.085, -0.006),
            (1.535, 0.086, 0.071, -0.003),
            (1.543, 0.072, 0.064, -0.003),
        ],
        2,
    )
    loft(
        "Polo",
        [
            (1.506, 0.112, 0.091, -0.006),
            (1.52, 0.103, 0.085, -0.006),
            (1.544, 0.074, 0.066, -0.003),
        ],
        2,
    )
    for y in (1.401, 1.433, 1.466):
        z = rows([y])[0]
        oval("Nickel", 2, (0, y, z[2] + z[3] + 0.004), (0.004, 0.004, 0.002), 10)
    loft(
        "Slacks",
        [
            (0.844, 0.057, 0.069, 0),
            (0.868, 0.151, 0.108, -0.008),
            (0.896, 0.169, 0.12, -0.012),
            (0.94, 0.165, 0.115, 0),
            (0.985, 0.157, 0.108, 0),
            (1.017, 0.152, 0.103, 0),
        ],
        0,
        fold=0.014,
    )
    loft(
        "Band",
        [
            (0.979, 0.165, 0.118, 0.001),
            (0.987, 0.167, 0.117, 0),
            (1.017, 0.165, 0.117, 0),
            (1.022, 0.159, 0.114, 0),
        ],
        0,
    )
    oval("Nickel", 0, (0, 1.0, 0.117), (0.035, 0.017, 0.005))
    for a in (0.63, 1.14, 2.0, 2.50, 3.68, 4.4, 5.03, 5.75):
        oval(
            "Slacks",
            0,
            (0.165 * np.cos(a), 1, 0.117 * np.sin(a)),
            (0.008, 0.027, 0.008),
            12,
        )

    for index, side in enumerate([1, -1]):
        arm = 6 + index * 4
        origin = (0.0, 1.456, 0.0)
        shoulder = blend(2, arm, 0.118, 0.271)
        width = 0.88 if pine else 1.0
        hem = 0.341 if pine else 0.325
        profile = [
            (0.102, 0.029, 0.06),
            (0.146, 0.068, 0.09),
            (0.189, 0.071, 0.091),
            (0.219, 0.074, 0.084),
            (0.24, 0.077, 0.081),
            (0.268, 0.077, 0.075),
            (0.30, 0.070, 0.068),
            (hem - 0.009, 0.067, 0.066),
            (hem, 0.067, 0.066),
            (hem + 0.002, 0.063, 0.061),
            (hem - 0.008, 0.034, 0.04),
        ]
        loft(
            "Polo",
            [(x, y * width, z * width, 0.0) for x, y, z in profile],
            shoulder,
            origin,
            side,
            fold=0.028,
        )
        loft(
            "Trim",
            [
                (hem - 0.016, 0.068 * width, 0.067 * width, 0.0),
                (hem - 0.008, 0.068 * width, 0.068 * width, 0.0),
            ],
            arm,
            origin,
            side,
        )
        if blue:
            for x in [0.235, 0.269, 0.303]:
                loft(
                    "Stripe",
                    [
                        (
                            x + j,
                            0.072 + max(0, 0.305 - x) * 0.13,
                            0.069 + max(0, 0.305 - x) * 0.20,
                            0,
                        )
                        for j in (0, 0.005)
                    ],
                    shoulder,
                    origin,
                    side,
                )
        # Bridge the T-pose wrist cut to the original rigid glove sockets.
        lead = index == int(lefty)
        loft(
            "White" if lead else "Band",
            [
                (0.765, 0.027, 0.029, 0),
                (0.771, 0.028, 0.029, 0),
                (0.787, 0.03, 0.031, 0),
                (0.801, 0.028, 0.027, 0),
                (0.806, 0.015, 0.01, 0),
            ],
            arm + 1,
            (0.0, 1.46, 0.0),
            side,
        )
        leg = 13 + index * 4
        ankle = (0.098 * side, 0, 0)

        def trouser(y):
            if y > 0.68:
                return blend(leg, 0, 0.76, 0.994)(y)
            return blend(leg + 1, leg, 0.41, 0.58)(y)

        if not pine:
            pants_leg = [
                (0.56, 0.088, 0.106, 0.009),
                (0.598, 0.091, 0.111, 0.009),
                (0.671, 0.098, 0.118, 0.0),
                (0.782, 0.101, 0.119, -0.004),
                (0.866, 0.093, 0.121, -0.007),
                (0.905, 0.086, 0.107, 0),
                (0.94, 0.071, 0.096, 0),
            ]
            if not blue:
                pants_leg = [
                    (0.071, 0.067, 0.076, 0.013),
                    (0.084, 0.069, 0.076, 0.014),
                    (0.109, 0.073, 0.072, 0.009),
                    (0.134, 0.064, 0.071, 0.002),
                    (0.18, 0.061, 0.071, 0.001),
                    (0.25, 0.062, 0.076, -0.007),
                    (0.35, 0.065, 0.085, -0.011),
                    (0.421, 0.068, 0.078, -0.006),
                    (0.49, 0.07, 0.089, 0),
                    (0.511, 0.074, 0.089, 0.005),
                ] + pants_leg
            loft("Slacks", pants_leg, trouser, ankle, fold=0.048)
        else:
            loft(
                "Slacks",
                [
                    (0.695, 0.104, 0.128, 0),
                    (0.789, 0.105, 0.131, 0),
                    (0.889, 0.085, 0.124, 0),
                    (0.933, 0.078, 0.111, 0),
                ],
                trouser,
                ankle,
            )
        foot = leg + 2
        if blue or pine:
            loft(
                "Canvas",
                [
                    (0.06, 0.046, 0.057, -0.004),
                    (0.094, 0.042, 0.052, -0.003),
                    (0.130, 0.043, 0.05, -0.004),
                    (0.14, 0.045, 0.05, -0.004),
                ],
                leg + 1,
                ankle,
            )
        loft(
            "Rubber",
            [
                (0, 0.049, 0.124, 0.061),
                (0.003, 0.054, 0.133, 0.061),
                (0.011, 0.057, 0.141, 0.064),
            ],
            foot,
            ankle,
        )
        loft(
            "Canvas",
            [
                (0.008, 0.056, 0.14, 0.064),
                (0.016, 0.06, 0.142, 0.064),
                (0.025, 0.058, 0.143, 0.064),
                (0.037, 0.058, 0.141, 0.063),
                (0.051, 0.055, 0.136, 0.06),
                (0.062, 0.051, 0.12, 0.044),
                (0.080, 0.05, 0.089, 0.023),
                (0.099, 0.047, 0.069, 0.008),
                (0.116, 0.043, 0.06, 0.002),
                (0.118, 0.037, 0.05, 0.001),
            ],
            foot,
            ankle,
        )
        loft(
            "Cord",
            [(0.019, 0.060, 0.143, 0.064), (0.025, 0.06, 0.144, 0.064)],
            foot,
            ankle,
        )
        for i in range(5):
            oval(
                "Cord",
                foot,
                (0.098 * side, 0.058 + i * 0.0078, 0.162 - i * 0.015),
                (0.024, 0.0031, 0.0052),
                12,
            )
    if pine:
        loft(
            "Slacks",
            [
                (0.665, 0.226, 0.194, 0),
                (0.675, 0.229, 0.193, 0),
                (0.743, 0.223, 0.182, 0),
                (0.822, 0.209, 0.168, 0),
                (0.884, 0.193, 0.145, 0),
                (0.961, 0.171, 0.119, 0),
                (1.001, 0.158, 0.112, 0),
            ],
            0,
            fold=0.034,
            n=56,
        )
        # Follow the nearer thigh at the hem, bridging both legs at the
        # centre pleat, with an unchanged belt attachment at the waist.
        v, _, j, w = parts["Slacks"]
        skirt = v[-1]
        x, y = skirt[:, 0], skirt[:, 1]
        j[-1][:, 1] = np.where(x > 0, 13, 17)
        w[-1][:] = np.clip((0.955 - y) / 0.19, 0, 1) * 0.92
        inner = (abs(x) < 0.088) & (y < 0.79)
        j[-1][inner] = [13, 17]
        w[-1][inner] = np.clip(0.50 - x[inner] / 0.18, 0, 1)
    # Crown, stitched band, curved visor and hair. X right, Z forward.
    if pine:
        loft(
            "Hair",
            [
                (1.59, 0.038, 0.036, -0.046),
                (1.646, 0.078, 0.072, -0.031),
                (1.69, 0.081, 0.098, -0.015),
                (1.74, 0.077, 0.094, -0.012),
                (1.77, 0.058, 0.073, -0.013),
                (1.789, 0.033, 0.048, -0.018),
                (1.792, 0.001, 0.003, -0.023),
            ],
            4,
            fold=0.028,
        )
        for i in range(11):
            a = 2 * np.pi * i / 11
            locks = [
                (1.438, 0.004, -0.146),
                (1.483, 0.012, -0.147),
                (1.528, 0.017, -0.165),
                (1.584, 0.014, -0.164),
                (1.633, 0.011, -0.148),
                (1.681, 0.006, -0.108),
                (1.702, 0.008, -0.088),
            ]
            loft(
                "Thread" if i % 4 == 1 else "Hair",
                [
                    (y + (0.008 * np.sin(i * 3.9)), r, r, z + 0.014 * np.sin(a))
                    for y, r, z in locks
                ],
                4,
                (0.021 * np.cos(a), 0, 0),
                n=10,
            )
        oval("Hair", 4, (0, 1.691, -0.104), (0.039, 0.029, 0.038))
    else:
        loft(
            "Hair",
            [
                (1.602, 0.048, 0.029, -0.065),
                (1.664, 0.08, 0.061, -0.068),
                (1.696, 0.082, 0.082, -0.054),
                (1.748, 0.078, 0.093, -0.035),
            ],
            4,
        )
    cap = [
        (1.698, 0.087, 0.115, -0.015),
        (1.708, 0.089, 0.118, -0.015),
        (1.735, 0.09, 0.119, -0.015),
    ]
    if not pine:
        cap.extend(
            [
                (1.751, 0.086, 0.112, -0.017),
                (1.772, 0.076, 0.099, -0.019),
                (1.792, 0.057, 0.076, -0.02),
                (1.8, 0.033, 0.044, -0.02),
                (1.804, 0.001, 0.002, -0.02),
            ]
        )
    loft("Cap", cap, 4, n=52)
    if not pine:
        oval("Cap", 4, (0, 1.805, -0.018), (0.008, 0.004, 0.008))
    u = np.linspace(-1, 1, 33)
    brim = []
    for z, h in [(0, 0), (0.97, 0), (1, 0.002), (0.97, 0.005), (0, 0.005), (0, 0)]:
        brim.append(
            np.stack(
                [
                    0.085 * u,
                    1.724 - 0.025 * u * u - 0.011 * z + h,
                    0.019 + 0.056 * (1 - u * u) + z * (0.099 - 0.027 * u * u),
                ],
                axis=1,
            )
        )
    surface("Cap", np.array(brim), [(4, 4, 0)] * 6, wrap=False)
    for name, (v, f, j, w) in parts.items():
        publish(
            stage,
            name,
            np.vstack(v),
            np.vstack(f),
            np.vstack(j),
            np.concatenate(w),
            paints[name],
        )


def check_sources(source, pack):
    """Accept the pinned upstream archive or its three unmodified skin maps."""
    if pack.is_dir():
        maps = {name: (pack / f"{name}.png").read_bytes() for name in LOOKS}
    else:
        with pack.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != PACK_SHA256:
                raise ValueError("Check the system asset pack version")
        maps = {}
        with ZipFile(pack) as z:
            for variant, (name, _) in LOOKS.items():
                (skin,) = [
                    p
                    for p in z.namelist()
                    if p.startswith("skins/" + name + "/")
                    and p.endswith(("_diffuse.png", "_diffuse3.png"))
                ]
                maps[variant] = z.read(skin)
    for name, pixels in maps.items():
        if hashlib.sha256(pixels).hexdigest() != MAP_SHA256[name]:
            raise ValueError("Unexpected skin texture " + name)
    data = source / "makehuman/data"
    for name, expected in SOURCE_SHA256.items():
        with (data / name).open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != expected:
                raise ValueError("Unexpected MakeHuman asset " + name)
    return data, maps


def build(source, pack, folder):
    from pxr import UsdSkel

    data, maps = check_sources(source, pack)
    folder.mkdir(exist_ok=True, parents=True)
    (folder / "eyes.png").write_bytes(
        (data / "eyes/materials/brown_eye.png").read_bytes()
    )
    for variant, pixels in maps.items():
        (folder / (variant + ".png")).write_bytes(pixels)
        for side in ("R", "L"):
            s = _stage(lambda s: UsdSkel.Root.Define(s, "/Golfer"))
            rest(s)
            anatomy(s, data, variant)
            clothes(s, variant, side == "L")
            _save(s, folder / (variant + "_" + side + ".usdc"))


def address(head, lefty):
    """Construct an illustrative ready pose from dimensions. No source motion."""
    from vision.omni_equipment import club_spec
    from vision.video_club_assets import wrist_offsets
    from vision.video_club_motion import _axes
    from vision.video_swing_rig import (
        _CALF,
        _LOWER,
        _THIGH,
        _UPPER,
        _limb,
        _positions,
        _unit,
    )

    direction = -1 if lefty else 1
    world = np.tile(np.eye(3), (1, len(_PARENT), 1, 1))
    root = np.array([[0.0, 0.907, 0.0]])
    for j, pitch in enumerate((35, 44, 44, 49, 58)):
        tilt = 0 if j < 1 else 10 * direction
        world[0, j] = Rotation.from_euler("xz", [pitch, tilt], degrees=True).as_matrix()
    world[0, [5, 9]] = world[0, 2]
    xyz = _positions(root, world)
    lie = np.deg2rad(club_spec("7i")["lie_deg"])
    shaft = np.array([[0, -np.sin(lie), np.cos(lie)]])
    axes = _axes(shaft, np.array([[direction, 0, 0]]), np.zeros(1))
    center = np.array([[0, 0.004 - np.min(head @ axes[0, 1]), 0.438]])
    wrists = center[:, None] + wrist_offsets(lefty) @ axes.swapaxes(-1, -2)
    for n, sign in enumerate((1, -1)):
        k = 6 + 4 * n
        pole = np.array([[0.0, 0.0, -1.0]])
        upper, lower, hinge = _limb(
            xyz[:, k],
            np.array([[sign * 0.207, 1.0, 0.275]]),
            wrists[:, n],
            _UPPER,
            _LOWER,
            pole,
        )
        for j, v in [(k, upper), (k + 1, lower)]:
            x, y = sign * _unit(v), sign * hinge
            world[:, j] = np.stack([x, y, np.cross(x, y)], axis=2)
        world[:, k + 2] = axes
        k = 13 + 4 * n
        ankle = np.array([[0.204 * sign, 0.07, 0.116]])
        upper, lower, hinge = _limb(
            xyz[:, k],
            np.array([[0.167 * sign, 0.501, 0.22]]),
            ankle,
            _THIGH,
            _CALF,
            -pole,
        )
        for j, v in [(k, upper), (k + 1, lower)]:
            x, y = -hinge, -_unit(v)
            world[:, j] = np.stack([x, y, np.cross(x, y)], axis=2)
        world[0, k + 2 : k + 4] = Rotation.from_euler(
            "y", sign * 9, degrees=True
        ).as_matrix()
    body = _positions(root, world)
    if np.max(abs(body[:, [8, 12]] - wrists)) > 1.0e-6:
        raise ValueError("Hand socket outside reach")
    return body, world, center, axes


def examples(folder, grasp):
    """Pose each outfit with the reference 7-iron, including both handednesses."""
    from vision.video_club_assets import make_equipment
    from vision.video_club_export import head_vertices, write

    for side in ("R", "L"):
        tool = folder / f"7i_{side}.usdc"
        make_equipment(tool, "7i", side == "L", grasp)
        pose = address(head_vertices(tool), side == "L")
        for name in LOOKS:
            model = folder / f"{name}_{side}.usdc"
            write(folder.parent / "examples" / model.name, model, tool, 30, *pose)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for key in ["source", "pack", "folder"]:
        p.add_argument(key, type=Path)
    p.add_argument(
        "--grasp", type=Path, help="Optional Dimple hand archive for six posed examples"
    )
    args = p.parse_args()
    build(args.source, args.pack, args.folder)
    if args.grasp:
        examples(args.folder, args.grasp)
