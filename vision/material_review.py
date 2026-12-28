"""Bake Arc Lab material review overlays over a verified coupled release.

    python -m vision.material_review SCENES ARC_LAB NEW_FOLDER --ball golf

The USD stage plays recorded positions. The descriptive dimple:physics
attribute neither drives PhysX nor enrolls these layers for model use.
"""

import argparse
import hashlib
import json
import os
import subprocess
from pathlib import Path

import numpy as np

from .equipment_study import registry, setup_metadata
from .omni_eval import VENUES, preflight
from .omni_fairway import _height
from .venue_contact import FPS, IMPACT, _first_hit, _objects, _wall, install_room
from .venue_depth import range_ground

# Engine displacements are forward, right, up. USD metres are forward, left, up.
_TO_USD = np.array([1, -1, 1])
_BALL = "/World/ShotBall"


def _request(level, ball):
    d = level["delivery"]
    return dict(
        fps=FPS,
        ball=ball,
        surface="fairway",
        delivery=dict(
            club="7 Iron",
            clubSpeed=d["club_speed_mps"] / 0.44704,
            attack=d["attack_deg"],
            path=d["path_deg"],
            face=d["face_deg"],
            dynamicLoft=d["dynamic_loft_deg"],
            side=d["toe_mm"],
            height=d["high_mm"],
        ),
    )


def read_calibration(path):
    """Read a private JSON input, rejecting duplicate fields at every depth."""

    def unique(items):
        values = dict(items)
        if len(values) != len(items):
            raise ValueError("Duplicate golf calibration key")
        return values

    raw = Path(path).read_bytes()
    return json.loads(raw, object_pairs_hook=unique), hashlib.sha256(raw).hexdigest()


def _calibration(request, golf_aero, golf_study=None):
    if golf_aero is not None and golf_study is not None:
        raise ValueError("Choose a golf study or a separate aerodynamic calibration")
    if golf_aero is None and golf_study is None:
        return {"kind": "engine-default"}
    if request["ball"] != "golf":
        raise ValueError("A golf calibration cannot be used for foam")

    study = golf_study is not None
    # The pinned Arc Lab engine owns the schema and numeric limits.
    profile, digest = read_calibration(golf_study if study else golf_aero)
    request["golfStudy" if study else "golfAero"] = profile
    return {
        "kind": "private-golf-study" if study else "private-golf",
        "sha256": digest,
    }


def _provenance(request, source, properties, setup_id=None):
    """Describe the overrides after the engine has accepted the profile."""
    if "golfStudy" not in request:
        return {"aero_source": source}
    study = request["golfStudy"]
    setups = registry(study)
    if setups is not None:
        if setup_id not in setups:
            raise ValueError("Engine returned an unknown setup")
        selected = setups[setup_id]
        if (
            request.get("setupId", setup_id) != setup_id
            or selected["club"] != request["delivery"]["club"]
        ):
            raise ValueError("Engine selected different equipment")
        source = {**source, "equipment": setup_metadata(selected)}
        study = {
            **selected,
            "impact": selected["head"],
            "ballProperties": selected["ball"],
        }
    if "ballProperties" in study:
        ball = properties["ball"]
        resolved = {**ball, **ball["material"]}
        if any(resolved.get(k) != v for k, v in study["ballProperties"].items()):
            raise ValueError("Engine ball differs from requested study properties")
    # The release swing uses an iron. A profile may only cover other clubs.
    applied = {
        "impact": "rotation" in properties["club"],
        "aero": "aero" in study,
        "tee": "teeResponse" in properties["ground"]["material"],
        "ballProperties": "ballProperties" in study,
    }
    return {
        "aero_source": source if applied["aero"] else {"kind": "engine-default"},
        "study_source": {
            **source,
            "requested_stages": [k for k in applied if k in study],
            "stages": [k for k, active in applied.items() if active],
            "tee_substitution": applied["tee"],
            "review_only": True,
        },
    }


def _simulate(arc, request):
    result = subprocess.run(
        ["node", Path(__file__).with_name("material_replay.mjs"), arc],
        input=json.dumps(request, allow_nan=False),
        text=True,
        stdout=subprocess.PIPE,
        check=True,
        timeout=30,
    )
    shot = json.loads(result.stdout)
    if shot["fps"] != FPS or shot["review_only"] is not True:
        raise ValueError("Expected 240 Hz review output from Arc Lab")
    return shot


