"""Capture one retargeted delivery from fitted or fixed range cameras in Kit."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import time
import traceback
from pathlib import Path

import numpy as np

if __package__:
    from .range_capture import camera_pose, half_size
    from .swing_stage import BALL_RADIUS, TO_STAGE, ball_position
    from .video_club_render import png, prepare
else:
    from range_capture import camera_pose, half_size
    from swing_stage import BALL_RADIUS, TO_STAGE, ball_position
    from video_club_render import png, prepare

# Duration hypotheses in ms. There is no calibrated exposure or readout log.
STYLES = {"daylight": 0.8, "overcast": 2.5, "olive": 1.7, "dusk": 5.0}
# rate -> first and last frame relative to the modeled contact
WINDOWS = {30: (-40, 20), 240: (-12, 12)}
RANGE_VIEWS = ("trail", "lead", "behind")


def schedule(shot, style, probe=False):
    """Midpoint quadrature over each global exposure on the 240 Hz USD clock."""
    if shot["fps"] != 240 or not np.isfinite(shot["impact"]) or style not in STYLES:
        raise ValueError("Expected the 240 Hz neutral iron and a known scene")
    for fps, (first, last) in WINDOWS.items():
        exposure = STYLES[style] if fps == 30 else 1.0
        for i, offset in enumerate(range(first, last + 1)):
            rel = offset * (240 // fps)
            key = shot["impact"] + rel
            if probe and (fps != 30 or offset not in (-40, -9, -2, 0, 1, 10)):
                continue
            # Increase the time resolution where the club or ball crosses the mat.
            if fps == 240:
                n = 4
            elif -24 <= rel <= 24:
                n = 8
            elif -80 <= rel <= 80:
                n = 3
            else:
                n = 1 if probe else 2
            times = key + 0.24 * exposure * ((np.arange(n) + 0.5) / n - 0.5)
            if min(times) < 0 or max(times) > 592:
                raise ValueError("Exposure would go outside the authored motion")
            yield dict(
                fps=fps, index=i, key=key, exposure_ms=exposure, times=times.tolist()
            )


def define_camera(stage, path, camera, transform, focal):
    """Use the same USD optics for the live render product and saved cameras."""
    from pxr import Gf, UsdGeom

    cam = UsdGeom.Camera.Define(stage, path)
    cam.CreateHorizontalApertureAttr(36.0)
    cam.CreateVerticalApertureAttr(36.0 * camera["height"] / camera["width"])
    cam.CreateFocalLengthAttr(float(focal))
    cam.CreateClippingRangeAttr(Gf.Vec2f(0.04, 500))
    cam.CreateFStopAttr(0.0)
    cam.AddTransformOp().Set(Gf.Matrix4d(transform.tolist()))


def setup(stage, folder, camera, shot, style):
    from pxr import Gf, Sdf, Usd, UsdGeom, UsdShade

    if __package__:
        from . import matched_venue as venue
    else:
        import matched_venue as venue

    transform, focal = camera_pose(camera, shot)
    if (camera["width"], camera["height"]) not in ((540, 960), (720, 960), (960, 540)):
        raise ValueError("Expected a supported half-resolution camera")
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    world = UsdGeom.Xform.Define(stage, "/World")
    stage.SetDefaultPrim(world.GetPrim())
    light = venue.install(
        stage, folder, shot["ball_m"], transform[3, :3] @ TO_STAGE.T, style
    )
    light(*venue.LIGHTS[style])
    define_camera(stage, "/World/Camera", camera, transform, focal)
    ball = UsdGeom.Sphere.Define(stage, "/World/ShotBall")
    ball.CreateRadiusAttr(BALL_RADIUS)
    mat = UsdShade.Material.Define(stage, "/World/BallPaint")
    surface = UsdShade.Shader.Define(stage, "/World/BallPaint/Surface")

    surface.CreateIdAttr("UsdPreviewSurface")
    surface.CreateInput("diffuseColor", Sdf.ValueTypeNames.Color3f).Set(
        Gf.Vec3f(*venue.BALL_COLORS[style])
    )
    surface.CreateInput("roughness", Sdf.ValueTypeNames.Float).Set(0.48)
    mat.CreateSurfaceOutput().ConnectToSource(surface.ConnectableAPI(), "surface")
    UsdShade.MaterialBindingAPI.Apply(ball.GetPrim()).Bind(mat)
    pos = ball.AddTranslateOp()

    def place(key, time_code=Usd.TimeCode.Default()):
        pt = ball_position(shot, key, flight_seconds=None)
        pos.Set(Gf.Vec3d(*(pt @ TO_STAGE).tolist()), time_code)

    place(0)
    return place


def capture_scene(args, app, stage, style, camera, shot, *, view=None):
    import omni.replicator.core as rep

    start = time.monotonic()
    folder = args.folder
    if view and (folder / "Scene").is_dir():
        folder = folder / "Scene"
    place = setup(stage, folder, camera, shot, style)
    model, update, count = prepare(stage, folder, "Iron")
    if count != 593:
        raise ValueError("Unexpected neutral swing length")
    w, h = camera["width"] * args.scale, camera["height"] * args.scale
    update(shot["impact"] - 320)
    product = rep.create.render_product("/World/Camera", (w, h))
    rgb = rep.AnnotatorRegistry.get_annotator("rgb")
    rgb.attach([product])
    name = view or style
    out = args.out / name
    out.mkdir()
    rows = []
    lut = (np.arange(256, dtype=np.float32) / 255.0) ** 2.2
    model.MakeInvisible()
    try:
        for _ in range(160):
            app.update()
        model.MakeVisible()
        for j, record in enumerate(schedule(shot, style, args.probe)):
            accum = None
            for k, key in enumerate(record["times"]):
                update(key)
                place(key)
                # Flush rigid transforms as well as skinned vertices at the same time.
                rep.orchestrator.step(rt_subframes=1, delta_time=0.0)
                for attempt in range(6):
                    rep.orchestrator.step(
                        rt_subframes=10 if (j == k == 0 or attempt) else args.steps,
                        delta_time=0.0,
                    )
                    frame = np.asarray(rgb.get_data())
                    if j == k == 0:
                        print(
                            "BUFFER",
                            name,
                            frame.shape,
                            frame.dtype,
                            np.mean(frame),
                            np.std(frame),
                            flush=True,
                        )
                    if (
                        frame.shape[:2] == (h, w)
                        and frame.ndim == 3
                        and frame.shape[2] >= 3
                        and frame.dtype == np.uint8
                        and frame[::8, ::8, :3].std() > 2
                    ):
                        break
                else:
                    raise RuntimeError(
                        f"Invalid RGB at {name} {record}, {frame.shape} {frame.dtype} min={frame.min(initial=255)} max={frame.max(initial=0)}"
                    )
                data = frame[:, :, :3]
                if args.scale == 2:
                    data = half_size(data)
                if accum is None:
                    accum = lut[data]
                else:
                    accum += lut[data]
            accum /= len(record["times"])
            np.power(accum, 1 / 2.2, out=accum)
            pixels = np.rint(255 * accum).astype(np.uint8)
            stem = f"{record['fps']}-{record['index']:02d}.png"
            png(out / stem, pixels)
            rows.append(record)
            if j % 10 == 0:
                print(
                    "FRAME",
                    name,
                    stem,
                    j + 1,
                    round(time.monotonic() - start, 2),
                    flush=True,
                )
    finally:
        rgb.detach([product])
        product.destroy()
    manifest = dict(
        camera=camera,
        style=style,
        shot=shot,
        frames=rows,
        flight_end_key=592,
        seconds=time.monotonic() - start,
    )
    (out / "frames.json").write_text(json.dumps(manifest, indent=2, allow_nan=False))
    print("DONE", name, round(manifest["seconds"], 1), flush=True)
    return manifest


def render(args, app):
    import carb.settings
    import omni.usd

    cfg = carb.settings.get_settings()
    cfg.set("/rtx/rendermode", "PathTracing")
    cfg.set("/rtx/pathtracing/spp", args.spp)
    cfg.set("/rtx/pathtracing/totalSpp", args.spp)
    cfg.set("/rtx/pathtracing/optixDenoiser/enabled", True)
    cfg.set("/rtx/post/motionblur/enabled", False)
    cfg.set("/rtx/domeLight/visibleInPrimaryRay", True)
    cameras = json.loads((args.folder / "cameras.json").read_text())
    shot = json.loads((args.folder / "shot.json").read_text())
    result = {}
    ctx = omni.usd.get_context()
    for i, name in enumerate(args.range_views or args.styles):
        style = "daylight" if args.range_views else name
        if i:
            ctx.new_stage()
            for _ in range(8):
                app.update()
        result[name] = capture_scene(
            args,
            app,
            ctx.get_stage(),
            style,
            cameras[name],
            shot,
            view=name if args.range_views else None,
        )
    return dict(
        scenes=result,
        probe=args.probe,
        scale=args.scale,
        spp=cfg.get("/rtx/pathtracing/spp"),
        renderer=cfg.get("/rtx/rendermode"),
        steps=args.steps,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--probe", action="store_true")
    selection = parser.add_mutually_exclusive_group()
    selection.add_argument(
        "--range-views",
        nargs="+",
        choices=RANGE_VIEWS,
        help="Use fixed cameras on the same daylight range and swing",
    )
    selection.add_argument(
        "--styles", nargs="+", choices=list(STYLES), default=list(STYLES)
    )
    parser.add_argument("--spp", type=int, default=5)
    parser.add_argument("--scale", type=int, choices=(1, 2), default=2)
    parser.add_argument("--steps", type=int, choices=(1, 2, 3), default=2)
    args = parser.parse_args()
    args.out.mkdir(exist_ok=True, parents=True)
    names = args.range_views or args.styles
    if (
        any(args.out.iterdir())
        or len(set(names)) != len(names)
        or not 1 <= args.spp <= 128
    ):
        parser.error("Use a fresh folder, unique scenes and a valid sample count")
    from isaacsim import SimulationApp

    app = SimulationApp(
        dict(
            headless=True,
            width=540 * args.scale,
            height=960 * args.scale,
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
        (args.out / "complete.json").write_text(
            json.dumps(result, indent=2, allow_nan=False)
        )
    except Exception:
        print(traceback.format_exc(), flush=True)
        raise
    finally:
        app.close()


if __name__ == "__main__":
    main()
