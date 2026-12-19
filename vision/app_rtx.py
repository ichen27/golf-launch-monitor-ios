"""NVIDIA Isaac Sim capture of the shared golfer on a Dimple recording clock."""

import argparse
import json
import time
import traceback
from pathlib import Path

import numpy as np

if __package__:
    from .app_shutter import plan, projected, sensor_pose
    from .omni_exposure import integrate, schedule
    from .omni_swing_capture import load_scene
    from .shared_rig import verify
    from .video_club_render import png
else:
    from app_shutter import plan, projected, sensor_pose
    from omni_exposure import integrate, schedule
    from omni_swing_capture import load_scene
    from shared_rig import verify
    from video_club_render import png

VIEWS = ("behind", "trail", "lead")


def set_camera(stage, name, camera, ball):
    from pxr import Gf, UsdGeom

    view = UsdGeom.Camera.Get(stage, "/World/" + name.title())
    matrix, mm = sensor_pose(camera, ball)
    view.GetPrim().GetAttribute("xformOp:transform").Set(Gf.Matrix4d(matrix.tolist()))
    view.GetHorizontalApertureAttr().Set(36.0)
    view.GetVerticalApertureAttr().Set(20.25)
    view.GetFocalLengthAttr().Set(mm)
    view.GetFStopAttr().Set(0.0)


def bay_materials(stage):
    """A light neutral trouser and white shoes on the shared anonymous mesh."""
    from pxr import Gf, Sdf

    def attr(path, key):
        return stage.GetPrimAtPath(path).GetAttribute("inputs:" + key)

    attr("/World/BallPaint/Surface", "diffuseColor").Set(Gf.Vec3f(0.96, 0.96, 0.96))
    for name, rgb in dict(
        Trousers=(0.29, 0.244, 0.185),
        Canvas=(0.82, 0.78, 0.69),
        Rubber=(0.37, 0.32, 0.27),
        Cord=(0.86, 0.84, 0.8),
        Jersey=(0.026, 0.028, 0.032),
        Cap=(0.22, 0.15, 0.09),
    ).items():
        attr("/World/PlayerIron/Golfer/Looks/" + name + "/Surface", "diffuseColor").Set(
            Gf.Vec3f(*rgb)
        )
    # Compress the contrast of the pile without blurring the passing club.
    base = "/World/Venue/Set/Looks/"
    for surface, bias in (
        ("Olive_hitting_carpet", (0.108, 0.135, 0.055)),
        ("Run_out_turf", (0.074, 0.094, 0.044)),
    ):
        prim = stage.GetPrimAtPath(base + surface + "/Color")
        for key, rgba in (
            ("scale", (0.12, 0.14, 0.13, 1)),
            ("bias", (*bias, 0)),
        ):
            prim.CreateAttribute("inputs:" + key, Sdf.ValueTypeNames.Float4).Set(
                Gf.Vec4f(*rgba)
            )
        attr(base + surface + "/Surface", "normal").SetConnections([])
    attr(base + "Woven_impact_screen/Color", "scale").Set(Gf.Vec4f(1.15, 1.52, 2.32, 1))
    # A smaller source preserves the concentrated shadow on the simulator mat.
    base = "/World/Venue/Set/Lights/"
    for key in ("width", "height"):
        attr(base + "Hitting_spot", key).Set(0.21)
    for key, value in dict(
        Hitting_spot=1360000.0, Camera_fill=640.0, Rim_001=1700.0, Screen_bounce=1100.0
    ).items():
        attr(base + key, "intensity").Set(value)


def read(rep, app, products, settle):
    rep.orchestrator.step(rt_subframes=1, delta_time=0.0)
    for retry in range(12):
        rep.orchestrator.step(rt_subframes=8 if settle or retry else 1, delta_time=0.0)
        pixels = {}
        for name, (_, rgb) in products.items():
            data = np.asarray(rgb.get_data())
            if (
                data.ndim != 3
                or data.shape[:2] != (1080, 1920)
                or data.shape[2] < 3
                or data.dtype != np.uint8
                or data[::32, ::32, :3].std() < 2
            ):
                break
            pixels[name] = np.ascontiguousarray(data[:, :, :3]).copy()
        if len(pixels) == len(products):
            return pixels
        for _ in range(5):
            app.update()
    raise RuntimeError("No stable 1080p render buffer")


