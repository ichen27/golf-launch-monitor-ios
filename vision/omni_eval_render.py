"""Render full-resolution, synchronized sharp samples inside NVIDIA Isaac Sim."""

import argparse
import gzip
import hashlib
import json
import subprocess
import time
import traceback
from contextlib import ExitStack, contextmanager
from pathlib import Path

import numpy as np

if __package__:
    from .omni_render import build_scene
    from .omni_stage import camera_transform
else:
    from omni_render import build_scene
    from omni_stage import camera_transform

OBJECTS = {"ball": "Ball", "head": "Head", "shaft": "Shaft", "body": "Golfer"}


def compose(stage, plan):
    from pxr import Gf, UsdGeom

    move = build_scene(stage, plan)
    stage.SetTimeCodesPerSecond(240)
    stage.SetFramesPerSecond(240)
    for name, cam in plan["cameras"].items():
        lens = UsdGeom.Camera.Define(stage, "/World/" + name)
        aperture = 36.0
        lens.CreateHorizontalApertureAttr(aperture)
        lens.CreateVerticalApertureAttr(aperture * cam["height"] / cam["width"])
        lens.CreateFocalLengthAttr(aperture * cam["focal"] / cam["width"])
        lens.CreateClippingRangeAttr((0.01, 240.0))
        lens.CreateFStopAttr(0.0)
        lens.AddTransformOp().Set(Gf.Matrix4d(*camera_transform(cam).ravel()))
    hidden = [
        UsdGeom.Imageable(stage.GetPrimAtPath("/World/" + name))
        for name in ("Golfer", "Shaft", "Head", "Tee")
        if stage.GetPrimAtPath("/World/" + name)
    ]
    sky = stage.GetPrimAtPath("/World/Sky").GetAttribute("inputs:intensity")
    intensity = sky.Get()
    address = dict(plan["frames"][0][0], ball=[0, 0, 0.021335])
    move(address)
    for obj in hidden:
        obj.MakeInvisible()

    def sample(index):
        if index < plan["setup_frames"]:
            # Fixed mount and ball, fresh ray samples under a small smooth change in
            # fill light. No duplicated setup images or moving calibration targets.
            sky.Set(float(intensity * (1.0 + 0.012 * np.sin(2 * np.pi * index / 205))))
        else:
            if index == plan["setup_frames"]:
                sky.Set(intensity)
                for obj in hidden:
                    obj.MakeVisible()
            move(plan["frames"][index - plan["setup_frames"]][0])

    return sample


@contextmanager
def encoder(ffmpeg, dest, w, h):
    cmd = [
        ffmpeg,
        "-v",
        "error",
        "-nostdin",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgba",
        "-s",
        f"{w}x{h}",
        "-framerate",
        "240",
        "-i",
        "pipe:0",
        "-an",
        "-c:v",
        "libx264",
        "-threads",
        "3",
        "-preset",
        "veryfast",
        "-crf",
        "16",
        "-pix_fmt",
        "yuv420p",
        "-video_track_timescale",
        "24000",
        "-movflags",
        "+faststart",
        str(dest),
    ]
    with subprocess.Popen(cmd, stdin=subprocess.PIPE) as proc:
        try:
            yield proc.stdin
        finally:
            proc.stdin.close()
    if proc.returncode:
        raise RuntimeError(f"FFmpeg failed for {dest}")


def coverage(packet):
    # Count visible semantic pixels, retaining the ball footprint for timing QA.
    labels = packet["info"]["idToLabels"]
    ids = np.asarray(packet["data"])
    result = dict.fromkeys(OBJECTS, 0)
    for key, meta in labels.items():
        name = meta.get("class")
        if name in OBJECTS:
            mask = ids == int(key)
            count = int(np.count_nonzero(mask))
            result[name] += count
            if name == "ball" and count:
                y, x = np.nonzero(mask)
                result["ball_xy"] = [
                    round(float(x.mean()), 3),
                    round(float(y.mean()), 3),
                ]
    return result


def read(rep, app, products, settle):
    rep.orchestrator.step(rt_subframes=1, delta_time=0.0)
    for attempt in range(8):
        rep.orchestrator.step(
            rt_subframes=6 if settle or attempt else 1, delta_time=0.0
        )
        images = {}
        for name, (rgb, seg, w, h) in products.items():
            image = np.asarray(rgb.get_data())
            if (
                image.shape != (h, w, 4)
                or image.dtype != np.uint8
                or image[::32, ::32, :3].std() < 2
            ):
                break
            packet = seg.get_data()
            if not isinstance(packet, dict) or np.asarray(packet["data"]).size != h * w:
                break
            packet["data"] = np.asarray(packet["data"]).reshape(h, w)
            images[name] = (image, packet)
        if len(images) == len(products):
            return images
        for _ in range(4):
            app.update()
    raise RuntimeError(f"No usable 1080p RTX buffer for {name}, shape {image.shape}")


