"""Rolling, restartable Omniverse camera batches on the checked swing family.

One process per visible GPU. Use --probe before --groups. Neither launch
values, camera profiles from the field, nor drawing helpers enter the pixels.
"""

import argparse
import json
import traceback
from pathlib import Path

import numpy as np

if __package__:
    from . import expansion_rtx as r
    from .flight_optics import make_camera, project
else:
    import expansion_rtx as r
    from flight_optics import make_camera, project

SCHEMA = "dimple-rtx-sweep-v1"
LEVELS = dict(bright=1.55, day=1.0, dim=0.25, dark=0.0625, twilight=0.115)
EXPOSURES = (0.00025, 0.0005, 0.001, 0.0016, 0.002, 0.0035)
VIEWS = r.VIEWS


# Material overrides only. No new motion source or golfer identity is
# implied by the wardrobe. Linear diffuse reflectance in USD scene space.
OUTFITS = (
    ((0.58, 0.62, 0.68), (0.036, 0.044, 0.065), (0.7, 0.71, 0.72)),
    ((0.11, 0.19, 0.33), (0.24, 0.19, 0.13), (0.045, 0.048, 0.055)),
    ((0.024, 0.15, 0.095), (0.50, 0.41, 0.29), (0.78, 0.76, 0.70)),
    ((0.43, 0.047, 0.04), (0.19, 0.2, 0.22), (0.14, 0.12, 0.08)),
    ((0.036, 0.038, 0.04), (0.072, 0.068, 0.071), (0.029, 0.03, 0.031)),
)


def wardrobe(stage, model, index):
    """Leave skinned geometry and the wrist sockets intact."""
    from pxr import Gf

    jersey, trousers, shoes = OUTFITS[index]
    tones = dict(Jersey=jersey, Cap=jersey, Trousers=trousers, Canvas=shoes, Cord=shoes)
    root = str(model.GetPath()) + "/Golfer/Looks/"
    for name, color in tones.items():
        path = root + name + "/Surface.inputs:diffuseColor"
        attr = stage.GetAttributeAtPath(path)
        if not attr or not attr.Set(Gf.Vec3f(*color)):
            raise ValueError("Missing material " + name)


def sensor_luma(rgb, setup, view, tick):
    """Unmarked sensor stress cases. Noise levels are synthetic, not a device fit."""
    gray = rgb @ np.array([0.299, 0.587, 0.114], np.float32)
    if setup.get("read_noise", 0):
        rng = np.random.default_rng([setup["seed"], VIEWS.index(view), tick + 2, 722])
        sigma = np.sqrt(setup["read_noise"] ** 2 + gray * setup["shot_noise"])
        gray += sigma * rng.standard_normal(gray.shape, dtype=np.float32)
    return np.clip(np.rint(gray), 0, 255).astype(np.uint8)


def checked(folder):
    scene = r.omni_eval.preflight(folder / "Release")
    variants = folder / "Variants"
    path = variants / "plan.json"
    plan = json.loads(path.read_bytes())
    rows = plan["shots"]
    if (
        scene != plan["scene"]
        or plan["files"]
        != r.omni_eval.fingerprint(
            variants, [p for p in variants.iterdir() if p != path]
        )
        or len({row["id"] for row in rows}) != 52
        or len({row["club"] for row in rows}) != 13
        or any(row["max_wrist_gap_mm"] > 0.4 or row["min_sole_mm"] < 0 for row in rows)
    ):
        raise ValueError("Inconsistent motion family")
    return scene, r.digest(path), rows


