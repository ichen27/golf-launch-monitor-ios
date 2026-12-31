"""Build a bag of checked motions from the shared full-scene actor.

Do not pass a private video or camera profile to the renderer. The relative
Arc Lab flight starts at strike. Tee height changes its placement for this
100 ms window. No outdoor landing label is inferred from that approximation.
"""

import argparse
import json
from pathlib import Path

import numpy as np

from . import expansion_motion as motion
from . import expansion_plan, omni_eval, video_club_export

# Small tees on the highest-loft wedges keep impact inside the face perimeter.
TEE = {"Driver": 0.020, "3W": 0.014, "5W": 0.016, "SW": 0.009, "LW": 0.012}
RATES = (1.10, 0.82, 1.32, 0.98)
AIMS = (0.0, -4.0, 4.0, -2.25)

# Ball-to-mat gaps for the app's standard Driver setting and a higher tee.
# Both gaps occur in training and again on separate development/test motions.
DRIVER_TEES_M = (0.035, 0.040, 0.040, 0.035)


def lead_tee(club, variant, *, high=False):
    """Additional ground-to-ball gaps, restricted to checked face tangency."""
    if club not in expansion_plan.CLUB_NAMES or variant not in range(len(RATES)):
        raise ValueError("Unknown delivery")
    if high and club in ("Driver", "3W", "5W"):
        # Keep the original family IDs. Expose high tees on training motions
        # without importing a single held-out pose or moving its split.
        gaps = (23, 27, 12, 17) if club == "Driver" else (17, 19, 6, 11)
        return gaps[variant] / 1000
    if club == "Driver":
        mm = (12, 17, 23, 27)
    elif club in ("3W", "5W"):
        mm = (5, 8, 10, 12)
    else:
        mm = (3, 5, 7, 8)
    # Do not make height alone a predictor of the speed family.
    return mm[(list(expansion_plan.CLUB_NAMES).index(club) + variant) % 4] / 1000


def strike_heights(
    club, variant, *, lead_tees=False, lead_high_tees=False, lead_driver_tees=False
):
    """Return ball gap and sole clearance in metres at the strike key."""
    if sum((lead_tees, lead_high_tees, lead_driver_tees)) > 1:
        raise ValueError("Select one tee height schedule")
    if club not in expansion_plan.CLUB_NAMES or variant not in range(len(RATES)):
        raise ValueError("Unknown delivery")
    if lead_driver_tees and club == "Driver":
        gap = DRIVER_TEES_M[variant]
        # Straighten the torso to let the club cross higher through impact.
        # A vertical translation of the golfer would lift both planted feet.
        return gap, 0.020 if gap == 0.035 else 0.024
    if lead_tees or lead_high_tees:
        return lead_tee(club, variant, high=lead_high_tees), 0.003
    return TEE.get(club, 0), 0.003


def build(
    root, arc, out, *, lead_tees=False, lead_high_tees=False, lead_driver_tees=False
):
    from pxr import Usd

    heights = {
        (club, k): strike_heights(
            club,
            k,
            lead_tees=lead_tees,
            lead_high_tees=lead_high_tees,
            lead_driver_tees=lead_driver_tees,
        )
        for club in expansion_plan.CLUB_NAMES
        for k in range(len(RATES))
    }
    if root.parent != out.parent or root.name != "Release":
        raise ValueError("Place the checked Release beside the output")
    receipt = omni_eval.preflight(root)
    out.mkdir()
    rig = root / "Rig"
    source = Usd.Stage.Open(str(rig / "animated/Iron.usdc"))
    base = rig / "assets/7i_R.usdc"
    golfer = rig / "assets/blue_R.usdc"
    rows, rejected = [], []
    for j, club in enumerate(expansion_plan.CLUB_NAMES):
        tool = out / (club + "_R.usdc")
        motion._wedge(base, tool, club)
        vertices = video_club_export.head_vertices(tool)
        rest = np.array(json.loads((rig / "shot.json").read_text())["ball_m"])
        for k, rate in enumerate(RATES):
            tee, sole = heights[club, k]
            ball = rest.copy()
            ball[1] += tee
            aim = AIMS[(k + j) % len(AIMS)]
            ident = "s" + str(j).zfill(2) + "_" + str(k)
            path = out / (ident + ".usdc")
            pose = motion._pose(
                source, club, rate, aim, ball, vertices, sole_at_impact_m=sole
            )
            video_club_export.write(path, golfer, tool, 240, *pose)
            row = dict(
                id=ident,
                club=club,
                phase_rate=rate,
                aim_deg=aim,
                tee_m=tee,
                **motion._check(path, club, ball, vertices),
            )
            try:
                expansion_plan.flights(root, arc, out, [row])
            except ValueError as exc:
                # Never continue through a screen or a ceiling. The same
                # trajectory can be physically admissible outdoors.
                if (
                    not str(exc).startswith("Return intersects ")
                    and str(exc)
                    not in {
                        "Expected the projection screen to intercept the shot",
                        "Shot misses the padded panel",
                        "Home wall must intercept the ball before the furniture",
                        "Expected a physical stop in the indoor reference",
                        "Return intersects Mat_backing",
                        "Unexpected indoor surface topology",
                    }
                    or "launch" not in row
                ):
                    raise
                rejected.append([ident, str(exc)])
            row["venues"] = ["Range", "Fairway", *row["indoor"]]
            rows.append(row)
            print(
                ident,
                club,
                round(row["launch"]["speed_mph"], 1),
                row["venues"],
                flush=True,
            )
    manifest = dict(
        scene=receipt,
        shots=rows,
        indoor_exclusions=rejected,
        files=omni_eval.fingerprint(out, list(out.iterdir())),
    )
    (out / "plan.json").write_text(json.dumps(manifest, allow_nan=False, indent=2))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("package", type=Path)
    p.add_argument("checkout", type=Path)
    options = p.add_mutually_exclusive_group()
    options.add_argument(
        "--lead-tees",
        action="store_true",
        help="Solve additional tee heights for Lead from the same motion families.",
    )
    options.add_argument(
        "--lead-high-tees",
        action="store_true",
        help="Solve high tees on the two training deliveries for driver and woods.",
    )
    options.add_argument(
        "--lead-driver-tees",
        action="store_true",
        help="Refit all four Driver deliveries for 35 and 40 mm gaps.",
    )
    args = p.parse_args()
    root = args.package.resolve()
    build(
        root / "Release",
        args.checkout.resolve(),
        root / "Variants",
        lead_tees=args.lead_tees,
        lead_high_tees=args.lead_high_tees,
        lead_driver_tees=args.lead_driver_tees,
    )