def _keys(shot, origin):
    """Preserve exact collision and final partial-frame times alongside 240 Hz keys."""
    points = np.asarray(shot["positions_m"])
    summary = shot["summary"]
    end = summary.get("cutoffS", summary["restS"]) * FPS
    if (
        points.ndim != 2
        or points.shape[1] != 3
        or not len(points) - 2 < end <= len(points) - 1 + 1e-8
        or not np.isfinite(points).all()
        or points[0].any()
    ):
        raise ValueError("Invalid Arc Lab trajectory")
    keys = {IMPACT + i: p for i, p in enumerate(points[:-1])}
    keys[IMPACT + end] = points[-1]
    for event in shot["events"]:
        t, p = event["time"] * FPS, np.asarray(event["position"])
        if not 0 <= t <= end or p.shape != (3,) or not np.isfinite(p).all():
            raise ValueError("Invalid contact key")
        keys[IMPACT + t] = p
    return {t: origin + keys[t] * _TO_USD for t in sorted(keys)}


def _indoor(stage, venue, origin, radius, level, request, arc):
    """Locate the obstacle on this ball's free flight. Only Arc Lab resolves it."""
    from pxr import Gf, Usd

    room = list(_objects(stage))
    path = stage.GetPrimAtPath(_BALL).GetAttribute("xformOp:translate")
    session = stage.GetSessionLayer()
    session.timeCodesPerSecond = FPS
    # Use a disposable layer to probe the room with the unconstrained flight.
    with Usd.EditContext(stage, session):
        for k, p in enumerate(level["positions_m"][:49]):
            path.Set(Gf.Vec3d(*(origin + p * _TO_USD)), IMPACT + k)
    first = _first_hit(path, radius, room)
    tick, normal, panels = _wall(venue, path, radius, first, room)
    point = np.asarray(path.Get(tick)) - normal * radius
    floor, surface, barrier = (
        ("Ash_plank", "wood", "pad")
        if venue == "Home"
        else ("Run_out", "mat", "screen")
    )
    floor_z = max(p[:, 2].max() for n, _, p in room if n.startswith(floor))
    # Smooth the step at the edges across one radius. The small hitting mat
    # has the room floor's contact properties in this longitudinal section.
    mat = (
        ("green_edge", "green_pad")
        if venue == "Home"
        else ("Mat_backing", "Hitting_area")
    )
    bounds = next(p[:, 0] for n, _, p in room if n == mat[0]) - origin[0]
    left, right = float(bounds.min()), float(bounds.max())
    dz = float(floor_z - origin[2] + radius)
    shot = _simulate(
        arc,
        dict(
            request,
            surface=surface,
            terrain=[
                [left - radius, dz],
                [left, 0],
                [0, 0],
                [right, 0],
                [right + radius, dz],
            ],
            barrier={
                "material": barrier,
                "point": ((point - origin) * _TO_USD).tolist(),
                "normal": (normal * _TO_USD).tolist(),
            },
        ),
    )
    hit = next(e for e in shot["events"] if e["kind"] == "barrier")
    if abs(IMPACT + hit["time"] * FPS - tick) > 0.02:
        raise ValueError("Engine missed the room obstacle")
    # Reject returns through other objects in the room.
    keys = _keys(shot, origin)
    points = np.array([p for t, p in keys.items() if t >= IMPACT + hit["time"] * FPS])
    lo = np.minimum(points[:-1], points[1:]) - radius
    hi = np.maximum(points[:-1], points[1:]) + radius
    for name, _, xyz in room:
        if name.startswith(floor) or name in mat or name == "Projected_fairway":
            continue
        if np.any(((hi > xyz.min(0)) & (lo < xyz.max(0))).all(1)):
            raise ValueError(f"Unsupported {venue} return through {name}")
    return shot, panels


def _at_edge(shot, limit):
    """The open range ends at its last sampled triangle. Do not invent a wall."""
    for i, (x, _, _) in enumerate(shot["positions_m"]):
        if x <= limit:
            continue
        cutoff = (i - 1) / FPS
        if cutoff < shot["summary"]["hangS"]:
            raise ValueError("First landing outside supported terrain")
        shot["positions_m"] = shot["positions_m"][:i]
        shot["events"] = [event for event in shot["events"] if event["time"] <= cutoff]
        shot["summary"].update(
            cutoffS=cutoff,
            reason="End of modeled terrain",
            restS=None,
            totalM=None,
        )
        return


def _flight_line(shot, x):
    """Continue the last incoming direction without using any rebound state."""
    event = next(e for e in shot["events"] if e["kind"] == "ground")
    forward, right, _ = np.asarray(shot["positions_m"]).T
    flying = np.arange(len(forward)) / FPS < event["time"]
    end, side, _ = event["position"]
    vx, vy, _ = event["incoming"]
    before = np.r_[forward[flying], end]
    if vx <= 0 or np.any(np.diff(before) < 0):
        raise ValueError("Outdoor review needs a forward flight")
    line = np.interp(x, before, np.r_[right[flying], side])
    return line + np.maximum(x - end, 0) * (vy / vx)


