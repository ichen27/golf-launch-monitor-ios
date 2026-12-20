"""Bake a coupled impact, compliant golfer response, divot and full RTX fairway shot."""

import argparse
import json
import shutil
from pathlib import Path

import numpy as np

from . import swing_response, turf_cut, turf_surface


def _detail(s, origin):
    from pxr import Gf, UsdGeom

    eye = origin + [-0.070, -0.49, 0.295]
    target = origin + [0.087, 0, 0.024]
    cam = UsdGeom.Camera.Define(s, "/World/Detail")
    cam.CreateHorizontalApertureAttr(36.0)
    cam.CreateVerticalApertureAttr(20.25)
    cam.CreateFocalLengthAttr(41.0)
    cam.CreateClippingRangeAttr((0.01, 500))
    transform = (
        Gf.Matrix4d(1)
        .SetLookAt(Gf.Vec3d(*eye), Gf.Vec3d(*target), Gf.Vec3d(0, 0, 1))
        .GetInverse()
    )
    cam.AddTransformOp().Set(transform)
    return dict(
        width=960,
        height=540,
        eye=eye.tolist(),
        matrix=np.asarray(transform)[:3, :3].tolist(),
        focal=960 * 41 / 36,
    )


def _follow(s, origin, arc):
    """Film the physical sphere at scale. Smooth the eye through the hops."""
    from pxr import Gf, UsdGeom

    camera = UsdGeom.Camera.Define(s, "/World/Follow")
    camera.CreateHorizontalApertureAttr(36.0)
    camera.CreateVerticalApertureAttr(20.25)
    camera.CreateFocalLengthAttr(42.0)
    camera.CreateClippingRangeAttr((0.015, 600))
    xf = camera.AddTransformOp()
    xyz = origin + np.asarray(arc["positions_m"]) * [1, -1, 1]
    # A 150 ms weighted average keeps the camera above the ground during bounces.
    w = np.hanning(75)
    eye_z = np.convolve(np.pad(xyz[:, 2], 37, mode="edge"), w / w.sum(), mode="valid")
    for tick, ball in enumerate(xyz):
        fraction = np.clip(
            (tick - arc["impact"]) / arc["fps"] / arc["summary"]["hang_s"], 0, 1
        )
        height = np.sin(np.pi * fraction)
        d = 2.05 + 0.92 * height
        eye = ball + [-d, -0.77 - 0.34 * height, 0.0]
        eye[2] = eye_z[tick] + 0.72 + 0.72 * height
        aim = ball + [0.11, 0, 0.079]
        xf.Set(
            Gf.Matrix4d(1)
            .SetLookAt(Gf.Vec3d(*eye), Gf.Vec3d(*aim), Gf.Vec3d(0, 0, 1))
            .GetInverse(),
            tick,
        )
    return dict(width=960, height=540, focal=960 * 42 / 36)


def trajectory(s, arc):
    from pxr import Gf

    pos = s.GetPrimAtPath("/World/ShotBall").GetAttribute("xformOp:translate")
    origin = np.array(pos.Get(0))
    path = np.asarray(arc["positions_m"])
    if (
        arc["position_axes"] != ["forward", "right", "up"]
        or path.ndim != 2
        or path.shape[1] != 3
        or len(path) < 593
        or not np.isfinite(path).all()
        or path[: arc["impact"] + 1].any()
    ):
        raise ValueError("Invalid flight")
    for tick in range(arc["impact"], len(path)):
        pos.Set(Gf.Vec3d(*(origin + path[tick] * [1, -1, 1])), tick)
    s.SetEndTimeCode(len(path) - 1)
    return origin


