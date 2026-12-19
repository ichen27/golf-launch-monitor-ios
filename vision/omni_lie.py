"""Opt-in alternative tee lies on an exchangeable mat strip. SI units."""

import numpy as np

# 720 mm hitting lane, inside the stance and the pair of mat inlays.
_HALF = 0.360
_STEPS = (5, 10, 15, 20, 25)


def _limit(club):
    if club in ("3W", "5W"):
        return 25
    return 15 if club.endswith("i") else 10


def fit_lie(swing, row):
    """Return the unchanged rig, lie metadata and the actual swept interaction.

    The local contact calculation sees a plane at zero, so express the moving
    head relative to the lower insert. No world-space transform changes here.
    """
    from vision.omni_contact import _PILE, _sole, make_interaction
    from vision.omni_equipment import tee_height

    swing.sole_profile = False
    original = make_interaction(swing, row)
    swing.sole_profile = True
    before = make_interaction(swing, row)
    club = row["club"]
    lie = dict(
        variant="original",
        recess_m=0.0,
        support_m=tee_height(club, row["scene"]),
        original_overlap_m=original["overlap"],
        profile_overlap_m=before["overlap"],
        profile_exclusions=before["exclusions"],
        original_exclusions=original["exclusions"],
    )
    # An explicit zero must remain a true deck shot. Never silently change a
    # declared support height to rescue an invalid sweep through the ground.
    if "tee_mm" in row["scene"] or before["exclusions"] != ["mat_overlap"]:
        return swing, lie, before
    # Choose a real setting, leaving 0.25 mm allowance below the audit limit.
    depth = next(
        (
            mm * 0.001
            for mm in _STEPS
            if mm <= _limit(club) and before["overlap"] <= mm * 0.001 + 0.00175
        ),
        None,
    )
    if depth is None:
        return swing, lie, before
    vertices = _sole(
        club, (getattr(swing, "specification", None) or {}).get("volume_cc"), True
    )

    class StripFrame:
        specification = getattr(swing, "specification", None)
        sole_profile = True
        within = True

        def pose(self, t):
            ball, spin, head, face, shaft = swing.pose(t)
            # The translated-plane shortcut is valid only when EVERY point
            # close to the original mat is inside the flat hitting lane.
            pts = vertices @ face.T + head
            low = pts[pts[:, 2] <= _PILE["mat"]]
            if len(low) and (np.abs(low[:, :2]) >= [0.89, _HALF - 0.005]).any():
                self.within = False
            return ball, spin, head + [0, 0, depth], face, shaft

    frame = StripFrame()
    after = make_interaction(frame, row)
    if not frame.within or not after["training_ok"]:
        return swing, lie, before
    lie.update(
        variant="recessed-tee", recess_m=depth, support_m=lie["support_m"] + depth
    )
    return swing, lie, after


def apply_lie(stage, plan):
    """Replace the photographed mat top, leaving the stance and strike stationary."""
    from pxr import Gf, UsdGeom, UsdShade, Vt

    lie = plan["lie"]
    if lie["variant"] == "original":
        return
    depth = lie["recess_m"]
    if (
        lie["variant"] != "recessed-tee"
        or plan["scene"]["ground"] != "mat"
        or depth not in [n * 0.001 for n in _STEPS if n <= _limit(plan["club"])]
        or not np.isclose(lie["support_m"], depth + plan["tee"])
    ):
        raise ValueError("Incompatible mat insert")
    mat = UsdGeom.Mesh.Get(stage, "/World/Mat")
    if not mat:
        raise ValueError("A recessed tee requires the textured mat")

    # Separate the three flat faces. The exposed rubber shoulder connects
    # each stance panel to the detached insert. No overlapping upper mat.
    spans = [(-1.31, -_HALF, 0), (-_HALF, _HALF, -depth), (_HALF, 1.31, 0)]
    pts = np.array(
        [
            (x, y, z)
            for lo, hi, z in spans
            for x, y in [(-0.895, lo), (0.895, lo), (0.895, hi), (-0.895, hi)]
        ],
        dtype="f",
    )
    mat.GetPointsAttr().Set(Vt.Vec3fArray.FromNumpy(pts))
    mat.GetFaceVertexCountsAttr().Set([4] * 3)
    mat.GetFaceVertexIndicesAttr().Set(list(range(12)))
    uv = pts[:, :2] / 1.45
    uv[4:8] += [0.13, 0.32]
    UsdGeom.PrimvarsAPI(mat).GetPrimvar("st").Set(Vt.Vec2fArray.FromNumpy(uv))

    # Lower the backing's top only, keeping its base on the bay floor.
    backing = stage.GetPrimAtPath("/World/Backing")
    bottom, top = -0.0395, -depth - 0.0004
    backing.GetAttribute("xformOp:scale").Set(Gf.Vec3f(1.84, 2.68, top - bottom))
    backing.GetAttribute("xformOp:translate").Set(Gf.Vec3d(0, 0, (bottom + top) / 2))
    stage.RemovePrim("/World/RubberUnderlay")
    foam = UsdShade.Material.Get(stage, "/World/Looks/Foam")
    for i in (0, 2):
        lo, hi, _ = spans[i]
        pad = UsdGeom.Cube.Define(stage, f"/World/StancePad{i}")
        pad.CreateSizeAttr(1)
        pad.AddTranslateOp().Set(Gf.Vec3d(0, (lo + hi) / 2, -depth / 2 - 0.0004))
        pad.AddScaleOp().Set(Gf.Vec3f(1.79, hi - lo, depth))
        UsdShade.MaterialBindingAPI.Apply(pad.GetPrim()).Bind(foam)

    pile = UsdGeom.Mesh.Get(stage, "/World/Pile")
    tufts = np.array(pile.GetPointsAttr().Get()).reshape(-1, 3, 3)
    # Move whole tufts by root position so blades never stretch across the lip.
    tufts[np.abs(tufts[:, 0, 1]) < _HALF, :, 2] -= depth
    pile.GetPointsAttr().Set(Vt.Vec3fArray.FromNumpy(tufts.reshape(-1, 3)))
    mark = UsdGeom.Mesh.Get(stage, "/World/StrikeMark")
    if mark:
        mark.GetPrim().GetAttribute("xformOp:translate").Set(Gf.Vec3d(0, 0, -depth))

    tee = UsdGeom.Cylinder.Get(stage, "/World/Tee")
    if not tee:
        tee = UsdGeom.Cylinder.Define(stage, "/World/Tee")
        tee.AddTranslateOp()
        tee.CreateRadiusAttr(0.0035)
        UsdShade.MaterialBindingAPI.Apply(tee.GetPrim()).Bind(foam)
    tee.CreateHeightAttr().Set(float(lie["support_m"]))
    tee.GetPrim().GetAttribute("xformOp:translate").Set(
        Gf.Vec3d(0, 0, (plan["tee"] - depth) / 2)
    )


