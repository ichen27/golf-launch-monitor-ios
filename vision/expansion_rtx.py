"""Render native unmarked, three-position impact bursts from a checked package.

One 240 Hz clock and a 1 ms global exposure are synthetic. No camera recordings
or real launch labels are read. The scene and delivered swing have separate
receipts. A probe can never be consumed by expansion_fit.
"""

import argparse
import hashlib
import json
import time
from pathlib import Path

import numpy as np

if __package__:
    from . import app_rtx, omni_eval, omni_exposure, venue_contact, video_club_render
else:
    import app_rtx
    import omni_eval
    import omni_exposure
    import venue_contact
    import video_club_render

IDS = ("iron_a", "iron_b", "wedge_a", "wedge_b")
VIEWS = ("behind", "trail", "lead")
RENDER = "dimple-rtx-expansion-v1"
LEVELS = {"day": 1.0, "dim": 0.25, "dark": 0.0625}
LIGHTS = ("day", "dim", "dark", "day")
FPS = 240
IMPACT = 324
RADIUS = 0.021335
SIGN = np.array([1, -1, 1])


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def inputs(folder):
    root = folder / "Release"
    variant = folder / "Variants"
    scene = omni_eval.preflight(root)
    manifest = variant / "plan.json"
    plan = json.loads(manifest.read_bytes())
    if (
        plan["scene"] != scene
        or [row["id"] for row in plan["shots"]] != list(IDS)
        or plan["files"]
        != omni_eval.fingerprint(
            variant, [p for p in variant.iterdir() if p != manifest]
        )
    ):
        raise ValueError("Unexpected swing, equipment or launch")
    views = json.loads((root / "venues.json").read_text())["cameras"]
    camera = views["behind"]
    right, up, forward = np.asarray(camera["matrix"])
    camera.update(
        width=960, height=540, matrix=np.array([-up, right, forward]).tolist()
    )
    return scene, digest(manifest), plan["shots"], views


def setup(stage, root, venue, views):
    from pxr import UsdGeom

    stage.GetRootLayer().subLayerPaths = [str((root / venue / "Views.usda").resolve())]
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    stage.SetTimeCodesPerSecond(FPS)
    stage.SetFramesPerSecond(FPS)
    if stage.GetCompositionErrors() or not stage.GetPrimAtPath("/World/Venue/Set"):
        raise ValueError("Missing stage components")
    stage.GetPrimAtPath("/World/Actor").SetActive(False)
    # Keep the original turf at address. Never replay the reference divot
    # during a different delivery.
    response = stage.GetPrimAtPath("/World/Venue/Set/Response")
    if response:
        for mesh in response.GetChildren():
            points = mesh.GetAttribute("points")
            if points and points.ValueMightBeTimeVarying():
                points.Set(points.Get(320))
    sphere = UsdGeom.Sphere.Get(stage, "/World/ShotBall")
    if abs(sphere.GetRadiusAttr().Get() - RADIUS) > 1e-8:
        raise ValueError("Expected a regulation ball")
    pos = sphere.GetPrim().GetAttribute("xformOp:translate")
    anchor = np.asarray(pos.Get(IMPACT))
    sphere.GetVisibilityAttr().Set("inherited")
    # White ball in every comparison. Leave the original venue lights intact
    # until the per-shot scale is applied.
    from pxr import Gf

    stage.GetPrimAtPath("/World/BallPaint/Surface").GetAttribute(
        "inputs:diffuseColor"
    ).Set(Gf.Vec3f(0.96))
    lights = []
    for p in stage.Traverse():
        if p.GetTypeName().endswith("Light"):
            attr = p.GetAttribute("inputs:intensity")
            if attr and attr.Get() is not None:
                lights.append((attr, attr.Get()))
    if not lights:
        raise ValueError("No venue lighting")
    for view in VIEWS:
        c = views[view]
        if (c["width"], c["height"]) != (960, 540):
            raise ValueError("Incorrect native camera dimensions")
        app_rtx.set_camera(
            stage, view, dict(c, width=1920, height=1080, focal=2 * c["focal"]), anchor
        )
    return pos, anchor, lights


