"""Matched foam and regulation launches from one sampled club delivery."""

import numpy as np

from vision.curriculum import BAG, assignments, validate

# Material indices agree with PracticeBall. These are uncertain response priors.
# Each tuple describes a scenario, not a measurement of the user's equipment.
PROFILES = (
    ((4.0, 42.6), (5.0, 42.0)),
    ((3.5, 42.0), (7.0, 42.6), (9.0, 42.6), (12.0, 42.6)),
    ((7.5, 42.0), (9.0, 43.0)),
    ((13.0, 42.6), (13.5, 42.6)),
)


def compression(closing, head_kg, ball_kg, diameter_m, stiffness, recovery, damping):
    """Reduced-mass normal contact with a hardening loading curve.

    Integrate F = k*x*(1 + 16*(x/D)^2) to peak crush. The unloading
    energy fraction falls with strain. These are scenario priors in SI.
    """
    if not all(
        np.all(np.isfinite(x) & (np.asarray(x) > 0))
        for x in (closing, head_kg, ball_kg, diameter_m, stiffness)
    ):
        raise ValueError("Invalid contact")
    if not np.all(
        (recovery >= 0) & (recovery <= 1) & (damping >= 0) & np.isfinite(damping)
    ):
        raise ValueError("Invalid unloading curve")
    energy = 0.5 * closing**2 / (1 / head_kg + 1 / ball_kg)
    load = 2 * energy / (stiffness * diameter_m**2)
    strain = np.sqrt(2 * load / (1 + np.sqrt(1 + 32 * load)))
    if np.any(strain >= 1):
        raise ValueError("Compression outside model range")
    returned = energy * recovery * np.exp(-damping * strain)
    return strain, np.sqrt(returned / energy), energy - returned


