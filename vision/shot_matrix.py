"""Synthetic shot design, in mph, degrees, millimeters and seconds.

Profiles are sampling assumptions, never measured specifications. The impact
model supplies the base launch. Exceptional contacts have explicit overrides.
"""

from collections import defaultdict
from math import cos, hypot, radians, sin

import numpy as np

from flight import INITIAL, RADIUS, FoamAir, step
from vision.curriculum import BAG, Club
from vision.impact import Delivery, direction, unit
from vision.paired_contact import impact, launch_values

CLUBS = {"Driver": Club("driver", 10.5, 106, 1.135, 0.203)}
for number, loft in zip((2, 3, 4, 5, 7, 9), (13, 15, 17, 19, 22, 25)):
    CLUBS[f"{number}W"] = Club(
        "wood", loft, 103 - number * 1.7, 1.13 - 0.012 * number, 0.207 + 0.003 * number
    )
for number in range(2, 8):
    CLUBS[f"{number}H"] = Club(
        "hybrid",
        12 + 3 * number,
        98 - 2 * number,
        1.065 - 0.012 * number,
        0.225 + 0.004 * number,
    )
for number, loft in enumerate((17, 20, 23, 26, 30, 34, 38, 42), 2):
    CLUBS[f"{number}i"] = Club(
        "iron", loft, 99 - 2.5 * number, 1.008 - 0.013 * number, 0.217 + 0.007 * number
    )
for loft in range(44, 65, 2):
    name = {46: "PW", 50: "GW", 56: "SW", 60: "LW"}.get(loft, f"{loft}°")
    CLUBS[name] = Club("wedge", loft, 80 - 0.42 * (loft - 44), 0.884, 0.291)
CLUBS["Putter"] = Club("putter", 3, 9, 0.86, 0.35)

# Preserve the published 33-club matrix, its sequence and benchmark seeds.
# Engine replays additionally accept the complete picker, including distinct
# explicit loft selections even where the nominal loft matches a generic club.
ENGINE_CLUBS = BAG | CLUBS
for loft in range(44, 65, 2):
    group = "PW" if loft <= 48 else "GW" if loft <= 52 else "SW" if loft <= 56 else "LW"
    ENGINE_CLUBS[f"{group}{loft}°"] = Club(
        "wedge", loft, 80 - 0.42 * (loft - 44), 0.908 - 0.0016 * (loft - 46), 0.291
    )

EXTRA = {
    "driver": ("sky", "low-drive", "long-drive", "400-yard", "pop-up"),
    "wood": ("off-deck", "sky", "low-drive"),
    "hybrid": ("recovery", "stinger"),
    "iron": ("punch", "stinger", "shank", "bump-run", "chip", "flyer"),
    "wedge": (
        "10%",
        "35%",
        "60%",
        "90%",
        "chip",
        "pitch",
        "bump-run",
        "flop",
        "bunker",
        "shank",
        "flyer",
        "heavy",
    ),
}
SHAPES = {
    "draw": (3, -1, 4, 13),
    "fade": (-3, 1, 4, 13),
    "hook": (7, -1, 20, 44),
    "slice": (-7, 1, 20, 44),
    "pull-hook": (-2, -1, 22, 48),
    "push-slice": (2, 1, 22, 48),
}


def cases():
    for name, club in CLUBS.items():
        if club.family == "putter":
            for kind in ("tap-in", "lag", "whiff"):
                yield name, kind
            continue
        for kind in (
            "full",
            "25%",
            "50%",
            "75%",
            "choke-down",
            "thin",
            "chunk",
            "top",
            "toe",
            "heel",
            "high-face",
            "low-face",
            "push",
            "pull",
            "whiff",
            *SHAPES,
            *EXTRA[club.family],
        ):
            yield name, kind


START = {"train": 4100000, "test": 4200000}