def _reaction(folder, shot, arc, rise, *, body_kg=78.0):
    """Solve scalar soil work and its impulse time against the deflected sole."""
    from pxr import Sdf, Usd

    swing = folder / "Swing.usdc"
    original = folder.parent / "Rig/animated/Iron.usdc"
    stage = Usd.Stage.Open(str(folder / "Views.usda"))
    release = arc["impact_result"].get("diagnostics", {}).get("contact_ms", 0) / 1000
    work, when = 0.0, 0.004
    for step in range(8):
        # The level control includes club recoil but no soil impulse.
        candidate = folder / f"Pass{step}.usdc"
        model = swing_response.write_swing(
            original, candidate, arc, kg=body_kg, work=work, soil_at=when
        )
        for name in ["Golfer", "Equipment"]:
            prim = stage.GetPrimAtPath("/World/Actor/PlayerIron/" + name)
            prim.GetReferences().SetReferences(
                [Sdf.Reference("./" + candidate.name, "/" + name)]
            )
        if not step:
            control = turf_cut.cut(turf_cut.sample_sole(stage, shot), rise=0)
            if control.soil_entry is not None and control.soil_entry < 0:
                raise ValueError("Fat strike needs a pre-impact work solve")
        field = turf_cut.cut(turf_cut.sample_sole(stage, shot), rise=rise)
        if field.soil_entry is not None and field.soil_entry < 0:
            raise ValueError("Soil contact precedes the supported ball-first strike")
        if any(
            cut.soil_entry is not None and cut.soil_entry < release
            for cut in (control, field)
        ):
            raise ValueError(
                "Overlapping turf and ball contact needs a simultaneous solve"
            )
        c = turf_cut.fragments(field)
        if c is None:
            break
        next_when = np.average(field.peak_time, weights=field.depth)
        if abs(c["work"] - work) < 0.01 and abs(next_when - when) < 0.00005:
            break
        work, when = c["work"], next_when
    else:
        raise ValueError("Soil work did not converge")
    shutil.copyfile(candidate, swing)
    for name in ["Golfer", "Equipment"]:
        stage.GetPrimAtPath(
            "/World/Actor/PlayerIron/" + name
        ).GetReferences().SetReferences([Sdf.Reference("./Swing.usdc", "/" + name)])
    stage.GetRootLayer().Save()
    for i in range(step + 1):
        (folder / f"Pass{i}.usdc").unlink()
    native = Usd.Stage.Open(str(folder / "Set.usdc"))
    native.SetTimeCodesPerSecond(shot["fps"])
    native.SetFramesPerSecond(shot["fps"])
    turf_surface.apply(native, field, c, shot["impact"], shot["fps"])
    native.GetRootLayer().Save()
    return dict(
        response=model,
        passes=step + 1,
        flat=turf_cut.metrics(control, turf_cut.fragments(control)),
        turf=turf_cut.metrics(field, c),
    )


def build(scenes, arc, out, rise, *, body_kg=78.0):
    from pxr import Usd

    shot = json.loads((scenes / "Rig/shot.json").read_text())
    if (arc["fps"], arc["impact"]) != (shot["fps"], shot["impact"]) or (
        shot["fps"],
        shot["impact"],
    ) != (240, 324):
        raise ValueError("Expected the matching 240 Hz shared iron")
    if arc["impact_result"]["prior_work_j"] or not arc["impact_result"]["non_creation"]:
        raise ValueError("Expected a ball-first, dissipative strike")
    if not np.isfinite(body_kg) or body_kg <= 0:
        raise ValueError("Expected positive body mass in kg")
    out.mkdir(parents=True)
    for folder in ["Rig", "Fairway"]:
        shutil.copytree(scenes / folder, out / folder)
    shutil.copyfile(scenes / "Motion.usda", out / "Motion.usda")
    manifest = json.loads((scenes / "venues.json").read_text())
    view = Usd.Stage.Open(str(out / "Fairway/Views.usda"))
    origin = trajectory(view, arc)
    manifest["cameras"]["detail"] = _detail(view, origin)
    manifest["cameras"]["follow"] = _follow(view, origin, arc)
    view.GetRootLayer().Save()
    del view
    report = _reaction(out / "Fairway", shot, arc, rise, body_kg=body_kg)
    manifest = {k: manifest[k] for k in ["cameras", "rig_id"]}
    manifest.update(venues=["Fairway"], physics="physics.json")
    (out / "venues.json").write_text(json.dumps(manifest, indent=2))
    (out / "physics.json").write_text(json.dumps({**arc, **report}, allow_nan=False))
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scenes", type=Path)
    parser.add_argument("arc", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--rise-mm", type=float, default=10)
    parser.add_argument("--body-kg", type=float, default=78.0)
    args = parser.parse_args()
    print(
        json.dumps(
            build(
                args.scenes.resolve(),
                json.loads(args.arc.read_text()),
                args.out.resolve(),
                args.rise_mm / 1000,
                body_kg=args.body_kg,
            ),
            indent=2,
        )
    )