def audit(events, arc):
    """Compare the exact published assignments with the optional new lies."""
    import json
    from collections import Counter

    from vision.omni_equipment import equip
    from vision.omni_ground_audit import _PROFILE, _ROSTER
    from vision.omni_motion import wrap_swing
    from vision.omni_scenes import assignments, setup

    rows = assignments(events)
    if len(rows) != 252 or rows != list(
        map(json.loads, _ROSTER.read_text().splitlines())
    ):
        raise ValueError("Expected all 252 published assignments")
    lookup = {e["id"]: e for e in events}
    records = []
    for i, row in enumerate(rows):
        swing, _ = setup(lookup[row["event"]], row, arc)
        equip(swing, row["club"])
        if row["club"] == "7i":
            swing = wrap_swing(swing, _PROFILE)
        _, lie, interaction = fit_lie(swing, row)
        records.append(
            dict(
                row=i,
                split=row["split"],
                ground=row["scene"]["ground"],
                club=row["club"],
                control=row["control"],
                variant=lie["variant"],
                recess_mm=round(1000 * lie["recess_m"]),
                before_mm=round(1000 * lie["original_overlap_m"], 4),
                profile_mm=round(1000 * lie["profile_overlap_m"], 4),
                profile_ok=not lie["profile_exclusions"],
                response=interaction["kind"],
                after_mm=round(1000 * interaction["overlap"], 4),
                before_ok=not lie["original_exclusions"],
                ground_ok=interaction["training_ok"],
                exclusions=interaction["exclusions"],
            )
        )

    def counts(group):
        before = sum(r["before_ok"] for r in group)
        profile = sum(r["profile_ok"] for r in group)
        after = sum(r["ground_ok"] for r in group)
        return dict(
            total=len(group),
            original_pass=before,
            profile_pass=profile,
            alternative_pass=after - profile,
            combined_pass=after,
            rejected=len(group) - after,
        )

    def groups(field):
        return {
            v: counts([r for r in records if r[field] == v])
            for v in sorted({r[field] for r in records})
        }

    return dict(
        version=1,
        scope="synthetic-ground-only",
        motion_profile_7i=_PROFILE,
        summary=counts(records),
        by_ground=groups("ground"),
        by_split=groups("split"),
        exclusions=dict(Counter(x for r in records for x in r["exclusions"])),
        rows=records,
    )


def main():
    import argparse
    import json
    from pathlib import Path

    from vision.engine_video import read_events

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("events", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--arc", type=Path, required=True)
    args = parser.parse_args()
    if args.output.exists():
        parser.error("Choose a new report path")
    report = audit(read_events(args.events), args.arc)
    data = json.dumps(report, allow_nan=False, separators=(",", ":"))
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("x") as out:
        out.write(data + "\n")
    print(json.dumps(report["summary"]))


if __name__ == "__main__":
    main()