def plan(split):
    by_kind = defaultdict(list)
    for club, kind in cases():
        by_kind[kind].append(club)
    rng = np.random.default_rng(124 if split == "train" else 125)
    jobs = []
    for kind, clubs in by_kind.items():
        if split == "train":
            count = max(len(clubs) * 4, 48)
            if kind.endswith("%") or kind in ("chip", "pitch", "flop", "choke-down"):
                count += len(clubs) * 2
        else:
            count = max(len(clubs), 12)
        for i in range(count):
            club = clubs[i % len(clubs)]
            rep = i // len(clubs)
            jobs.append((club, kind, rep))
    rng.shuffle(jobs)
    for j, (club, kind, rep) in enumerate(jobs):
        seed = START[split] + j
        # Every training combination includes regulation and, when applicable, foam.
        foam = rep % 4 == 3 if split == "train" else j % 4 == 3
        yield seed, club, kind, foam


def training_plan(split):
    """Keep historical specialties (including putts), then add the full bag."""
    from vision.curriculum import MIN_VIDEO, VIDEO, scenario

    if split not in START:
        raise ValueError("Unknown shot split")
    yield from plan(split)
    key = "shots-" + split
    for seed in range(VIDEO[key], VIDEO[key] + MIN_VIDEO):
        row = scenario(key, seed)
        yield seed, row["club"], row["kind"], row["foam"]


STRIKE_PROFILES = ("centered", "challenge")
FACE_SLOTS = ("full", "heel", "toe", "high-face", "low-face")


def _joint_strike(c, seed, profile, face, path, loft):
    """Draw a clean, teed face contact in the MatrixSwing frame (mm).

    Use the same lie for both profiles. The geometry bounds in optics.frag
    describe the rendered proxies at contact, not measured club dimensions.
    """
    if profile not in STRIKE_PROFILES or c.family == "putter":
        raise ValueError("Unsupported joint strike profile or club")
    if 8_000_000 <= seed < 9_000_000 or 10_000_000 <= seed < 11_000_000:
        raise ValueError("Reserved benchmark seed")
    wood = c.family in ("driver", "wood", "hybrid")
    rng = np.random.default_rng([seed, 421])
    sl, cl = sin(radians(loft)), cos(radians(loft))
    # Lowest possible point below face origin: rotated ellipsoid or the
    # iron's bounding box. Pick a tee with clearance for a central strike.
    depth = 41 * sl + hypot(64 * sl, 30 * cl) if wood else 20 * sl + 10 * cl
    # The smaller ball gives the lower face origin for a given tee height.
    small_radius = 21.3
    tee = max(0, depth - small_radius * (1 - sl)) + rng.uniform(2, 16)
    normal = direction(face, loft)
    lateral = direction(face + 90, 0)
    vertical = np.cross(normal, lateral)
    shaft = direction(path - 90, 57 + 10 * (1.15 - c.length))
    rejected = dict(outside_face=0, ground=0, hosel=0)
    for _ in range(256):
        if profile == "centered":
            side = rng.normal(0, 9)
            height = rng.normal(0, 5)
        elif wood:
            side, height = rng.uniform(-48, 48), rng.uniform(-24, 24)
        else:
            side, height = rng.uniform(-46, 46), rng.uniform(-10, 32)

        if wood:
            inside = (41 / 64) ** 2 + (side / 62) ** 2 + (height / 30) ** 2 < 1
        else:
            # Keep off the rounded 3.4 mm bevel, including the sloping top.
            top = (38 if c.family == "iron" else 48) + 9 * side / 45
            inside = (
                abs(side) < 42.6 - 4 * (side / 45) ** 2 and -6.6 < height < top - 3.4
            )
        if not inside:
            rejected["outside_face"] += 1
            continue
        if small_radius * (1 - sl) + tee - height * cl < depth:
            rejected["ground"] += 1
            continue
        # Distance from ball center to the shaft ray. Inflate the entire
        # ray to the hosel radius and allow for both ball radii.
        gap = (
            (11 + small_radius) * normal
            + (side + (46 if wood else 41)) * lateral
            + height * vertical
        )
        # 7.4 mm hosel + 21.335 mm ball + 0.035 mm center shift, rounded up.
        if np.linalg.norm(gap - max(0.0, gap @ shaft) * shaft) < 28.8:
            rejected["hosel"] += 1
            continue
        return side, height, tee / 1000, rejected
    raise RuntimeError(f"No supported face contact for seed {seed}: {rejected}")


