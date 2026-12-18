"""Inspect OpenUSD shots with Isaac Sim's RTX path tracer. No truth file is used."""

import argparse
import json
import time
from pathlib import Path

import numpy as np

if __package__:
    from .omni_render import build_scene, plan_hash, save_sharp
else:
    from omni_render import build_scene, plan_hash, save_sharp


def frames(plan, mode, motion=None):
    if not plan.get("interaction", {}).get("training_ok"):
        raise ValueError("Review requires a screened impact plan")
    if mode == "motion":
        if not motion or len(motion["ticks"]) != len(motion["poses"]):
            raise ValueError("Expected a motion sequence with times")
        if not np.all(np.diff(motion["ticks"]) > 0):
            raise ValueError("Motion times must increase")
        if any(
            abs((t - 432) / 240 - p["seconds"]) > 1e-7
            for t, p in zip(motion["ticks"], motion["poses"])
        ):
            raise ValueError("Pose times differ from the inspection timeline")
        return dict(plan, camera=motion["camera"]), list(
            zip(motion["ticks"], motion["poses"])
        )
    if mode not in ("look", "probe", "burst"):
        raise ValueError("Unknown capture mode")
    if len(plan["frames"]) != 16 or any(
        len(p) != plan["samples"] for p in plan["frames"]
    ):
        raise ValueError("Malformed impact burst")
    if mode == "burst":
        return plan, [(k, v) for k, group in enumerate(plan["frames"]) for v in group]
    ix = [4, 6, 7, 12, 15] if mode == "look" else [6]
    return plan, [(i, plan["frames"][i][plan["samples"] // 2]) for i in ix]


def render(plan, args, app, motion):
    import carb.settings
    import omni.replicator.core as rep
    import omni.usd
    from pxr import UsdLux

    view, sequence = frames(plan, args.mode, motion)
    stage = omni.usd.get_context().get_stage()
    update = build_scene(stage, view)
    sky = UsdLux.DomeLight.Get(stage, "/World/Sky")
    initial = sky.GetIntensityAttr().Get()
    settings = carb.settings.get_settings()
    settings.set("/rtx/rendermode", "PathTracing")
    settings.set("/rtx/pathtracing/spp", args.spp)
    settings.set("/rtx/pathtracing/totalSpp", args.spp)
    settings.set("/rtx/pathtracing/optixDenoiser/enabled", True)
    settings.set("/rtx/post/motionblur/enabled", False)
    settings.set("/rtx/domeLight/visibleInPrimaryRay", True)
    update(sequence[0][1])
    w, h = plan["camera"]["width"] * args.scale, plan["camera"]["height"] * args.scale
    product = rep.create.render_product("/World/Camera", (w, h))
    rgb = rep.AnnotatorRegistry.get_annotator("rgb")
    rgb.attach([product])
    result = []
    try:
        for _ in range(95):
            app.update()
        rep.orchestrator.step(rt_subframes=8, delta_time=0.0)
        for j, (ix, pose) in enumerate(sequence):
            update(pose)
            for gain in args.sky:
                sky.GetIntensityAttr().Set(initial * gain)
                rep.orchestrator.step(rt_subframes=3, delta_time=0.0)
                pixels = np.asarray(rgb.get_data())
                if (
                    pixels.shape not in ((h, w, 4), (h, w, 3))
                    or pixels.dtype != np.uint8
                ):
                    raise ValueError(f"Unexpected frame {pixels.shape} {pixels.dtype}")
                a = np.ascontiguousarray(pixels[:, :, :3])
                if args.mode == "burst":
                    slot = j % plan["samples"]
                else:
                    slot = len(result) if args.mode == "probe" else 0
                save_sharp(args.out, ix, slot, a)
                info = dict(
                    frame=ix,
                    slot=slot,
                    seconds=pose["seconds"],
                    gain=gain,
                    mean=float(a.mean()),
                    std=float(a.std()),
                )
                result.append(info)
                print("SHOT", json.dumps(info), flush=True)
    finally:
        rgb.detach([product])
        product.destroy()
    return dict(
        planHash=plan_hash(plan),
        motionHash=plan_hash(motion) if motion else None,
        renderer=settings.get("/rtx/rendermode"),
        spp=settings.get("/rtx/pathtracing/spp"),
        width=w,
        height=h,
        mode=args.mode,
        captures=result,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("plan", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("mode", choices=("probe", "look", "motion", "burst"))
    parser.add_argument("--motion", type=Path)
    parser.add_argument("--scale", type=int, choices=(1, 2), default=1)
    parser.add_argument("--spp", type=int, default=8)
    parser.add_argument("--sky", type=float, nargs="+", default=[1.0])
    args = parser.parse_args()
    if (args.mode == "motion") != bool(args.motion):
        parser.error("Only motion mode requires a separate timeline")
    if args.mode == "burst" and args.scale != 1:
        parser.error("Use native plan resolution for shutter samples")
    if not 1 <= args.spp <= 128 or not all(0 < x <= 4096 for x in args.sky):
        parser.error("Invalid lighting gain or sample count")
    if len(args.sky) > 1 and args.mode != "probe":
        parser.error("Multiple light levels require probe mode")
    plan = json.loads(args.plan.read_text())
    motion = json.loads(args.motion.read_text()) if args.motion else None
    frames(plan, args.mode, motion)
    args.out.mkdir(parents=True, exist_ok=False)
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
        summary = render(plan, args, app, motion)
        summary["wallSeconds"] = time.monotonic() - start
        (args.out / "complete.json").write_text(
            json.dumps(summary, indent=2, allow_nan=False) + "\n"
        )
    finally:
        app.close()


if __name__ == "__main__":
    main()
