"""Prepare matched, synthetic impact bursts for Dimple and Omniverse."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from copy import copy
from pathlib import Path

import numpy as np

from vision.engine_video import (
    EngineSwing,
    Sensor,
    club_name,
    digest,
    event_tee,
    read_events,
    scan_projection,
    synthetic_profile,
)
from vision.omni_exposure import integrate, schedule
from vision.shot_matrix import CLUBS

FPS = 240
SEED = 17012
OFFSETS = range(-6, 10)
FIELDS = ("ball", "spin", "head", "face", "shaft")


def pose_at(swing, seconds):
    return {k: x.tolist() for k, x in zip(FIELDS, swing.pose(seconds), strict=True)}


def prepare(
    event, *, miss=False, light="day", readout=0.0025, exposure=0.001, samples=16
):
    """The transport file contains poses only. Keep event metadata and labels local."""
    if event["split"] != "train" or light not in ("day", "warm"):
        raise ValueError("Use a synthetic training event and day or warm light")
    if not (
        0 < exposure <= 1 / FPS and abs(readout) <= 1 / FPS and 1 <= samples <= 128
    ):
        raise ValueError("Timing or sample count outside the 240 fps pilot range")
    club = club_name(event["club"])
    if club not in ("Driver", "7i"):
        raise ValueError("Pilot geometry supports Driver and 7 iron")
    cal = synthetic_profile().calibration
    declared = event_tee(event)
    default = 0.035 if club == "Driver" else 0.0
    cal.update(tee=default if declared is None else declared, readout=readout)
    cam = Sensor(cal)
    cam.width //= 2
    cam.height //= 2
    cam.focal /= 2
    swing = EngineSwing(event, SEED, cal["tee"], miss)
    times, _ = schedule(cam.height, exposure, readout, samples)
    if (
        not miss
        and swing.route[-1, 0] < max(OFFSETS) / FPS + (abs(readout) + exposure) / 2
    ):
        raise ValueError("Engine path ends before the final exposure")
    camera = dict(
        eye=cam.eye.tolist(),
        matrix=cam.matrix.tolist(),
        width=cam.width,
        height=cam.height,
        focal=cam.focal,
    )
    plan = dict(
        version=1,
        camera=camera,
        club=club,
        length=CLUBS[club].length,
        tee=cal["tee"],
        light=light,
        fps=FPS,
        readout=readout,
        exposure=exposure,
        samples=samples,
        frames=[],
    )
    labels = []
    for i in OFFSETS:
        t = i / FPS
        plan["frames"].append([pose_at(swing, t + dt) for dt in times])
        labels.append(
            dict(
                seconds=t,
                ballXYDiameter=scan_projection(cam, swing, t).tolist(),
                clubFaceOriginXY=scan_projection(cam, swing, t, pose_index=2)[
                    :2
                ].tolist(),
            )
        )
    answers = dict(
        planHash=digest(plan),
        event=event["id"],
        family=event.get("family", event["id"]),
        split="train",
        control=miss,
        frames=labels,
        delivery=None if miss else event["delivery"],
        launch=None if miss else event["launch"],
    )
    return plan, answers, cam, swing


def export_usd(plan, path):
    from pxr import Usd

    from vision.omni_render import build_scene

    stage = Usd.Stage.CreateNew(str(path))
    stage.SetFramesPerSecond(FPS)
    stage.SetTimeCodesPerSecond(FPS)
    stage.SetStartTimeCode(0)
    stage.SetEndTimeCode(len(plan["frames"]) - 1)
    update = build_scene(stage, plan)
    offsets, _ = schedule(
        plan["camera"]["height"], plan["exposure"], plan["readout"], plan["samples"]
    )
    update(plan["frames"][0][0])
    for i, poses in enumerate(plan["frames"]):
        for dt, pose in zip(offsets, poses, strict=True):
            update(pose, time=i + dt * FPS)
    stage.GetRootLayer().Save()


def baseline(plan, cam, swing):
    from vision.color_scenes import appearance
    from vision.scene import Renderer

    renderer = Renderer(cam.width, cam.height, detailed=True)
    appearance(renderer, "white", plan["light"], np.random.default_rng(SEED))
    renderer.program["shaftLength"].value = plan["length"]
    renderer.program["woodScale"].value = 1.0
    renderer.program["markerCount"].value = 0
    # Match the RTX temporal sampling grid exactly. Apply the row exposure
    # once on the CPU instead of a second time in optics.frag.
    offsets, weights = schedule(
        cam.height, plan["exposure"], plan["readout"], plan["samples"]
    )
    sharp = copy(cam)
    sharp.readout = 0.0
    for frame in OFFSETS:
        images = (
            renderer.frame(
                sharp, swing, frame / FPS + dt, True, SEED, 0.0, 1, marking=4
            )[0]
            for dt in offsets
        )
        yield integrate(images, weights)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("events", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--index", type=int, default=0)
    parser.add_argument("--miss", action="store_true")
    parser.add_argument("--light", choices=("day", "warm"), default="day")
    parser.add_argument("--exposure-ms", type=float, default=1.0)
    parser.add_argument("--readout-ms", type=float, default=2.5)
    parser.add_argument("--samples", type=int, default=16)
    parser.add_argument("--usd", action="store_true")
    parser.add_argument("--baseline", action="store_true")
    args = parser.parse_args()
    events = read_events(args.events)
    if not 0 <= args.index < len(events):
        parser.error("event index out of range")
    plan, answers, cam, swing = prepare(
        events[args.index],
        miss=args.miss,
        light=args.light,
        readout=args.readout_ms / 1000,
        exposure=args.exposure_ms / 1000,
        samples=args.samples,
    )
    root = args.output
    root.mkdir(parents=True, exist_ok=False)
    (root / "plan.json").write_text(json.dumps(plan, allow_nan=False))
    (root / "answers.json").write_text(
        json.dumps(answers, allow_nan=False, indent=2) + "\n"
    )
    if args.usd:
        export_usd(plan, root / "impact.usdc")
    if args.baseline:
        np.save(
            root / "baseline.npy",
            np.stack(list(baseline(plan, cam, swing))),
            allow_pickle=False,
        )
    print(
        f"{len(plan['frames'])} frames, {plan['samples']} samples each, plan {answers['planHash']}"
    )


if __name__ == "__main__":
    main()
