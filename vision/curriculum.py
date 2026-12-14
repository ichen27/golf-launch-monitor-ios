"""Balanced simulation inputs shared by the detector and delivery studies.

All distances are SI except loft, angles (degrees), offsets (mm) and speeds
(mph). The published shot matrix and launch benchmark have separate frozen plans.
"""

from dataclasses import dataclass
from functools import lru_cache

import numpy as np

VERSION = "bag-v2"


@dataclass(frozen=True)
class Club:
    family: str
    loft: float
    speed: float
    length: float
    mass: float  # effective head mass, never whole-club weight


BAG = {"Driver": Club("driver", 10.5, 106, 1.156, 0.203)}
for n, loft in enumerate((15, 16.5, 18, 19.5, 21, 22.5, 24), 3):
    BAG[f"{n}W"] = Club(
        "wood", loft, 103 - 1.7 * n, 1.092 - 0.008 * (n - 3), 0.207 + 0.003 * n
    )
for n, loft in enumerate((17.5, 20, 22.5, 25.5, 29, 33, 37, 41), 2):
    BAG[f"{n}H"] = Club(
        "hybrid", loft, 98 - 2 * n, 1.035 - 0.0127 * (n - 2), 0.225 + 0.004 * n
    )
for n, loft in enumerate((22, 25, 28.5, 32.5, 37, 41.5), 4):
    BAG[f"{n}i"] = Club(
        "iron", loft, 99 - 2.5 * n, 0.9779 - 0.0127 * (n - 4), 0.217 + 0.007 * n
    )
for loft in (46, 48, 50, 52, 54, 56, 60):
    BAG["PW" if loft == 46 else f"{loft}°"] = Club(
        "wedge", loft, 80 - 0.42 * (loft - 44), 0.908 - 0.0016 * (loft - 46), 0.291
    )

KINDS = (
    "full",
    "half",
    "three-quarter",
    "high",
    "stinger",
    "draw",
    "fade",
    "slice",
    "hook",
    "thin",
    "chunk",
    "shank",
    "chip",
    "open-face",
    "soft-high",
)
COLORS = ("white", "yellow", "orange", "pink", "red", "lime")
LIGHTS = ("day", "warm", "cool", "dim", "bright", "shade")
GROUNDS = ("mat", "fairway", "rough", "sand", "carpet")
VENUES = ("room", "simulator", "course", "range")
NETS = (0.0, 1.75, 2.5, 4.0)
TEMPOS = ("slow", "medium", "fast")
MIN_PAIRS = len(BAG) * len(KINDS)
MIN_MOTION = MIN_PAIRS * 2
MIN_VIDEO = len(BAG) * (len(KINDS) + 1) * 2
# The two foam panels use common random draws but different input ranges.
PAIRS = {
    "foam-train": (36000, 412, False),
    "foam-eval": (4000, 805, False),
    "extended-train": (72000, 412, True),
    "extended-eval": (4000, 805, True),
    "delivery-train": (32768, 72101, True),
    "delivery-dev": (4096, 72102, True),
    "delivery-test": (8192, 72103, True),
    "fusion-train": (49152, 73201, True),
    "fusion-test": (8192, 73202, True),
    "transfer-test": (43500, 75101, True),
    "spin-prior-train": (1740, 74101, True),
    "spin-prior-eval": (870, 74102, True),
}


# Unique seeds, including between field pretraining and the dense detector.
# Offsets aligned to the split (not the worker or cache shard) permit resuming.
VIDEO = {
    "frames-dev": 7000000,
    "frames-test": 7100000,
    "frames-confirm": 7200000,
    "frames-stress": 7300000,
    "shots-train": 4400000,
    "shots-test": 4500000,
    "residual": 1100000,
    "audit": 1200000,
    "field-train": 6100000,
    "field-test": 6600000,
    "crop": 6200000,
    "training": 6260000,
    "development": 6400000,
    "holdout": 6500000,
    "motion-train": 310000,
    "motion-dev": 420000,
    "motion-test": 530000,
}


