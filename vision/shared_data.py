"""Paired numerical measurements for a regulation-ball contact experiment.

One incoming delivery supplies three camera views, plus Close for Driver and
7 iron. No pixels or device measurements are involved. Noise, visibility and
failure rates are explicit stress assumptions, not measured capture accuracy.
This is separate from the bag-v3 rendering and locked launch benchmarks.

Speeds are mph, angles degrees (right positive), impacts mm (toe and high
positive) and spin rpm. Only values, source, sigma, quality, view and the selected
club are inputs. Keep seed, truth and whiff on the training/scoring side.
"""

import subprocess
from dataclasses import dataclass
from pathlib import Path

import numpy as np

VERSION = "shared-measurements-v1"
OFFSET_VERSION = "shared-measurements-offset-v1"
CONFIDENCE_VERSION = "shared-measurements-confidence-v2"
SEEDS = {
    "train": 130_000_000,
    "dev": 131_000_000,
    "test": 132_000_000,
    "train2": 133_000_000,
    "dev2": 134_000_000,
    "test2": 135_000_000,
    "train3": 136_000_000,
    "dev3": 137_000_000,
    "test3": 138_000_000,
}
VIEWS = ("behind", "trail", "lead", "close")
CLUBS = (
    "7 iron",
    "Driver",
    "3 wood",
    "5 wood",
    "4 iron",
    "5 iron",
    "6 iron",
    "8 iron",
    "9 iron",
    "PW",
    "GW",
    "SW",
    "LW",
)
FIELDS = (
    "mph",
    "elevation",
    "direction",
    "speed",
    "path",
    "attack",
    "face",
    "loft",
    "lateralMM",
    "heightMM",
)


@dataclass(frozen=True)
class Measurements:
    seed: np.ndarray
    view: np.ndarray
    club: np.ndarray
    values: np.ndarray
    sigma: np.ndarray
    source: np.ndarray
    truth: np.ndarray
    whiff: np.ndarray
    quality: np.ndarray


# Use the original JS impact laws, including event() itself for both
# benchmark clubs. For the other profiles, translate the delivery about
# stock, with the explicit inertia/depth assumptions of engine/mechanics.js.
# Keep freeHead's constant restitution in every club. The alternative strike()
# receives exactly the same incoming club and contact, with its own response.
_EVENTS = """
import { delivery, event } from "./contact_data.js";
import { freeHead, heads } from "./range/freeHead.js";
import { stock, profiles, strike } from "./range/impact.js";

const [start, count] = process.argv.slice(1, 3).map(Number);
const clubs = process.argv.slice(3);
const out = new Float64Array(19 * count);
const result = s => [s.speed, s.loft, s.direction, s.spin, s.axis];
for (let i = 0; i < count; i++) {
  const seed = start + i;
  if (i % 4 < 2) {
    out.set(event(seed), 19 * i);
    continue;
  }
  const index = 2 + (2 * Math.floor(i / 4) + i % 2) % (clubs.length - 2);
  const club = clubs[index];
  const raw = delivery(seed), base = stock(raw.club), target = stock(club);
  const wood = club.endsWith("wood");
  const prior = wood ? "Driver" : "7 iron";
  const speed = target.speed * raw.speed / base.speed;
  const attack = target.attack + raw.attack - base.attack;
  const lift = (raw.loft - base.loft) * (wood ? 8 : 11) / (raw.club === "Driver" ? 8 : 11);
  const loft = Math.max(attack + 4, target.loft + lift);
  const { path, face, side, height } = raw;
  const d = { club, speed, loft, attack, face, path, side, height };
  const mass = profiles[club][0];
  const head = {
    mass, depth: wood ? 0.03 : club.endsWith("iron") ? 0.008 : 0.006,
    inertia: heads[prior].inertia.map(v => v * mass / profiles[prior][0]),
  };
  out.set([seed, index, speed, loft, attack, face, path, side, height,
    ...result(freeHead(d, head).launch), ...result(strike(d))], 19 * i);
}
process.stdout.write(Buffer.from(out.buffer));
"""


