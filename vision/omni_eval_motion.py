"""Full-scene camera study. Keep the answer key separate from the RTX plan.

All frame times are seconds from contact, or the equivalent pass on a miss.
World points are metres from the footprint of the resting ball. X points
downrange, Y right and Z up. Face columns are normal, toe and high. Spin
rotates the ball's printed cover into the same world coordinates.
"""

from copy import deepcopy

import numpy as np

from flight import RADIUS
from vision.engine_video import club_name, digest
from vision.omni_equipment import equip
from vision.omni_lie import fit_lie
from vision.omni_motion import fit_reach
from vision.omni_scenes import design, sample, setup
from vision.tee_study import engine
from vision.whole_motion import FPS

# Same order as the phone picker and course/bag_events.mjs.
CLUBS = (
    "PW",
    "GW",
    "SW",
    "LW",
    "PW 44°",
    "PW 46°",
    "PW 48°",
    "GW 50°",
    "GW 52°",
    "SW 54°",
    "SW 56°",
    "LW 58°",
    "LW 60°",
    "LW 62°",
    "LW 64°",
    *(f"{n} iron" for n in range(2, 10)),
    *(f"{n} hybrid" for n in range(2, 10)),
    "Driver",
    *(f"{n} wood" for n in range(3, 10)),
)


def _rig(club, seed, split, control, arc):
    # The random stream depends only on the physical seed. A second view,
    # renamed split or paired miss cannot silently create an independent shot.
    family = digest("full-scene-v1", seed)
    supports = (35,) if club == "Driver" else (0, 10, 15, 20, 25)
    events = engine(
        [
            dict(club=club, split=split, id=family, seed=family, teeMM=mm)
            for mm in supports
        ]
    )
    rejected = []
    for event in events:
        # Recompute launch, clearance and the entire rig for each candidate.
        # Never raise only the rendered ball to rescue a ground intersection.
        spec = design(event, "range", int(family[:8], 16))
        spec.update(ground="mat", disturbance="none", ball="white")
        # Constrain the original range of heights to the arm reach of this rig.
        style = spec["golfer"]
        style["stature"] = round(1.74 + (style["stature"] - 1.62) * 0.45, 3)
        row = dict(
            event=family,
            family=family,
            split=split,
            control=control,
            scene=spec,
            club=club_name(club),
        )
        swing, cam = setup(event, row, arc)
        equipment = equip(swing, row["club"])
        swing, lie, interaction = fit_lie(swing, row)
        if not interaction["training_ok"]:
            rejected.append(
                dict(teeMM=event["teeMM"], reasons=interaction["exclusions"])
            )
            continue
        plan = dict(
            version=1,
            fps=FPS,
            scene=spec,
            club=row["club"],
            length=swing.grip_length,
            equipment=equipment,
            tee=swing.tee,
            lie=lie,
            interaction=interaction,
            samples=1,
            readout=0.0,
            exposure=0.000999,
            frames=[],
            camera=dict(
                eye=cam.eye.tolist(),
                matrix=cam.matrix.tolist(),
                focal=1354.5454,
                width=1080,
                height=1920,
            ),
        )
        return fit_reach(swing), event, plan, rejected
    raise ValueError(f"No valid mat clearance for {club}, seed {seed}: {rejected}")


def _frame(swing, tick, pose):
    joints, _ = swing.body(tick / FPS)
    points = {k: v.tolist() for k, v in joints.items()}
    socket = np.array(pose["socket"])
    butt = socket + swing.grip_length * np.array(pose["shaft"])
    points.update(
        shaftSocket=socket.tolist(),
        shaftButt=butt.tolist(),
        clubface=pose["head"].copy(),
        ball=pose["ball"].copy(),
    )
    return dict(
        tick=tick,
        seconds=tick / FPS,
        points=points,
        face=deepcopy(pose["face"]),
        spin=deepcopy(pose["spin"]),
    )


def motion(club, seed, split, control, arc, ticks):
    """Build sharp 240 Hz motion and an independent frame-indexed answer key.

    The caller selects camera placement and handles the separate, unteed
    calibration interval. The swing itself retains its exact simulated lie.
    """
    ticks = list(ticks)
    if club not in CLUBS or split not in ("dev", "test") or type(control) is not bool:
        raise ValueError(
            "Expected a picker club, dev/test partition and boolean control"
        )
    if type(seed) is not int or seed < 0:
        raise ValueError("Expected a nonnegative integer family seed")
    if (
        not ticks
        or any(type(k) is not int for k in ticks)
        or any(b != a + 1 for a, b in zip(ticks, ticks[1:]))
        or ticks[0] < -2 * FPS
        or ticks[-1] > 2 * FPS
    ):
        raise ValueError(
            "Expected consecutive integer ticks within two seconds of contact"
        )

    swing, event, plan, rejected = _rig(club, seed, split, control, arc)
    truth = dict(
        club=club,
        seed=seed,
        split=split,
        control=control,
        family=event["id"],
        teeMM=event["teeMM"],
        rejectedSupports=rejected,
        delivery=None if control else event["delivery"],
        launch=None if control else event["launch"],
        flight=None
        if control
        else dict(
            carryYards=event["carry"],
            totalYards=event["total"],
            offlineYards=event["offline"],
            hangSeconds=event["hang"],
            landingAngleDegrees=event["landingAngle"],
        ),
        frames=[],
    )
    for tick in ticks:
        pose = sample(swing, tick / FPS, plan["scene"]["golfer"])
        if tick <= 0 or control:
            if not np.allclose(
                pose["ball"], [0, 0, RADIUS + plan["tee"]], atol=1e-9, rtol=0
            ):
                raise ValueError("Ball disagrees with the support")
        elif pose["ball"][0] <= 0:
            raise ValueError("Ball failed to travel downrange")
        if not control and tick == 0:
            local = (np.array(pose["ball"]) - pose["head"]) @ pose["face"]
            d = event["delivery"]
            if not np.allclose(
                local, [RADIUS, d["side"] / 1000, d["height"] / 1000], atol=1e-9, rtol=0
            ):
                raise ValueError("Face contact disagrees with the engine delivery")
        plan["frames"].append([pose])
        truth["frames"].append(_frame(swing, tick, pose))
    return plan, truth
