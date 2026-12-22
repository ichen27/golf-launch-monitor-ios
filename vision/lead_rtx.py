"""Unmarked Ultra Wide Lead bursts from the checked coupled-7i-1 motion bag.

Uses the phone's nominal horizontal FOV at 1080p240 and Dimple's 2:1 analysis
raster. Exposure, rolling shutter, colors, noise and pose are synthetic. Labels
are computed from the same moving USD transforms as the pixels and kept in the
manifest only. Probe PNGs never become training clips.
"""

import argparse
import json
import math
import traceback
from pathlib import Path

import numpy as np

if __package__:
    from . import sweep_rtx as sweep
else:
    import sweep_rtx as sweep

r = sweep.r
SCHEMA = "dimple-lead-ultrawide-v1"
HORIZONTAL_FOV = 106.20069885253906
FOCAL = 480 / math.tan(math.radians(HORIZONTAL_FOV / 2))
TICKS = tuple(range(-12, 25))
SPLITS = ("train", "train", "dev", "test")
COLORS = {
    "white": (0.96, 0.96, 0.96),
    "yellow": (0.97, 0.86, 0.015),
    "lime": (0.49, 0.96, 0.014),
    "orange": (1.0, 0.245, 0.008),
    "pink": (0.97, 0.09, 0.32),
    "blue": (0.33, 0.77, 0.97),
}
VENUES = r.omni_eval.VENUES
FACE_TABLE = Path(__file__).with_name("lead-faces.json")
FACE_HASH = "26f4b21fce783d10f6b16d49ee580546fce2ff671f650a06e35869a48fb1d7d7"


# Disjoint camera seeds across the original and supplemental tee solves.
BAG_OFFSETS = {
    "1baf571c1da177bde83b3a702658c52c7acfa12136bc01278bd72dd191826a71": 0,
    "2a074dd3864b46d23ea988eea179a9de63e2c712d9e089dc494d2ff819144454": 10000,
    "91dd1d32213417039c3ae2cd35aeaf5f9a6ee2a41005d8b97a8f32c0e19ad51f": 20000,
    "91c4b97503b1a5c3ff0c26cbb7ac8bbcec4d11822513abd3fe6a82c4d76c8a04": 30000,
}


def batches(signature, indices=None, start=0, size=None, groups=1):
    """Explicit lists keep their supplied order and publish one take per batch."""
    if signature not in BAG_OFFSETS:
        raise ValueError("Unexpected trajectory package")
    base = BAG_OFFSETS[signature]
    if indices is not None:
        if start or size not in (None, 1) or groups != 1:
            raise ValueError("Use indices alone or contiguous groups")
        data = indices.strip()
        ids = json.loads(data if data.startswith("[") else "[" + data + "]")
        if not ids or any(type(i) is not int for i in ids) or len(set(ids)) != len(ids):
            raise ValueError("Expected distinct integer indices")
        blocks = [range(i, i + 1) for i in ids]
    else:
        size = 2 if size is None else size
        if size <= 0 or groups <= 0 or groups * size > 10000:
            raise ValueError("Invalid batch size or group count")
        blocks = [
            range(start + j * size, start + (j + 1) * size) for j in range(groups)
        ]
    if any(b.start < base or b.stop > base + 10000 for b in blocks):
        raise ValueError("Camera seed outside this package's range")
    return blocks