def _events(start, count):
    # One Node invocation per split. Both processes have the same byte order.
    raw = subprocess.run(
        ["node", "--input-type=module", "-e", _EVENTS, str(start), str(count), *CLUBS],
        cwd=Path(__file__).resolve().parents[1] / "course",
        stdout=subprocess.PIPE,
        check=True,
    ).stdout
    rows = np.frombuffer(raw, dtype=np.float64).reshape(count, 19)
    if not np.isfinite(rows).all() or not np.array_equal(
        rows[:, 0], np.arange(start, start + count)
    ):
        raise ValueError("Bad paired contact data")
    return rows


def _offset_launch(start, club, delivery):
    """Vectorized vision.impact.offset_strike for the same seven incoming fields.

    Match the Driver and 7 iron geometry from vision.impact_views.trial.
    Extend its wood and iron assumptions to woods and irons/wedges using
    each club's own head mass. Strike height is still measured on the face.
    """
    from flight import RADIUS
    from vision.impact import MASS, MPH
    from vision.paired_contact import direction, launch_values
    from vision.shot_matrix import CLUBS as heads

    profiles = [heads[key.replace(" iron", "i").replace(" wood", "W")] for key in CLUBS]
    mass = np.array([p.mass for p in profiles])[club]
    wood = np.array([p.family in ("driver", "wood") for p in profiles])[club]
    speed, path, attack, face, loft, side, height = delivery.T
    velocity = direction(path, attack) * (MPH * speed[:, None])
    normal = direction(face, loft)
    toe = direction(face + 90, np.zeros_like(face))
    arm = (
        np.where(wood, 0.04, 0.008)[:, None] * normal
        + side[:, None] * 0.001 * toe
        + (height * 0.001 - np.where(wood, 0, 0.013))[:, None] * np.cross(normal, toe)
    )
    moments = np.where(
        wood[:, None], [0.0003, 0.0003, 0.00045], [0.00025, 0.00009, 0.00024]
    )
    # Independent of visibility, sensor noise and the incoming delivery.
    restitution, friction = (
        np.random.default_rng([start, 4])
        .uniform([0.72, 0.14], [0.82, 0.28], (len(club), 2))
        .T
    )
    identity = np.eye(3)
    skew = np.cross(identity, arm[:, None, :])
    tangent = identity - normal[:, :, None] * normal[:, None, :]
    k = (
        (1 / MASS + 1 / mass)[:, None, None] * identity
        + (2.5 / MASS) * tangent
        - (skew / moments[:, None, :]) @ skew
    )
    closing = (velocity * normal).sum(1)
    target = velocity + (restitution * closing)[:, None] * normal
    impulse = np.linalg.solve(k, target[:, :, None])[:, :, 0]
    normal_impulse = (impulse * normal).sum(1)
    if (closing <= 0).any() or (normal_impulse <= 0).any():
        raise ValueError("Separating offset contact")

    # At the Coulomb cap, recompute the normal impulse along the sliding
    # direction. Clipping just the tangent would change restitution.
    shear = (tangent @ impulse[:, :, None])[:, :, 0]
    length = np.linalg.norm(shear, axis=1)
    slide = length > friction * normal_impulse
    n = normal[slide]
    axis = n + (friction[slide] / length[slide])[:, None] * shear[slide]
    response = np.einsum("ni,nij,nj->n", n, k[slide], axis)
    if (response <= 0).any():
        raise ValueError("Invalid sliding impulse")
    impulse[slide] = axis * ((n * target[slide]).sum(1) / response)[:, None]
    spin = np.cross(-normal, impulse) * (2.5 / (RADIUS * MASS))
    outcome = launch_values(impulse / MASS, spin)
    if not np.isfinite(outcome).all():
        raise ValueError("Nonfinite offset launch")
    return outcome


