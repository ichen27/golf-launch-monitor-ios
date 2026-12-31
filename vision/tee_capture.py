"""Isaac Sim capture of compact, calibrated strike zones at all three stations.

Place this file beside omni_stage, omni_equipment, omni_venue and maps inside
the capture package. Only render geometry is sent to the capture worker.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import time
from pathlib import Path

import numpy as np

if __package__:
    from .omni_stage import build_stage, camera_transform
    from .tee_registration import features
else:
    from omni_stage import build_stage, camera_transform
    from tee_registration import features

VIEWS = ("behind", "trail", "lead")
COLORS = {
    "white": (0.86, 0.86, 0.82),
    "yellow": (0.94, 0.92, 0.022),
    "orange": (1.0, 0.22, 0.012),
}


def control(pose, anchor, offset):
    """Companion practice pass with a displaced club and a stationary ball."""
    out = dict(pose, ball=anchor["ball"], spin=anchor["spin"])
    for key in ("head", "socket"):
        if key in out:
            out[key] = (np.asarray(out[key]) + [0, offset, 0.030]).tolist()
    return out


def scene(stage, plan):
    from pxr import Gf, UsdGeom, UsdLux

    move = build_stage(stage, plan)
    tee = UsdGeom.Cylinder.Get(stage, "/World/Tee")
    sky = UsdLux.DomeLight.Get(stage, "/World/Sky").GetIntensityAttr()
    gain = float(sky.Get()) * 850
    color = stage.GetPrimAtPath("/World/Looks/Cover/Surface").GetAttribute(
        "inputs:diffuseColor"
    )
    cameras = {}
    for v in VIEWS:
        cam = UsdGeom.Camera.Define(stage, "/World/" + v)
        cam.CreateHorizontalApertureAttr(36.0)
        cam.CreateVerticalApertureAttr(36.0)
        cam.CreateClippingRangeAttr(Gf.Vec2f(0.04, 500.0))
        cam.CreateFStopAttr(0.0)
        cameras[v] = (cam, cam.AddTransformOp())

    def reset(shot):
        h = shot["tee_mm"] / 1000
        if (
            not 0 <= h <= 0.102
            or abs(shot["frames"][0]["ball"][2] - 0.021335 - h) > 1e-7
        ):
            raise ValueError("Inconsistent visible clearance")
        tee.GetHeightAttr().Set(max(h, 0.0001))
        tee.GetPrim().GetAttribute("xformOp:translate").Set(Gf.Vec3d(0.0, 0.0, h / 2))
        tee.GetVisibilityAttr().Set("inherited" if h else "invisible")
        sky.Set(gain * shot["light"])
        color.Set(Gf.Vec3f(*COLORS[shot["ball"]]))
        for v, c in shot["cameras"].items():
            cam, op = cameras[v]
            cam.CreateFocalLengthAttr(36 * c["focal"] / c["width"])
            op.Set(Gf.Matrix4d(*camera_transform(c).ravel()))
        move(shot["frames"][0])

    return reset, move


def capture(app, stage, src, dest):
    import omni.replicator.core as rep

    start = time.monotonic()
    data = json.loads(src.read_text())
    reset, move = scene(stage, data["plan"])
    reset(data["shots"][0])
    products = []
    ids = []
    recording = []
    try:
        for view in VIEWS:
            product = rep.create.render_product("/World/" + view, (192, 192))
            rgb = rep.AnnotatorRegistry.get_annotator("rgb")
            rgb.attach([product])
            products.append((product, rgb))
        for _ in range(25):
            app.update()
        for i, shot in enumerate(data["shots"]):
            reset(shot)
            frames = shot["frames"]
            streams = {}
            # Alternate presentation order independently of split membership.
            for miss in [True, False] if int(shot["id"], 16) % 2 else [False, True]:
                current = []
                for j, frame in enumerate(frames):
                    pose = (
                        control(frame, frames[0], shot["miss_offset"])
                        if miss
                        else frame
                    )
                    move(pose)
                    rep.orchestrator.step(
                        rt_subframes=2 if not j else 1, delta_time=0.0
                    )
                    for attempt in range(30 if not i and not j else 5):
                        rep.orchestrator.step(
                            rt_subframes=6 if (not i and not j) or attempt else 1,
                            delta_time=0.0,
                        )
                        imgs = [np.asarray(rgb.get_data()) for _, rgb in products]
                        if all(
                            x.ndim == 3
                            and x.shape[:2] == (192, 192)
                            and x.shape[2] >= 3
                            and x.dtype == np.uint8
                            and x[::6, ::6, :3].std() > 2
                            for x in imgs
                        ):
                            break
                        app.update()
                    else:
                        raise RuntimeError(
                            "Render product did not return three valid RGB buffers"
                        )
                    current.append(np.stack([x[:, :, :3] for x in imgs]))
                streams[miss] = np.stack(current)
            recording.append(np.stack([streams[False], streams[True]]))
            ids.append(shot["id"])
            if i % 4 == 0:
                print(
                    "FRAME", src.stem, i, round(time.monotonic() - start, 1), flush=True
                )
    finally:
        for product, rgb in products:
            rgb.detach([product])
            product.destroy()
    tmp = dest / (src.stem + ".pending")
    with tmp.open("wb") as f:
        np.savez(f, pixels=np.stack(recording), ids=np.array(ids))
    features(tmp, dest / (src.stem + "-features.npz"))
    tmp.rename(dest / (src.stem + ".npz"))
    print("DONE", src.stem, len(ids), round(time.monotonic() - start, 1), flush=True)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--spp", type=int, default=4)
    a = p.parse_args()
    from isaacsim import SimulationApp

    app = SimulationApp(
        dict(
            headless=True,
            width=192,
            height=192,
            renderer="PathTracing",
            samples_per_pixel_per_frame=a.spp,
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
        for name in ("spp", "totalSpp"):
            cfg.set("/rtx/pathtracing/" + name, a.spp)
        cfg.set("/rtx/pathtracing/optixDenoiser/enabled", True)
        cfg.set("/rtx/post/motionblur/enabled", False)
        ctx = omni.usd.get_context()
        files = sorted(a.root.glob("club??.json"))
        if len(files) != 39:
            raise ValueError("Incomplete bag")
        for i, src in enumerate(files):
            if (a.out / (src.stem + ".npz")).exists():
                continue
            if i:
                ctx.new_stage()
                for _ in range(12):
                    app.update()
            capture(app, ctx.get_stage(), src, a.out)
        report = dict(
            renderer=cfg.get("/rtx/rendermode"),
            spp=cfg.get("/rtx/pathtracing/spp"),
            panels=len(files),
            views=VIEWS,
            fps=240,
        )
        (a.out / "complete.json").write_text(json.dumps(report))
    finally:
        app.close()


if __name__ == "__main__":
    main()
