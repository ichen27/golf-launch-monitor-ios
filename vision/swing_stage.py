"""Render a single Y-up iron swing from fixed, calibrated square studio cameras.

The host can use project() without loading OpenUSD or Isaac Sim. On the renderer
put this file beside video_club_render.py and the input folder's two JSON files.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import numpy as np

# Row-vector convention. prepare() rotates the character from Y up to Z up.
TO_STAGE = np.array([[1.0, 0, 0], [0, 0, 1], [0, -1, 0]])
APERTURE = 36.0
BALL_RADIUS = 0.04267 / 2
FLIGHT_SECONDS = 0.12


def _point(xyz):
    values = np.asarray(xyz, float)
    if values.shape != (3,) or not np.isfinite(values).all():
        raise ValueError("Expected three finite coordinates")
    return values


def lens(view):
    """Return a USD row transform in Z-up metres and focal length in aperture units."""
    eye = _point(view["eye"])
    back = eye - _point(view["aim"])
    span = float(view["span"])
    distance = np.linalg.norm(back)
    if distance <= 1e-7 or not np.isfinite(span) or span <= 0:
        raise ValueError("Camera needs a positive distance and field width")
    back /= distance
    right = np.cross([0, 1, 0], back)
    if np.linalg.norm(right) <= 1e-7:
        raise ValueError("An exactly vertical sight line has no unique horizontal")
    right /= np.linalg.norm(right)
    up = np.cross(back, right)
    transform = np.eye(4)
    transform[:3, :3] = np.stack([right, up, back]) @ TO_STAGE
    transform[3, :3] = eye @ TO_STAGE
    return transform, APERTURE * distance / span


def project(points, view, size):
    """Project (..., 3) Y-up points to unclipped pixels with origin at upper left."""
    p = np.asarray(points, float)
    if (
        p.shape[-1:] != (3,)
        or not np.isfinite(p).all()
        or not np.isfinite(size)
        or size <= 0
    ):
        raise ValueError("Expected finite XYZ points and a positive image size")
    matrix, focal = lens(view)
    xyz = (p @ TO_STAGE - matrix[3, :3]) @ matrix[:3, :3].T
    depth = -xyz[..., 2:]
    if np.any(depth <= 1e-8):
        raise ValueError("Cannot project a point on or behind the eye plane")
    return size * (0.5 + (focal / APERTURE) * xyz[..., :2] * [1, -1] / depth)


def ball_position(shot, key, *, flight_seconds=FLIGHT_SECONDS):
    """Ballistic launch in Y-up metres. Use None for the full follow-through."""
    rate = float(shot["fps"])
    if not np.isfinite(rate) or rate <= 0:
        raise ValueError("Invalid animation rate")
    home = _point(shot["ball_m"])
    velocity = _point(shot["velocity_mps"])
    t = max(0.0, (key - shot["impact"]) / rate)
    if flight_seconds is not None and t > flight_seconds:
        return None
    return home + velocity * t - [0.0, 4.905 * t * t, 0.0]


def selection(capture, shot, count, views=None, probe=False):
    """Check the authored clock, requested samples and safe output folder names."""
    import re

    top, hit = shot["top"], shot["impact"]
    if type(top) is not int or type(hit) is not int or not 0 < top < hit < count - 1:
        raise ValueError("Top and impact must be ordered interior keys")
    ball_position(shot, hit)
    keys = capture["keys"]
    if (
        not keys
        or any(type(k) is not int or not 0 <= k < count for k in keys)
        or keys != sorted(set(keys))
    ):
        raise ValueError("Expected increasing, distinct integer keys in the clip")
    available = capture["views"]
    names = list(available) if views is None else views
    if (
        not names
        or len(set(names)) != len(names)
        or any(
            not re.fullmatch(r"[a-zA-Z][a-zA-Z0-9_-]*", name) or name not in available
            for name in names
        )
    ):
        raise ValueError("Unknown, unsafe or repeated camera name")
    for name in names:
        lens(available[name])
    return ([0, top, hit, count - 1] if probe else keys), {
        n: available[n] for n in names
    }


def _paint(stage, obj, color, roughness):
    from pxr import Gf, Sdf, UsdShade

    path = "/World/Looks/" + obj.GetPrim().GetName()
    mat = UsdShade.Material.Define(stage, path)
    shader = UsdShade.Shader.Define(stage, path + "/Surface")
    shader.CreateIdAttr("UsdPreviewSurface")
    shader.CreateInput("diffuseColor", Sdf.ValueTypeNames.Color3f).Set(Gf.Vec3f(*color))
    shader.CreateInput("roughness", Sdf.ValueTypeNames.Float).Set(roughness)
    mat.CreateSurfaceOutput().ConnectToSource(
        shader.CreateOutput("surface", Sdf.ValueTypeNames.Token)
    )
    UsdShade.MaterialBindingAPI.Apply(obj.GetPrim()).Bind(mat)


def _sweep(stage):
    """Bend the shadow-catching floor into the wall with a smooth quarter circle."""
    from pxr import UsdGeom

    # Values are depth, height, inward normal Y and normal Z, all in stage space.
    profile = [(float(y), 0.0, 0.0, 1.0) for y in (-18, 4.0)]
    for t in np.linspace(0, np.pi / 2, 49)[1:]:
        c, s = np.cos(t), np.sin(t)
        profile.append((4.0 + 3.5 * s, 3.5 * (1 - c), -s, c))
    profile.append((7.5, 9.0, -1.0, 0.0))
    surface = UsdGeom.Mesh.Define(stage, "/World/Sweep")
    surface.CreatePointsAttr(
        [(x, y, z) for y, z, _, _ in profile for x in (-18.0, 18.0)]
    )
    surface.CreateNormalsAttr([(0.0, a, b) for _, _, a, b in profile for _ in range(2)])
    surface.SetNormalsInterpolation(UsdGeom.Tokens.vertex)
    n = len(profile) - 1
    surface.CreateFaceVertexCountsAttr([4] * n)
    surface.CreateFaceVertexIndicesAttr(
        [2 * i + k for i in range(n) for k in (0, 1, 3, 2)]
    )
    surface.CreateSubdivisionSchemeAttr("none")
    _paint(stage, surface, (0.094, 0.115, 0.148), 0.89)
    return surface.AddTransformOp()


def studio(stage):
    """Return setters for the physical camera and ball. Lights stay fixed across cuts."""
    from pxr import Gf, UsdGeom, UsdLux

    UsdGeom.SetStageMetersPerUnit(stage, 1.0)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    UsdGeom.Xform.Define(stage, "/World")
    UsdGeom.Scope.Define(stage, "/World/Looks")
    sky = UsdLux.DomeLight.Define(stage, "/World/Fill")
    sky.CreateIntensityAttr(355.0)
    sky.CreateColorAttr((0.82, 0.91, 1.0))
    # Front and line cameras both see the same broad key, with cooler highlights
    # over the shoulders from behind. The soft penumbra anchors the shoes.
    for name, intensity, rgb, angle, tilt, yaw in (
        ("Key", 1050.0, (1.0, 0.94, 0.85), 20.0, 46, -44),
        ("Rim", 545.0, (0.72, 0.86, 1.0), 29.0, 45, 136),
    ):
        light = UsdLux.DistantLight.Define(stage, "/World/" + name)
        light.CreateIntensityAttr(intensity)
        light.CreateColorAttr(rgb)
        light.CreateAngleAttr(angle)
        light.AddRotateXYZOp().Set(Gf.Vec3f(tilt, 0, yaw))

    floor = _sweep(stage)
    sphere = UsdGeom.Sphere.Define(stage, "/World/Ball")
    sphere.CreateRadiusAttr(BALL_RADIUS)
    _paint(stage, sphere, (0.94, 0.94, 0.91), 0.46)
    position = sphere.AddTranslateOp()
    camera = UsdGeom.Camera.Define(stage, "/World/Camera")
    camera.CreateHorizontalApertureAttr(APERTURE)
    camera.CreateVerticalApertureAttr(APERTURE)
    camera.CreateProjectionAttr(UsdGeom.Tokens.perspective)
    camera.CreateClippingRangeAttr(Gf.Vec2f(0.05, 120.0))
    camera.CreateFStopAttr(0.0)
    camera_op = camera.AddTransformOp()

    def set_camera(view):
        matrix, focal = lens(view)
        camera_op.Set(Gf.Matrix4d(matrix.tolist()))
        camera.GetFocalLengthAttr().Set(float(focal))
        # Face the seamless sweep towards this camera without tilting the floor.
        wall = np.eye(4)
        wall[0, :3] = matrix[0, :3]
        wall[1, :3] = np.cross([0, 0, 1], wall[0, :3])
        floor.Set(Gf.Matrix4d(wall.tolist()))

    def set_ball(shot, key):
        center = ball_position(shot, key)
        if center is None:
            sphere.MakeInvisible()
        else:
            position.Set(Gf.Vec3d(*(center @ TO_STAGE).tolist()))
            sphere.MakeVisible()

    return set_camera, set_ball


def _pixels(rep, rgb, size, first):
    # A cold renderer may need additional time to produce its first RGB sample.
    # Warm up at zero delta to avoid silently shifting any requested pose.
    for attempt in range(22 if first else 1):
        rep.orchestrator.step(rt_subframes=12 if attempt else 3, delta_time=0.0)
        pixels = np.asarray(rgb.get_data())
        if (
            pixels.ndim == 3
            and pixels.shape[:2] == (size, size)
            and pixels.shape[2] >= 3
            and pixels.dtype == np.uint8
            and pixels[:, :, :3].std() >= 2
        ):
            return np.ascontiguousarray(pixels[:, :, :3])
    raise ValueError(
        f"Bad capture {pixels.shape}, {pixels.dtype}, range {pixels.min()} - {pixels.max()}, mean {pixels.mean(axis=(0, 1))}"
    )


def render(args, app):
    import json

    import carb.settings
    import omni.replicator.core as rep
    import omni.usd

    if __package__:
        from .video_club_render import png, prepare
    else:
        from video_club_render import png, prepare

    cfg = carb.settings.get_settings()
    cfg.set("/rtx/rendermode", "PathTracing")
    cfg.set("/rtx/pathtracing/spp", args.spp)
    cfg.set("/rtx/pathtracing/totalSpp", args.spp)
    cfg.set("/rtx/pathtracing/optixDenoiser/enabled", True)
    cfg.set("/rtx/post/motionblur/enabled", False)
    cfg.set("/rtx/domeLight/visibleInPrimaryRay", True)
    capture = json.loads((args.folder / "capture.json").read_text())
    shot = json.loads((args.folder / "shot.json").read_text())
    stage = omni.usd.get_context().get_stage()
    model, update, count = prepare(stage, args.folder, "Iron")
    model.MakeInvisible()
    camera, ball = studio(stage)
    keys, views = selection(capture, shot, count, args.views, args.probe)
    camera(next(iter(views.values())))
    update(keys[0])
    ball(shot, keys[0])
    product = rep.create.render_product("/World/Camera", (args.size, args.size))
    rgb = rep.AnnotatorRegistry.get_annotator("rgb")
    rgb.attach([product])
    results = []
    try:
        for _ in range(165):
            app.update()
        model.MakeVisible()
        for name, view in views.items():
            output = args.out / name
            output.mkdir(parents=True, exist_ok=True)
            camera(view)
            update(keys[0])
            ball(shot, keys[0])
            rep.orchestrator.step(rt_subframes=10, delta_time=0.0)
            for index, k in enumerate(keys):
                update(k)
                ball(shot, k)
                pixels = _pixels(rep, rgb, args.size, index == 0)
                png(output / f"{k:04d}.png", pixels)
                results.append(
                    dict(view=name, key=k, frame=k, mean=float(pixels.mean()))
                )
                if index % 10 == 0:
                    print("CAPTURE", name, index, len(keys), flush=True)
            print("DONE", name, flush=True)
    finally:
        rgb.detach([product])
        product.destroy()
    return dict(
        renderer=cfg.get("/rtx/rendermode"),
        spp=cfg.get("/rtx/pathtracing/spp"),
        width=args.size,
        height=args.size,
        fps=shot["fps"],
        views=views,
        captures=results,
    )


def main():
    import argparse
    import json
    import time
    import traceback
    from pathlib import Path

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--size", type=int, default=800)
    parser.add_argument("--spp", type=int, default=14)
    parser.add_argument("--probe", action="store_true")
    parser.add_argument("--views", nargs="+", help="Subset of named cameras")
    args = parser.parse_args()
    if args.size <= 0 or args.spp <= 0:
        parser.error("Image size and samples must be positive")
    args.out.mkdir(parents=True, exist_ok=True)
    if (args.out / "complete.json").exists():
        parser.error("Output already contains a finished capture")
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
        (args.out / "complete.json").write_text(
            json.dumps(result, allow_nan=False, indent=2) + "\n"
        )
    except Exception:
        trace = traceback.format_exc()
        (args.out / "error.txt").write_text(trace)
        print(trace, flush=True)
        raise
    finally:
        app.close()


if __name__ == "__main__":
    main()