# Stress scales in FIELDS order. Start near the numerical perturbations in
# vision.contact_transfer.NOISE. Vary depth precision, angle precision and
# visibility by mount. Zero denotes an unsupported direct measurement.
_SCALE = np.array(
    [
        [3.5, 1.2, 0.8, 5.8, 2.7, 2.2, 3.0, 3.8, 8.0, 6.0],  # Behind
        [1.6, 0.9, 0.6, 4.5, 2.1, 1.6, 0, 0, 6.5, 5.5],  # Trail
        [2.5, 0.7, 1.1, 3.8, 2.0, 0, 3.0, 0, 6.0, 0],  # Lead
        [2.0, 0.7, 0.9, 3.4, 1.8, 0, 2.2, 3.2, 4.8, 4.0],  # Close
    ]
)
_TAGS = np.array(
    [
        ["estimated"] * 10,
        ["tracked"] * 3 + ["estimated"] * 3 + ["missing"] * 2 + ["tracked"] * 2,
        ["tracked"] * 5 + ["missing", "projected", "missing", "projected", "missing"],
        ["tracked"] * 3 + ["estimated", "estimated", "missing"] + ["estimated"] * 4,
    ]
)


def _observe(start, event, view, physical, whiff, *, with_quality=False):
    """Perturb only observable quantities. Never consume reference spin or axis."""
    n = len(event)
    # Separate streams and row-major draws keep prefixes stable at any count.
    # Poor lighting is shared by views. Blur and calibration are mount-specific.
    dim = np.random.default_rng([start, 1]).random(len(physical)) < 0.18
    u = np.random.default_rng([start, 2]).random((n, 10))
    blur = u[:, 0] < 0.15
    difficulty = 0.65 * dim[event] + 0.75 * blur
    scale = _SCALE[view] * (0.8 + 0.4 * u[:, 1] + difficulty)[:, None]

    # V3 adds a range of track support on each axis. Both the measurement
    # error and the tracker quality proxy depend on acquisition conditions,
    # never on a realized residual. Keep the original panels byte-compatible.
    quality = np.full_like(scale, np.nan)
    if with_quality:
        rng = np.random.default_rng([start, 5])
        support, jitter, unavailable = rng.random((n, 3, 10)).transpose(1, 0, 2)
        # Simulate strong and weak tracks in the same shot. The Close mount
        # can resolve motion before and after impact, including dynamic loft.
        strength = np.clip(0.58 + 0.56 * support - 0.42 * difficulty[:, None], 0, 1)
        quality = np.clip(strength + 0.24 * (jitter - 0.5), 0, 1)
        quality[unavailable < 0.12] = np.nan
        # Assumed relative noise floors under good light, in FIELDS order.
        floors = np.array(
            [
                [0.55, 0.55, 0.55, 0.35, 0.65, 0.80, 0.85, 0.80, 0.80, 0.85],
                [0.65, 0.65, 0.65, 0.60, 0.60, 0.60, 1, 1, 0.80, 0.85],
                [0.65, 0.65, 0.65, 0.60, 0.55, 1, 0.75, 1, 0.75, 1],
                [0.55, 0.55, 0.55, 0.35, 0.55, 1, 0.35, 0.20, 0.45, 0.45],
            ]
        )
        scale *= 1 - strength**2 * (1 - floors[view])

    # A shared scale error affects both speeds, pitch affects vertical angles,
    # yaw affects horizontal angles. Extrapolation timing couples strike offsets.
    z = np.random.default_rng([start, 3]).standard_normal((n, 14))
    common = z[:, [10, 11, 12, 10, 12, 11, 12, 11, 13, 13]]
    weight = np.array([0.72, 0.63, 0.80, 0.58, 0.64, 0.55, 0.58, 0.65, 0.52, -0.48])
    noise = z[:, :10] * np.sqrt(1 - weight**2) + common * weight
    values = physical[event] + scale * noise
    source = _TAGS[view]
    available = scale > 0
    launch = ~whiff & (u[:, 2] > 0.035 + 0.16 * difficulty)
    club = (launch | (view == 2)) & (u[:, 3] > 0.12 + 0.27 * difficulty)

    # Only the pre-impact Trail regressor supplies error scales in the app.
    # Approximate its absolute error outputs, never the realized residuals.
    sigma = np.full_like(values, np.nan)
    reported = scale[:, 3:6] * (0.6 + 0.4 * u[:, 7:10])
    trail = view == 1
    speed, path, attack = values[:, 3:6].T
    supported = (
        (speed >= 18)
        & (speed <= 117)
        & (abs(path) <= 19)
        & (attack >= -10)
        & (attack <= 7)
        & (reported[:, 0] <= np.minimum(8, speed / 4))
        & (reported[:, 1] <= 5)
        & (reported[:, 2] <= 3)
    )
    club &= ~trail | supported
    sigma[trail & club, 3:6] = reported[trail & club]
    available[:, :3] &= launch[:, None]
    available[:, 3:] &= club[:, None]
    # A lost club edge may leave a speed track but no contact coordinates.
    edge = u[:, 4] > 0.12 + 0.22 * difficulty
    available[:, 6:8] &= edge[:, None]
    available[:, 8] &= edge & (u[:, 5] > 0.22 + 0.18 * difficulty)
    available[:, 9] &= edge & (u[:, 6] > 0.32 + 0.20 * difficulty)
    values[~available] = np.nan
    source[~available] = "missing"

    # Include derived fields so consumers must honor provenance. These crude
    # inverse estimates use ONLY the noisy readings, never the true face or
    # loft. They are deliberately not independent evidence for another fit.
    observed = launch & club
    for target, angle, motion in ((6, 2, 4), (7, 1, 5)):
        inferred = observed & ~available[:, target] & available[:, motion]
        values[inferred, target] = (
            values[inferred, angle] - 0.15 * values[inferred, motion]
        ) / 0.85
        source[inferred, target] = "inferred"
    quality[~available] = np.nan
    return values, sigma, source, quality


