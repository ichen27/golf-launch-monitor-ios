"""Opt-in, grouped 7-iron motion controls for the Dimple swing rig."""

import csv
from collections import Counter, defaultdict
from copy import copy, deepcopy
from pathlib import Path

import numpy as np

from vision.omni_reference import STREAM, measure

# Sampling knots in fractions of the backswing and downswing. The hand
# peak is phase 1, and the annotated impact is phase 2.
_PHASE = np.linspace(0, 2, 17)
_NAMES = ("quick", "measured", "extended")
_CONTROL_KEYS = ("hands", "shift", "rise", "sway")


def _track(seconds, data, impact):
    report = measure(seconds, data, impact)
    if "rejected" in report:
        return report["rejected"]
    peak = report["metrics"]["hand_peak_before_ms"] / 1000
    if not 0.20 <= peak <= 0.65:
        return "peak_window"
    t = np.asarray(seconds).reshape(-1) - float(impact)
    ties = np.diff(t) == 0
    valid = ~(np.r_[ties, False] | np.r_[False, ties])
    t = t[valid]
    sl = slice(t.searchsorted(-1, side="right") - 1, t.searchsorted(0) + 1)
    t = t[sl]
    p = np.asarray(data)[valid][sl].reshape(-1, 21, 3)
    # Approximate a downrange direction from the stance. This is not a
    # measured target line, and only differences over time are transferred.
    feet = (p[:, 6] - p[:, 3])[:, [0, 2]]
    axis = np.median(feet, axis=0)
    span = np.linalg.norm(axis)
    if not 15 <= span <= 70 or np.max(np.linalg.norm(feet - axis, axis=1)) > 20:
        return "stance"
    direction = np.array([axis[0], 0, axis[1]]) / span
    hip = p[:, 0] - (p[:, 3] + p[:, 6]) / 2
    hands = (p[:, 16] + p[:, 20]) / 2 - p[:, 0]
    head = p[:, 12] - p[:, 0]
    times = np.interp(_PHASE, [0, 1, 2], [-1, -peak, 0])
    controls = np.array(
        [
            np.interp(times, t, channel)
            for channel in (hands[:, 1], hip @ direction, hip[:, 1], head @ direction)
        ]
    )
    controls[1:] -= controls[1:, -1:]
    return peak, controls


def derive_profiles(manifest):
    """Read private input locally. Return only cohort medians and aggregate counts."""
    import h5py

    manifest = Path(manifest).resolve()
    groups = {k: defaultdict(list) for k in _NAMES}
    rejected = Counter()
    seen = set()
    with manifest.open(encoding="utf-8-sig", newline="") as f:
        for row in csv.DictReader(f):
            if (
                not row["shot"]
                or row["shot"] in seen
                or not row["golfer"]
                or row["club"] != "7-iron"
            ):
                raise ValueError("Expected distinct 7-iron attempts with group labels")
            seen.add(row["shot"])
            path = (manifest.parent / row["imc_file"]).resolve()
            if not path.is_relative_to(manifest.parent):
                raise ValueError("Record outside dataset")
            try:
                with h5py.File(path, "r") as src:
                    g = src[STREAM]
                    result = _track(
                        g["time_s"][:], g["data"][:], row["front_impact_unix_s"]
                    )
            except (KeyError, OSError, ValueError):
                result = "unreadable"
            if isinstance(result, str):
                rejected[result] += 1
                continue
            lead, controls = result
            key = "quick" if lead < 0.30 else "measured" if lead < 0.40 else "extended"
            groups[key][row["golfer"]].append(np.r_[lead, controls.ravel()])

    profiles = {}
    for key, players in groups.items():
        if len(players) < 5:
            raise ValueError("At least five golfer groups required in each timing band")
        # Compute each group's median first, giving all golfers equal weight.
        center = np.median([np.median(v, axis=0) for v in players.values()], axis=0)
        rows = np.round(center[1:].reshape(4, -1) * 10).astype(int).tolist()
        profiles[key] = dict(
            lead_ms=round(float(center[0]) * 1000),
            **dict(zip(_CONTROL_KEYS, rows, strict=True)),
        )
    return profiles, dict(
        attempts=len(seen),
        accepted={
            k: sum(len(v) for v in players.values()) for k, players in groups.items()
        },
        groups={k: len(v) for k, v in groups.items()},
        rejected=dict(rejected),
    )


