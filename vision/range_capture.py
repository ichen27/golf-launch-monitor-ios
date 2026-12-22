"""Capture shared, sharp shutter samples for one seven-iron range study in Isaac Sim."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import time
import traceback
from pathlib import Path

import numpy as np

if __package__:
    from . import range_venue
    from .omni_stage import camera_transform
    from .swing_stage import BALL_RADIUS, TO_STAGE, ball_position, lens
    from .video_club_render import png, prepare
else:
    import range_venue
    from omni_stage import camera_transform
    from swing_stage import BALL_RADIUS, TO_STAGE, ball_position, lens
    from video_club_render import png, prepare


def camera_pose(camera, shot):
    """Place the measured camera relative to the patch of ground under the ball."""
    transform = camera_transform(camera)
    home = np.asarray(shot["ball_m"]) @ TO_STAGE
    transform[3, :2] += home[:2]
    if (
        not np.isfinite(transform).all()
        or not np.allclose(
            transform[:3, :3] @ transform[:3, :3].T, np.eye(3), atol=1e-6
        )
        or not np.isclose(np.linalg.det(transform), 1)
    ):
        raise ValueError("Invalid pose")
    return transform, 36 * camera["focal"] / camera["width"]


def requests(plan, shot, probe=False):
    if (
        plan["fps"] != shot["fps"]
        or plan["fps"] != 240
        or plan["frames"] != 25
        or plan["impact_index"] != 12
    ):
        raise ValueError("Expected 25 frames centered at impact")
    offsets = np.array(plan["offsets_s"])
    if (
        offsets.shape != (8,)
        or not np.all(np.diff(offsets) > 0)
        or not abs(offsets).max() < 0.5 / plan["fps"]
    ):
        raise ValueError("Invalid shutter bins")
    if probe:
        return [(f"check-{i}", float(shot["impact"] + i)) for i in (-12, 0, 5)]
    return [
        (
            f"{i:02d}-{j}",
            float(shot["impact"] + i - plan["impact_index"] + t * plan["fps"]),
        )
        for i in range(plan["frames"])
        for j, t in enumerate(offsets)
    ]


def setup(stage, folder, plan, shot):
    from pxr import Gf, UsdGeom, UsdShade

    view = plan["camera"]
    transform, focal = camera_pose(view, shot)
    if (view["width"], view["height"]) != (960, 540):
        raise ValueError("Expected the half-size analysis camera")
    UsdGeom.SetStageMetersPerUnit(stage, 1.0)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    UsdGeom.Xform.Define(stage, "/World")
    model, update, count = prepare(stage, folder, "Iron")
    light = range_venue.install(
        stage, folder, shot["ball_m"], transform[3, :3] @ TO_STAGE.T
    )
    cam = UsdGeom.Camera.Define(stage, "/World/Camera")
    cam.CreateHorizontalApertureAttr(36.0)
    cam.CreateVerticalApertureAttr(36 * view["height"] / view["width"])
    cam.CreateClippingRangeAttr(Gf.Vec2f(0.04, 500.0))
    cam.CreateFStopAttr(0.0)
    op = cam.AddTransformOp()

    def select(wide=False):
        # The overview is for review only. It has no role in camera metrics.
        matrix, fl = (
            lens(dict(eye=[-4.35, 1.47, 1.67], aim=[0.12, 1.06, 0.38], span=5.96))
            if wide
            else (transform, focal)
        )
        op.Set(Gf.Matrix4d(matrix.tolist()))
        cam.CreateFocalLengthAttr().Set(float(fl))

    select()
    ball = UsdGeom.Sphere.Define(stage, "/World/ShotBall")
    ball.CreateRadiusAttr(BALL_RADIUS)
    mat = range_venue._material(stage, "/World/Orange", (0.93, 0.134, 0.012), 0.58)
    UsdShade.MaterialBindingAPI.Apply(ball.GetPrim()).Bind(mat)
    position = ball.AddTranslateOp()

    def pose(k):
        if not 0 <= k < count:
            raise ValueError("Sample outside swing")
        update(k)
        point = ball_position(shot, k)
        if point is None:
            ball.MakeInvisible()
        else:
            ball.MakeVisible()
            position.Set(Gf.Vec3d(*(point @ TO_STAGE).tolist()))

    return model, pose, light, select


def half_size(pixels):
    """Reduce the native 1080p raster to the Dimple analysis grid."""
    a = pixels[::2, ::2].astype(np.uint16)
    a += pixels[::2, 1::2]
    a += pixels[1::2, ::2]
    a += pixels[1::2, 1::2]
    return ((a + 2) // 4).astype(np.uint8)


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
    plan = json.loads((args.folder / "plan.json").read_text())
    shot = json.loads((args.folder / "shot.json").read_text())
    samples = requests(plan, shot, args.probe)
    if args.overview:
        # Separate context movie. The neutral iron has keys 0...592 at 240 Hz.
        samples = [(f"{i:03d}", k) for i, k in enumerate(range(0, 593, 4))]
    stage = omni.usd.get_context().get_stage()
    model, pose, light, select = setup(stage, args.folder, plan, shot)
    names = args.lights or list(plan["lights"])
    if len(names) != len(set(names)) or any(
        n not in plan["lights"] or not n.isalpha() for n in names
    ):
        raise ValueError("Expected known, unique daylight settings")
    model.MakeInvisible()
    pose(samples[0][1])
    light(*plan["lights"][names[0]])
    w, h = 960 * args.scale, 540 * args.scale
    product = rep.create.render_product("/World/Camera", (w, h))
    rgb = rep.AnnotatorRegistry.get_annotator("rgb")
    rgb.attach([product])
    results = []

    def capture(folder, stem, k, first=False, wide=False):
        start = time.monotonic()
        pose(k)
        # Hydra consumes rigid transform edits one update later than deformed
        # mesh points on this Kit path. Flush both at the same frozen time.
        # Extra subframes alone can still leave the previous club in the shot.
        rep.orchestrator.step(rt_subframes=1, delta_time=0.0)
        for attempt in range(18 if first else 2):
            rep.orchestrator.step(
                rt_subframes=10 if attempt or first else args.steps, delta_time=0.0
            )
            frame = np.asarray(rgb.get_data())
            if (
                frame.shape[:2] == (h, w)
                and frame.dtype == np.uint8
                and frame.ndim == 3
                and frame.shape[-1] >= 3
                and frame[::8, ::8, :3].std() > 2
            ):
                break
        else:
            raise ValueError(f"Bad GPU readback {frame.shape}, {frame.dtype}")
        data = frame[:, :, :3]
        if args.scale == 2 and not args.probe and not wide:
            data = half_size(data)
        png(folder / (stem + ".png"), data)
        results.append(
            dict(
                light=folder.name,
                sample=stem,
                key=k,
                overview=wide,
                mean=float(data[::8, ::8].mean()),
                seconds=round(time.monotonic() - start, 4),
            )
        )

    try:
        for _ in range(160):
            app.update()
        model.MakeVisible()
        for name in names:
            light(*plan["lights"][name])
            output = args.out / name
            output.mkdir(exist_ok=False)
            select(args.overview)
            for i, (tag, k) in enumerate(samples):
                capture(output, tag, k, first=i == 0, wide=args.overview)
                if i % 20 == 0:
                    print("CAPTURE", results[-1], flush=True)
            if args.probe:
                select(True)
                for i, k in enumerate([0, shot["top"], shot["impact"], 592]):
                    capture(output, f"wide-{k}", k, first=i == 0, wide=True)
            (args.out / (name + ".json")).write_text(
                json.dumps(results[-len(samples) :] if not args.probe else results[-7:])
            )
            print("DONE", name, flush=True)
    finally:
        rgb.detach([product])
        product.destroy()
    return dict(
        plan=plan,
        shot=shot,
        renderer=cfg.get("/rtx/rendermode"),
        spp=cfg.get("/rtx/pathtracing/spp"),
        width=w,
        height=h,
        rt_subframes=args.steps,
        probe=args.probe,
        records=results,
    )


def main():
    a = argparse.ArgumentParser(description=__doc__)
    a.add_argument("folder", type=Path)
    a.add_argument("out", type=Path)
    a.add_argument("--spp", type=int, default=6)
    a.add_argument("--scale", type=int, choices=[1, 2], default=2)
    a.add_argument("--steps", type=int, choices=[1, 2, 3], default=2)
    mode = a.add_mutually_exclusive_group()
    mode.add_argument("--probe", action="store_true")
    mode.add_argument(
        "--overview",
        action="store_true",
        help="Wide context at 60 Hz, separate from the impact study.",
    )
    a.add_argument("--lights", nargs="+")
    args = a.parse_args()
    args.out.mkdir(exist_ok=True, parents=True)
    if any(args.out.iterdir()) or not 1 <= args.spp <= 128:
        a.error("Use a fresh output directory and 1 to 128 samples per pixel")
    from isaacsim import SimulationApp

    start = time.monotonic()
    app = SimulationApp(
        dict(
            headless=True,
            width=960 * args.scale,
            height=540 * args.scale,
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
        result["seconds"] = time.monotonic() - start
        (args.out / "complete.json").write_text(
            json.dumps(result, indent=2, allow_nan=False)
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
