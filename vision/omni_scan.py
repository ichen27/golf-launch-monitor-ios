"""Pose a locally licensed, Z-up textured rig for render-only inspection."""

from pathlib import Path

import numpy as np

if __package__:
    from .omni_hands import forearm_offsets, wrist_targets
    from .omni_venue import _texture
else:
    from omni_hands import forearm_offsets, wrist_targets
    from omni_venue import _texture

_MIRROR = np.array([1.0, -1.0, 1.0])


def _segment(a, b):
    """Map a rest bone to a target bone without stretching the cross section."""
    original, target = np.linalg.norm(a), np.linalg.norm(b)
    if min(original, target) < 1e-7:
        raise ValueError("Collapsed bone")
    u, v = a / original, b / target
    x, y, z = np.cross(u, v)
    skew = np.array([[0, -z, y], [z, 0, -x], [-y, x, 0]])
    if u @ v < -0.999999:
        axis = np.cross(u, np.eye(3)[np.argmin(np.abs(u))])
        turn = 2 * np.outer(axis, axis) / (axis @ axis) - np.eye(3)
    else:
        turn = np.eye(3) + skew + skew @ skew / (1 + u @ v)
    return turn + (target / original - 1) * np.outer(v, u)


def normals(points, triangles):
    a, b, c = points[triangles].transpose(1, 0, 2)
    normal = np.cross(b - a, c - a)
    ids = triangles.ravel()
    sums = np.array(
        [
            np.bincount(ids, weights=np.repeat(w, 3), minlength=len(points))
            for w in normal.T
        ]
    ).T
    return sums / np.maximum(np.linalg.norm(sums, axis=1, keepdims=True), 1e-13)


class Rig:
    def __init__(self, rig):
        self.triangles = rig["triangles"]
        self.st = rig["st"]
        self.rest = rig["rest"]
        weights = rig["weights"]
        self.bones = dict(zip(rig["names"].tolist(), rig["joints"], strict=True))
        if not np.allclose(weights.sum(axis=1), 1) or (weights < 0).any():
            raise ValueError("Expected normalized skin weights")
        self.groups = {}
        for name, w in zip(self.bones, weights.T, strict=True):
            ids = np.flatnonzero(w > 0)
            if len(ids):
                self.groups[name] = (ids, w[ids, None])

    def deform(self, pose, length):
        rig = self.bones
        body = pose["body"]
        j = {k: np.asarray(x) * _MIRROR for k, x in body["joints"].items()}
        waist, chest, head, *feet = (
            np.asarray(body["axes"]).transpose(0, 2, 1) * _MIRROR[:, None] * _MIRROR
        )
        wrists = wrist_targets(pose, length) * _MIRROR
        xyz = np.zeros_like(self.rest)
        shoulder = (rig["L_UpperArm"] + rig["R_UpperArm"]) / 2

        def put(name, pivot, target, rotate):
            ids, w = self.groups[name]
            xyz[ids] += w * ((self.rest[ids] - pivot) @ rotate.T + target)

        put("Pelvis", rig["Pelvis"], j["pelvis"], waist)
        for name in ("Spine", "Spine1", "Spine2"):
            f = (rig[name][2] - rig["Pelvis"][2]) / (shoulder[2] - rig["Pelvis"][2])
            joint = (1 - f) * j["pelvis"] + f * j["chest"]
            base = (1 - f) * rig["Pelvis"] + f * shoulder
            # Interpolate on SO(3) to avoid collapsing the waist during rotation.
            u, _, vt = np.linalg.svd((1 - f) * waist + f * chest)
            put(name, base, joint, u @ vt)
        put("Neck", rig["Neck"], j["neck"], chest)
        put("Head", rig["Head"] + [0, 0, 0.078], j["head"], head)
        for i, (side, prefix) in enumerate((("left", "L_"), ("right", "R_"))):
            put(prefix + "Clavicle", shoulder, j["chest"], chest)
            foot = prefix + "Foot"
            ankle = j[side + "Ankle"].copy()
            # Rest shoes have different sole offsets. Seat the lowest weighted
            # point on the floor, allowing heel lift about the toe.
            ids, w = self.groups[foot]
            sole = (self.rest[ids[w[:, 0] > 0.5]] - rig[foot]) @ feet[i][2]
            ankle[2] = -0.006 - sole.min()
            put(foot, rig[foot], ankle, feet[i])
            for start, end, p, q in [
                ("Thigh", "Calf", j[side + "Hip"], j[side + "Knee"]),
                ("Calf", "Foot", j[side + "Knee"], ankle),
                ("UpperArm", "Forearm", j[side + "Shoulder"], j[side + "Elbow"]),
                ("Forearm", "Hand", j[side + "Elbow"], wrists[i]),
            ]:
                a = rig[prefix + start]
                r = _segment(rig[prefix + end] - a, q - p)
                put(prefix + start, a, p, r)
            hand = rig[prefix + "Hand"]
            bone = rig[prefix + "Forearm"] - hand
            ids, w = self.groups[prefix + "Forearm"]
            fraction = (self.rest[ids] - hand) @ bone / (bone @ bone)
            xyz[ids] += w * forearm_offsets(pose, length, i, fraction)
        return xyz


