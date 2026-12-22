"""Run with Isaac Sim's python.sh on an RTX host using just the synthetic plan."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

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
    if plan.get("lie"):
        if __package__:
            from .omni_lie import apply_lie
        else:
            from omni_lie import apply_lie
        apply_lie(stage, plan)
    if plan.get("scan"):
        if __package__:
            from .omni_hands import attach_hands
            from .omni_scan import attach_scan
        else:
            from omni_hands import attach_hands
            from omni_scan import attach_scan
        scan = attach_scan(stage, plan)
        hands = attach_hands(stage, plan)

        def animate(pose, time=None):
            move_club(pose, time)
            scan(pose, time)
            hands(pose, time)

        return animate
    if "golfer" not in plan.get("scene", {}):
        return move_club
    if __package__:
        from .omni_golfer import attach_golfer
    else:
        from omni_golfer import attach_golfer
    move_player = attach_golfer(stage, plan)
    tailor = None
    if plan.get("tailored"):
        if __package__:
            from .omni_tailor import attach_tailor
        else:
            from omni_tailor import attach_tailor
        tailor = attach_tailor(stage, plan)
    apparel = None
    if plan.get("venue"):
        if __package__:
            from .omni_apparel import attach_apparel
            from .omni_venue import cloth_shader
        else:
            from omni_apparel import attach_apparel
            from omni_venue import cloth_shader
        apparel = attach_apparel(stage, plan)
        cloth_shader(stage, plan)
    hands = None
    if plan.get("smooth_grip"):
        if __package__:
            from .omni_hands import attach_hands
        else:
            from omni_hands import attach_hands
        hands = attach_hands(stage, plan)

    def update(pose, time=None):
        move_club(pose, time)
        move_player(pose, time)
        if tailor is not None:
            tailor(pose, time)
        if apparel is not None:
            apparel(pose, time)
        if hands is not None:
            hands(pose, time)

    return update


def save_sharp(folder, index, slot, image):
    """Write top-down 8-bit RGB samples in Kit without a dependency on OpenCV."""
    import struct
    import zlib

    def chunk(tag, payload):
        checksum = zlib.crc32(tag + payload)
        return (
            struct.pack(">I", len(payload))
            + tag
            + payload
            + struct.pack(">I", checksum)
        )

    if image.ndim != 3 or image.shape[2] != 3 or image.dtype != np.uint8:
        raise ValueError("Sharp render must be RGB8")
    h, w, _ = image.shape
    header = struct.pack(">2I5B", w, h, 8, 2, 0, 0, 0)
    scanlines = np.zeros((h, 1 + 3 * w), np.uint8)
    scanlines[:, 1:] = image.reshape(h, 3 * w)
    filename = folder / f"sharp-{index:03}-{slot:02}.png"
    with filename.open("xb") as stream:
        stream.write(bytes.fromhex("89504e470d0a1a0a"))
        stream.write(chunk(b"IHDR", header))
        stream.write(chunk(b"IDAT", zlib.compress(scanlines.tobytes(), 1)))
        stream.write(chunk(b"IEND", b""))


def capture(plan, output, app, sharp=False):
    if plan.get("review_only") or plan.get("scan"):
        raise ValueError("Visual comparisons cannot produce labeled training captures")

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

        def images(index, poses, coverage):
            for slot, (pose, rows) in enumerate(zip(poses, weights.T, strict=True)):
                update(pose)
                rep.orchestrator.step(rt_subframes=4, delta_time=0.0)
                image = np.asarray(rgb.get_data())
                if image.shape not in ((h, w, 3), (h, w, 4)):
                    raise ValueError(f"Unexpected RTX output {image.shape}")
                coverage += masks(seg.get_data(), (h, w)) * rows[:, None, None]
                if sharp:
                    save_sharp(output, index, slot, image[:, :, :3])
                yield image[:, :, :3]

        for index, poses in enumerate(plan["frames"]):
            coverage = np.zeros((h, w, 3), dtype=np.float32)
            frame = integrate(images(index, poses, coverage), weights)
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
    parser.add_argument(
        "--phone-samples",
        action="store_true",
        help="Keep the sharp RTX frames for offline phone processing",
    )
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
    if args.phone_samples and "phone" not in plan:
        parser.error("--phone-samples requires a fidelity plan")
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
        capture(plan, args.output, app, sharp=args.phone_samples)
        if args.phone_samples:
            (args.output / "plan.json").write_text(
                json.dumps(plan, allow_nan=False) + "\n"
            )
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