def sample(name, kind, seed, foam=False, *, foam_grams=None, strike_profile=None):
    c = CLUBS[name]
    f = c.family
    rng = np.random.default_rng(seed)
    u = rng.uniform
    # At 50% halve this delivery's sampled full club speed, not its carry.
    full = c.speed * u(0.69, 1.13)
    fraction = float(kind[:-1]) / 100 if kind.endswith("%") else 1.0
    path = u(-10, 10)
    face = path + u(-4, 4)
    attack = (
        u(-4, 8)
        if f == "driver"
        else u(-7, 2)
        if f in ("wood", "hybrid")
        else u(-10, 1)
    )
    loft = max(4, c.loft + u(-9, 3))
    tee = u(0.022, 0.048) if f == "driver" else 0.002
    side, height = u(-6, 6), u(-4, 4)
    length = c.length
    if kind in SHAPES:
        base, sign, lo, hi = SHAPES[kind]
        path = base + u(-1, 1)
        face = path + sign * (u(1.8, 3.5) if lo == 4 else u(5, 10))
    elif kind in ("push", "pull"):
        path = (1 if kind == "push" else -1) * u(8, 18)
        face = path + u(-0.7, 0.7)
    elif kind == "choke-down":
        length -= u(0.025, 0.085)
        fraction = u(0.62, 0.91)
    elif kind in ("punch", "stinger", "low-drive", "recovery"):
        loft = u(4, 13)
        attack = u(-7, -1)
        fraction = u(0.7, 1)
    elif kind == "off-deck":
        tee = 0
        attack = u(-6, 0)
    elif kind in ("toe", "heel", "shank"):
        side = {"toe": u(19, 32), "heel": u(-34, -21), "shank": u(-44, -38)}[kind]
    elif kind in ("high-face", "low-face", "thin", "top"):
        height = {
            "high-face": u(12, 19),
            "low-face": u(-10, -6),
            "thin": u(-14, -9),
            "top": u(-22, -16),
        }[kind]
    elif kind in ("chunk", "heavy"):
        attack = u(-14, -5)
        height = u(7, 16)
    elif kind in ("sky", "pop-up"):
        tee = u(0.042, 0.056)
        height = u(22, 30)
        attack = u(-5, 6)
    elif kind in ("chip", "pitch", "bump-run", "flop", "bunker"):
        fraction = {
            "chip": u(0.1, 0.32),
            "pitch": u(0.29, 0.66),
            "bump-run": u(0.14, 0.41),
            "flop": u(0.47, 0.9),
            "bunker": u(0.38, 0.84),
        }[kind]
        loft = {
            "chip": u(19, 42),
            "pitch": u(34, 55),
            "bump-run": u(7, 18),
            "flop": u(61, 76),
            "bunker": u(48, 68),
        }[kind]
        attack = u(-12, -3) if kind == "bunker" else u(-7, 1)
    elif kind in ("long-drive", "400-yard"):
        full = u(124, 146) if kind == "long-drive" else u(148, 154)
        path = u(-2, 2)
        face = path + u(-0.7, 0.7)
        attack = u(4, 9)
        loft = u(13, 19)
    elif f == "putter":
        full = u(1.5, 4) if kind == "tap-in" else u(6, 14)
        loft, attack, face, path = 3, 1, u(-3, 3), u(-3, 3)
    sampling = {}
    if strike_profile is not None:
        if kind not in FACE_SLOTS:
            raise ValueError("Joint sampling requires a full-swing face slot")
        # Draw after the historical slot consumes its usual random numbers.
        # Both ball materials use the same strike and the original solver.
        side, height, tee, rejected = _joint_strike(
            c, seed, strike_profile, face, path, loft
        )
        sampling = dict(
            strike_profile=strike_profile, source_kind=kind, rejected=rejected
        )
        kind = "full"
    foam = bool(foam and kind not in ("400-yard", "long-drive", "tap-in", "lag"))
    grams = float(rng.choice([4, 9, 13])) if foam else 45.93
    if foam_grams is not None:
        if not foam or foam_grams not in (4, 7, 9, 13):
            raise ValueError("Unsupported foam profile")
        grams = float(foam_grams)
    rebound = {4: 0.28, 7: 0.42, 9: 0.42, 13: 0.56}.get(grams, 0.8)
    mass = grams / 1000
    radius = 0.0213 if foam else RADIUS
    speed = full * fraction
    # Model loss before ball contact and reduced effective mass off center.
    loss = (
        u(0.2, 0.61)
        if kind in ("chunk", "heavy")
        else u(0.45, 0.78)
        if kind == "bunker"
        else 1.0
    )
    velocity = direction(path, attack) * speed * 0.44704 * loss
    normal = direction(face, loft)
    effective = c.mass / (1 + (side / 50) ** 2 + (height / 38) ** 2)
    v, w = impact(
        velocity[None, :],
        normal[None, :],
        np.array([effective]),
        np.array([mass]),
        np.array([radius]),
        np.array([rebound]),
        np.array([u(0.12, 0.33)]),
        np.array([u(0.6, 0.95)]),
    )
    mph, elev, az, rpm, tilt = launch_values(v, w)[0]
    # Approximate gear effect. A positive face coordinate is toe-side.
    tilt -= side * (0.5 if f in ("wood", "hybrid", "driver") else 0.12)
    rpm -= height * 35
    if kind in SHAPES:
        tilt = sign * u(lo, hi)
    if kind in ("sky", "pop-up", "thin", "top", "shank", "flyer"):
        # Templates for edge, turf and hosel interactions outside a planar collision.
        if kind in ("sky", "pop-up"):
            mph *= u(0.35, 0.72)
            elev = u(43, 73)
            rpm = u(2800, 7900)
        if kind == "thin":
            elev = u(2, 9)
            rpm *= 0.52
        if kind == "top":
            mph *= u(0.24, 0.64)
            elev = u(0.25, 2.5)
            tilt = u(150, 179)
        if kind == "shank":
            az = u(32, 70)
            elev = u(3, 19)
            mph *= u(0.45, 0.83)
        if kind == "flyer":
            rpm *= 0.46
            mph *= 1.04
    if kind == "400-yard":
        # Long-distance stress distribution. Verify carry with the game integrator.
        mph, elev, az, rpm, tilt = (
            u(225.5, 226.5),
            u(16.8, 17.2),
            u(-0.6, 0.6),
            u(2300, 2400),
            u(-1, 1),
        )
    wind = 15 if kind == "400-yard" else 0
    shot = [
        float(np.clip(mph, 1, 230)),
        float(np.clip(elev, 0.2, 82)),
        float(np.clip(az, -80, 80)),
        float(np.clip(rpm, 30, 15500)),
        float(np.clip(tilt, -179, 179)),
    ]
    return dict(
        seed=seed,
        club=name,
        kind=kind,
        full=full,
        fraction=fraction,
        speed=speed,
        path=path,
        attack=attack,
        face=face,
        loft=loft,
        side=side,
        height=height,
        length=length,
        tee=tee,
        loss=loss,
        wind=wind,
        shot=shot,
        foam=foam,
        grams=grams,
        miss=kind == "whiff",
        **sampling,
    )


