"""Composite a padded practice wall in the fixed Home review cameras."""

from pathlib import Path

import cv2
import numpy as np

from .omni_swing_capture import load_scene


def _panel(u, v, width, height):
    """Soft horizontal lighting across four upholstered pads, in metres."""
    edge = np.minimum.reduce((u, v, width - u, height - v))
    seam = np.abs((u + width / 8) % (width / 4) - width / 8)
    side = np.minimum(edge, seam)
    light = 0.75 + 0.32 * v / height + 0.08 * np.cos(u * 2.1)
    light *= 1 - 0.42 * np.exp(-side / 0.016) - 0.18 * np.exp(-v / 0.12)
    light += 0.08 * np.exp(-(((side - 0.028) / 0.016) ** 2))
    # Fabric grain remains registered to the panel, including across replays.
    light += np.random.default_rng(324).normal(0, 0.024, u.shape)
    fabric = np.array([62, 77, 47])
    hem = np.array([41, 48, 38])
    color = np.where(((edge < 0.027) | (v < 0.075))[:, None], hem, fabric)
    return np.clip(color * light[:, None], 0, 255).astype(np.uint8)


def _silhouette(mesh, camera, focal, center, mask):
    """Project a mesh, preserving gaps between limbs and the shaft."""
    transform = np.asarray(mesh.ComputeLocalToWorldTransform(0) * camera)
    p = np.asarray(mesh.GetPointsAttr().Get()) @ transform[:3, :3] + transform[3, :3]
    if p[:, 2].max() >= -0.01:
        return
    q = center + p[:, :2] * [-focal, focal] / p[:, 2:3]
    if (q.max(0) < 0).any() or (q.min(0) >= mask.shape[::-1]).any():
        return
    xy = np.rint(q).astype(np.int32)
    if mesh.GetPath().HasPrefix("/World/PlayerIron/Club"):
        # Each glove, head part and shaft section is a separate mesh.
        cv2.fillConvexPoly(mask, cv2.convexHull(xy), 255)
        return
    counts = np.asarray(mesh.GetFaceVertexCountsAttr().Get())
    indices = np.asarray(mesh.GetFaceVertexIndicesAttr().Get())
    start = np.cumsum(counts) - counts
    for n in np.unique(counts):
        faces = xy[indices[start[counts == n, None] + np.arange(n)]]
        inside = (faces.max(1) >= 0).all(1) & (faces.min(1) < mask.shape[::-1]).all(1)
        for face in faces[inside]:
            cv2.fillConvexPoly(mask, face, 255)


def make_wall(root: Path, view: str, changed_object: dict):
    """Return an in-place BGR painter for the native fixed camera raster."""
    from pxr import Usd, UsdGeom

    stage = Usd.Stage.CreateInMemory()
    player, pose = load_scene(stage, Path(root), "Home")
    cam = UsdGeom.Camera.Get(stage, "/World/" + view)
    width, height = (540, 960) if view == "Behind" else (960, 540)
    focal = (
        width * cam.GetFocalLengthAttr().Get() / cam.GetHorizontalApertureAttr().Get()
    )
    world = cam.ComputeLocalToWorldTransform(324)
    camera = world.GetInverse()
    eye = np.asarray(world.ExtractTranslation())
    center = (np.array([width, height]) - 1) / 2
    size = np.asarray(changed_object["size_m"])
    corner = np.asarray(changed_object["center_m"]) - size / 2
    # Intersect pixel rays with the front face. In Lead the wall is offscreen.
    y, x = np.indices((height, width))
    dirs = np.stack((x - center[0], center[1] - y, np.full_like(x, -focal, float)), -1)
    rays = dirs @ np.asarray(world)[:3, :3]
    depth = (corner[0] - eye[0]) / np.maximum(rays[:, :, 0], 1e-8)
    u, v = (eye[1:] - corner[1:] + rays[:, :, 1:] * depth[:, :, None]).transpose(
        2, 0, 1
    )
    panel = (u >= 0) & (u <= size[1]) & (v >= 0) & (v <= size[2])
    if not panel.any():
        return lambda frame_bgr, tick: None
    # Ground contact shadow decays over the first few centimetres of floor.
    k = (eye[2] - corner[2]) / np.maximum(-rays[:, :, 2], 1e-8)
    gap = corner[0] - eye[0] - rays[:, :, 0] * k
    side = eye[1] - corner[1] + rays[:, :, 1] * k
    shadow = (gap >= 0) & (gap < 0.19) & (side >= 0) & (side <= size[1])
    shadow &= (rays[:, :, 2] < 0) & ~panel
    x0, y0, w, h = cv2.boundingRect((panel | shadow).astype(np.uint8))
    region = np.s_[y0 : y0 + h, x0 : x0 + w]
    origin = center - [x0, y0]
    crop = panel[region]
    paint = np.zeros((h, w, 3), np.uint8)
    paint[crop] = _panel(u[panel], v[panel], *size[1:])
    alpha = crop.astype(np.float32)
    alpha[shadow[region]] = 0.46 * np.exp(-gap[shadow] / 0.047)

    static = np.zeros((h, w), np.uint8)
    objects = stage.GetPrimAtPath("/World/Venue/Set/Objects")
    bounds = UsdGeom.BBoxCache(324, [UsdGeom.Tokens.default_])
    for prim in Usd.PrimRange(objects, Usd.TraverseInstanceProxies()):
        if prim.IsA(UsdGeom.Mesh):
            box = bounds.ComputeWorldBound(prim).ComputeAlignedRange()
            if box.GetMax()[0] < corner[0] and box.GetMax()[2] > 0.01:
                _silhouette(UsdGeom.Mesh(prim), camera, focal, origin, static)
    meshes = [
        UsdGeom.Mesh(p) for p in Usd.PrimRange(player.GetPrim()) if p.IsA(UsdGeom.Mesh)
    ]
    previous = weights = None

    def apply(frame_bgr, tick, _stage=stage):
        nonlocal previous, weights
        if frame_bgr.shape != (height, width, 3):
            raise ValueError("Expected the native Home review camera size")
        t = min(588, tick)
        if t != previous:
            pose(float(t))
            mask = static.copy()
            for mesh in meshes:
                _silhouette(mesh, camera, focal, origin, mask)
            blend = alpha * (mask == 0)
            weights = cv2.GaussianBlur(blend, (3, 3), 0.48)[:, :, None]
            previous = t
        dst = frame_bgr[region]
        dst[:] = np.rint(dst * (1 - weights) + paint * weights)

    return apply
