"""Run the shared-iron impact and flight pipeline against a local Arc Lab checkout."""

import argparse
import json
import shutil
import subprocess
import tempfile
from pathlib import Path

from . import club_delivery, course_contact, divot_stage, shared_rig, swing_response


def _solve(checkout, scenes, *args):
    with tempfile.TemporaryDirectory() as tmp:
        out = Path(tmp) / "arc.json"
        subprocess.run(
            [
                "node",
                str(Path(__file__).with_name("arc_trajectory.mjs")),
                str(checkout),
                str(scenes / "Rig/shot.json"),
                *map(str, args),
                str(out),
            ],
            check=True,
            stdout=subprocess.DEVNULL,
            timeout=60,
        )
        return json.loads(out.read_text())


def _mat(scenes, out, name, arc, *, body_kg=78.0):
    from pxr import Sdf, Usd

    site = out / name
    shutil.copytree(scenes / name, site)
    model = swing_response.write_swing(
        out / "Rig/animated/Iron.usdc", site / "Swing.usdc", arc, kg=body_kg
    )
    # Keep the existing indoor free-flight window. Do not show a ball through
    # a wall or present the outdoor rollout as a net collision.
    view = Usd.Stage.Open(str(site / "Views.usda"))
    divot_stage.trajectory(view, arc)
    view.SetEndTimeCode(592)
    for part in ["Golfer", "Equipment"]:
        prim = view.GetPrimAtPath("/World/Actor/PlayerIron/" + part)
        prim.GetReferences().SetReferences([Sdf.Reference("./Swing.usdc", "/" + part)])
    view.GetRootLayer().Save()
    return model


def run(
    scenes, checkout, out, rise=0.010, reference=None, *, contact=None, body_kg=78.0
):
    if out.exists():
        raise FileExistsError("Choose a new export directory")
    rig = shared_rig.verify(scenes / "Rig")
    delivery = club_delivery.read_delivery(scenes)
    with tempfile.TemporaryDirectory() as tmp:
        shot = Path(tmp) / "delivery.json"
        shot.write_text(json.dumps(delivery, allow_nan=False))
        options = ("--contact", contact) if contact is not None else ()
        plane = _solve(checkout, scenes, "--delivery", shot, *options)
    arc = course_contact.on_course(plane, checkout)
    report = divot_stage.build(scenes, arc, out, rise, body_kg=body_kg)
    manifest = json.loads((out / "venues.json").read_text())
    if rig["id"] != manifest["rig_id"]:
        raise ValueError("Source venues do not match the rig")
    mat = {}
    for name in ("Range", "Bay", "Home"):
        if (scenes / name / "Views.usda").is_file():
            mat[name] = _mat(scenes, out, name, plane, body_kg=body_kg)
            manifest["venues"].append(name)
    manifest["course_only_cameras"] = ["detail", "follow"]
    manifest["level_reference"] = "level.json"
    (out / "level.json").write_text(
        json.dumps(dict(plane, mat_response=mat), allow_nan=False)
    )
    if reference is not None:
        control = _solve(checkout, scenes, *reference)
        course = course_contact.on_course(control, checkout)
        (out / "reference.json").write_text(
            json.dumps(dict(level=control, course=course), allow_nan=False)
        )
        manifest["supplied_launch_control"] = "reference.json"
    (out / "venues.json").write_text(json.dumps(manifest, indent=2))
    return dict(
        launch=arc["launch"], level=plane["summary"], course=arc["summary"], **report
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scenes", type=Path)
    parser.add_argument("arc_lab", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--rise-mm", type=float, default=10)
    parser.add_argument(
        "--reference-spin", nargs=2, metavar=("BACK_RPM", "SIDE_RPM"), type=float
    )
    parser.add_argument(
        "--contact",
        type=Path,
        help="Finite-contact 7-iron solver options in JSON. Omit for Arc Lab impact.",
    )
    parser.add_argument("--body-kg", type=float, default=78.0)
    args = parser.parse_args()
    print(
        json.dumps(
            run(
                args.scenes.resolve(),
                args.arc_lab.resolve(),
                args.out.resolve(),
                args.rise_mm / 1000,
                args.reference_spin,
                contact=args.contact,
                body_kg=args.body_kg,
            ),
            indent=2,
        )
    )