def camera(rng, tee):
    """Sample a mount directly in ball coordinates. X is downrange, Z is up."""
    for _ in range(400):
        eye = rng.uniform([0.05, 0.80, 0.72], [0.43, 1.50, 1.43])
        az, pitch, roll = np.deg2rad(rng.uniform([0, 33, -5], [42, 66, 5]))
        right = np.array([np.cos(az), np.sin(az), 0])
        forward = np.array([np.sin(az), -np.cos(az), 0]) * np.cos(pitch)
        forward[2] = -np.sin(pitch)
        up = np.cross(forward, right)
        matrix = np.stack(
            (
                right * np.cos(roll) + up * np.sin(roll),
                up * np.cos(roll) - right * np.sin(roll),
                forward,
            )
        )
        c = dict(
            width=960,
            height=540,
            cx=479.5,
            cy=269.5,
            focal=FOCAL,
            eye=eye.tolist(),
            matrix=matrix.tolist(),
            horizontal_fov_deg=HORIZONTAL_FOV,
            pitch_deg=float(np.rad2deg(pitch)),
            roll_deg=float(np.rad2deg(roll)),
        )
        x, y, d = sweep.project(c, [0, 0, r.RADIUS + tee])
        if 240 <= x <= 420 and 200 <= y <= 365 and 7 <= d <= 16:
            return c
    raise ValueError("Address outside the Lead guide")


def scenario(venue, index, rows, *, dense=False):
    """One pass covers every valid delivery, shuffled in club-balanced rounds."""
    if index < 0:
        raise ValueError("Negative index")
    vi = VENUES.index(venue)
    pools = {}
    for row in rows:
        if venue in row["venues"]:
            pools.setdefault(row["club"], []).append(row)
    cycle, slot = divmod(index, sum(map(len, pools.values())))
    order = np.random.default_rng([vi, cycle, 2513])
    groups = list(pools.values())
    for group in groups:
        order.shuffle(group)
    sequence = []
    for j in range(max(map(len, groups))):
        active = [g[j] for g in groups if j < len(g)]
        order.shuffle(active)
        sequence.extend(active)
    row = sequence[slot]
    seed = 4 * index + vi
    rng = np.random.default_rng([seed, 912224])
    light = list(sweep.LEVELS)[(index + vi) % len(sweep.LEVELS)]
    level = sweep.LEVELS[light] * rng.uniform(0.88, 1.15)
    noise = rng.uniform(0.45, 1.55) * min(3, 1 / np.sqrt(level))
    exposure = float(rng.choice([0.25, 0.5, 0.5, 0.5, 1, 2, 3.5])) / 1000
    readout = float(rng.choice([0, 0.8, 1.8, 3, 3, 3, 3.5])) / 1000
    color = (
        "white" if index == 0 or rng.random() < 0.4 else str(rng.choice(list(COLORS)))
    )
    return row, dict(
        seed=seed,
        view="lead",
        split=SPLITS[int(row["id"].split("_")[-1])],
        light=light,
        level=level,
        read_noise=float(noise),
        shot_noise=float(0.018 * noise),
        exposure_s=exposure,
        readout_s=readout,
        shutter_samples=max(
            3,
            math.ceil(
                (abs(readout) + exposure)
                / (min(0.00025, exposure) if dense else exposure)
            ),
        ),
        stationary=(index + 2 * vi) % 11 == 8,
        ball_color=color,
        outfit=int(rng.integers(len(sweep.OUTFITS))),
        clutter=int(rng.integers(4)),
        impact_tick=float(rng.uniform(-0.45, 0.45)),
        camera=camera(rng, row["tee_m"]),
    )


def at_row(c, tick, readout_s, position):
    """Solve for the exposure midpoint of the row seeing a moving landmark."""
    mid = tick
    for _ in range(12):
        xyz = np.asarray(position(mid))
        if (xyz - c["eye"]) @ c["matrix"][2] <= 0:
            return xyz.tolist(), [-10000.0] * 3, float(mid)
        xy = sweep.project(c, xyz)
        row = np.clip((xy[1] + 0.5) / c["height"], 0.0, 1.0)
        target = tick + r.FPS * readout_s * (row - 0.5)
        if abs(target - mid) < 1e-6:
            return xyz.tolist(), xy.tolist(), float(mid)
        mid = float(target)
    raise ValueError("Nonconvergent rolling shutter projection")