# Group medians, timing in ms and displacements in mm. See docs/OMNI-MOTION.md.
# fmt: off
_PROFILES = {
    "quick": {
        "lead_ms": 277,
        "hands": [-113, -94, -19, 91, 223, 366, 527, 618, 666, 658, 637, 587, 505, 381, 246, 114, 12],
        "shift": [-27, -41, -53, -63, -64, -65, -65, -65, -53, -45, -34, -24, -15, -8, -4, -2, 0],
        "rise": [16, 13, 10, 7, 4, 2, 3, 2, 2, 2, 4, 6, 10, 11, 9, 5, 0],
        "sway": [33, 22, 10, -1, -16, -32, -35, -29, -21, -20, -21, -23, -23, -19, -14, -10, 0],
    },
    "measured": {
        "lead_ms": 345,
        "hands": [-48, -3, 107, 236, 352, 491, 546, 624, 647, 636, 613, 549, 459, 299, 153, 24, -10],
        "shift": [-52, -61, -66, -80, -90, -94, -100, -100, -94, -89, -77, -59, -43, -29, -18, -10, 0],
        "rise": [14, 10, 6, 3, 1, -2, -1, -1, -2, -1, 1, 5, 9, 11, 8, 3, 0],
        "sway": [22, 20, 7, 6, 1, -5, -1, 6, 13, 15, 16, 18, 23, 15, -5, 2, 0],
    },
    "extended": {
        "lead_ms": 424,
        "hands": [88, 177, 269, 357, 433, 496, 561, 614, 626, 621, 594, 525, 411, 272, 64, -37, 3],
        "shift": [-76, -81, -86, -91, -96, -100, -104, -106, -108, -107, -103, -84, -71, -52, -32, -14, 0],
        "rise": [5, 2, 2, -2, -5, -4, 0, 1, 1, 4, 6, 7, 7, 6, 4, 1, 0],
        "sway": [27, 32, 34, 34, 29, 24, 21, 20, 31, 40, 40, 29, 15, -9, -17, -2, 0],
    },
}
# fmt: on


def load_profiles():
    """Return a fresh copy of the three nonidentifying control profiles."""
    return deepcopy(_PROFILES)


def _clock(t, lead, native):
    # Integrate a trapezoid with 15% ramps, matching the original velocity
    # both at delivery and when the grip reaches its highest position.
    x = np.clip((-t - 0.045) / (lead - 0.045), 0, 1)
    blend = (
        x * x / 0.30
        if x < 0.15
        else x - 0.075
        if x < 0.85
        else 0.85 - (1 - x) ** 2 / 0.30
    )
    return float(t + (lead - native) * blend / 0.85)


def wrap_swing(swing, profile):
    """Return a copy retargeted to a timing band, or the original when disabled."""
    if profile is None:
        return swing
    from scipy.interpolate import PchipInterpolator
    from scipy.optimize import brentq

    from vision.scene import rotation
    from vision.whole_motion import Y, bend, ease

    if isinstance(profile, str):
        profile = _PROFILES.get(profile)
    if profile not in _PROFILES.values():
        raise ValueError("Unknown motion profile")
    lead = profile["lead_ms"] / 1000
    knots = np.interp(_PHASE, [0, 1, 2], [-1, -lead, 0])
    curves = PchipInterpolator(
        knots, np.asarray([profile[k] for k in _CONTROL_KEYS]).T / 1000
    )
    # Do not stack the exploratory random delay and grip drop on these tracks.
    source = copy(swing)
    source.delay = source.drop = 0.0
    at_hit = source.motion(0)
    # Match the peak of the hand pair relative to the pelvis, not a club event.
    grid = np.linspace(-0.7, -0.08, 150)
    grip = np.stack([source.motion(t) for t in grid])
    native = float(-grid[np.argmax(grip[:, 2] - 0.38 * grip[:, 21])])
    if lead - native >= 0.85 * (lead - 0.045):
        raise ValueError("Cannot retime this motion without reversing its clock")
    driven = copy(source)
    old_body = driven.body

    def source_time(t):
        return _clock(t, lead, native)

    driven.source_time = source_time
    # The club transition is an independent event from the hand apex.
    driven.events = {
        k: brentq(lambda t: _clock(t, lead, native) - value, -2, 2)
        for k, value in source.events.items()
    }

    def weight(t):
        return ease(t, -1, -0.85) * ease(-t, 0.045, 0.175)

    def motion(t):
        m = source.motion(source_time(t)).copy()
        w = weight(t)
        if w:
            height, shift, rise, _ = curves(t)
            m[20] += 0.65 * w * np.clip(at_hit[20] + shift - m[20], -0.06, 0.06)
            m[21] += 0.55 * w * np.clip(at_hit[21] + rise / 0.38 - m[21], -0.035, 0.035)
            # Keep the same offset for grip, head and hosel. Suppress vertical
            # adjustment when the club is low enough to brush the ground.
            elevated = ease(m[5], 0.12, 0.45)
            hip_z = 0.916 * source.scale + 0.38 * m[21]
            target = hip_z + height - source.lift[2]
            m[2:9:3] += w * elevated * 0.19 * np.tanh((target - m[2]) / 0.22)
        return m

    def body(t):
        joints, axes = old_body(t)
        w = weight(t)
        if not w:
            return joints, axes
        # Tilt the upper body as a unit. Preserve both wrists on the club
        # and solve the elbows again against the new shoulder positions.
        angle = w * np.clip(curves(t)[3] / 0.64, -0.09, 0.09)
        tilt = rotation(Y, angle)
        pelvis = joints["pelvis"]
        for key in (
            "chest",
            "neck",
            "head",
            "nose",
            "crown",
            "leftShoulder",
            "rightShoulder",
        ):
            joints[key] = pelvis + tilt @ (joints[key] - pelvis)
        for side, sign in (("left", 1), ("right", -1)):
            shoulder = joints[side + "Shoulder"]
            wrist = joints[side + "Wrist"]
            # A bounded shoulder glide reduces excess reach without moving
            # the club or forcing the elbows through a locked position.
            delta = wrist - shoulder
            reach = np.linalg.norm(delta)
            slide = np.clip(reach - 0.684 * source.scale, 0, 0.050 * w)
            if slide > 0:
                shoulder += delta * (slide / reach)
            joints[side + "Elbow"] = bend(
                shoulder,
                wrist,
                np.array([sign * 0.54, -0.46, -0.86]),
                0.342 * source.scale,
            )
        return joints, (axes[0], axes[1] @ tilt.T, axes[2] @ tilt.T, *axes[3:])

    driven.motion = motion
    driven.body = body
    return driven


