"""Run with Isaac Sim's python.sh on an RTX host using just the synthetic plan."""

import argparse
import hashlib
import json
import time
from pathlib import Path

import numpy as np

if __package__:
    from .omni_exposure import integrate, schedule
    from .omni_stage import build_stage
else:
    from omni_exposure import integrate, schedule
    from omni_stage import build_stage

CLASSES = ("ball", "head", "shaft")


def plan_hash(plan):
    """Mirror engine_video.digest(plan) without installing Dimple on the GPU."""
    payload = json.dumps([plan], sort_keys=True, allow_nan=False, separators=(",", ":"))
    return hashlib.sha256(payload.encode()).hexdigest()


def masks(packet, shape):
    """Do not assume semantic IDs are stable between frames or Kit releases."""
    labels = packet["info"]["idToLabels"]
    ids = np.asarray(packet["data"]).reshape(shape)
    result = np.zeros((*shape, len(CLASSES)), dtype=np.uint8)
    for key, values in labels.items():
        label = values.get("class")
        if label in CLASSES:
            result[:, :, CLASSES.index(label)][ids == int(key)] = 1
    return result


def build_scene(stage, plan):
    """Keep the original three-file render package usable for club-only scenes."""
    move_club = build_stage(stage, plan)
    if "golfer" not in plan.get("scene", {}):
        return move_club
    if __package__:
        from .omni_golfer import attach_golfer
    else:
        from omni_golfer import attach_golfer
    move_player = attach_golfer(stage, plan)

    def update(pose, time=None):
        move_club(pose, time)
        move_player(pose, time)

    return update


def capture(plan, output, app):
    import omni.replicator.core as rep
    import omni.usd
    from isaacsim.core.utils.semantics import add_labels

    stage = omni.usd.get_context().get_stage()
    update = build_scene(stage, plan)
    for name in CLASSES:
        add_labels(
            stage.GetPrimAtPath("/World/" + name.title()),
            labels=[name],
        )
    update(plan["frames"][0][0])
    camera = plan["camera"]
    h, w = camera["height"], camera["width"]
    _, weights = schedule(h, plan["exposure"], plan["readout"], plan["samples"])
    rp = rep.create.render_product("/World/Camera", (w, h))
    rgb = rep.AnnotatorRegistry.get_annotator("rgb")
    seg = rep.AnnotatorRegistry.get_annotator(
        "semantic_segmentation", init_params={"colorize": False}
    )
    rgb.attach([rp])
    seg.attach([rp])
    try:
        for _ in range(80):
            app.update()
        rep.orchestrator.step(rt_subframes=12, delta_time=0.0)

        def images(poses, coverage):
            for pose, rows in zip(poses, weights.T, strict=True):
                update(pose)
                rep.orchestrator.step(rt_subframes=4, delta_time=0.0)
                image = np.asarray(rgb.get_data())
                if image.shape not in ((h, w, 3), (h, w, 4)):
                    raise ValueError(f"Unexpected RTX output {image.shape}")
                coverage += masks(seg.get_data(), (h, w)) * rows[:, None, None]
                yield image[:, :, :3]

        for index, poses in enumerate(plan["frames"]):
            coverage = np.zeros((h, w, 3), dtype=np.float32)
            frame = integrate(images(poses, coverage), weights)
            np.savez_compressed(
                output / f"{index:03d}.npz",
                rgb=frame,
                coverage=np.rint(255 * coverage).clip(0, 255).astype(np.uint8),
            )
            print(
                f"Frame {index} RGB mean {frame.mean():.1f}, visible pixels {coverage.sum(axis=(0, 1))}",
                flush=True,
            )
    finally:
        rgb.detach([rp])
        seg.detach([rp])
        rp.destroy()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("plan", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    plan = json.loads(args.plan.read_text())
    if (
        plan["version"] != 1
        or plan["fps"] != 240
        or len(plan["frames"]) != 16
        or not 1 <= plan["samples"] <= 128
        or (plan["camera"]["width"], plan["camera"]["height"]) != (960, 540)
    ):
        parser.error("Expected a Dimple 960x540 impact plan")
    key = plan_hash(plan)
    args.output.mkdir(parents=True, exist_ok=False)
    from isaacsim import SimulationApp

    start = time.monotonic()
    app = SimulationApp(
        dict(
            headless=True,
            width=960,
            height=540,
            renderer="RayTracedLighting",
            multi_gpu=False,
            anti_aliasing=0,
            extra_args=["--/rtx/post/motionblur/enabled=false"],
        )
    )
    try:
        capture(plan, args.output, app)
        summary = dict(
            planHash=key,
            frames=len(plan["frames"]),
            classes=CLASSES,
            seconds=time.monotonic() - start,
        )
        (args.output / "complete.json").write_text(json.dumps(summary, indent=2) + "\n")
    finally:
        app.close()


if __name__ == "__main__":
    main()