def annotations(folder, row, setup, model, anchor, center, ticks):
    """Sample the nominal face sweet spot in the rendered rigid tool frame."""
    from pxr import Usd, UsdGeom

    src = Usd.Stage.Open(str(folder / "Variants" / (row["id"] + ".usdc")))
    gear = UsdGeom.Xformable(src.GetPrimAtPath("/Equipment"))
    mount = np.asarray(model.GetLocalTransformation())
    point = np.array([*json.loads(FACE_TABLE.read_text())[row["club"]], 1.0])
    hit = r.IMPACT - setup["impact_tick"]

    def club(t):
        world = point @ np.asarray(gear.GetLocalTransformation(float(hit + t))) @ mount
        return (world[:3] - anchor) * r.SIGN + [0, 0, r.RADIUS]

    def samples(fn):
        return list(
            zip(*(at_row(setup["camera"], t, setup["readout_s"], fn) for t in ticks))
        )

    ball_xyz, ball_px, ball_t = samples(lambda t: center(hit + t))
    head_xyz, head_px, head_t = samples(club)
    return dict(
        centers_m=ball_xyz,
        ball_px=ball_px,
        ball_row_ticks=ball_t,
        club_m=head_xyz,
        club_px=[p[:2] for p in head_px],
        club_row_ticks=head_t,
    )


