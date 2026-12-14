"""Predeclared, outcome-independent sampling for the v1 launch benchmark."""

from dataclasses import dataclass, replace
from hashlib import sha256
from itertools import product

import numpy as np

from vision.shot_matrix import CLUBS

WOODS = tuple(k for k, c in CLUBS.items() if c.family in ("wood", "hybrid"))
WEDGES = tuple(k for k, c in CLUBS.items() if c.family == "wedge")
IRONS = tuple(f"{n}i" for n in range(2, 10))
BAG = ("Driver", *WOODS, *IRONS, *WEDGES)
# Each normal group gets the same 20 shot slots in each environment.
STANDARD = ("full",) * 7 + (
    "75%",
    "50%",
    "choke-down",
    "draw",
    "fade",
    "pull",
    "push",
    "hook",
    "slice",
    "heel",
    "toe",
    "thin",
    "chunk",
)
CORE = {
    "driver": (("Driver",), STANDARD),
    "wood-hybrid": (WOODS, STANDARD),
    "long-iron": (IRONS[:4], STANDARD),
    "short-iron": (IRONS[4:], STANDARD),
    "wedge": (WEDGES, STANDARD),
    "partial": (
        WEDGES,
        (
            "25%",
            "35%",
            "50%",
            "60%",
            "75%",
            "pitch",
            "pitch",
            "chip",
            "bump-run",
            "choke-down",
        )
        * 2,
    ),
}
STRESS = {
    "fast": (("Driver",), ("long-drive",) * 4 + ("400-yard",)),
    "slow": (("Putter",), ("tap-in", "lag", "lag", "tap-in", "lag")),
    "wide": (IRONS + WEDGES, ("shank",) * 5),
    "high": (WEDGES, ("flop", "flop", "bunker", "flop", "bunker")),
    "low": (IRONS, ("top", "punch", "top", "stinger", "bump-run")),
    "contact": (("Driver",), ("sky", "pop-up", "high-face", "low-face", "low-drive")),
}
COUNTS = {"core": 240, "stress": 60, "foam": 60, "control": 40}
BLOCKS = {"dev": 1, "test": 5}


@dataclass(frozen=True)
class Trial:
    seed: int
    group: str
    stratum: str
    club: str
    kind: str
    inside: bool
    cm: int
    angle: int
    color: str
    exposure: float
    lead: int
    foam_grams: int | None


def design():
    for inside in (True, False):
        for group, table in (("core", CORE), ("stress", STRESS)):
            for stratum, (clubs, kinds) in table.items():
                for kind in kinds:
                    yield group, stratum, clubs, kind, inside
        for label, clubs in [
            ("iron", ("7i", "8i", "9i")),
            ("wedge", ("PW", "SW", "GW")),
            ("bag", BAG),
        ]:
            for kind in ("full",) * 4 + ("25%", "50%", "75%", "draw", "fade", "thin"):
                yield "foam", label, clubs, kind, inside
        for _ in range(20):
            yield "control", "whiff", BAG, "whiff", inside


def plan(split, key):
    # Separate render-seed ranges. An independent shuffle hides the case order.
    n = BLOCKS[split]
    digest = sha256(f"launch-v1/{split}/{key}".encode()).digest()
    rng = np.random.default_rng(int.from_bytes(digest, "big"))
    start = 8_000_000 if split == "dev" else 10_000_000
    slots = list(design()) * n
    seeds = rng.choice(1_000_000, len(slots), replace=False) + start
    # Shuffle conditions within each group and environment to avoid confounding.
    out = []
    for group, inside in product(COUNTS, (True, False)):
        cell = [s for s in slots if s[0] == group and s[-1] == inside]
        rng.shuffle(cell)
        colors = ["white"] * 5 + ["yellow", "orange", "lime", "pink", "red"]
        if group == "foam":
            colors = ["orange"] * 5 + ["yellow"] * 2 + ["white", "pink", "lime"]
        colors *= len(cell) // len(colors)
        rng.shuffle(colors)
        height_order, angle_order, stress_order = [
            rng.permutation(len(cell)) for _ in range(3)
        ]
        for i, (_, label, clubs, kind, _) in enumerate(cell):
            if inside:
                exposure = [rng.uniform(0.2, 1.35), rng.uniform(1.35, 3.8), 4.038][
                    i % 3
                ]
            else:
                exposure = rng.uniform(0.15, 1.1)
            cm = 90 if height_order[i] % 4 == 0 else int(rng.integers(50, 106))
            angle = int(rng.integers(0, 16))
            if angle_order[i] % 5 == 1:
                angle = int(rng.integers(16, 46))
            if group == "stress" and stress_order[i] % 3 == 2:
                cm = int(rng.integers(18, 50))
                angle = int(rng.integers(46, 65))
            out.append(
                Trial(
                    int(seeds[len(out)]),
                    group,
                    label,
                    str(rng.choice(clubs)),
                    kind,
                    inside,
                    cm,
                    angle,
                    colors[i],
                    float(exposure) / 1000,
                    int(rng.integers(7, 12)),
                    None,
                )
            )
    # Every mass occurs in both environments. Alternate which mass gets the extra draw.
    indices = [i for i, t in enumerate(out) if t.group == "foam"]
    for offset in (0, len(indices) // 2):
        cell = indices[offset : offset + len(indices) // 2]
        rng.shuffle(cell)
        for j, i in enumerate(cell):
            out[i] = replace(out[i], foam_grams=(4, 7, 9, 13)[(j + offset) % 4])
    rng.shuffle(out)
    return out
