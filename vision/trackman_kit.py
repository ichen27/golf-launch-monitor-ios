"""Render individual USD replays with Isaac Sim's headless Omniverse Kit.

    ./python.sh trackman_kit.py NEW_FOLDER [--probe] path/to/flight.usdc

A probe samples the first frame, peak, first landing and end. Full runs use
30 frames per second, including one final sample at the exact end time.
"""

import argparse
import hashlib
import json
import traceback
from pathlib import Path

import numpy as np


def ticks(track, probe, end=None):
    times = track.GetTimeSamples()
    if end is None:
        end = times[-1]
    if probe:
        z = np.asarray([track.Get(t)[2] for t in times])
        peak = int(np.argmax(z))
        ground = np.flatnonzero(z[peak:] <= z[0] + 1e-10)
        impact = peak + int(ground[0]) if len(ground) else len(times) - 1
        return sorted({0.0, times[peak], times[impact], end})
    return [*np.arange(0, end, 8.0), end]


def capture(app, path, out, probe):
    import omni.replicator.core as rep
    import omni.timeline
    import omni.usd
    from PIL import Image
    from pxr import Usd, UsdGeom

    out.mkdir()
    ctx = omni.usd.get_context()
    source = Usd.Stage.Open(str(path.resolve()))
    root = source.GetRootLayer()
    if (
        source.GetCompositionErrors()
        or source.GetTimeCodesPerSecond() != 240
        or root.customLayerData.get("reviewOnly") is not True
    ):
        raise RuntimeError("Expected a complete review replay")
    # Kit authors render products in the writable stage above the original
    # read-only animation. Keep the two layer clocks identical.
    stage = ctx.get_stage()
    stage.SetTimeCodesPerSecond(240)
    stage.SetFramesPerSecond(240)
    stage.SetStartTimeCode(0)
    stage.SetEndTimeCode(source.GetEndTimeCode())
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    stage.GetRootLayer().subLayerPaths = [root.identifier]
    if stage.GetCompositionErrors() or not stage.GetPrimAtPath("/World/Venue/Set"):
        raise RuntimeError("Unresolved review assets")
    overview = root.customLayerData.get("replayMode") == "Compare"
    camera = "/World/Overview" if overview else "/World/Follow"
    actor = "/World/Matched" if overview else "/World/ShotBall"
    track = stage.GetPrimAtPath(actor).GetAttribute("xformOp:translate")
    samples = ticks(track, probe, stage.GetEndTimeCode())
    timeline = omni.timeline.get_timeline_interface()
    timeline.pause()
    width, height = 1152, 648
    rp = rep.create.render_product(camera, (width, height))
    rgb = rep.AnnotatorRegistry.get_annotator("rgb")
    rgb.attach([rp])
    for _ in range(110):
        app.update()
    frames = []
    try:
        for i, t in enumerate(samples):
            timeline.set_current_time(float(t) / 240.0)
            timeline.commit()
            app.update()
            rep.orchestrator.step(rt_subframes=1, delta_time=0.0)
            for attempt in range(50):
                rep.orchestrator.step(
                    rt_subframes=8 if i == 0 or attempt else 3, delta_time=0.0
                )
                pixels = np.asarray(rgb.get_data())
                if (
                    pixels.ndim == 3
                    and pixels.shape[:2] == (height, width)
                    and pixels.dtype == np.uint8
                    and pixels[::8, ::8, :3].std() > 2
                ):
                    break
                if attempt % 5 == 0:
                    print(
                        "Waiting for RTX",
                        i,
                        attempt,
                        pixels.shape,
                        pixels.dtype,
                        float(pixels.mean()) if pixels.size else None,
                        flush=True,
                    )
                for _ in range(8):
                    app.update()
            else:
                raise RuntimeError("No rendered image")
            observed = timeline.get_current_time() * 240
            if abs(observed - t) > 0.001:
                raise RuntimeError(f"Clock mismatch {observed} vs {t}")
            center = (
                UsdGeom.XformCache(float(observed))
                .GetLocalToWorldTransform(track.GetPrim())
                .ExtractTranslation()
            )
            file = out / f"{i:04d}.jpg"
            Image.fromarray(pixels[:, :, :3]).save(file, quality=96, subsampling=0)
            frames.append(
                dict(
                    tick=t,
                    sampled_s=observed / 240,
                    center=list(center),
                    sha256=hashlib.sha256(file.read_bytes()).hexdigest(),
                )
            )
            if i % 24 == 0:
                print("frame", i, len(samples), list(center), flush=True)
    finally:
        rgb.detach([rp])
        rp.destroy()
    if len({f["sha256"] for f in frames}) < 2:
        raise RuntimeError("No motion in capture")
    receipt = dict(
        fps=30,
        probe=probe,
        source=hashlib.sha256(path.read_bytes()).hexdigest(),
        frames=frames,
    )
    (out / "frames.json").write_text(json.dumps(receipt, allow_nan=False))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("out", type=Path)
    parser.add_argument("stages", type=Path, nargs="+")
    parser.add_argument("--probe", action="store_true")
    args = parser.parse_args()
    args.out.mkdir()
    from isaacsim import SimulationApp

    app = SimulationApp(
        dict(
            headless=True,
            width=1152,
            height=648,
            renderer="RayTracedLighting",
            denoiser=True,
            multi_gpu=False,
            anti_aliasing=0,
            extra_args=["--/rtx/post/motionblur/enabled=false"],
        )
    )
    try:
        import carb.settings

        cfg = carb.settings.get_settings()
        cfg.set("/rtx/domeLight/visibleInPrimaryRay", True)
        cfg.set("/rtx/rendermode", "RaytracedLighting")
        for index, path in enumerate(args.stages):
            if index:
                import omni.usd

                omni.usd.get_context().new_stage()
                for _ in range(12):
                    app.update()
            capture(app, path, args.out / path.stem, args.probe)
        (args.out / "complete").touch()
    except Exception:
        print(traceback.format_exc(), flush=True)
        raise
    finally:
        app.close()


if __name__ == "__main__":
    main()