def run(app, args):
    import carb.settings
    import omni.replicator.core as rep
    import omni.usd

    info = json.loads((args.root / "venues.json").read_text())
    if verify(args.root / "Rig")["id"] != info["rig_id"]:
        raise ValueError("Incorrect actor assets")
    cfg = carb.settings.get_settings()
    cfg.set("/rtx/rendermode", "PathTracing")
    cfg.set("/rtx/domeLight/visibleInPrimaryRay", True)
    for name in ("spp", "totalSpp"):
        cfg.set("/rtx/pathtracing/" + name, args.spp)
    cfg.set("/rtx/pathtracing/optixDenoiser/enabled", True)
    cfg.set("/rtx/post/motionblur/enabled", False)
    ctx = omni.usd.get_context()
    stage = ctx.get_stage()
    model, pose = load_scene(stage, args.root, args.venue)
    pose(4.0)
    model.MakeInvisible()
    if args.venue == "Bay":
        bay_materials(stage)
    profiles = json.loads(args.profiles.read_text())
    clock = None
    ball_pos = stage.GetPrimAtPath("/World/ShotBall").GetAttribute("xformOp:translate")
    visibility = stage.GetPrimAtPath("/World/ShotBall").GetAttribute("visibility")
    ball = list(ball_pos.Get())
    for view in args.views:
        p = profiles[view]
        rows = plan(p, args.before, args.after, scale=args.samples_scale)
        if clock is not None and clock != rows:
            raise ValueError(
                "Group only equal exposure clocks. Run unlike views separately."
            )
        clock = rows
        set_camera(stage, view, p["camera"], ball)
    if args.probe:
        inds = sorted(
            {
                0,
                args.before - 8,
                args.before - 2,
                args.before - 1,
                args.before,
                args.before + 1,
                args.before + 5,
            }
        )
        if min(inds) < 0 or max(inds) >= len(clock):
            raise ValueError(
                "A probe requires at least eight frames before and six after"
            )
    else:
        inds = range(len(clock))
    start = time.monotonic()
    products = {}
    audit = []
    try:
        for view in args.views:
            product = rep.create.render_product("/World/" + view.title(), (1920, 1080))
            reader = rep.AnnotatorRegistry.get_annotator("rgb")
            reader.attach([product])
            products[view] = product, reader
            (args.out / view).mkdir()
        for _ in range(110):
            app.update()
        model.MakeVisible()
        for i in inds:
            row = clock[i]
            samples = {v: [] for v in args.views}
            for t in row["ticks"]:
                pose(t)
                data = read(
                    rep, app, products, not audit and not samples[args.views[0]]
                )
                for v, rgb in data.items():
                    samples[v].append(rgb)
            pose(row["mid"])
            xyz = list(ball_pos.Get())
            enabled = visibility.Get() != "invisible"
            uv = {
                v: projected(profiles[v]["camera"], xyz, ball).tolist()
                if enabled
                else None
                for v in args.views
            }
            for v in args.views:
                p = profiles[v]
                frames = samples[v]
                _, weights = schedule(
                    1080, p["exposure_s"], p["readout_s"] or 0.0, len(frames)
                )
                image = integrate(frames, weights)
                dest = args.out / v
                png(dest / f"{i:04d}.png", image)
                if args.probe or abs(i - args.before) <= 6:
                    png(dest / f"instant-{i:04d}.png", frames[len(frames) // 2])
            audit.append(dict(index=i, **row, ball_m=xyz, ball_enabled=enabled, uv=uv))
            if args.probe or len(audit) % 10 == 1:
                print(
                    "EXPOSED",
                    i,
                    len(audit),
                    len(inds),
                    round(time.monotonic() - start, 1),
                    flush=True,
                )
    finally:
        for product, reader in products.values():
            reader.detach([product])
            product.destroy()
    return dict(
        venue=args.venue,
        rig=info["rig_id"],
        renderer=cfg.get("/rtx/rendermode"),
        samples_per_pixel=cfg.get("/rtx/pathtracing/spp"),
        sensor_wh=[1920, 1080],
        contact_tick=324,
        views=args.views,
        records=audit,
    )


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("root", type=Path)
    ap.add_argument("profiles", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("--views", nargs="+", choices=VIEWS, required=True)
    ap.add_argument(
        "--venue", choices=("Bay", "Range", "Fairway", "Home"), default="Bay"
    )
    ap.add_argument("--before", type=int, default=128)
    ap.add_argument("--after", type=int, default=48)
    ap.add_argument("--spp", type=int, default=4)
    ap.add_argument("--samples-scale", type=int, default=1)
    ap.add_argument("--probe", action="store_true")
    args = ap.parse_args()
    if len(set(args.views)) != len(args.views) or not 1 <= args.spp <= 128:
        ap.error("Expected unique views and 1–128 samples per pixel")
    args.out.mkdir(parents=True, exist_ok=False)
    from isaacsim import SimulationApp

    app = SimulationApp(
        dict(
            headless=True,
            width=1920,
            height=1080,
            renderer="PathTracing",
            samples_per_pixel_per_frame=args.spp,
            denoiser=True,
            multi_gpu=False,
            anti_aliasing=0,
            extra_args=["--/rtx/post/motionblur/enabled=false"],
        )
    )
    try:
        result = run(app, args)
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
