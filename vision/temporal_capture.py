"""Render physical poses for chronological replay. Requires Isaac Sim on RTX."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import time
from pathlib import Path

import numpy as np

if __package__:
    from .tee_capture import VIEWS, scene
else:
    from tee_capture import VIEWS, scene


def read(rep, products, settle):
    for retry in range(8):
        rep.orchestrator.step(rt_subframes=6 if retry or settle else 2, delta_time=0.0)
        images = [np.asarray(reader.get_data()) for _, reader in products]
        if all(
            rgb.ndim == 3
            and rgb.shape[:2] == (192, 192)
            and rgb.shape[2] >= 3
            and rgb.dtype == np.uint8
            and rgb[::8, ::8, :3].std() > 2
            for rgb in images
        ):
            return np.stack([rgb[:, :, :3] for rgb in images])
    raise RuntimeError("Incomplete or blank RTX camera products")


def capture(app, stage, source, out):
    import omni.replicator.core as rep

    start = time.monotonic()
    data = json.loads(source.read_text())
    reset, move = scene(stage, data["plan"])
    reset(data["shots"][0])
    products = []
    panel = []
    ids = []
    try:
        for view in VIEWS:
            product = rep.create.render_product("/World/" + view, (192, 192))
            reader = rep.AnnotatorRegistry.get_annotator("rgb")
            reader.attach([product])
            products.append((product, reader))
        for _ in range(24):
            app.update()
        for i, shot in enumerate(data["shots"]):
            reset(shot)
            poses = []
            for j, frame in enumerate(shot["frames"]):
                move(frame)
                if j == 0:
                    rep.orchestrator.step(rt_subframes=3, delta_time=0.0)
                rgb = read(rep, products, j == 0)
                if i == 0 and j in (1, 4, 18):
                    # A delayed GPU buffer can move contact one timestamp.
                    # Compare a second observation before changing the pose.
                    same = read(rep, products, False)
                    d = np.abs(rgb.astype("i2") - same).mean((1, 2, 3))
                    print("REPEAT", source.stem, j, d.tolist(), flush=True)
                    if np.max(d) > 12:
                        raise RuntimeError("Unsettled render product")
                poses.append(rgb)
            panel.append(np.stack(poses))
            ids.append(shot["id"])
            if i % 5 == 0:
                print(
                    "SHOT",
                    source.stem,
                    i,
                    round(time.monotonic() - start, 1),
                    flush=True,
                )
    finally:
        for product, reader in products:
            reader.detach([product])
            product.destroy()
    tmp = out / (source.stem + ".pending")
    with tmp.open("wb") as f:
        np.savez(f, pixels=np.stack(panel), ids=np.array(ids))
    tmp.rename(out / (source.stem + ".npz"))
    print("DONE", source.stem, len(ids), round(time.monotonic() - start, 1), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--spp", type=int, default=4)
    args = parser.parse_args()
    from isaacsim import SimulationApp

    app = SimulationApp(
        dict(
            headless=True,
            width=192,
            height=192,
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
        for attr in ("spp", "totalSpp"):
            cfg.set("/rtx/pathtracing/" + attr, args.spp)
        cfg.set("/rtx/pathtracing/optixDenoiser/enabled", True)
        cfg.set("/rtx/post/motionblur/enabled", False)
        ctx = omni.usd.get_context()
        files = sorted(args.root.glob("club??.json"))
        if len(files) != 39:
            raise ValueError("Incomplete club inventory")
        for i, src in enumerate(files):
            if (args.out / (src.stem + ".npz")).exists():
                continue
            if i:
                ctx.new_stage()
                for _ in range(12):
                    app.update()
            capture(app, ctx.get_stage(), src, args.out)
        summary = dict(
            renderer=cfg.get("/rtx/rendermode"),
            spp=cfg.get("/rtx/pathtracing/spp"),
            panels=len(files),
            views=VIEWS,
            fps=240,
        )
        (args.out / "complete.json").write_text(json.dumps(summary))
    finally:
        app.close()


if __name__ == "__main__":
    main()
