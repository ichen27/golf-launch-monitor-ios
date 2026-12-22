"""Render a single synchronized iron swing through three RTX camera products.

Use Isaac Sim Python. Place this file beside video_club_render.py and
shared_rig.py, or invoke it as a module. No source footage is required.
"""

import argparse
import json
import time
import traceback
from pathlib import Path

import numpy as np

if __package__:
    from .shared_rig import verify
    from .video_club_render import png, prepare
else:
    from shared_rig import verify
    from video_club_render import png, prepare

VENUES = ("Range", "Home", "Bay", "Fairway")
VIEWS = ("Behind", "Trail", "Lead")


def ticks(probe=False, detail=False):
    """Take 30 Hz bin centres on the 240 Hz stage, including exact impact."""
    if detail:
        if probe:
            return [324, 324.5, 325, 326, 332, 372]
        return sorted(
            set(ticks())
            | {i / 8 for i in range(322 * 8, 329 * 8)}
            | set(range(329, 357))
        )
    return [4, 252, 324, 332] if probe else list(range(4, 593, 8))


def frame_name(t):
    return f"{int(t):03d}.png" if int(t) == t else f"{t:07.3f}.png"


def load_scene(stage, root, name, *, ball_keys=None):
    """Keep the saved cameras and set. Use explicit skinned points for RTX."""
    from pxr import Usd, UsdGeom

    source = root / name / "Views.usda"
    stage.GetRootLayer().subLayerPaths = [str(source.resolve())]
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    stage.SetTimeCodesPerSecond(240)
    stage.SetFramesPerSecond(240)
    if stage.GetCompositionErrors() or not stage.GetPrimAtPath("/World/Venue/Set"):
        raise ValueError("Missing USD venue " + name)
    # Read the composed animation before authoring any stronger defaults.
    ball = UsdGeom.Sphere.Get(stage, "/World/ShotBall")
    pos = ball.GetPrim().GetAttribute("xformOp:translate")
    vis = ball.GetVisibilityAttr()
    # A second stage keeps weak time samples readable after RTX overrides.
    src = Usd.Stage.Open(str(source.resolve()))
    original = UsdGeom.Sphere.Get(src, "/World/ShotBall")
    path = original.GetPrim().GetAttribute("xformOp:translate")
    if ball_keys is not None:
        # Session-only overrides leave the shared venue files unchanged.
        # The anonymous session otherwise defaults to 24 Hz and the 240 Hz
        # root layer stretches its samples by a factor of ten.
        src.GetSessionLayer().timeCodesPerSecond = src.GetTimeCodesPerSecond()
        with Usd.EditContext(src, src.GetSessionLayer()):
            original.GetVisibilityAttr().Set(UsdGeom.Tokens.inherited)
            for tick, center in ball_keys:
                path.Set(tuple(center), float(tick))
    follow = src.GetPrimAtPath("/World/Follow")
    if follow:
        moving = follow.GetAttribute("xformOp:transform")
        active = stage.GetPrimAtPath("/World/Follow").GetAttribute("xformOp:transform")
    response = src.GetPrimAtPath("/World/Venue/Set/Response")
    meshes = []
    if response:
        for p in Usd.PrimRange(response):
            if (
                p.IsA(UsdGeom.Mesh)
                and UsdGeom.Mesh(p).GetPointsAttr().ValueMightBeTimeVarying()
            ):
                meshes.append(
                    (
                        UsdGeom.Mesh(p).GetPointsAttr(),
                        UsdGeom.Mesh.Get(stage, p.GetPath()),
                    )
                )
    stage.GetPrimAtPath("/World/Actor").SetActive(False)
    over = root / name / "Swing.usdc"
    if not over.is_file() and (root / "physics.json").is_file():
        raise ValueError(f"Missing coupled swing for {name}")
    opts = {"override": over} if over.is_file() else {}
    model, update, count = prepare(stage, root / "Rig", "Iron", **opts)
    if count != 593 or abs(ball.GetRadiusAttr().Get() - 0.021335) > 1e-8:
        raise ValueError("Unexpected swing or ball diameter")

    def pose(t, _source=src):
        position, visibility = path.Get(t), original.GetVisibilityAttr().Get(t)
        for attr, mesh in meshes:
            pts = attr.Get(t)
            mesh.GetPointsAttr().Set(pts)
            mesh.GetExtentAttr().Set(UsdGeom.PointBased.ComputeExtent(pts))
        if follow:
            active.Set(moving.Get(t))
        pos.Set(position)
        vis.Set(visibility)
        update(min(592, t))

    return model, pose