def scenario(venue, index, rows):
    """Cover all admissible clubs before repeating the motion in a new setup."""
    if index < 0 or venue not in r.omni_eval.VENUES:
        raise ValueError("Invalid sequence")
    vi = r.omni_eval.VENUES.index(venue)
    pool = [row for row in rows if venue in row["venues"]]
    cycle, slot = divmod(index, len(pool))
    order = np.random.default_rng([vi, cycle, 520]).permutation(len(pool))
    delivery = pool[order[slot]]
    seed = index * 4 + vi
    rng = np.random.default_rng([seed, 20261222])
    light = list(LEVELS)[(index + vi) % len(LEVELS)]
    level = LEVELS[light] * rng.uniform(0.82, 1.16)
    # Vary exposure separately from light level. The first cycle covers all
    # light/shutter pairs, plus both global and row-dependent sampling.
    shutter = EXPOSURES[(index + vi * 2) % len(EXPOSURES)]
    readout = 0.0 if (index // 30 + vi) % 2 == 0 else min(1.8 * shutter, 0.0018)
    cameras = {}
    for view in VIEWS:
        for _ in range(80):
            camera = make_camera(rng, view)
            if view == "lead" and index % 3 == 1:
                # Include shallower side angles and off-centre addresses.
                camera["eye"][2] *= 0.84
            roll = np.deg2rad(rng.uniform(-3, 3))
            a, b, c = np.array(camera["matrix"])
            camera["matrix"] = np.stack(
                [
                    a * np.cos(roll) + b * np.sin(roll),
                    b * np.cos(roll) - a * np.sin(roll),
                    c,
                ]
            ).tolist()
            x, y, _ = project(camera, [0, 0, r.RADIUS + delivery["tee_m"]])
            if 40 < x < 919 and 40 < y < 499:
                break
        else:
            raise ValueError("Lost address")
        cameras[view] = camera
    # Preserve the first 16 registered deliveries per venue as clean renders.
    # Later batches vary clothing independently of the club and use correlated
    # light/noise levels without giving the detector a position or trajectory.
    extras = {}
    if index >= 16:
        outfit = int(rng.integers(len(OUTFITS)))
        gain = rng.choice([0.0, 0.5, 1.0, 1.5]) * min(3.0, 1 / max(0.1, np.sqrt(level)))
        extras = dict(
            outfit=outfit, read_noise=float(gain), shot_noise=float(0.018 * gain)
        )
    return delivery, dict(
        **extras,
        seed=seed,
        light=light,
        level=level,
        stationary=(index + vi * 2) % 9 == 5,
        exposure_s=shutter,
        readout_s=readout,
        shutter_samples=3,
        clutter=(index + vi) % 4,
        cameras=cameras,
    )


def place(stage, folder, state, venue, row, setup, name):
    from pxr import Gf, UsdGeom, UsdShade

    pos, anchor, lights = state
    variants = folder / "Variants"
    ident = row["id"]
    tee = row["tee_m"]
    for attr, power in lights:
        attr.Set(power * setup["level"])
    for view, c in setup["cameras"].items():
        r.app_rtx.set_camera(
            stage, view, dict(c, width=1920, height=1080, focal=2 * c["focal"]), anchor
        )
    at, contact, room = r.motion(variants, venue, ident, anchor + [0, 0, tee])
    if (
        room
        and room["changed_objects"]
        and not stage.GetPrimAtPath("/World/Venue/Set/Objects/Padded_practice_wall")
    ):
        r.venue_contact.install_room(stage, room)
    model, update, count = r.video_club_render.prepare(
        stage, folder / "Release/Rig", name, override=variants / (ident + ".usdc")
    )
    if count != 593:
        raise ValueError("Missing swing samples")
    if "outfit" in setup:
        wardrobe(stage, model, setup["outfit"])
    if setup["stationary"]:
        # Shift the entire golfer and club laterally so it misses the ball.
        model.AddTranslateOp().Set(Gf.Vec3d(0, 0, -0.21))
        contact = None
    material = UsdShade.Material.Get(stage, "/World/BallPaint")
    props = UsdGeom.Xform.Define(stage, "/World/Props" + name)
    if tee:
        peg = UsdGeom.Cylinder.Define(stage, str(props.GetPath()) + "/Tee")
        peg.GetHeightAttr().Set(tee)
        peg.GetRadiusAttr().Set(0.003)
        peg.AddTranslateOp().Set(Gf.Vec3d(*(anchor - [0, 0, r.RADIUS - tee / 2])))
    for i in range(setup["clutter"]):
        sphere = UsdGeom.Sphere.Define(stage, str(props.GetPath()) + f"/Spare{i}")
        sphere.GetRadiusAttr().Set(r.RADIUS)
        sphere.AddTranslateOp().Set(
            Gf.Vec3d(*(anchor + [-0.18 - 0.08 * i, -0.18 - 0.05 * (i % 2), 0]))
        )
        UsdShade.MaterialBindingAPI.Apply(sphere.GetPrim()).Bind(material)

    def position(t):
        return at(r.IMPACT if setup["stationary"] else t)

    def pose(t):
        update(float(t))
        pos.Set(tuple(position(t)))

    def center(t):
        return ((position(t) - anchor) * r.SIGN + [0, 0, r.RADIUS]).tolist()

    return pose, center, contact, (model, props)


def capture(
    rep, app, stage, folder, output, state, venue, products, index, rows, probe
):
    row, setup = scenario(venue, index, rows)
    tag = f"take{setup['seed']:06}"
    name = f"{venue}-{row['id']}-{tag}"
    pose, center, contact, objects = place(stage, folder, state, venue, row, setup, tag)
    ticks = [-2, 0, 2, 6, 12, 22] if probe else list(range(-2, 25))
    pose(r.IMPACT - 2)
    for _ in range(12):
        app.update()
    frames = {v: [] for v in VIEWS}
    offsets, weights = r.omni_exposure.schedule(
        540, setup["exposure_s"], setup["readout_s"], setup["shutter_samples"]
    )
    for t in ticks:
        samples = []
        for dt in offsets:
            pose(r.IMPACT + t + r.FPS * dt)
            samples.append(r.render(rep, app, products, t == -2 and not samples))
        for v in VIEWS:
            rgb = r.omni_exposure.integrate([s[v] for s in samples], weights)
            if probe:
                r.video_club_render.png(output / f"{name}-{v}-{t}.png", rgb)
            else:
                frames[v].append(sensor_luma(rgb, setup, v, t))
    for obj in objects:
        obj.MakeInvisible()
    cameras = setup.pop("cameras")
    clips = []
    for v in VIEWS:
        path = output / f"{name}-{v}.npz"
        if not probe:
            np.savez_compressed(path, frames=np.asarray(frames[v]))
        clips.append(
            dict(
                **setup,
                id=row["id"],
                club=row["club"],
                venue=venue,
                view=v,
                camera=cameras[v],
                tee_m=row["tee_m"],
                file=path.name if not probe else None,
                sha256=r.digest(path) if not probe else None,
                centers_m=[center(r.IMPACT + t) for t in ticks],
                first_contact_tick=contact,
            )
        )
    return clips


def run(app, package, folder, out, venue, start, groups, size, probe):
    import carb.settings
    import omni.replicator.core as rep
    import omni.usd

    scene, signature, rows = package
    cfg = carb.settings.get_settings()
    cfg.set("/rtx/rendermode", "PathTracing")
    for k in ("spp", "totalSpp"):
        cfg.set("/rtx/pathtracing/" + k, 2)
    cfg.set("/rtx/pathtracing/optixDenoiser/enabled", True)
    cfg.set("/rtx/post/motionblur/enabled", False)
    cfg.set("/rtx/domeLight/visibleInPrimaryRay", True)
    stage = omni.usd.get_context().get_stage()
    initial = scenario(venue, start, rows)[1]
    state = r.setup(stage, folder / "Release", venue, initial["cameras"])
    products = {}
    try:
        for v in VIEWS:
            product = rep.create.render_product("/World/" + v.title(), (960, 540))
            rgb = rep.AnnotatorRegistry.get_annotator("rgb")
            rgb.attach([product])
            products[v] = product, rgb
        for _ in range(85):
            app.update()
        for block in range(groups):
            first = start + block * size
            dest = out / f"{venue}-{first:06}"
            dest.mkdir()
            clips = []
            for index in range(first, first + size):
                clips.extend(
                    capture(
                        rep,
                        app,
                        stage,
                        folder,
                        dest,
                        state,
                        venue,
                        products,
                        index,
                        rows,
                        probe,
                    )
                )
                print("CAPTURED", venue, index, flush=True)
            data = dict(
                schema=SCHEMA,
                scene=scene,
                expansion_sha256=signature,
                probe=probe,
                clips=clips,
                clock_hz=r.FPS,
                renderer=cfg.get("/rtx/rendermode"),
                spp=cfg.get("/rtx/pathtracing/spp"),
            )
            tmp = dest / "writing"
            tmp.write_text(json.dumps(data, allow_nan=False))
            tmp.replace(dest / "complete.json")
            print("DONE", dest.name, r.digest(dest / "complete.json"), flush=True)
    finally:
        for p, reader in products.values():
            reader.detach([p])
            p.destroy()


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("folder", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("venue", choices=r.omni_eval.VENUES)
    ap.add_argument("--probe", action="store_true")
    ap.add_argument("--groups", type=int, default=1)
    ap.add_argument("--size", type=int, default=2)
    ap.add_argument("--start", type=int, default=0)
    args = ap.parse_args()
    package = checked(args.folder)
    if args.groups <= 0 or args.start < 0 or args.size <= 0:
        ap.error("Expected a positive batch")
    args.out.mkdir(exist_ok=True)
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
        run(
            app,
            package,
            args.folder,
            args.out,
            args.venue,
            args.start,
            args.groups,
            args.size,
            args.probe,
        )
    except Exception:
        # Some Kit versions exit from close() before printing Python errors.
        traceback.print_exc()
        raise
    finally:
        app.close()


if __name__ == "__main__":
    main()