class MatrixSwing(Delivery):
    """Use the delivery arc and shaft, with explicit impact location and launch."""

    def __init__(self, s):
        c = (BAG if "curriculum" in s else ENGINE_CLUBS)[s["club"]]
        self.net = s.get("net")
        self.downswing = s.get("downswing")
        self.metrics = [s["speed"] * s["loss"], s["path"], s["attack"]]
        self.spin = s["shot"][3:]
        self.club = (
            0
            if c.family in ("driver", "wood", "hybrid")
            else 2
            if c.family == "wedge"
            else 1
        )
        self.radius = s.get("diameter", 42.6) / 2000 if s["foam"] else RADIUS
        self.origin = np.array([0.0, 0.0, self.radius + s["tee"]])
        self.velocity = (
            direction(s["path"], s["attack"]) * s["speed"] * 0.44704 * s["loss"]
        )
        normal = direction(s["face"], s["loft"])
        lateral = direction(s["face"] + 90, 0)
        self.basis = np.column_stack([normal, lateral, np.cross(normal, lateral)])
        self.local_center = np.array(
            [-0.04 if self.club == 0 else -0.008, 0.0, 0.0 if self.club == 0 else 0.013]
        )
        self.contact = (
            self.origin
            - normal * self.radius
            - self.basis @ np.array([0, s["side"], s["height"]]) / 1000
        )
        if s.get("contact") == "hosel":
            # Align the rendered hosel tube with the sampled contact normal.
            shaft = direction(s["path"] - 90, 57 + 10 * (1.15 - s["length"]))
            hosel_axis = self.origin - np.array(s["normal"]) * (self.radius + 0.0074)
            self.contact = (
                hosel_axis
                + lateral * (0.046 if self.club == 0 else 0.041)
                + normal * 0.011
                - shaft * 0.022
            )
        elif s.get("contact") == "leading-edge":
            self.contact += (normal - np.array(s["normal"])) * self.radius
        if s["miss"]:
            self.contact += np.array([0, 0.16, 0.055])
        self.center = self.contact + self.basis @ self.local_center
        self.shaft = direction(s["path"] - 90, 57 + 10 * (1.15 - s["length"]))
        self.hinge = unit(np.cross(self.velocity, self.shaft))
        self.arm = unit(np.cross(self.velocity, self.hinge)) * (s["length"] + 0.48)
        self.texture = rotation_texture(s["seed"])
        mph, elev, yaw, rpm, tilt = s["shot"]
        v = direction(yaw, elev) * mph * 0.44704
        right = direction(yaw + 90, 0)
        self.axis = -np.cos(np.radians(tilt)) * right + np.sin(
            np.radians(tilt)
        ) * np.cross(unit(v), right)
        self.omega = rpm * np.pi / 30
        if s["miss"]:
            v[:] = 0
            self.omega = 0
        mass = s["grams"] / 1000
        self.after = self.velocity - v * mass / c.mass
        self.samples = [self.origin]
        drag = 0.5 * 1.184 * np.pi * self.radius**2 * 0.35 / mass
        wind = np.array([s["wind"] * 0.44704, 0.0, 0.0])
        # Keep the published benchmark and historical matrix on their
        # frozen equations. Current curriculum rows supply the air profile.
        air = None
        if s["foam"] and "curriculum" in s:
            air = FoamAir(
                s["grams"],
                self.radius * 2000,
                s["texture"],
                s["air_forward"],
                s["air_right"],
                s["decay"],
            ).prepare(1)
            self.decay = s["decay"]
        dt = 1 / 960
        ground = False
        for i in range(108):
            last = self.samples[-1]
            if s["miss"]:
                pos = last
            elif ground:
                pos = last + v * dt
                v *= 0.997
            elif air is not None:
                pos, v = step(
                    last[:, None],
                    v[:, None],
                    i * dt,
                    dt,
                    self.axis[:, None],
                    np.array([self.omega * self.radius]),
                    air,
                )
                pos, v = pos[:, 0], v[:, 0]
            elif s["foam"]:
                a = -drag * np.linalg.norm(v) * v - [0, 0, 9.80665]
                pos = last + v * dt + 0.5 * a * dt * dt
                v += a * dt
            else:
                pos, rel = step(
                    last[:, None],
                    (v - wind)[:, None],
                    i * dt,
                    dt,
                    self.axis[:, None],
                    np.array([self.omega * self.radius]),
                    INITIAL,
                )
                pos = pos[:, 0] + wind * dt
                v = rel[:, 0] + wind
            if pos[2] < self.radius:
                pos[2] = self.radius
                v[2] = 0
                ground = True
            self.samples.append(pos)
        self.samples = np.array(self.samples)

    def head(self, t):
        if self.downswing is None or t >= 0:
            return super().head(t)
        # Local acceleration over the pre-impact window; endpoint speed
        # and position at contact stay fixed as downswing duration varies.
        return super().head(t + 0.25 * t * t / self.downswing)


def rotation_texture(seed):
    from scipy.spatial.transform import Rotation

    return Rotation.random(random_state=seed).as_matrix()
