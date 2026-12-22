"""Build a private visual comparison. No source pixels, identity or labels in plans."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import csv
import json
from pathlib import Path

import numpy as np

from vision.engine_video import read_events
from vision.omni_exposure import schedule
from vision.omni_hands import wrist_targets
from vision.omni_lens import native_capture
from vision.omni_mocap import load_track, match_timing, retarget
from vision.omni_pilot import pose_at
from vision.omni_scenes import assignments, prepare_scene
from vision.scene import Camera

# 120 fps through the takeaway, then every frame within 67 ms of impact.
# Stop before an indoor flight would require a wall interaction.
TICKS = [*range(72, 416, 2), *range(416, 449)]


def sample(swing, seconds):
    pose = dict(pose_at(swing, seconds), seconds=float(seconds))
    pose["socket"] = (swing.motion(seconds)[6:9] + swing.lift).tolist()
    joints, axes = swing.body(seconds)
    pose["elbows"] = [joints[s + "Elbow"].tolist() for s in ("left", "right")]
    pose["body"] = dict(
        joints={k: v.tolist() for k, v in joints.items() if k not in ("club", "grip")},
        axes=np.array(axes).tolist(),
    )
    return pose


def comparison(events, arc, manifest, device, *, timing=None):
    row = assignments(events)[71]
    if row["split"] != "train" or row["club"] != "7i":
        raise ValueError("Expected the screened 7-iron pilot row")
    row["scene"].update(
        environment="simulator", ground="mat", ball="orange", lighting="warm"
    )
    event = next(e for e in events if e["id"] == row["event"])
    plan, _, swing = prepare_scene(
        event,
        row,
        arc,
        8,
        fidelity=True,
        review=True,
        motion_profile="measured",
        fit_arms=True,
    )
    if plan["lie"]["variant"] != "original" or not plan["interaction"]["training_ok"]:
        raise ValueError("Expected a clear, flat impact surface")
    swing = retarget(swing, load_track(manifest))
    if timing is not None:
        swing = match_timing(swing, timing)
    camera, phone = device["camera"], device["phone"]
    offsets = np.array(device["timing"]["times_from_impact_s"])
    if offsets.shape != (16,) or not np.allclose(
        offsets, np.arange(-6, 10) / 240, atol=0.0005
    ):
        raise ValueError("Expected 16 frames near 240 fps centered at frame six")
    if (
        phone["fps"] != 240
        or phone["samples"] != 8
        or phone["readout_s"] != 0
        or not 0 < phone["exposure_s"] < 1 / 240
    ):
        raise ValueError("Expected a matched 240 fps device profile")
    for key in ("tailored", "venue"):
        del plan[key]
    plan.update(
        room=True,
        scan=True,
        smooth_grip=True,
        review_only=True,
        light="warm",
        camera=camera,
        phone=phone,
        exposure=phone["exposure_s"],
        readout=phone["readout_s"],
    )
    plan["scene"]["camera"].update(
        distance=-camera["eye"][0],
        lateral=camera["eye"][1],
        height=camera["eye"][2],
        focal=camera["focal"],
        exposure=plan["exposure"],
        readout=plan["readout"],
    )
    plan["scene"]["golfer"]["skin"] = [0.52, 0.28, 0.20]
    times, _ = schedule(camera["height"], plan["exposure"], plan["readout"], 8)
    plan["frames"] = [[sample(swing, t + dt) for dt in times] for t in offsets]
    action = dict(
        camera=camera,
        ticks=TICKS,
        poses=[sample(swing, (t - 432) / 240) for t in TICKS],
    )
    return plan, action


def inspections(plan, action):
    def view(ticks, eye, look, focal):
        cam = Camera(eye, look, focal)
        return dict(
            camera=dict(
                plan["camera"],
                eye=eye.tolist(),
                matrix=cam.matrix.tolist(),
                focal=focal,
            ),
            ticks=ticks,
            poses=[action["poses"][action["ticks"].index(t)] for t in ticks],
        )

    tick = 104
    address = action["poses"][action["ticks"].index(tick)]
    grip = wrist_targets(address, plan["length"]).mean(axis=0)
    yield "grip", view([tick], grip + [-0.31, 0.49, 0.075], grip, 1230)
    yield "front", view([tick, 432], grip + [0.3, 0.66, 0.02], grip, 1250)
    yield (
        "wide",
        view(
            [tick, 264, 336, 424, 432, 440, 448],
            np.array([-2.45, 0.24, 1.24]),
            np.array([0, -0.45, 1.05]),
            595,
        ),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ["events", "arc", "manifest", "device", "out"]:
        parser.add_argument(key, type=Path)
    parser.add_argument(
        "--timing",
        nargs=2,
        metavar=("SWINGS_CSV", "SHOT"),
        help="Apply one screened hand arc to the body and club clock",
    )
    args = parser.parse_args()
    timing = None
    if args.timing:
        filename, shot = args.timing
        with Path(filename).open(newline="", encoding="utf-8-sig") as f:
            matches = [r for r in csv.DictReader(f) if r["shot"] == shot]
        if len(matches) != 1:
            parser.error("Expected one matching shot")
        timing = matches[0]
    p, a = comparison(
        read_events(args.events),
        args.arc,
        args.manifest,
        json.loads(args.device.read_text()),
        timing=timing,
    )
    args.out.mkdir(exist_ok=True, parents=True)
    for name, obj in [
        ("shot", p),
        ("native", native_capture(p)),
        ("swing", a),
        *inspections(p, a),
    ]:
        (args.out / (name + ".json")).write_text(
            json.dumps(obj, separators=(",", ":"), allow_nan=False) + "\n"
        )


if __name__ == "__main__":
    main()