def motion(variants, venue, ident, anchor):
    """Keep indoor impacts at fractional ticks, including within one exposure."""
    if venue in ("Home", "Bay"):
        result = json.loads((variants / f"{ident}-{venue}.json").read_bytes())
        contact = result["contacts"][0]["tick"] - IMPACT
        keys = venue_contact.keyed_centers(result)
        changes = result
    else:
        result = json.loads((variants / f"{ident}-flight.json").read_bytes())
        contact = None
        keys = list(enumerate(anchor + np.asarray(result["positions_m"]) * SIGN))
        changes = None
    t, path = map(np.asarray, zip(*keys))
    if not (np.all(np.diff(t) > 0) and t[0] <= 320 and t[-1] > 349):
        raise ValueError("Incomplete trajectory")

    def at(tick):
        return np.array([np.interp(tick, t, p) for p in path.T])

    if np.linalg.norm(at(IMPACT) - anchor) > 1e-7:
        raise ValueError("Ball at contact disagrees with the player")
    return at, contact, changes


def delivery(stage, folder, venue, row, state):
    pos, anchor, lights = state
    ident = row["id"]
    # Rotate the lighting assignment across venues so every swing and club
    # appears at all three light levels.
    light = LIGHTS[(IDS.index(ident) + omni_eval.VENUES.index(venue)) % len(LIGHTS)]
    for attr, original in lights:
        attr.Set(original * LEVELS[light])
    variants = folder / "Variants"
    at, contact, room = motion(variants, venue, ident, anchor)
    if (
        room
        and room["changed_objects"]
        and not stage.GetPrimAtPath("/World/Venue/Set/Objects/Padded_practice_wall")
    ):
        venue_contact.install_room(stage, room)
    model, update, count = video_club_render.prepare(
        stage, folder / "Release" / "Rig", ident, override=variants / (ident + ".usdc")
    )
    if count != 593:
        raise ValueError("Incomplete animation")

    def pose(tick):
        pos.Set(tuple(at(tick)))
        update(tick)

    def center(tick):
        return ((at(tick) - anchor) * SIGN + [0, 0, RADIUS]).tolist()

    return model, pose, center, light, contact


def render(rep, app, products, settle):
    rep.orchestrator.step(rt_subframes=1, delta_time=0.0)
    failures = []
    for attempt in range(8):
        rep.orchestrator.step(
            rt_subframes=8 if settle or attempt else 1, delta_time=0.0
        )
        result = {}
        for view, (_, reader) in products.items():
            image = np.asarray(reader.get_data())
            if image.size == 0 or (image.ndim == 0 and image.item() is None):
                reason = "missing frame"
            elif (
                image.ndim != 3
                or image.shape[:2] != (540, 960)
                or image.shape[2] < 3
                or image.dtype != np.uint8
            ):
                reason = f"format {image.shape} {image.dtype}"
            else:
                sample = image[::16, ::16, :3]
                spread = sample.std()
                reason = (
                    f"uniform mean={sample.mean():.2f} std={spread:.2f}"
                    if spread < 2
                    else None
                )
            if reason:
                failures.append(f"{attempt + 1} {view} {reason}")
                break
            result[view] = image[:, :, :3].copy()
        if len(result) == len(products):
            return result
        for _ in range(4):
            app.update()
    raise RuntimeError("Invalid RTX buffer. " + " | ".join(failures))