def generate(
    n,
    seed,
    *,
    extended=False,
    images=False,
    misses=False,
    rebound_shift=0.0,
    strict=True,
    short_game=False,
):
    from vision.paired_contact import REBOUND, direction, impact, launch_values

    a = assignments(n, seed, images=images, misses=misses)
    rng = np.random.default_rng([seed, 197])

    def u(lo, hi):
        return rng.uniform(lo, hi, n)

    def spec(field):
        return np.array([getattr(BAG[k], field) for k in a["club"]])

    kind = a["kind"]
    driver = a["club"] == "Driver"
    family = spec("family")
    nominal = spec("loft")
    length = spec("length")
    full = spec("speed") * u(0.54 if extended else 0.66, 1.19 if extended else 1.12)
    backswing = np.select(
        [kind == "chip", kind == "half", kind == "three-quarter", kind == "soft-high"],
        [u(0.12, 0.29), 0.5, 0.75, 0.75],
        default=1.0,
    )
    # A half backswing need not produce half the head speed.
    fraction = np.where(backswing < 1, backswing**0.8 * u(0.88, 1.08), 1.0)
    tempo = np.select(
        [a["tempo"] == "slow", a["tempo"] == "medium"],
        [u(0.31, 0.38), u(0.24, 0.30)],
        default=u(0.18, 0.23),
    )
    # Include softer, loft-added iron swings with normal-size light EVA balls.
    # Sample delivery inputs only, never accept/reject on predicted carry.
    soft = (kind == "soft-high") & (family == "iron")
    full[soft] = u(66, 84)[soft]
    speed = full * fraction
    if short_game:
        # Independent draws keep all other delivery and environment inputs paired.
        chip = kind == "chip"
        speed[chip] = np.random.default_rng([seed, 199]).uniform(3, 40, chip.sum())
        full[chip] = np.maximum(full[chip], speed[chip] / 0.65)
        fraction[chip] = speed[chip] / full[chip]
        backswing[chip] = fraction[chip] ** 1.25
    path = u(-17, 17) if extended else u(-10, 10)
    face = path + u(-4, 4)
    attack = np.select(
        [driver, np.isin(family, ["wood", "hybrid"])],
        [u(-4, 8), u(-7, 3)],
        default=u(-10, 2),
    )
    loft = nominal + u(-10, 5)
    height = u(-4, 4)
    side = u(-6, 6)
    for shape, sign, curve in (
        ("draw", -1, False),
        ("fade", 1, False),
        ("hook", -1, True),
        ("slice", 1, True),
    ):
        m = kind == shape
        path[m] = -sign * u(5 if curve else 2, 10 if curve else 5)[m]
        face[m] = path[m] + sign * u(7 if curve else 2, 15 if curve else 4.5)[m]
    low = kind == "stinger"
    loft[low] = np.clip(nominal[low] * 0.44, 6, 14) + u(-1, 1)[low]
    attack[low] = u(-6, -1)[low]
    high = np.isin(kind, ["high", "soft-high"])
    loft[high] += u(6, 13)[high]
    loft[soft] = nominal[soft] + u(4, 9)[soft]
    attack[soft] = u(-5, 0)[soft]
    opened = kind == "open-face"
    face[opened] = path[opened] + u(9, 23)[opened]
    loft[opened] += u(4, 13)[opened]
    thin = kind == "thin"
    height[thin] = u(-15, -10)[thin]
    chunk = kind == "chunk"
    attack[chunk] = u(-14, -5)[chunk]
    height[chunk] = u(6, 15)[chunk]
    loss = np.where(chunk, u(0.22, 0.67), 1.0)
    # Turf slows the head before contact. Store both dry-swing and delivered speed.
    loft = np.clip(np.maximum(loft, attack + 3), 5, 73)
    velocity = direction(path, attack) * (0.44704 * speed * loss)[:, None]
    normal = direction(face, loft)
    # A leading-edge hit has a lower normal. A right-handed shank hits
    # the rounded hosel, not the flat heel. Use a radial contact normal.
    normal[thin] = direction(face, u(5, 13))[thin]
    hosel = kind == "shank"
    side[hosel] = np.where(np.isin(family, ["wood", "hybrid", "driver"]), -46.0, -41.0)[
        hosel
    ]
    normal[hosel] = direction(path + u(43, 68), u(8, 20))[hosel]
    mass = spec("mass") / (1 + (side / 50) ** 2 + (height / 38) ** 2)
    material = a["material"]
    material[soft] = 1
    profile = np.zeros((n, 2))
    for m, choices in enumerate(PROFILES):
        mask = material == m
        profile[mask] = np.array(choices)[rng.integers(len(choices), size=mask.sum())]
    profile[soft] = (7.0, 42.6)
    grams = np.clip(profile[:, 0] + rng.normal(0, 0.27, n), 3, 14)
    mm = np.clip(profile[:, 1] + rng.normal(0, 0.23, n), 40, 45)
    # Vary both the response and its speed dependence. Never infer
    # restitution from mass alone or apply one patent value to every ball.
    closing = (velocity * normal).sum(1)
    if np.any(closing <= 0):
        raise ValueError("Non-approaching contact")
    # Preserve the same random draws for regulation delivery and labels.
    # Draw physical nuisance parameters separately from observation noise.
    response = REBOUND[material] + u(-0.19, 0.16) + rebound_shift
    damping = u(0.5, 2.1)
    physics = np.random.default_rng([seed, 198])
    stiffness = np.array([12000, 22000, 28000, 45000])[material] * physics.uniform(
        0.65, 1.45, n
    )
    recovery = np.clip(response + 0.075, 0.03, 0.98) ** 2
    strain, rebound, absorbed = compression(
        closing, mass, grams / 1000, mm / 1000, stiffness, recovery, damping
    )
    outside = np.isin(a["venue"], ["range", "course"])
    weather = physics.uniform(-4, 4, (2, n)) * outside
    regular_cor = u(0.68, 0.83)
    grip = u(0.55, 1.0)

    def strike(g, diam, cor, compliance):
        v, w = impact(
            velocity,
            normal,
            mass,
            g / 1000,
            diam / 2000,
            cor,
            u(0.08, 0.32),
            compliance,
        )
        launch = launch_values(v, w)
        launch[:, 1] = np.maximum(0.2, launch[:, 1])
        launch[thin, 3] *= 0.53
        return launch

    reg = strike(np.full(n, 45.93), np.full(n, 42.67), regular_cor, np.ones(n))
    practice = strike(grams, mm, rebound, grip)
    noise = rng.normal(size=(n, 5)) * [1.5, 0.75, 0.65, 150, 3]
    noise *= np.where((a["light"] == "dim") | a["clutter"], 1.2, 0.9)[:, None]
    obs = practice + noise
    obs[:, [0, 3]] = np.maximum(0.01, obs[:, [0, 3]])
    a.update(
        nominal=nominal,
        full=full,
        fraction=fraction,
        speed=speed,
        backswing=backswing,
        downswing=tempo,
        path=path,
        attack=attack,
        face=face,
        loft=loft,
        side=side,
        height=height,
        length=length,
        tee=np.where(driver, u(0.022, 0.048), 0.002),
        contact=np.where(hosel, "hosel", np.where(thin, "leading-edge", "face")),
        normal=normal,
        loss=loss,
        grams=grams,
        diameter=mm,
        rebound=rebound,
        stiffness=stiffness,
        strain=strain,
        recovery=recovery,
        damping=damping,
        absorbed_j=absorbed,
        texture=physics.uniform(0, 1, n),
        decay=physics.uniform(0.10, 0.45, n),
        air_forward=weather[0],
        air_right=weather[1],
        practice=practice,
        regulation=reg,
        observation=obs,
    )
    if short_game:
        # Clearance below the ball, measured from the local playing surface.
        tee = np.zeros(n)
        for club in ("Driver", *(f"{i}W" for i in range(3, 10))):
            selected = a["club"] == club
            count = selected.sum()
            heights = np.linspace(0, 0.070 if club == "Driver" else 0.035, count)
            if club != "Driver":
                heights[::2] = 0
            tee[selected] = rng.permutation(heights)
        a["tee"] = tee
    if strict:
        validate(a, images=images, misses=misses)
    return a


def pairs(a, return_delivery=False):
    result = (
        a["observation"],
        a["regulation"],
        a["grams"],
        a["diameter"],
        a["material"],
    )
    if return_delivery:
        return *result, np.column_stack(
            [a["speed"] * a["loss"], a["path"], a["attack"]]
        )
    return result