def fit_reach(swing):
    """Fit the upper body around the equipped grip. Apply after wrap_swing.

    Reconstruct the original shoulder girdle before fitting so this replaces
    the profile's shoulder glide. Neither the head nor the delivery moves.
    """
    from scipy.spatial.transform import Rotation

    from vision.whole_motion import bend, ease

    result = copy(swing)
    scale = swing.scale
    length = 0.684 * scale
    sides = ("left", "right")

    def body(t):
        joints, (waist, upper, head, left, right) = swing.body(t)
        pelvis, chest = joints["pelvis"], joints["chest"]
        center = chest + 0.026 * scale * upper[1]
        shoulders = center + np.array([[1], [-1]]) * (0.181 * scale * upper[0])
        wrists = np.array([joints[side + "Wrist"] for side in sides])
        delta = wrists - shoulders
        distances = np.linalg.norm(delta, axis=1)
        if not np.all(np.isfinite(distances) & (distances > 1e-8)):
            raise ValueError("Invalid shoulder-to-wrist direction")

        # A small rotation about the pelvis shortens each span at a rate
        # given by its moment arm. Blend both corrections continuously,
        # emphasizing the longer arm. Ramp gently into full extension.
        lever = np.cross(shoulders - pelvis, delta / distances[:, None])
        need = np.logaddexp(0, (distances - length + 0.004) / 0.004) * 0.004
        gain = need**2 / (need.sum() + 0.001) / ((lever**2).sum(axis=1) + 0.082)
        turn = gain @ lever
        tilt = Rotation.from_rotvec(
            turn / max(1.0, np.linalg.norm(turn) / 0.155)
        ).as_matrix()
        joints["chest"] = pelvis + tilt @ (chest - pelvis)
        joints["neck"] = joints["chest"] + 0.075 * scale * (tilt @ upper[2])
        shoulders = pelvis + (shoulders - pelvis) @ tilt.T
        pivot = ease(t, 0.08, 0.46) * (0.28 if swing.chip else 1)
        for side, sign, shoulder, wrist in zip(
            sides, (1, -1), shoulders, wrists, strict=True
        ):
            direction = wrist - shoulder
            reach = np.linalg.norm(direction)
            glide = 0.003 * np.logaddexp(0, (reach - length + 0.003) / 0.003)
            glide = min(glide, 0.045 * scale)
            if not 1e-8 < reach - glide <= length:
                raise ValueError("Grip outside bounded arm reach")
            shoulder = shoulder + direction * (glide / reach)
            joints[side + "Shoulder"] = shoulder
            pole = np.array([sign * 0.54, -0.46, -0.86])
            pole += pivot * np.array([0.68, 0.2 if sign == 1 else 1.03, -0.1])
            joints[side + "Elbow"] = bend(shoulder, wrist, pole, length / 2)
        return joints, (waist, upper @ tilt.T, head, left, right)

    result.body = body
    return result