def _outdoor(stage, venue, origin, level, request, arc):
    """Sample a longitudinal terrain section along the predicted track.

    The second solve updates the section using the first sloped rollout. The
    selected contact response applies throughout. No transverse grade or
    grain is modeled.
    """

    def height(x, y):
        if venue == "Fairway":
            return _height(y, x)
        points = np.column_stack((x, -y, np.zeros_like(x))) + origin
        z = range_ground(stage, points)
        z[x < 1.25] = 0  # level launch mat ahead of the first range triangles
        return z

    x = np.arange(0, 145.01, 0.125)
    lateral = _flight_line(level, x)
    for iteration in range(2):
        z = height(x, lateral)
        if venue == "Range":
            # Resolve the mesh footprint at this lateral position.
            stop = np.flatnonzero(~np.isfinite(z))
            if stop.size:
                x, z = x[: stop[0]], z[: stop[0]]
        shot = _simulate(arc, dict(request, terrain=np.column_stack((x, z)).tolist()))
        if iteration == 0:
            # Preserve both vertices of the segment containing first contact.
            # Using the outgoing track here lets the material change the carry.
            event = next(e for e in shot["events"] if e["kind"] == "ground")
            first = np.searchsorted(x, event["position"][0]) + 1
            forward, right, _ = np.asarray(shot["positions_m"]).T
            lateral = lateral[: len(x)].copy()
            advancing = np.r_[True, forward[1:] > np.maximum.accumulate(forward[:-1])]
            lateral[first:] = np.interp(x[first:], forward[advancing], right[advancing])
    _at_edge(shot, x[-1])
    forward, right, up = np.asarray(shot["positions_m"]).T
    clearance = up - height(forward, right)
    if (
        forward.max() > x[-1]
        or not np.isfinite(clearance).all()
        or clearance.min() < -0.002
        or (shot["summary"]["restS"] is not None and abs(clearance[-1]) > 0.002)
    ):
        raise ValueError(f"Shot outside supported {venue} terrain")
    return shot, []


def _verify_keys(dest, expected, radius=None):
    """Check the serialized USD timeline, including every fractional contact."""
    from pxr import Usd

    stage = Usd.Stage.Open(str(dest))
    stage.GetRootLayer().Reload(True)
    sphere = stage.GetPrimAtPath(_BALL)
    if radius is not None:
        bounds = np.array([[-radius] * 3, [radius] * 3], dtype=np.float32)
        if sphere.GetAttribute("radius").Get() != radius or not np.array_equal(
            sphere.GetAttribute("extent").Get(), bounds
        ):
            raise ValueError("USD ball size does not match the engine")
    path = sphere.GetAttribute("xformOp:translate")
    times = path.GetTimeSamples()
    if (
        stage.GetTimeCodesPerSecond() != FPS
        or stage.GetFramesPerSecond() != FPS
        or times != list(expected)
    ):
        raise ValueError("USD ball timing does not match the engine")
    values = np.array([path.Get(t) for t in times])
    if not np.allclose(values, list(expected.values()), atol=1e-9, rtol=0):
        raise ValueError("USD ball positions do not match the engine")


def _write(source, dest, origin, shot, panels, provenance):
    from pxr import Gf, Sdf, Usd, UsdGeom

    stage = Usd.Stage.CreateNew(str(dest))
    layer = stage.GetRootLayer()
    layer.subLayerPaths = [os.path.relpath(source, dest.parent)]
    stage.SetTimeCodesPerSecond(FPS)
    stage.SetFramesPerSecond(FPS)
    stage.SetStartTimeCode(0)
    keys = _keys(shot, origin)
    stage.SetEndTimeCode(max(stage.GetEndTimeCode(), max(keys)))
    stage.SetDefaultPrim(stage.GetPrimAtPath("/World"))
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    install_room(stage, {"changed_objects": panels})
    ball = UsdGeom.Sphere.Get(stage, _BALL)
    radius = shot["properties"]["ball"]["radiusM"]
    ball.GetRadiusAttr().Set(radius)
    ball.CreateExtentAttr([Gf.Vec3f(-radius), Gf.Vec3f(radius)])
    ball.GetVisibilityAttr().Set(UsdGeom.Tokens.inherited)
    path = ball.GetPrim().GetAttribute("xformOp:translate")
    authored = {0: origin, **keys}
    for t, p in authored.items():
        path.Set(Gf.Vec3d(*p), t)
    metadata = dict(
        engine=shot["engine"],
        source_sha256=shot["source_sha256"],
        properties=shot["properties"],
        **provenance,
        units="kg, m, s, rad. Vectors forward, right, up from impact. USD +Y is left.",
        mode="Baked review only. Illustrative properties. No live dynamics or model use.",
        summary=shot["summary"],
        geometry=(
            "Longitudinal section, level across play. Approximate mat edges and floor material."
            if shot["properties"]["barrier"]
            else "Longitudinal section, level across play. Uniform fairway material."
        ),
    )
    if provenance.get("study_source", {}).get("tee_substitution"):
        metadata["geometry"] = (
            "Longitudinal section, level across play. Tee-turf response substituted "
            "for the fairway control. Fairway roll retained. No venue-specific rebound measurement."
        )
    ball.GetPrim().CreateAttribute("dimple:physics", Sdf.ValueTypeNames.String).Set(
        json.dumps(metadata, allow_nan=False, separators=(",", ":"))
    )
    layer.Save()
    _verify_keys(dest, authored, radius)
    return len(authored)