def generate(split: str, count: int, *, control=False, offset=False) -> Measurements:
    """Simulate count independent events. Group, split and resample by seed.

    Driver and 7 iron each receive 25% of events in complete blocks of 44.
    Each other club receives two. Unsupported Close views are omitted.
    Use control=True for the range law or offset=True for the camera study
    law, with identical deliveries and measurement noise. The train2, dev2
    and test2 panels use fresh events independent of the original splits.
    train3, dev3 and test3 add shot-specific evidence quality on new seeds.
    Whiffs have no launch input or impact targets. They test abstention on
    absent evidence, not a pixel detector's false-trigger rate. Failed reads
    from real contacts retain their scoring labels.
    """
    if not isinstance(split, str) or split not in SEEDS:
        raise ValueError(f"Expected one of {tuple(SEEDS)}")
    if (
        isinstance(count, bool)
        or not isinstance(count, (int, np.integer))
        or not 1 <= count <= 100_000
    ):
        raise ValueError("Expected 1 to 100000 events")
    if not all(isinstance(v, (bool, np.bool_)) for v in (control, offset)):
        raise ValueError("Expected boolean impact-law switches")
    if control and offset:
        raise ValueError("Choose one alternative impact law")
    start = SEEDS[split]
    data = _events(start, int(count))
    club = data[:, 1].astype(int)
    width = np.where(club < 2, 4, 3)
    event = np.repeat(np.arange(count), width)
    view = np.arange(len(event)) - (width.cumsum() - width)[event]
    whiffs = np.random.default_rng([start, 0]).random(count) < 0.06
    whiff = whiffs[event]
    first = 14 if control else 9
    physical = data[:, [first, first + 1, first + 2, 2, 6, 4, 5, 3, 7, 8]]
    spin = data[:, first + 3 : first + 5]
    if offset:
        alternative = _offset_launch(start, club, physical[:, 3:])
        physical[:, :3] = alternative[:, :3]
        spin = alternative[:, 3:]
    values, sigma, source, quality = _observe(
        start, event, view, physical, whiff, with_quality=split.endswith("3")
    )
    truth = np.column_stack((physical, spin))[event]
    truth[whiff] = np.nan
    return Measurements(
        seed=start + event,
        view=np.asarray(VIEWS)[view],
        club=np.asarray(CLUBS)[club[event]],
        values=values,
        sigma=sigma,
        source=source,
        truth=truth,
        whiff=whiff,
        quality=quality,
    )
