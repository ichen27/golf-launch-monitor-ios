"""Bind the checked swing family to new, isolated Lead camera review layers."""

import json
import os

import numpy as np

from flight import RADIUS

from . import camera, fit, trajectory

HIT = 324
SIGN = np.array([1.0, -1.0, 1.0])
SPLITS = ("train", "train", "dev", "test")
HEADS = {"tsi3": "Driver", "stealth_plus": "Driver", "pro241": "7i"}
OUTDOOR = ("Fairway", "Range")


def plan(rows, repeats=2, seed=2930):
    """Change the camera, conditions and venue within a locked motion split."""
    if repeats < 1 or seed < 0:
        raise ValueError("Expected positive repeats and nonnegative seed")
    for j in range(repeats):
        for n, (key, club) in enumerate(HEADS.items()):
            family = sorted(
                (r for r in rows if r["club"] == club), key=lambda r: r["id"]
            )
            if [int(r["id"].split("_")[-1]) for r in family] != list(range(4)):
                raise ValueError("Expected the complete four-motion family")
            for i, row in enumerate(family):
                venues = [
                    v for v in ("Fairway", "Range", "Bay", "Home") if v in row["venues"]
                ]
                # At least one outdoor take for every motion. Home is kept
                # diagnostic, even on train motions, to preserve its venue holdout.
                pool = [v for v in venues if (v in OUTDOOR) == (j % 2 == 0)] or venues
                venue = pool[(n + i + j // 2) % len(pool)]
                clip_seed = seed + j * 12 + n * 4 + i
                rng = np.random.default_rng(clip_seed)
                close = bool((i + n + j) % 2)
                tee = row["tee_m"]
                cam = camera.camera(rng, tee, close=close)
                indoor = venue not in OUTDOOR
                grade = [0.0, 0.0175, -0.02, 0.01][(i + n + j) % 4]
                conditions = dict(
                    tee_m=tee,
                    surface="mat"
                    if indoor
                    else ("fairway", "rough", "green")[(i + n + j) % 3],
                    slope=0.0 if indoor else grade,
                    elevation_m=0
                    if indoor
                    else (0, 450, 1350, 2100)[(i + n + j // 2) % 4],
                    wind_mps=[0, 0]
                    if indoor
                    else rng.uniform([-2, -3], [2, 3]).tolist(),
                )
                # Two illuminated anchor scenarios and two lower-light stress cases.
                level = (1.05, 0.8, 0.38, 0.65)[(i + j + n) % 4]
                exposure = float(rng.choice([0.00040, 0.00055, 0.00080]))
                readout = float(rng.choice([0, 0.0006, 0.0012]))
                yield dict(
                    clip_id=f"{key}-{row['id']}-{venue}-{clip_seed}",
                    motion_id=row["id"],
                    split=SPLITS[i],
                    head=key,
                    venue=venue,
                    diagnostic=venue == "Home",
                    seed=clip_seed,
                    camera=cam,
                    phase=float(rng.uniform(-0.45, 0.45)),
                    level=level,
                    exposure_s=exposure,
                    readout_s=readout,
                    samples=max(3, int(np.ceil((readout + exposure) / 0.0003))),
                    conditions=conditions,
                    hit=True,
                )


def delivery(row):
    d = row["delivery"]
    if (
        d["fps"] != camera.FPS
        or d["impact_tick"] != HIT
        or abs(d["contact_residual_mm"]) > 0.25
    ):
        raise ValueError("Motion does not meet the delivery clock or contact tolerance")
    return dict(
        club_mph=d["club_speed_mps"] / 0.44704,
        loft_deg=d["dynamic_loft_deg"],
        **{
            k: d[k] for k in ("attack_deg", "path_deg", "face_deg", "toe_mm", "high_mm")
        },
    )


def path_for(api, package, anchor, spec, state, launch):
    """Intersect new trajectories with the actual bowed screen or padded wall."""
    conditions = spec["conditions"]
    tee = conditions["tee_m"]
    rest = [0, 0, RADIUS + tee]
    if not spec["hit"]:
        return dict(
            times_s=[0.0, 0.2],
            positions_m=[rest, rest],
            events=[],
            phases=["still"] * 2,
        )
    path = trajectory.simulate(state, launch, **conditions)
    if spec["venue"] in OUTDOOR:
        return path
    contact = api.r.venue_contact
    offsets = np.zeros((HIT + 49, 3))
    offsets[HIT + 1 :] = np.asarray(path["positions_m"][1:49]) - rest
    room = contact.rebound(package / "Release", spec["venue"], flight=offsets, tee=tee)
    knots = contact.keyed_centers(room)
    first = room["contacts"][0]["tick"]

    def relative(pos):
        return ((np.asarray(pos) - anchor) * SIGN + [0, 0, RADIUS]).tolist()

    keys = [(t, relative(pos)) for t, pos in knots if t >= HIT]
    events = [path["events"][0]] + [
        dict(
            kind="barrier" if i == 0 else "floor",
            time_s=(e["tick"] - HIT) / camera.FPS,
            position_m=relative(e["position_m"]),
            object=e["object"],
            incoming_mps=(SIGN * e["before_mps"]).tolist(),
            outgoing_mps=(SIGN * e["after_mps"]).tolist(),
        )
        for i, e in enumerate(room["contacts"])
    ]
    return dict(
        times_s=[(t - HIT) / camera.FPS for t, _ in keys],
        positions_m=[pos for _, pos in keys],
        events=events,
        summary=dict(
            first_barrier_s=(first - HIT) / camera.FPS,
            rest_s=(room["rest_tick"] - HIT) / camera.FPS,
            rest_m=keys[-1][1],
        ),
        materials=room["materials"],
        environment=path["environment"],
    )


def _motion_keyframes(path):
    keys = dict(zip(path["times_s"], path["positions_m"], strict=True))
    for e in path["events"]:
        keys[e["time_s"]] = e["position_m"]
    t = sorted(keys)
    return np.array(t), np.array([keys[k] for k in t])


class Scene:
    def __init__(self, api, package, row, spec, bundle, mode):
        from pxr import Usd, UsdGeom

        self.api, self.package, self.spec, self.row = api, package, spec, row
        self.stage = stage = Usd.Stage.CreateInMemory()
        self.cam = spec["camera"]
        venue = spec["venue"]
        if (
            row["id"] != spec["motion_id"]
            or row["club"] != HEADS[spec["head"]]
            or venue not in row["venues"]
        ):
            raise ValueError("Unmatched source motion, head or venue")
        self.settings = dict(
            cameras={"lead": self.cam},
            level=spec["level"],
            stationary=not spec["hit"],
            clutter=spec["seed"] % 3,
        )
        self.state = api.r.setup(
            stage, package / "Release", venue, dict.fromkeys(api.sweep.VIEWS, self.cam)
        )
        self.anchor = self.state[1]
        self.origin = self.anchor - [0, 0, RADIUS]
        self.update, _, _, objs = api.sweep.place(
            stage, package, self.state, venue, row, self.settings, "Clip"
        )
        self.mount = np.asarray(objs[0].GetLocalTransformation())
        self.swing = package / "Variants" / (row["id"] + ".usdc")
        self.src = Usd.Stage.Open(str(self.swing))
        self.tool = UsdGeom.Xformable(self.src.GetPrimAtPath("/Equipment"))
        self.point = np.array(
            [*json.loads(api.FACE_TABLE.read_text())[row["club"]], 1.0]
        )
        self.delivery = delivery(row)
        self.launch = (
            fit.launch(bundle, spec["head"], self.delivery, mode=mode)
            if spec["hit"]
            else None
        )
        self.path = path_for(
            api, package, self.anchor, spec, bundle["flight"], self.launch
        )
        self.times, self.positions = _motion_keyframes(self.path)
        self.stop = next(
            (
                e["time_s"]
                for e in self.path["events"]
                if e["kind"] in ("barrier", "landing")
            ),
            None,
        )
        self.clock = (np.array(camera.TICKS) - spec["phase"]) / camera.FPS
        self.frames = self.labels()
        if (
            abs(self.times[0]) > 1e-10
            or np.linalg.norm(self.positions[0] - [0, 0, RADIUS + row["tee_m"]]) > 1e-7
        ):
            raise ValueError("Discontinuous launch origin")

    def ball(self, t):
        return np.array([np.interp(t, self.times, col) for col in self.positions.T])

    def transform(self, t):
        return (
            np.asarray(self.tool.GetLocalTransformation(float(HIT + camera.FPS * t)))
            @ self.mount
        )

    def club(self, t):
        return ((self.point @ self.transform(t))[:3] - self.origin) * SIGN

    def labels(self, visible=None):
        return camera.labels(
            self.cam,
            self.clock,
            self.ball,
            self.club,
            readout_s=self.spec["readout_s"],
            exposure_s=self.spec["exposure_s"],
            visible=visible,
            hit=self.spec["hit"],
            first_contact_s=self.stop,
        )

    def pose(self, t):
        self.update(float(HIT + camera.FPS * t))
        self.state[0].Set(tuple(self.origin + SIGN * self.ball(t)))

    def write_layer(self, file):
        """Compose an independent USD with referenced skin, tool and venue."""
        from pxr import Gf, Usd, UsdGeom

        stage = Usd.Stage.CreateNew(str(file))
        pos, _, lights = self.api.r.setup(
            stage,
            self.package / "Release",
            self.spec["venue"],
            dict.fromkeys(self.api.sweep.VIEWS, self.cam),
        )
        # Keep dependencies portable when the private package and output move together.
        layer = stage.GetRootLayer()
        layer.subLayerPaths = [os.path.relpath(layer.subLayerPaths[0], file.parent)]
        stage.SetStartTimeCode(310)
        stage.SetEndTimeCode(350)
        for attr, value in lights:
            attr.Set(value * self.spec["level"])
        if self.spec["venue"] == "Home":
            room = json.loads(
                (
                    self.package / "Variants" / (self.row["id"] + "-Home.json")
                ).read_text()
            )
            self.api.r.venue_contact.install_room(stage, room)
        player = UsdGeom.Xform.Define(stage, "/World/PlayerClip")
        player.AddTransformOp().Set(Gf.Matrix4d(self.mount.tolist()))
        for part in ("Golfer", "Equipment"):
            prim = stage.OverridePrim("/World/PlayerClip/" + part)
            prim.GetReferences().AddReference(
                os.path.relpath(self.swing, file.parent), "/" + part
            )
        # Reuse the same static tee and distractors as the local sensor pass.
        from pxr import Sdf

        props = "/World/PropsClip"
        Sdf.CopySpec(self.stage.GetRootLayer(), props, layer, props)
        for tick in [310, *range(HIT, 351)]:
            pos.Set(
                Gf.Vec3d(*(self.origin + SIGN * self.ball((tick - HIT) / camera.FPS))),
                float(tick),
            )
        for t, p in zip(self.times, self.positions, strict=True):
            if 0 < t < (350 - HIT) / camera.FPS:
                pos.Set(
                    Gf.Vec3d(*(self.origin + SIGN * p)), float(HIT + camera.FPS * t)
                )
        if stage.GetCompositionErrors():
            raise ValueError("Cannot compose review scene")
        layer.Save()
        self.check_layer(file)

    def check_layer(self, file):
        from pxr import Usd, UsdGeom

        stage = Usd.Stage.Open(str(file))
        if stage.GetCompositionErrors() or not stage.GetPrimAtPath(
            "/World/PlayerClip/Golfer/Skeleton"
        ):
            raise ValueError("Incomplete rig in review layer")
        tool = stage.GetPrimAtPath("/World/PlayerClip/Equipment")
        pos = stage.GetAttributeAtPath("/World/ShotBall.xformOp:translate")
        for tick in (312, 323.5, 324, 325.5, 338, 348):
            t = (tick - HIT) / camera.FPS
            actual = (
                self.point
                @ np.array(UsdGeom.XformCache(tick).GetLocalToWorldTransform(tool))
            )[:3]
            if (
                np.linalg.norm(actual - self.origin - SIGN * self.club(t)) > 1e-6
                or np.linalg.norm(
                    np.asarray(pos.Get(tick)) - self.origin - SIGN * self.ball(t)
                )
                > 1e-6
            ):
                raise ValueError("Layer differs from the labelled motion")