def capture(app, stage, args, info, name):
    import omni.replicator.core as rep

    start = time.monotonic()
    model, pose = load_scene(stage, args.root, name)
    pose(4)
    model.MakeInvisible()
    products = []
    keys = ticks(args.probe, args.detail)
    if "Follow" in args.views:
        physics = json.loads((args.root / "physics.json").read_text())
        end = len(physics["positions_m"]) - 1
        strike = physics["impact"]
        first = round(strike + physics["summary"]["hang_s"] * physics["fps"])
        keys = (
            [strike, strike + 80, (strike + first) // 2, first, first + 56, end]
            if args.probe
            else sorted(set(range(strike, end, 8)) | {end})
        )
    try:
        for view in args.views:
            cam = info["cameras"][view.lower()]
            size = (cam["width"], cam["height"])
            product = rep.create.render_product("/World/" + view, size)
            rgb = rep.AnnotatorRegistry.get_annotator("rgb")
            rgb.attach([product])
            folder = args.out / (name + "-" + view)
            folder.mkdir()
            products.append((product, rgb, folder, size))
        for _ in range(110):
            app.update()
        model.MakeVisible()
        for i, t in enumerate(keys):
            pose(t)
            # Wait for both the deforming skin and the rigid tool, then sample
            # the same time in every render product before changing the pose.
            rep.orchestrator.step(rt_subframes=1, delta_time=0.0)
            for attempt in range(30 if not i else 6):
                rep.orchestrator.step(
                    rt_subframes=10 if not i or attempt else 1, delta_time=0.0
                )
                data = []
                for _, rgb, folder, (w, h) in products:
                    pixels = np.asarray(rgb.get_data())
                    if (
                        pixels.ndim != 3
                        or pixels.shape[:2] != (h, w)
                        or pixels.shape[2] < 3
                        or pixels.dtype != np.uint8
                        or pixels[::8, ::8, :3].std() < 2
                    ):
                        if attempt % 5 == 0:
                            print(
                                "WAIT",
                                folder,
                                t,
                                pixels.shape,
                                pixels.dtype,
                                np.std(pixels[::8, ::8, :3])
                                if pixels.ndim == 3
                                else None,
                                flush=True,
                            )
                        for _ in range(8):
                            app.update()
                        break
                    data.append(pixels[:, :, :3])
                if len(data) == len(products):
                    break
            else:
                raise RuntimeError(
                    f"Invalid render buffer {folder} at {t}: {pixels.shape}"
                )
            for (_, _, folder, _), pixels in zip(products, data, strict=True):
                png(folder / frame_name(t), pixels)
            if i % 5 == 0 or args.probe:
                print("FRAME", name, t, round(time.monotonic() - start, 1), flush=True)
    finally:
        for product, rgb, _, _ in products:
            rgb.detach([product])
            product.destroy()
    report = dict(
        venue=name, ticks=keys, views=args.views, seconds=time.monotonic() - start
    )
    (args.out / (name + ".json")).write_text(json.dumps(report))
    print("DONE", name, round(report["seconds"], 1), flush=True)
    return report


def run(args, app, info):
    import carb.settings
    import omni.usd

    cfg = carb.settings.get_settings()
    cfg.set("/rtx/rendermode", "PathTracing")
    cfg.set("/rtx/pathtracing/spp", args.spp)
    cfg.set("/rtx/pathtracing/totalSpp", args.spp)
    cfg.set("/rtx/pathtracing/optixDenoiser/enabled", True)
    cfg.set("/rtx/post/motionblur/enabled", False)
    cfg.set("/rtx/domeLight/visibleInPrimaryRay", True)
    ctx = omni.usd.get_context()
    results = []
    for i, name in enumerate(args.venues):
        if i:
            ctx.new_stage()
            for _ in range(12):
                app.update()
        results.append(capture(app, ctx.get_stage(), args, info, name))
    return dict(
        rig_id=info["rig_id"],
        spp=cfg.get("/rtx/pathtracing/spp"),
        renderer=cfg.get("/rtx/rendermode"),
        fps=30,
        probe=args.probe,
        scenes=results,
    )


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--venues", choices=VENUES, nargs="+", default=VENUES)
    p.add_argument(
        "--views", choices=VIEWS + ("Detail", "Follow"), nargs="+", default=VIEWS
    )
    p.add_argument(
        "--detail",
        action="store_true",
        help="Subsample the strike at 1920 Hz for slow motion",
    )
    p.add_argument("--probe", action="store_true")
    p.add_argument("--spp", type=int, default=12)
    args = p.parse_args()
    args.out.mkdir(exist_ok=True, parents=True)
    if (
        any(args.out.iterdir())
        or not 1 <= args.spp <= 128
        or len(set(args.venues)) != len(args.venues)
        or len(set(args.views)) != len(args.views)
    ):
        p.error("Use a fresh output directory, unique selections and 1 to 128 samples.")
    if "Follow" in args.views and (len(args.views) != 1 or args.detail):
        p.error("Capture Follow separately on its own flight clock")
    if set(args.views).intersection({"Detail", "Follow"}) and list(args.venues) != [
        "Fairway"
    ]:
        p.error("Detail and Follow require the fairway alone")
    info = json.loads((args.root / "venues.json").read_text())
    if any(view.lower() not in info["cameras"] for view in args.views):
        p.error("Camera missing from scene package")
    if verify(args.root / "Rig")["id"] != info["rig_id"]:
        raise ValueError("Actor identity mismatch")
    from isaacsim import SimulationApp

    app = SimulationApp(
        dict(
            headless=True,
            width=960,
            height=540,
            renderer="PathTracing",
            samples_per_pixel_per_frame=args.spp,
            denoiser=True,
            multi_gpu=False,
            anti_aliasing=0,
            extra_args=["--/rtx/post/motionblur/enabled=false"],
        )
    )
    try:
        result = run(args, app, info)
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