def render(app, stage, packet, args):
    import omni.replicator.core as rep
    from isaacsim.core.utils.semantics import add_labels

    start = time.monotonic()
    compressed = packet.read_bytes()
    plan = json.loads(gzip.decompress(compressed))
    folder = args.output / plan["id"]
    folder.mkdir(parents=True, exist_ok=False)
    sample = compose(stage, plan)
    for name, prim in OBJECTS.items():
        add_labels(stage.GetPrimAtPath("/World/" + prim), labels=[name])
    count = plan["setup_frames"]
    frames = count + len(plan["frames"])
    picks = (
        [
            0,
            1,
            count - 1,
            count,
            count + 120,
            count + 239,
            count + 240,
            count + 241,
            count + 264,
            frames - 1,
        ]
        if args.probe
        else range(frames)
    )
    receipts = []
    with ExitStack() as stack:
        products = {}
        pipes = {}
        for name, cam in plan["cameras"].items():
            w, h = cam["width"], cam["height"]
            rp = rep.create.render_product("/World/" + name, (w, h))
            stack.callback(rp.destroy)
            rgb = rep.AnnotatorRegistry.get_annotator("rgb")
            seg = rep.AnnotatorRegistry.get_annotator(
                "semantic_segmentation", init_params={"colorize": False}
            )
            for reader in (rgb, seg):
                reader.attach([rp])
                stack.callback(reader.detach, [rp])
            products[name] = (rgb, seg, w, h)
            pipes[name] = stack.enter_context(
                encoder(args.ffmpeg, folder / (name + ".mp4"), w, h)
            )
        for _ in range(90):
            app.update()
        for index in picks:
            sample(index)
            images = read(rep, app, products, index in (0, count))
            record = dict(frame=index)
            for name, (image, seg) in images.items():
                pipes[name].write(memoryview(np.ascontiguousarray(image)))
                if index >= count or index in (0, count - 1):
                    record[name] = coverage(seg)
                else:
                    record[name] = {}
                record[name]["sample"] = hashlib.blake2b(
                    image[::16, ::16, :3].tobytes(), digest_size=12
                ).hexdigest()
            receipts.append(record)
            if args.probe or index % 50 == 0:
                print(
                    "FRAME",
                    plan["id"],
                    index,
                    round(time.monotonic() - start, 2),
                    flush=True,
                )
    result = dict(
        id=plan["id"],
        fps=240,
        probe=args.probe,
        frames=receipts,
        renderer="PathTracing",
        spp=args.spp,
        shutter="sharp midpoint",
        seconds=time.monotonic() - start,
        packet_sha256=hashlib.sha256(compressed).hexdigest(),
    )
    (folder / "capture.json").write_text(json.dumps(result, allow_nan=False))
    print("DONE", plan["id"], round(result["seconds"], 2), flush=True)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("output", type=Path)
    p.add_argument("packets", type=Path, nargs="+")
    p.add_argument("--probe", action="store_true")
    p.add_argument("--spp", type=int, default=4)
    p.add_argument("--ffmpeg", default="ffmpeg")
    args = p.parse_args()
    if not 1 <= args.spp <= 128:
        p.error("Expected 1 to 128 samples per pixel")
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
        import carb.settings
        import omni.usd

        cfg = carb.settings.get_settings()
        cfg.set("/rtx/rendermode", "PathTracing")
        for key in ("spp", "totalSpp"):
            cfg.set("/rtx/pathtracing/" + key, args.spp)
        cfg.set("/rtx/pathtracing/optixDenoiser/enabled", True)
        cfg.set("/rtx/post/motionblur/enabled", False)
        cfg.set("/rtx/domeLight/visibleInPrimaryRay", True)
        ctx = omni.usd.get_context()
        for i, path in enumerate(args.packets):
            if i:
                ctx.new_stage()
                for _ in range(12):
                    app.update()
            render(app, ctx.get_stage(), path, args)
    except Exception:
        print(traceback.format_exc(), flush=True)
        raise
    finally:
        app.close()


if __name__ == "__main__":
    main()