def export(
    scenes, arc, out, ball="golf", golf_aero=None, golf_study=None, setup_id=None
):
    scenes, arc, out = (Path(p).resolve() for p in (scenes, arc, out))
    if out.is_relative_to(scenes) or out.exists():
        raise ValueError("Choose a new review directory outside the release")
    receipt = preflight(scenes)
    from pxr import Usd, UsdGeom

    request = _request(json.loads((scenes / "level.json").read_text()), ball)
    calibration = _calibration(request, golf_aero, golf_study)
    if setup_id is not None:
        request["setupId"] = setup_id
    level = _simulate(arc, request)
    provenance = _provenance(
        request, calibration, level["properties"], level.get("setupId")
    )
    radius = level["properties"]["ball"]["radiusM"]
    report = dict(
        review_only=True,
        source=receipt,
        engine=level["engine"],
        source_sha256=level["source_sha256"],
        **provenance,
        ball=ball,
        fps=FPS,
        impact=IMPACT,
        delivery=request["delivery"],
        venues={},
    )
    overlays = []
    venues = VENUES if golf_study is None else ("Fairway", "Range")
    for venue in venues:
        source = scenes / venue / "Views.usda"
        stage = Usd.Stage.Open(str(source))
        sphere = UsdGeom.Sphere.Get(stage, _BALL)
        origin = np.array(
            sphere.GetPrim().GetAttribute("xformOp:translate").Get(IMPACT)
        )
        origin[2] += radius - sphere.GetRadiusAttr().Get()
        if venue in ("Home", "Bay"):
            shot, panels = _indoor(stage, venue, origin, radius, level, request, arc)
        else:
            shot, panels = _outdoor(stage, venue, origin, level, request, arc)
        overlays.append((source, out / f"{venue}.usda", origin, shot, panels))
        report["venues"][venue] = {k: shot[k] for k in ("launch", "events", "summary")}
    out.mkdir(parents=True)
    for venue, overlay in zip(venues, overlays, strict=True):
        report["venues"][venue]["verified_keys"] = _write(*overlay, provenance)
    (out / "review.json").write_text(
        json.dumps(report, indent=2, allow_nan=False) + "\n"
    )
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scenes", type=Path)
    parser.add_argument("arc", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--ball", choices=("golf", "foam"), default="golf")
    calibration = parser.add_mutually_exclusive_group()
    calibration.add_argument(
        "--golf-aero",
        type=Path,
        help="Private golf aerodynamic coefficients for review only",
    )
    calibration.add_argument(
        "--golf-study",
        type=Path,
        help="Private golf profile for Fairway and Range review only",
    )
    parser.add_argument("--setup-id", help="Exact 7 Iron equipment ID in --golf-study")
    args = parser.parse_args()
    if args.setup_id is not None and not args.golf_study:
        parser.error("--setup-id requires --golf-study")
    if args.ball != "golf" and (args.golf_study or args.golf_aero):
        parser.error("A golf calibration cannot be used for foam")
    report = export(
        args.scenes,
        args.arc,
        args.out,
        args.ball,
        args.golf_aero,
        args.golf_study,
        args.setup_id,
    )
    print(f"{report['engine']} • {args.ball} • baked review only • {args.out}")
    if "study_source" in report:
        stages = report["study_source"]["stages"]
        print("Applied study stages • " + (", ".join(stages) or "none"))
        if "impact" not in stages:
            print("Standard seven-iron impact retained")
        if "tee" in stages:
            print("Tee-turf rebound substituted for fairway. Fairway roll retained.")
    for venue, item in report["venues"].items():
        if item["summary"]["restS"] is None:
            print(f"{venue} ends at the terrain boundary before rest")


if __name__ == "__main__":
    main()