def capture(rep, app, stage, folder, out, venue, views, rows, probe):
    state = setup(stage, folder / "Release", venue, views)
    products = {}
    clips = []
    ticks = [-2, 0, 2, 6, 12, 22] if probe else range(-2, 25)
    offsets, weights = omni_exposure.schedule(540, 0.001, 0.0, 3)
    try:
        for name in VIEWS:
            product = rep.create.render_product("/World/" + name.title(), (960, 540))
            rgb = rep.AnnotatorRegistry.get_annotator("rgb")
            rgb.attach([product])
            products[name] = product, rgb
        for _ in range(85):
            app.update()
        for row in rows:
            start = time.monotonic()
            ident = row["id"]
            model, pose, center, light, contact = delivery(
                stage, folder, venue, row, state
            )
            pose(float(IMPACT - 2))
            model.MakeVisible()
            for _ in range(12):
                app.update()
            frames = {name: [] for name in VIEWS}
            for tick in ticks:
                samples = []
                for offset in offsets:
                    pose(float(IMPACT + tick + offset * FPS))
                    samples.append(
                        render(rep, app, products, tick == -2 and not samples)
                    )
                for name in VIEWS:
                    image = omni_exposure.integrate(
                        [sample[name] for sample in samples], weights
                    )
                    if probe:
                        video_club_render.png(
                            out / f"{venue}-{ident}-{name}-{tick}.png", image
                        )
                    else:
                        y = np.rint(
                            image @ np.array([0.299, 0.587, 0.114], np.float32)
                        ).astype(np.uint8)
                        frames[name].append(y)
                if tick in (-2, 6, 16, 24):
                    print(
                        "FRAME",
                        venue,
                        ident,
                        light,
                        tick,
                        round(time.monotonic() - start, 1),
                        flush=True,
                    )
            model.MakeInvisible()
            if not probe:
                for name in VIEWS:
                    dest = out / f"{venue}-{ident}-{name}.npz"
                    np.savez_compressed(dest, frames=np.asarray(frames[name]))
                    clips.append(
                        dict(
                            id=ident,
                            club=row["club"],
                            venue=venue,
                            light=light,
                            view=name,
                            file=dest.name,
                            sha256=digest(dest),
                            camera=views[name],
                            centers_m=[center(IMPACT + t) for t in ticks],
                            first_contact_tick=contact,
                        )
                    )
    finally:
        for product, rgb in products.values():
            rgb.detach([product])
            product.destroy()
    return clips


def run(app, folder, out, venues, probe, checked):
    import carb.settings
    import omni.replicator.core as rep
    import omni.usd

    scene, signature, rows, views = checked
    cfg = carb.settings.get_settings()
    cfg.set("/rtx/rendermode", "PathTracing")
    for key in ("spp", "totalSpp"):
        cfg.set("/rtx/pathtracing/" + key, 2)
    cfg.set("/rtx/pathtracing/optixDenoiser/enabled", True)
    cfg.set("/rtx/post/motionblur/enabled", False)
    cfg.set("/rtx/domeLight/visibleInPrimaryRay", True)
    ctx = omni.usd.get_context()
    for i, venue in enumerate(venues):
        if i:
            ctx.new_stage()
            for _ in range(12):
                app.update()
        site = out / venue
        site.mkdir()
        clips = capture(
            rep, app, ctx.get_stage(), folder, site, venue, views, rows, probe
        )
        data = dict(
            schema=RENDER,
            scene=scene,
            expansion_sha256=signature,
            probe=probe,
            clips=clips,
            renderer=cfg.get("/rtx/rendermode"),
            spp=cfg.get("/rtx/pathtracing/spp"),
            shutter_samples=3,
            exposure_s=0.001,
            clock_hz=FPS,
            readout_s=0.0,
        )
        (site / "complete.json").write_text(json.dumps(data, allow_nan=False))
        print("DONE", venue, digest(site / "complete.json"), flush=True)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("folder", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument(
        "--venues", nargs="+", choices=omni_eval.VENUES, default=omni_eval.VENUES
    )
    ap.add_argument("--probe", action="store_true")
    args = ap.parse_args()
    checked = inputs(args.folder)
    args.out.mkdir()
    from isaacsim import SimulationApp

    app = SimulationApp(
        dict(
            headless=True,
            width=960,
            height=540,
            renderer="PathTracing",
            samples_per_pixel_per_frame=2,
            denoiser=True,
            multi_gpu=False,
            anti_aliasing=0,
            extra_args=["--/rtx/post/motionblur/enabled=false"],
        )
    )
    try:
        run(app, args.folder, args.out, args.venues, args.probe, checked)
    finally:
        app.close()


if __name__ == "__main__":
    main()