def trouser_faces(positions, triangles, st):
    """Expand from the knees to the boundaries of both trouser UV islands."""
    _, links = np.unique(st, axis=0, return_inverse=True)
    links = links.reshape(-1, 3)
    z = positions[triangles, 2].mean(axis=1)
    selected = (z > 0.43) & (z < 0.61)
    mask = np.zeros(links.max() + 1, bool)
    while True:
        mask[links[selected]] = True
        grown = mask[links].any(axis=1)
        if np.array_equal(grown, selected):
            break
        selected = grown
    if not selected.any() or (z[selected] < 0.085).any() or (z[selected] > 0.9).any():
        raise ValueError("Expected the separate clothing atlas of the evaluation rig")
    return np.flatnonzero(selected).astype("i")


def attach_scan(stage, plan):
    from pxr import Sdf, Usd, UsdGeom, UsdShade, Vt

    if plan.get("review_only") is not True:
        raise ValueError("Only visual comparisons may load a licensed rig")
    folder = (
        Path(__file__).resolve().parent
        if not __package__
        else Path(stage.GetRootLayer().realPath).parent
    )
    with np.load(folder / "rig.npz", allow_pickle=False) as arrays:
        rig = Rig(arrays)
    mesh = UsdGeom.Mesh.Define(stage, "/World/Player")
    mesh.CreateSubdivisionSchemeAttr("none")
    mesh.CreateDoubleSidedAttr(True)
    mesh.CreateFaceVertexCountsAttr(
        Vt.IntArray.FromNumpy(np.full(len(rig.triangles), 3, "i"))
    )
    mesh.CreateFaceVertexIndicesAttr(Vt.IntArray.FromNumpy(rig.triangles.ravel()))
    mesh.SetNormalsInterpolation(UsdGeom.Tokens.vertex)
    uv = UsdGeom.PrimvarsAPI(mesh).CreatePrimvar(
        "st", Sdf.ValueTypeNames.TexCoord2fArray, UsdGeom.Tokens.faceVarying
    )
    uv.Set(Vt.Vec2fArray.FromNumpy(rig.st))

    def material(name, tint=None):
        path = "/World/Looks/" + name
        mat = UsdShade.Material.Define(stage, path)
        shader = UsdShade.Shader.Define(stage, path + "/Surface")
        shader.CreateIdAttr("UsdPreviewSurface")
        shader.CreateInput("roughness", Sdf.ValueTypeNames.Float).Set(0.69)
        mat.CreateSurfaceOutput().ConnectToSource(shader.ConnectableAPI(), "surface")
        _texture(stage, path, "albedo.jpg")
        if tint:
            tex = UsdShade.Shader.Get(stage, path + "/Color")
            tex.CreateInput("scale", Sdf.ValueTypeNames.Float4).Set((*tint, 1.0))
        return mat

    binding = UsdShade.MaterialBindingAPI.Apply(mesh.GetPrim())
    binding.Bind(material("Player"))
    faces = trouser_faces(rig.rest, rig.triangles, rig.st)
    subset = binding.CreateMaterialBindSubset("Trousers", Vt.IntArray.FromNumpy(faces))
    UsdShade.MaterialBindingAPI.Apply(subset.GetPrim()).Bind(
        material("Slate", (0.17, 0.205, 0.24))
    )

    def vec(values):
        return Vt.Vec3fArray.FromNumpy(np.ascontiguousarray(values, dtype="f"))

    def update(pose, time=None):
        tick = Usd.TimeCode.Default() if time is None else Usd.TimeCode(float(time))
        xyz = rig.deform(pose, plan["length"])
        mesh.GetPointsAttr().Set(vec(xyz), tick)
        mesh.GetExtentAttr().Set(vec([xyz.min(0), xyz.max(0)]), tick)
        mesh.GetNormalsAttr().Set(vec(normals(xyz, rig.triangles)), tick)

    return update
