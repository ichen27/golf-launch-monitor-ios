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


def build(root, arc, out):
    from pxr import Usd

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
        tee = TEE.get(club, 0)
        ball = np.array(json.loads((rig / "shot.json").read_text())["ball_m"])
        ball[1] += tee
        for k, rate in enumerate(RATES):
            aim = AIMS[(k + j) % len(AIMS)]
            ident = "s" + str(j).zfill(2) + "_" + str(k)
            path = out / (ident + ".usdc")
            pose = motion._pose(source, club, rate, aim, ball, vertices)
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
    args = p.parse_args()
    root = args.package.resolve()
    build(root / "Release", args.checkout.resolve(), root / "Variants")