def chroma(rgb):
    """BT.601 full-range, centered 4:2:0 samples accompanying 8-bit luma."""
    h, w, _ = rgb.shape
    avg = rgb.reshape(h // 2, 2, w // 2, 2, 3).mean(axis=(1, 3), dtype=np.float32)
    mat = np.array(
        [[-0.168736, 0.5], [-0.331264, -0.418688], [0.5, -0.081312]], np.float32
    )
    return np.clip(np.rint(128 + avg @ mat), 0, 255).astype(np.uint8)


def capture(rep, app, stage, args, dest, state, products, index, rows):
    from pxr import Gf

    row, setup = scenario(args.venue, index, rows, dense=args.dense_shutter)
    tag = f"take{setup['seed']:06}"
    name = f"{args.venue}-{row['id']}-{tag}-lead"
    paint = stage.GetAttributeAtPath("/World/BallPaint/Surface.inputs:diffuseColor")
    if not paint.Set(Gf.Vec3f(*COLORS[setup["ball_color"]])):
        raise ValueError("Missing ball material")
    pose, center, contact, objects = sweep.place(
        stage,
        args.folder,
        state,
        args.venue,
        row,
        dict(setup, cameras={"lead": setup["camera"]}),
        tag,
    )
    ticks = [-12, -4, -1, 0, 2, 6, 12, 22] if args.probe else list(TICKS)
    labels = annotations(args.folder, row, setup, objects[0], state[1], center, ticks)
    pose(r.IMPACT + ticks[0] - setup["impact_tick"])
    for _ in range(12):
        app.update()
    frames, uv = [], []
    offsets, weights = r.omni_exposure.schedule(
        540, setup["exposure_s"], setup["readout_s"], setup["shutter_samples"]
    )
    for tick in ticks:
        samples = []
        for dt in offsets:
            pose(r.IMPACT + tick - setup["impact_tick"] + r.FPS * dt)
            samples.append(
                r.render(rep, app, products, tick == ticks[0] and not samples)["lead"]
            )
        rgb = r.omni_exposure.integrate(samples, weights)
        gray = sweep.sensor_luma(rgb, setup, "lead", tick - TICKS[0])
        if args.probe:
            r.video_club_render.png(dest / f"{name}-{tick}.png", rgb)
        else:
            frames.append(gray)
            if args.rgb:
                uv.append(chroma(rgb))
    for obj in objects:
        obj.MakeInvisible()
    path = dest / f"{name}.npz"
    if not args.probe:
        np.savez_compressed(
            path,
            frames=np.asarray(frames),
            **({"chroma": np.asarray(uv)} if uv else {}),
        )
    return dict(
        **setup,
        **labels,
        id=row["id"],
        club=row["club"],
        venue=args.venue,
        ticks=ticks,
        tee_m=row["tee_m"],
        delivery=row["delivery"],
        launch=None if setup["stationary"] else row["launch"],
        first_contact_tick=None if contact is None else contact + setup["impact_tick"],
        file=None if args.probe else path.name,
        sha256=None if args.probe else r.digest(path),
        chroma_format="bt601-full-centered-420" if uv else None,
    )


def run(app, package, args):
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
    # The shared stage initializes all three cameras. Attach only the Lead reader.
    first = args.batches[0].start
    initial = sweep.scenario(args.venue, first, rows)[1]["cameras"]
    initial["lead"] = scenario(args.venue, first, rows)[1]["camera"]
    state = r.setup(stage, args.folder / "Release", args.venue, initial)
    product = rep.create.render_product("/World/Lead", (960, 540))
    reader = rep.AnnotatorRegistry.get_annotator("rgb")
    reader.attach([product])
    products = {"lead": (product, reader)}
    try:
        for _ in range(85):
            app.update()
        for block in args.batches:
            first = block.start
            dest = args.out / f"{args.venue}-{first:06}"
            dest.mkdir()
            clips = []
            for index in block:
                clips.append(
                    capture(rep, app, stage, args, dest, state, products, index, rows)
                )
                print("CAPTURED", args.venue, index, flush=True)
            data = dict(
                schema=SCHEMA,
                scene=scene,
                expansion_sha256=signature,
                face_sha256=FACE_HASH,
                probe=args.probe,
                clips=clips,
                clock_hz=r.FPS,
                renderer=cfg.get("/rtx/rendermode"),
                spp=cfg.get("/rtx/pathtracing/spp"),
            )
            encoded = json.dumps(data, allow_nan=False)
            for name in ("manifest.json", "complete.json"):
                tmp = dest / "writing"
                tmp.write_text(encoded)
                tmp.replace(dest / name)
            print("DONE", dest.name, r.digest(dest / "complete.json"), flush=True)
    finally:
        reader.detach([product])
        product.destroy()


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("folder", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("venue", choices=VENUES)
    ap.add_argument("--probe", action="store_true")
    ap.add_argument(
        "--rgb", action="store_true", help="Keep chroma alongside lossless luma."
    )
    ap.add_argument("--groups", type=int, default=1)
    ap.add_argument("--size", type=int)
    ap.add_argument("--indices", help="Explicit CSV or JSON list of singleton indices")
    ap.add_argument(
        "--dense-shutter",
        action="store_true",
        help="Limit spacing between exposure taps to 0.25 ms",
    )
    ap.add_argument("--start", type=int, default=0)
    ap.add_argument("--check-only", action="store_true")
    args = ap.parse_args()
    if r.digest(FACE_TABLE) != FACE_HASH:
        raise ValueError("Unexpected club face reference")
    args.folder = args.folder.resolve()
    package = sweep.checked(args.folder)
    try:
        args.batches = batches(
            package[1], args.indices, args.start, args.size, args.groups
        )
    except ValueError as exc:
        ap.error(str(exc))
    if args.check_only:
        for i in (i for block in args.batches for i in block):
            row, setup = scenario(args.venue, i, package[2], dense=args.dense_shutter)
            print(
                json.dumps(
                    dict(
                        **setup,
                        id=row["id"],
                        venue=args.venue,
                        club=row["club"],
                        tee_m=row["tee_m"],
                    )
                )
            )
        return
    if any(
        (args.out / f"{args.venue}-{block.start:06}").exists() for block in args.batches
    ):
        ap.error("One or more requested output batches already exist")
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
        run(app, package, args)
    except Exception:
        traceback.print_exc()
        raise
    finally:
        app.close()


if __name__ == "__main__":
    main()
