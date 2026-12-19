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


def prepare(stage, folder, key, *, override=None):
    """Evaluate the actual UsdSkel skin and rigid tool for each integer key."""
    from pxr import Usd, UsdGeom, UsdShade, UsdSkel, Vt

    if not re.fullmatch(r"[A-Za-z][A-Za-z0-9_]*", key):
        raise ValueError("Invalid clip identifier")
    src = Usd.Stage.Open(
        str((override or folder / "animated" / (key + ".usdc")).resolve())
    )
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
    flex = []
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
        # Copy authored face-varying UVs as well as vertex UVs. Indexing is
        # independent of the positions, especially at skin and clothing seams.
        st = UsdGeom.PrimvarsAPI(prim).GetPrimvar("st")
        if st and st.HasAuthoredValue():
            dest = UsdGeom.PrimvarsAPI(target).CreatePrimvar(
                "st", st.GetTypeName(), st.GetInterpolation()
            )
            dest.Set(st.Get())
            if st.IsIndexed():
                dest.SetIndices(st.GetIndices())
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
            if m.GetPointsAttr().ValueMightBeTimeVarying():
                flex.append((m.GetPointsAttr(), target))
                continue
            normals = m.GetNormalsAttr().Get()
            if normals:
                target.CreateNormalsAttr(normals)
                target.SetNormalsInterpolation(m.GetNormalsInterpolation())
    if not body:
        raise ValueError("No renderable skin")

    def update(t, _source=src):
        skin = query.ComputeSkinningTransforms(t)
        xf.Set(equipment.GetLocalTransformation(t))
        for attr, mesh in flex:
            pts = attr.Get(t)
            mesh.GetPointsAttr().Set(pts)
            mesh.GetExtentAttr().Set(UsdGeom.PointBased.ComputeExtent(pts))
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


def samples(view, count, venue, probe):
    """Yield output key, subfolder and actual sampling time in animation keys."""
    hit = view["impact"]
    top = view["top"]
    if not 0 < top < hit < count:
        raise ValueError("Out-of-range swing events")
    if venue == "phone":
        if not 29.8 < view["fps"] < 30.1 or hit < 45 or hit + 2 >= count:
            raise ValueError("Phone comparison requires a 30 Hz strike window")
        ids = [hit - 45, top, hit, hit + 2] if probe else range(hit - 45, hit + 3)
    else:
        ids = [0, top, hit, count - 1] if probe else range(count)
    for i in ids:
        if venue == "phone" and not probe and hit - 4 <= i <= hit + 2:
            yield i, "before", i - 0.01123
            yield i, "after", i + 0.01123
        yield i, "", i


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
    cfg.set("/rtx/domeLight/visibleInPrimaryRay", True)
    stage = omni.usd.get_context().get_stage()
    folder = args.folder
    views = json.loads((folder / "views.json").read_text())
    if args.keys:
        views = {key: views[key] for key in args.keys}
    if not views or (args.venue == "phone" and len(views) != 1):
        raise ValueError("Specify a single --keys ID for a phone comparison")
    tracks = {}
    for key in views:
        model, update, n = prepare(stage, folder, key)
        model.MakeInvisible()
        update(0)
        tracks[key] = model, update, n
    first = next(iter(views))
    if args.venue == "phone":
        if __package__:
            from .video_detail_phone import install_phone
        else:
            from video_detail_phone import install_phone
        ball = install_phone(
            stage,
            folder / "phone",
            tracks[first][0],
            folder / "animated" / (first + ".usdc"),
        )
    else:
        if args.venue == "course":
            if __package__:
                from .video_detail_course import frame_grip, install_course
            else:
                from video_detail_course import frame_grip, install_course
            camera = install_course(stage, folder)
        else:
            camera = studio(stage)
        ball = camera(views[first])
    width, height = (1920, 1080) if args.venue == "phone" else (args.size, args.size)
    product = rep.create.render_product("/World/Camera", (width, height))
    rgb = rep.AnnotatorRegistry.get_annotator("rgb")
    rgb.attach([product])
    results = []
    try:
        for _ in range(95):
            app.update()
        for key, view in views.items():
            model, update, n = tracks[key]
            if key != first:
                ball = camera(view)
            model.MakeVisible()
            output = args.out / ("phone" if args.venue == "phone" else key)
            output.mkdir(parents=True, exist_ok=True)
            ids = list(samples(view, n, args.venue, args.probe))
            update(ids[0][2])
            if ball:
                ball(ids[0][2])
            rep.orchestrator.step(rt_subframes=10, delta_time=0.0)
            for index, (j, side, t) in enumerate(ids):
                update(t)
                if ball:
                    ball(t)
                if args.grip:
                    frame_grip(stage, view, model)
                # The first GPU read may precede shader compilation. Repeat
                # only that pose, without advancing the animation or capture ID.
                for attempt in range(6 if not index else 1):
                    rep.orchestrator.step(
                        rt_subframes=3 if not attempt else 12, delta_time=0.0
                    )
                    pixels = np.asarray(rgb.get_data())
                    if (
                        pixels.ndim == 3
                        and pixels.shape[:2] == (height, width)
                        and pixels.shape[2] >= 3
                        and pixels.dtype == np.uint8
                        and pixels[:, :, :3].std() >= 2
                    ):
                        break
                    print(
                        "Incomplete RGB",
                        key,
                        index,
                        pixels.shape,
                        pixels.dtype,
                        flush=True,
                    )
                else:
                    raise ValueError(f"Bad capture {pixels.shape}, {pixels.dtype}")
                path = output / side
                path.mkdir(exist_ok=True)
                png(path / f"{j:04d}.png", np.ascontiguousarray(pixels[:, :, :3]))
                results.append(
                    dict(
                        key=key, frame=j, sample=t, mean=float(pixels[:, :, :3].mean())
                    )
                )
                if index % 10 == 0:
                    print("CAPTURE", key, index, len(ids), flush=True)
            model.MakeInvisible()
            print("DONE", key, flush=True)
    finally:
        rgb.detach([product])
        product.destroy()
    return dict(
        grip_inspection=args.grip,
        renderer=cfg.get("/rtx/rendermode"),
        spp=cfg.get("/rtx/pathtracing/spp"),
        venue=args.venue,
        width=width,
        height=height,
        captures=results,
    )


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--size", type=int, default=800)
    p.add_argument("--spp", type=int, default=12)
    p.add_argument("--probe", action="store_true")
    p.add_argument(
        "--grip",
        action="store_true",
        help="Render course grip details in a 48 cm window",
    )
    p.add_argument("--venue", choices=["studio", "course", "phone"], default="studio")
    p.add_argument("--keys", nargs="+", help="Only render the given IDs")
    args = p.parse_args()
    if args.grip and args.venue != "course":
        p.error("Grip inspection uses the course camera")
    if args.spp < 1 or args.size < 1:
        p.error("Image size and samples must be positive")
    args.out.mkdir(parents=True, exist_ok=True)
    from isaacsim import SimulationApp

    now = time.monotonic()
    app = SimulationApp(
        dict(
            headless=True,
            width=1920 if args.venue == "phone" else args.size,
            height=1080 if args.venue == "phone" else args.size,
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
