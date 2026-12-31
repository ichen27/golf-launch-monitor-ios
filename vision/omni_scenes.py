"""Design separate synthetic scene families and prepare individual OpenUSD captures."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import random
from collections import Counter
from pathlib import Path

import numpy as np

from vision.engine_video import (
    club_name,
    digest,
    event_tee,
    read_events,
    scan_projection,
)
from vision.measurement_splits import check
from vision.omni_equipment import tee_height
from vision.omni_exposure import schedule
from vision.omni_pilot import FPS, OFFSETS, export_usd, pose_at
from vision.scene import Camera
from vision.shot_matrix import ENGINE_CLUBS
from vision.whole_motion import WholeSwing, ease

ENVIRONMENTS = ("course", "range", "simulator")
BALLS = ("white", "yellow", "orange", "pink")
FINISHES = ("chrome", "satin", "black")
SPLITS = {"train": 144, "dev": 36, "test": 36}
SHIRTS = (
    (0.024, 0.13, 0.20),
    (0.58, 0.62, 0.59),
    (0.23, 0.034, 0.055),
    (0.068, 0.29, 0.22),
)
SKINS = (
    (0.18, 0.073, 0.038),
    (0.48, 0.23, 0.135),
    (0.73, 0.41, 0.285),
    (0.31, 0.138, 0.071),
)
PANTS = ((0.04, 0.04, 0.055), (0.36, 0.27, 0.16), (0.105, 0.13, 0.15))


def design(event, environment, seed):
    """Assumptions for appearance. A spray effect cannot supply impact labels."""
    rng = random.Random(seed)
    club = club_name(event["club"])
    family = ENGINE_CLUBS[club].family
    descending = event["delivery"]["attack"] < -1.5
    ground = "mat"
    debris = "none"
    if environment == "course":
        if family == "driver":
            ground = "tee-grass"
        elif (
            family == "wedge"
            and descending
            and event["shape"] in ("Heavy", "Chip", "Partial")
            and rng.random() < 0.5
        ):
            ground, debris = "sand", "sand-splash"
        else:
            ground = rng.choice(("fairway", "fairway", "rough"))
            if (
                descending
                and family in ("iron", "wedge")
                and (event["shape"] == "Heavy" or rng.random() < 0.52)
            ):
                debris = "divot"
    elif environment == "range":
        ground = rng.choice(("tee-grass", "mat", "mat"))
    elif environment != "simulator":
        raise ValueError("Unknown environment")
    indoor = environment == "simulator"
    # Exploratory 7-iron variation only. Keep the environment RNG independent.
    motion = random.Random(seed + 713856)
    seven = club == "7i"
    lie = {"tee_mm": event["teeMM"]} if event_tee(event) is not None else {}
    return dict(
        **lie,
        seed=seed,
        environment=environment,
        ground=ground,
        disturbance=debris,
        lighting=rng.choice(
            ("cool-led", "warm-led") if indoor else ("sun", "low-sun", "overcast")
        ),
        ball=rng.choice(BALLS),
        finish=rng.choice(FINISHES),
        golfer=dict(
            shirt=list(rng.choice(SHIRTS)),
            skin=list(rng.choice(SKINS)),
            trousers=list(rng.choice(PANTS)),
            stature=round(rng.uniform(1.62, 1.91), 3),
            tempo=round(rng.uniform(0.86, 1.14), 3),
            transition_delay=round(motion.uniform(0.015, 0.22), 3) if seven else 0,
            grip_drop=round(motion.uniform(0, 0.24), 3) if seven else 0,
        ),
        camera=dict(
            distance=round(rng.uniform(3.45, 4.35), 3),
            lateral=round(rng.uniform(-0.45, 1.10), 3),
            height=round(rng.uniform(0.87, 1.23), 3),
            focal=rng.randint(587, 720),
            readout=rng.choice((0.0015, 0.0025, 0.0033)),
            exposure=rng.choice((0.0005, 0.001, 0.0016)),
        ),
    )


def assignments(events):
    """Keep each control paired with its own strike, including appearance and camera."""
    if Counter(e["split"] for e in events) != SPLITS:
        raise ValueError("Expected the complete omni_events.mjs roster")
    rows = []
    for k, (split, count) in enumerate(SPLITS.items()):
        group = sorted(
            (e for e in events if e["split"] == split), key=lambda e: e["index"]
        )
        rng = random.Random(5391 + k)
        rooms = list(ENVIRONMENTS) * (count // 3)
        rng.shuffle(rooms)
        # Pair one in six per environment so the venue cannot predict a miss.
        paired = set()
        for room in ENVIRONMENTS:
            pool = [i for i, r in enumerate(rooms) if r == room]
            paired.update(rng.sample(pool, len(pool) // 6))
        for i, (event, env) in enumerate(zip(group, rooms, strict=True)):
            seed = 14_000_000 + k * 1000 + i
            spec = design(event, env, seed)
            for miss in (False, True) if i in paired else (False,):
                row = dict(
                    event=event["id"],
                    family=event.get("family", event["id"]),
                    split=split,
                    club=club_name(event["club"]),
                    shape=event["shape"],
                    control=miss,
                    scene=dict(spec, disturbance="none") if miss else spec,
                )
                rows.append(row)
    check([inventory(row) for row in rows])
    return rows


def inventory(row):
    """Projected render inventory only. File hashes are required after capture."""
    return dict(
        dataset="omni-scenes",
        version="1",
        event_id=row["event"],
        family_id=row["family"],
        split=row["split"],
        seed=row["scene"]["seed"],
        modality="rendered",
        view="behind",
        variant="miss" if row["control"] else "strike",
    )


class SceneSwing(WholeSwing):
    """For a practice swing move the grip, hosel and head together past the ball."""

    delay = drop = 0.0

    def source_time(self, t):
        # Run the transition earlier, leaving the last 45 ms untouched.
        # Max derivative of smoothstep is 1.5. With <=220 ms extra time,
        # the source clock always advances, even in the longest transition.
        return t + self.delay * ease(-t, 0.045, 0.21 + self.delay)

    def motion(self, t):
        u = self.source_time(t)
        m = super().motion(u)
        if self.drop and u < -0.045:
            # Lower hands, hosel and head as one rigid unit at the top.
            # The vertical displacement fades to zero at address and delivery.
            lift = ease(m[2] - self.address_z, 0.05, 0.83)
            m[2:9:3] -= self.drop * lift * ease(-u, 0.045, 0.19)
        if hasattr(self, "specification"):
            # The narrower hybrid crown places its socket closer to the face
            # center. Keep the head motion and the entire hand pair together.
            if self.equipment_club.endswith("H"):
                m[6:9] += np.cross(m[15:18], m[12:15]) * 0.011
            m[:3] = m[6:9] + (self.grip_length - 0.1) * m[9:12]
        if self.miss:
            m[:9].reshape(3, 3)[:, 1] -= 0.16
        return m

    def pose(self, t):
        ball, spin, *club = super().pose(t)
        if self.miss:
            return self.origin.copy(), self.texture.copy(), *club
        return ball, spin, *club


def setup(event, row, arc):
    spec = row["scene"]
    if (row["event"], row["split"], row["club"], row["family"]) != (
        event["id"],
        event["split"],
        club_name(event["club"]),
        event.get("family", event["id"]),
    ):
        raise ValueError("Scene and engine event mismatch")
    declared = event_tee(event)
    if declared is not None:
        if "tee_mm" not in spec or tee_height(row["club"], spec) != declared:
            raise ValueError("Scene and engine tee height mismatch")
    elif "tee_mm" in spec:
        event = dict(event, teeMM=spec["tee_mm"])
    if (
        "club" in event["delivery"]
        and club_name(event["delivery"]["club"]) != row["club"]
    ):
        raise ValueError("Scene and delivery club mismatch")
    style = spec["golfer"]
    swing = SceneSwing(
        event, arc, seed=spec["seed"], stature=style["stature"], tempo=style["tempo"]
    )
    swing.miss = row["control"]
    swing.address_z = swing.motion(-1.8)[2]
    swing.delay, swing.drop = style["transition_delay"], style["grip_drop"]
    if not (0 <= swing.delay <= 0.22 and 0 <= swing.drop <= 0.24):
        raise ValueError("Movement variation outside the 7-iron experiment")
    if row["club"] != "7i" and (swing.delay or swing.drop):
        raise ValueError("Movement variation requires a 7 iron")
    lens = spec["camera"]
    cam = Camera(
        np.array([-lens["distance"], lens["lateral"], lens["height"]]),
        np.array([0.0, -0.46, 0.91]),
        lens["focal"],
        readout=lens["readout"],
    )
    return swing, cam


def sample(swing, t, style):
    from vision.omni_golfer import sample_golfer

    pose = dict(
        pose_at(swing, t), seconds=float(t), golfer=sample_golfer(swing, t, style)
    )
    if hasattr(swing, "specification"):
        pose["socket"] = (swing.motion(t)[6:9] + swing.lift).tolist()
    return pose


def prepare_scene(
    event,
    row,
    arc,
    samples=16,
    *,
    fidelity=False,
    motion_profile=None,
    fit_arms=False,
    review=False,
):
    if type(samples) is not int or not 1 <= samples <= 128:
        raise ValueError("Expected 1–128 subframes per frame")
    if review and not fidelity:
        raise ValueError("Review requires fidelity")
    if fit_arms and not motion_profile and not review:
        raise ValueError("Reach fit requires a 7-iron motion profile")
    if motion_profile and not fidelity:
        raise ValueError("Set fidelity for motion profiles")
    if fidelity:
        from copy import deepcopy
        from dataclasses import asdict

        from vision.omni_contact import make_interaction
        from vision.omni_equipment import equip
        from vision.omni_motion import wrap_swing
        from vision.omni_phone import PhoneProfile

        row = deepcopy(row)
        lens = row["scene"]["camera"]
        if review:
            from vision.omni_lens import matched_profile

            profile = matched_profile(samples=samples)
            lens.update(
                focal=profile.focal_px,
                exposure=profile.exposure_s,
                readout=profile.readout_s,
            )
        else:
            lens.update(focal=677.27272727, exposure=0.000999, readout=0.0025)
    swing, cam = setup(event, row, arc)
    spec = row["scene"]
    lens = spec["camera"]
    times, _ = schedule(cam.height, lens["exposure"], cam.readout, samples)
    plan = dict(
        version=1,
        scene=spec,
        club=row["club"],
        length=swing.grip_length,
        tee=swing.tee,
        camera=dict(
            eye=cam.eye.tolist(),
            matrix=cam.matrix.tolist(),
            width=cam.width,
            height=cam.height,
            focal=cam.focal,
        ),
        light="warm" if spec["lighting"] in ("low-sun", "warm-led") else "day",
        fps=FPS,
        readout=cam.readout,
        exposure=lens["exposure"],
        samples=samples,
        frames=[],
    )
    if fidelity:
        plan["equipment"] = equip(swing, row["club"])
        plan["length"] = swing.grip_length
        if motion_profile and row["club"] != "7i":
            raise ValueError("Body reference is restricted to 7 irons")
        swing = wrap_swing(swing, motion_profile)
        if review:
            from vision.omni_lie import fit_lie

            swing, plan["lie"], plan["interaction"] = fit_lie(swing, row)
            plan["tailored"] = True
        else:
            plan["interaction"] = make_interaction(swing, row)
        if fit_arms:
            from vision.omni_motion import fit_reach

            swing = fit_reach(swing)
            plan["fit_reach"] = True
        plan["motion_profile"] = motion_profile
        spec["disturbance"] = plan["interaction"]["kind"]
        plan["venue"] = "photographic-v1"
        plan["phone"] = asdict(
            profile
            if review
            else PhoneProfile(
                width=cam.width,
                height=cam.height,
                focal_px=cam.focal,
                exposure_s=plan["exposure"],
                readout_s=cam.readout,
                samples=samples,
                iso=3432,
                observation_count=14,
            )
        )
    labels = []
    for frame in OFFSETS:
        t = frame / FPS
        plan["frames"].append([sample(swing, t + dt, spec["golfer"]) for dt in times])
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
        event=row["event"],
        family=row["family"],
        split=row["split"],
        control=row["control"],
        frames=labels,
        delivery=None if row["control"] else event["delivery"],
        launch=None if row["control"] else event["launch"],
    )
    return plan, answers, swing


def inspection_motion(plan, swing):
    """Generate 30 Hz inspection poses, switching to 240 Hz around impact."""
    camera = plan["camera"]
    wide = Camera(np.array(camera["eye"]), np.array([0, -0.46, 1.10]), camera["focal"])
    ticks = [*range(80, 416, 8), *range(416, 449), *range(456, 681, 8)]
    return dict(
        camera=dict(camera, matrix=wide.matrix.tolist()),
        ticks=ticks,
        poses=[
            sample(swing, (tick - 432) / FPS, plan["scene"]["golfer"]) for tick in ticks
        ],
    )


def export_motion(plan, swing, path):
    """Longer animation for inspection only. Add dense keys around contact."""
    from pxr import Usd

    from vision.omni_render import build_scene

    stage = Usd.Stage.CreateNew(str(path))
    stage.SetFramesPerSecond(FPS)
    stage.SetTimeCodesPerSecond(FPS)
    stage.SetStartTimeCode(0)
    stage.SetEndTimeCode(720)
    # Tilt up slightly to include the club at the top. This camera is for
    # inspection only. Never reuse the impact camera's labels for it.
    camera = plan["camera"]
    wide = Camera(np.array(camera["eye"]), np.array([0, -0.46, 1.10]), camera["focal"])
    update = build_scene(
        stage, dict(plan, camera=dict(camera, matrix=wide.matrix.tolist()))
    )
    update(sample(swing, -1.8, plan["scene"]["golfer"]))
    for i in sorted(set(range(0, 721, 4)).union(range(420, 445))):
        pose = sample(swing, (i - 432) / FPS, plan["scene"]["golfer"])
        update(pose, time=i)
    if plan.get("smooth_grip"):
        from vision.omni_mocap import rigid_playback

        rigid_playback(stage)
    stage.GetRootLayer().Save()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("events", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--row", type=int)
    parser.add_argument("--arc", type=Path)
    parser.add_argument("--samples", type=int, default=16)
    parser.add_argument("--usd", action="store_true")
    parser.add_argument("--motion", action="store_true")
    parser.add_argument("--fidelity", action="store_true")
    parser.add_argument("--fit-reach", action="store_true")
    parser.add_argument(
        "--review",
        action="store_true",
        help="Fit the sole, check the lie and use the observed capture mode with the reshaped golfer",
    )
    parser.add_argument("--motion-profile", choices=("quick", "measured", "extended"))
    args = parser.parse_args()
    events = read_events(args.events)
    rows = assignments(events)
    if args.row is None:
        if (
            args.usd
            or args.motion
            or args.arc
            or args.fidelity
            or args.motion_profile
            or args.fit_reach
            or args.review
        ):
            parser.error("Select a row to build its stage")
        args.output.mkdir(parents=True, exist_ok=False)
        for name, items in (
            ("schedule", rows),
            ("planned", [inventory(r) for r in rows]),
        ):
            (args.output / f"{name}.jsonl").write_text(
                "".join(json.dumps(v, allow_nan=False) + "\n" for v in items)
            )
        return
    if not 0 <= args.row < len(rows) or not args.arc:
        parser.error("Select an in-range row and provide --arc")
    row = rows[args.row]
    if args.motion:
        if row["scene"]["environment"] != "course" and not row["control"]:
            parser.error(
                "Use course or practice-swing events for long follow-through previews"
            )
    event = next(e for e in events if e["id"] == row["event"])
    plan, answers, swing = prepare_scene(
        event,
        row,
        args.arc,
        args.samples,
        fidelity=args.fidelity,
        motion_profile=args.motion_profile,
        fit_arms=args.fit_reach,
        review=args.review,
    )
    args.output.mkdir(parents=True, exist_ok=False)
    for name, data in (("plan", plan), ("answers", answers)):
        (args.output / f"{name}.json").write_text(
            json.dumps(data, allow_nan=False, separators=(",", ":")) + "\n"
        )
    if args.fidelity:
        from vision.omni_venue import stage_maps

        stage_maps(args.output)
    if args.usd:
        export_usd(plan, args.output / "impact.usdc")
        if args.fidelity:
            from vision.omni_venue import binding_manifest

            binding_manifest(args.output / "impact.usdc")
    if args.motion:
        export_motion(plan, swing, args.output / "motion.usdc")
        if args.review:
            (args.output / "swing.json").write_text(
                json.dumps(
                    inspection_motion(plan, swing),
                    allow_nan=False,
                    separators=(",", ":"),
                )
                + "\n"
            )


if __name__ == "__main__":
    main()
