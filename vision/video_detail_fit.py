"""Evaluate a proposed wrist correction against the actual textured skin."""

from functools import lru_cache

import numpy as np

from vision.video_club_validate import overlaps
from vision.video_swing_rig import _NAMES, _positions


@lru_cache(maxsize=6)
def garment_mesh(path):
    """Cache bind-space garment and skin triangles for one immutable reference asset."""
    from pxr import Usd, UsdGeom, UsdSkel

    stage = Usd.Stage.Open(str(path))
    sk = UsdSkel.Skeleton.Get(stage, "/Golfer/Skeleton")
    if list(sk.GetJointNamesAttr().Get()) != list(_NAMES):
        raise ValueError("Unexpected detailed skeleton")
    bind = np.asarray(sk.GetBindTransformsAttr().Get())
    if not np.allclose(bind[:, :3, :3], np.eye(3)):
        raise ValueError("Expected aligned bind axes")
    screened = {
        i
        for i, name in enumerate(_NAMES)
        if name in ("Hips", "Spine", "Chest", "Neck", "Head") or name.endswith("Arm")
    }
    pts = []
    ids = []
    weights = []
    tri = []
    n = 0
    for prim in stage.Traverse():
        if not prim.IsA(UsdGeom.Mesh):
            continue
        mesh = UsdGeom.Mesh(prim)
        m = UsdSkel.BindingAPI(prim)
        idx = np.asarray(m.GetJointIndicesPrimvar().Get()).reshape(-1, 2)
        w = np.asarray(m.GetJointWeightsPrimvar().Get()).reshape(-1, 2)
        pos = np.array(mesh.GetPointsAttr().Get())
        count = mesh.GetFaceVertexCountsAttr().Get()
        corners = np.asarray(mesh.GetFaceVertexIndicesAttr().Get())
        if len(idx) != len(pos) or idx.shape != w.shape:
            raise ValueError("Each vertex must have two influences")
        base = 0
        for length in count:
            face = corners[base : base + length]
            base += length
            if idx[face[0], 0] not in screened:
                continue
            tri.extend(
                (n + face[0], n + b, n + c) for b, c in zip(face[1:-1], face[2:])
            )
        n += len(pos)
        pts.append(pos)
        ids.append(idx)
        weights.append(w)
    use, local = np.unique(np.array(tri).ravel(), return_inverse=True)
    idx = np.vstack(ids)[use]
    relative = np.vstack(pts)[use, None] - bind[idx, 3, :3]
    return relative, idx, np.vstack(weights)[use], local.reshape(-1, 3)


def accepts(path):
    """Return a batched-skin predicate for final candidate selection.

    The full OpenUSD validator remains authoritative. Only reviewed poses
    are proposed here and both roots keep their original transforms.
    """
    point, idx, w, tri = garment_mesh(path)
    labels = np.zeros(len(tri), dtype=int)

    def clear(root, rot, center, axes, length):
        pivot = _positions(root[None], rot[None])[0]
        posed = np.einsum("vrai,vri->vra", rot[idx], point) + pivot[idx]
        vertices = np.sum(posed * w[:, :, None], axis=1)
        xf = np.eye(4)
        xf[:3, :3] = axes.T
        xf[3, :3] = center
        return not overlaps(
            vertices[None], tri, labels, xf[None], 0.096 - length, 0.101
        )["crossing_keys"]

    return clear
