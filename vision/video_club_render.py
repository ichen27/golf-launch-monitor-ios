"""Render anonymous fitted swings in Isaac Sim with fixed comparison cameras."""

import argparse
import json
import re
import struct
import time
import traceback
import zlib
from pathlib import Path

import numpy as np


def png(path, image):
    def block(name, data):
        return (
            struct.pack(">I", len(data))
            + name
            + data
            + struct.pack(">I", zlib.crc32(name + data))
        )

    h, w = image.shape[:2]
    payload = b"".join(b"\0" + row.tobytes() for row in image)
    path.write_bytes(
        b"\x89PNG\r\n\x1a\n"
        + block(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
        + block(b"IDAT", zlib.compress(payload, 2))
        + block(b"IEND", b"")
    )


def studio(stage):
    from pxr import Gf, Sdf, UsdGeom, UsdLux, UsdShade

    UsdGeom.SetStageMetersPerUnit(stage, 1.0)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    UsdGeom.Xform.Define(stage, "/World")
    sky = UsdLux.DomeLight.Define(stage, "/World/Fill")
    sky.CreateIntensityAttr(460.0)
    sky.CreateColorAttr((0.80, 0.89, 1.0))
    sun = UsdLux.DistantLight.Define(stage, "/World/Sun")
    sun.CreateIntensityAttr(1120.0)
    sun.CreateColorAttr((1.0, 0.937, 0.83))
    sun.CreateAngleAttr(9.0)
    sun.AddRotateXYZOp().Set(Gf.Vec3f(41, 8, -35))

    def box(name, at, size, rgb):
        p = UsdGeom.Cube.Define(stage, "/World/" + name)
        p.CreateSizeAttr(1.0)
        p.AddTranslateOp().Set(Gf.Vec3d(*at))
        p.AddScaleOp().Set(Gf.Vec3f(*size))
        mat = UsdShade.Material.Define(stage, "/World/Mat" + name.replace("/", "_"))
        sh = UsdShade.Shader.Define(stage, str(mat.GetPath()) + "/Surface")
        sh.CreateIdAttr("UsdPreviewSurface")
        sh.CreateInput("diffuseColor", Sdf.ValueTypeNames.Color3f).Set(Gf.Vec3f(*rgb))
        sh.CreateInput("roughness", Sdf.ValueTypeNames.Float).Set(0.91)
        mat.CreateSurfaceOutput().ConnectToSource(sh.ConnectableAPI(), "surface")
        UsdShade.MaterialBindingAPI.Apply(p.GetPrim()).Bind(mat)

    box("Grass", (0, 0, -0.052), (48.0, 48.0, 0.10), (0.111, 0.215, 0.102))
    box("Turf", (0, -0.32, -0.016), (4.8, 3.5, 0.032), (0.071, 0.161, 0.073))
    # Place a distant neutral backdrop behind each long-lens view.
    backdrop = UsdGeom.Xform.Define(stage, "/World/Backdrop")
    op = backdrop.AddTransformOp()
    box("Backdrop/Matte", (0.0, 7.0, 4.0), (24.0, 0.1, 8.0), (0.38, 0.46, 0.45))
    camera = UsdGeom.Camera.Define(stage, "/World/Camera")
    camera.CreateHorizontalApertureAttr(36.0)
    camera.CreateVerticalApertureAttr(36.0)
    camera.CreateClippingRangeAttr(Gf.Vec2f(0.1, 120.0))
    camera.CreateFStopAttr(0.0)
    camera_op = camera.AddTransformOp()

    def set_camera(view):
        right, up, eye = np.asarray([view[k] for k in ("right", "up", "toward")])
        origin = (np.asarray(view["crop_center"]) - view["center"]) / view["scale"]
        aim = right * origin[0] - up * origin[1]
        transform = np.array([[1, 0, 0], [0, 0, 1], [0, -1, 0]], float)
        mat = np.eye(4)
        mat[:3, :3] = np.array([right, up, eye]) @ transform
        mat[3, :3] = (aim + 48 * eye) @ transform
        camera_op.Set(Gf.Matrix4d(mat.tolist()))
        camera.GetFocalLengthAttr().Set(
            float(36 * 48 * view["scale"] / view["side_px"])
        )
        direction = mat[2] * -1
        direction[2] = 0
        direction /= np.linalg.norm(direction)
        wall = np.eye(4)
        wall[1, :3] = direction[:3]
        wall[0, :3] = np.cross(direction[:3], [0.0, 0.0, 1.0])
        op.Set(Gf.Matrix4d(wall.tolist()))

    return set_camera


def prepare(stage, folder, key):
    """Evaluate the actual UsdSkel skin and rigid tool for each integer key."""
    from pxr import Usd, UsdGeom, UsdShade, UsdSkel, Vt

    if not re.fullmatch(r"[A-Za-z][A-Za-z0-9_]*", key):
        raise ValueError("Invalid clip identifier")
    src = Usd.Stage.Open(str((folder / "animated" / (key + ".usdc")).resolve()))
    cache = UsdSkel.Cache()
    cache.Populate(UsdSkel.Root.Get(src, "/Golfer"), Usd.PrimDefaultPredicate)
    query = cache.GetSkelQuery(UsdSkel.Skeleton.Get(src, "/Golfer/Skeleton"))
    if not query or not query.GetAnimQuery():
        raise ValueError("Missing skeleton animation")
    root = "/World/Player" + key
    model = UsdGeom.Xform.Define(stage, root)
    model.AddRotateXOp().Set(90.0)
    gear = UsdGeom.Xform.Define(stage, root + "/Club")
    equipment = UsdGeom.Xformable(src.GetPrimAtPath("/Equipment"))
    xf = gear.AddTransformOp()
    body = []
    for prim in src.Traverse():
        if not prim.IsA(UsdGeom.Mesh):
            continue
        m = UsdGeom.Mesh(prim)
        on_player = prim.GetPath().HasPrefix("/Golfer")
        prefix = root if on_player else root + "/Club"
        target = UsdGeom.Mesh.Define(stage, prefix + str(prim.GetPath()))
        points = m.GetPointsAttr().Get()
        target.CreatePointsAttr(points)
        counts = m.GetFaceVertexCountsAttr().Get()
        indices = m.GetFaceVertexIndicesAttr().Get()
        target.CreateFaceVertexCountsAttr(counts)
        target.CreateFaceVertexIndicesAttr(indices)
        target.CreateSubdivisionSchemeAttr("none")
        target.CreateDoubleSidedAttr(True)
        mat = UsdShade.MaterialBindingAPI(prim).ComputeBoundMaterial()[0]
        if not mat:
            raise ValueError("Missing material")
        ref = prefix + str(mat.GetPath())
        material = UsdShade.Material.Define(stage, ref)
        if not material.GetPrim().HasAuthoredReferences():
            material.GetPrim().GetReferences().AddReference(
                src.GetRootLayer().identifier, mat.GetPath()
            )
        UsdShade.MaterialBindingAPI.Apply(target.GetPrim()).Bind(material)
        if on_player:
            # Accumulate area-weighted normals on the deformed surface.
            ids = np.array(indices)
            triangles = []
            k = 0
            for n in counts:
                for i in range(1, n - 1):
                    triangles.append([ids[k], ids[k + i], ids[k + i + 1]])
                k += n
            body.append(
                (cache.GetSkinningQuery(prim), m, target, np.asarray(triangles))
            )
        else:
            normals = m.GetNormalsAttr().Get()
            if normals:
                target.CreateNormalsAttr(normals)
                target.SetNormalsInterpolation(m.GetNormalsInterpolation())
    if not body:
        raise ValueError("No renderable skin")

    def update(t, _source=src):
        skin = query.ComputeSkinningTransforms(t)
        xf.Set(equipment.GetLocalTransformation(t))
        for binding, m, target, triangles in body:
            pts = m.GetPointsAttr().Get()
            if not binding.ComputeSkinnedPoints(skin, pts, t):
                raise ValueError("Cannot evaluate skin")
            target.GetPointsAttr().Set(pts)
            p = np.asarray(pts)
            a, b, c = p[triangles].transpose(1, 0, 2)
            normals = np.zeros_like(p)
            area = np.cross(b - a, c - a)
            for v in triangles.T:
                np.add.at(normals, v, area)
            normals /= np.maximum(
                np.linalg.norm(normals, axis=1, keepdims=True), 1.0e-9
            )
            target.CreateNormalsAttr().Set(Vt.Vec3fArray.FromNumpy(normals))
            target.SetNormalsInterpolation(UsdGeom.Tokens.vertex)
            target.GetExtentAttr().Set(UsdGeom.PointBased.ComputeExtent(pts))
        return len(body)

    return model, update, int(src.GetEndTimeCode()) + 1


def render(args, app):
    import carb.settings
    import omni.replicator.core as rep
    import omni.usd

    cfg = carb.settings.get_settings()
    cfg.set("/rtx/rendermode", "PathTracing")
    cfg.set("/rtx/pathtracing/spp", args.spp)
    cfg.set("/rtx/pathtracing/totalSpp", args.spp)
    cfg.set("/rtx/pathtracing/optixDenoiser/enabled", True)
    cfg.set("/rtx/post/motionblur/enabled", False)
    stage = omni.usd.get_context().get_stage()
    camera = studio(stage)
    views = json.loads((args.folder / "views.json").read_text())
    tracks = {}
    for key in views:
        model, update, n = prepare(stage, args.folder, key)
        model.MakeInvisible()
        update(0)
        tracks[key] = model, update, n
    camera(next(iter(views.values())))
    size = args.size
    product = rep.create.render_product("/World/Camera", (size, size))
    rgb = rep.AnnotatorRegistry.get_annotator("rgb")
    rgb.attach([product])
    results = []
    try:
        for _ in range(95):
            app.update()
        for key, view in views.items():
            model, update, n = tracks[key]
            camera(view)
            model.MakeVisible()
            output = args.out / key
            output.mkdir(parents=True, exist_ok=True)
            ids = (
                [0, view["top"], view["impact"], n - 1]
                if args.probe
                else list(range(n))
            )
            rep.orchestrator.step(rt_subframes=10, delta_time=0.0)
            for j in ids:
                update(j)
                rep.orchestrator.step(rt_subframes=3, delta_time=0.0)
                pixels = np.asarray(rgb.get_data())
                if j == 0:
                    print("IMAGE", key, pixels.shape, pixels.dtype, flush=True)
                if (
                    pixels.shape[:2] != (size, size)
                    or pixels.dtype != np.uint8
                    or pixels.std() < 2
                ):
                    raise ValueError(
                        f"Bad capture {pixels.shape}, {pixels.dtype}, {pixels.std()}"
                    )
                png(output / f"{j:04d}.png", np.ascontiguousarray(pixels[:, :, :3]))
                results.append(
                    dict(key=key, frame=j, mean=float(pixels[:, :, :3].mean()))
                )
                if j % 10 == 0:
                    print("CAPTURE", key, j, n, flush=True)
            model.MakeInvisible()
            print("DONE", key, flush=True)
    finally:
        rgb.detach([product])
        product.destroy()
    return dict(
        renderer=cfg.get("/rtx/rendermode"),
        spp=cfg.get("/rtx/pathtracing/spp"),
        width=size,
        height=size,
        captures=results,
    )


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--size", type=int, default=800)
    p.add_argument("--spp", type=int, default=12)
    p.add_argument("--probe", action="store_true")
    args = p.parse_args()
    if args.spp < 1 or args.size < 1:
        p.error("Image size and samples must be positive")
    args.out.mkdir(parents=True, exist_ok=True)
    from isaacsim import SimulationApp

    now = time.monotonic()
    app = SimulationApp(
        dict(
            headless=True,
            width=args.size,
            height=args.size,
            renderer="PathTracing",
            samples_per_pixel_per_frame=args.spp,
            denoiser=True,
            multi_gpu=False,
            anti_aliasing=0,
            extra_args=["--/rtx/post/motionblur/enabled=false"],
        )
    )
    try:
        result = render(args, app)
        result["seconds"] = time.monotonic() - now
        (args.out / "complete.json").write_text(json.dumps(result, indent=2) + "\n")
    except Exception:
        trace = traceback.format_exc()
        (args.out / "error.txt").write_text(trace)
        print(trace, flush=True)
        raise
    finally:
        app.close()


if __name__ == "__main__":
    main()
