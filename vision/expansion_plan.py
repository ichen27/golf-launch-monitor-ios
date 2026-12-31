"""Prepare synthetic-only delivery variants against a verified scene package."""

import argparse
import json
from pathlib import Path

import numpy as np

from . import expansion_motion, omni_eval, shot_physics, venue_contact

CLUB_NAMES = {
    "Driver": "Driver",
    "3W": "3 Wood",
    "5W": "5 Wood",
    **{str(i) + "i": f"{i} Iron" for i in range(4, 10)},
    "PW": "Pitching wedge",
    "GW": "Gap wedge",
    "SW": "Sand wedge",
    "LW": "Lob wedge",
}


def flights(root, checkout, folder, rows):
    """Launch each trajectory from its moving mesh. Never reuse monitor launch."""
    source_model = json.loads((root / "level.json").read_text())["model"]
    for row in rows:
        delivery = dict(row["delivery"], club=CLUB_NAMES[row["club"]])
        request = folder / (row["id"] + ".json")
        request.write_text(json.dumps(delivery, allow_nan=False))
        arc = shot_physics._solve(checkout, root, "--delivery", request)
        for key in ("impact_sha256", "ground_sha256", "physics_sha256"):
            if arc["model"][key] != source_model[key]:
                raise ValueError("Arc Lab source differs from the coupled reference")
        if not arc["impact_result"]["non_creation"] or not arc["ground"]["contacts"]:
            raise ValueError("Expected a checked launch and landing")
        (folder / (row["id"] + "-flight.json")).write_text(
            json.dumps(arc, allow_nan=False)
        )
        row["launch"] = arc["launch"]
        row["summary"] = arc["summary"]
        row["indoor"] = {}
        for venue in ("Home", "Bay"):
            indoor = venue_contact.rebound(
                root, venue, flight=arc["positions_m"], tee=row.get("tee_m", 0)
            )
            row["indoor"][venue] = {
                "wall_ms": (indoor["contacts"][0]["tick"] - 324) / 0.24,
                "rest_s": (indoor["rest_tick"] - 324) / 240,
            }
            (folder / (row["id"] + "-" + venue + ".json")).write_text(
                json.dumps(indoor, allow_nan=False)
            )
    if not np.isfinite([r["launch"]["speed_mps"] for r in rows]).all():
        raise ValueError("Invalid launch")


def build(root, checkout, out):
    receipt = omni_eval.preflight(root)
    rows = expansion_motion.build(root, out)
    flights(root, checkout, out, rows)
    audit = dict(
        scene=receipt, shots=rows, files=omni_eval.fingerprint(out, list(out.iterdir()))
    )
    (out / "plan.json").write_text(json.dumps(audit, allow_nan=False, indent=2))
    return audit


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("checkout", type=Path)
    p.add_argument("out", type=Path)
    a = p.parse_args()
    print(
        json.dumps(
            build(a.root.resolve(), a.checkout.resolve(), a.out.resolve()), indent=2
        )
    )