def assignments(n, seed, *, images=False, misses=False):
    """Shuffle each club's scene factors independently within a complete block."""
    if n < 1 or seed < 0 or 8000000 <= seed < 9000000 or 10000000 <= seed < 11000000:
        raise ValueError("Invalid size or reserved benchmark seed")
    rng = np.random.default_rng(seed)
    kinds = KINDS + (("whiff",) if misses else ())
    k = len(kinds)
    repeats = 2 if images else 1
    size = len(BAG) * k * repeats
    groups = ((n + size - 1) // size) * len(BAG) * repeats
    clubs = np.tile(np.repeat(list(BAG), repeats), groups // (len(BAG) * repeats))
    ball = np.arange(groups) % repeats

    # Random phase prevents the same levels being overweighted on every club.
    def cycle(m):
        a = (np.arange(k) + rng.integers(m, size=(groups, 1))) % m
        return rng.permuted(a, axis=1).ravel()

    order = rng.permuted(np.arange(groups * k).reshape(-1, size), axis=1).ravel()[:n]
    site = cycle(len(VENUES) * len(NETS))
    out = dict(
        club=np.repeat(clubs, k),
        kind=np.tile(kinds, groups),
        foam=np.repeat(ball, k).astype(bool),
        tempo=np.array(TEMPOS)[cycle(3)],
        venue=np.array(VENUES)[site % len(VENUES)],
        net=np.array(NETS)[site // len(VENUES)],
        ground=np.array(GROUNDS)[cycle(len(GROUNDS))],
        clutter=cycle(2).astype(bool),
        color=np.array(COLORS)[cycle(len(COLORS))],
        light=np.array(LIGHTS)[cycle(len(LIGHTS))],
        material=cycle(4),
    )
    return {key: v[order] for key, v in out.items()}


def require_count(n, *, images=False, misses=False):
    minimum = MIN_VIDEO if misses else MIN_MOTION if images else MIN_PAIRS
    if n < minimum:
        raise ValueError(
            f"Need at least {minimum} rows for complete club and shot coverage"
        )


def validate(a, *, images=False, misses=False):
    """Audit realized columns, not just an expected number of examples."""
    n = len(a["club"])
    require_count(n, images=images, misses=misses)
    for key, values in a.items():
        if len(values) != n or (
            values.dtype.kind == "f" and not np.isfinite(values).all()
        ):
            raise ValueError(f"Invalid {key} column")
    kinds = KINDS + (("whiff",) if misses else ())
    if set(a["club"]) != set(BAG):
        raise ValueError("Missing or unknown club")
    for club in BAG:
        selected = a["club"] == club
        for foam in [False, True] if images else [False]:
            mask = selected & (a["foam"] == foam)
            for key, expected in (
                ("kind", kinds),
                ("tempo", TEMPOS),
                ("venue", VENUES),
                ("ground", GROUNDS),
                ("net", NETS),
                ("color", COLORS),
                ("light", LIGHTS),
                ("clutter", (True, False)),
                ("material", range(4)),
            ):
                if set(a[key][mask]) != set(expected):
                    raise ValueError(
                        f"Incomplete {key} coverage for {club}, foam={foam}"
                    )
        # Every club must cover slow and fast deliveries, both path signs,
        # changing attack and backswing. Test actual values, not category names.
        for axis, spread in (
            ("speed", 10),
            ("path", 8),
            ("attack", 2),
            ("downswing", 0.06),
        ):
            if np.ptp(a[axis][selected]) < spread:
                raise ValueError(f"Insufficient {axis} diversity for {club}")
        if not {0.5, 0.75, 1.0} <= set(a["backswing"][selected]):
            raise ValueError(f"Incomplete backswing coverage for {club}")
    if not np.array_equal(a["contact"] == "leading-edge", a["kind"] == "thin"):
        raise ValueError("Thin contact must use the leading edge")
    if not np.array_equal(a["contact"] == "hosel", a["kind"] == "shank"):
        raise ValueError("Shank must be a hosel contact")
    for tag, sign in (("draw", -1), ("hook", -1), ("fade", 1), ("slice", 1)):
        for ball in ("practice", "regulation"):
            if np.any(sign * a[ball][a["kind"] == tag, 4] <= 0):
                raise ValueError(f"Incorrect spin axis for {tag}")
    for ball in ("practice", "regulation"):
        launch = a[ball]
        hosel = a["kind"] == "shank"
        if np.any(launch[hosel, 2] - a["path"][hosel] <= 20):
            raise ValueError("Unrealistic hosel direction")
        if np.median(launch[a["kind"] == "high", 1]) <= np.median(
            launch[a["kind"] == "stinger", 1]
        ):
            raise ValueError("Missing high and low launch contrast")
    if not np.all(a["loss"][a["kind"] == "chunk"] < 1):
        raise ValueError("Missing turf loss")
    if np.any(
        a["face"][a["kind"] == "open-face"] <= a["path"][a["kind"] == "open-face"]
    ):
        raise ValueError("Closed face in open-face sample")
    if not set(zip(a["venue"], a["net"])) >= {(v, d) for v in VENUES for d in NETS}:
        raise ValueError("Missing venue and net combination")


@lru_cache(maxsize=12)
def block(split, number):
    from vision.paired_impact import generate

    motion = split.startswith("motion-")
    size = MIN_MOTION if motion else MIN_VIDEO
    seed = VIDEO[split] + number * size
    return generate(size, seed, extended=True, images=True, misses=not motion)


def scenario(split, seed):
    """One reproducible camera trial, with ordinary Python scalars for JSON."""
    index = seed - VIDEO[split]
    motion = split.startswith("motion-")
    if not 0 <= index < capacity(split):
        raise ValueError("Seed outside split")
    number, i = divmod(index, MIN_MOTION if motion else MIN_VIDEO)
    a = block(split, number)
    row = {
        k: v[i].tolist()
        for k, v in a.items()
        if k not in ("regulation", "practice", "observation")
    }
    foam = row["foam"]
    row.update(
        seed=seed,
        curriculum=VERSION,
        split=split,
        miss=row["kind"] == "whiff",
        wind=0,
        shot=a["practice" if foam else "regulation"][i].tolist(),
        inside=row["venue"] in ("room", "simulator"),
    )
    if not foam:
        row.update(grams=45.93, diameter=42.67)
    return row


def verify_row(info, split, seed):
    expected = scenario(split, seed)
    if expected["miss"]:
        expected["shot"] = None

    def matches(key, target):
        if key not in info:
            return False
        value = info[key]
        if isinstance(target, (float, list)):
            try:
                return np.shape(value) == np.shape(target) and np.allclose(
                    value, target, rtol=1e-10, atol=1e-10
                )
            except (ValueError, TypeError):
                return False
        return value == target

    if (
        any(not matches(k, v) for k, v in expected.items())
        or info.get("empirical")
        or info.get("private_plate")
    ):
        raise ValueError(f"Missing, stale or mismatched {split} scenario {seed}")


def capacity(split):
    if split.startswith("motion-"):
        return 10000
    return 60000 if split == "crop" else 100000


def video_split(seed):
    for name, start in VIDEO.items():
        if start <= seed < start + capacity(name):
            return name
    raise ValueError("Unknown camera seed")


def check_cache(data):
    if "curriculum" not in data or str(data["curriculum"]) != VERSION:
        raise ValueError(
            "Stale cache. Regenerate with the current club and scene schedule."
        )
    if not {"counts", "seeds", "x", "y"} <= set(data):
        raise ValueError("Missing training shard fields")
    counts = data["counts"]
    if (
        counts.ndim != 1
        or counts.dtype.kind not in "iu"
        or not len(counts)
        or len(counts) != len(data["seeds"])
        or len(np.unique(data["seeds"])) != len(counts)
        or np.any(counts <= 0)
        or counts.sum() != len(data["x"])
        or len(data["x"]) != len(data["y"])
    ):
        raise ValueError("Missing training samples or inconsistent shard")


def verify_clip(path, split, *, full=False):
    import json

    with np.load(path, allow_pickle=False) as raw:
        info = json.loads(str(raw["info"]))
        verify_row(info, split, int(path.stem))
        if full and info.get("crop") != [0, 0, 960, 540]:
            raise ValueError("Expected full-frame coverage clip")
        if not len(raw["truth"]) or len(raw["truth"]) != len(raw["sizes"]):
            raise ValueError("Empty or truncated burst")


def full_panel(coverage, split):
    """Check the compulsory full-frame panel before loading auxiliary clips."""
    key = "field-" + split
    start = VIDEO[key]
    panel = [coverage / split / f"{s}.npz" for s in range(start, start + MIN_VIDEO)]
    for path in panel:
        if not path.exists():
            raise ValueError(
                f"Missing coverage clip {path.name}. Render {key} with --full."
            )
        verify_clip(path, key, full=True)
    return panel


def with_panel(folder, coverage, split):
    panel = full_panel(coverage, split)
    if folder.name not in (("train",) if split == "train" else ("test", "benchmark")):
        raise ValueError("Unexpected supplemental split")
    return sorted(folder.glob("*.npz")) + panel
