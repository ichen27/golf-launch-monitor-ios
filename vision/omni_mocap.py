"""Local transfer of one inertial 7-iron swing. No source streams in render plans."""

import csv
from copy import copy
from pathlib import Path

import numpy as np
from scipy.interpolate import CubicSpline
from scipy.ndimage import gaussian_filter1d
from scipy.optimize import brentq
from scipy.spatial.transform import Rotation

from vision.omni_reference import STREAM
from vision.scene import rotation, unit
from vision.whole_motion import UP, X, bend, ease, facing

_PARENTS = (-1, 0, 1, 2, 0, 4, 5, 0, 7, 8, 9, 10, 11, 9, 13, 14, 15, 9, 17, 18, 19)
_QUATS = "pns-joint-quaternion/angle-values"


def _prepare(t, positions, quaternions):
    """Map the capture stance into X downrange, Y toward ball and Z up."""
    t = np.asarray(t, dtype=float)
    p = np.asarray(positions, dtype=float)
    q = np.asarray(quaternions, dtype=float)
    if (
        len(t) < 3
        or t.ndim != 1
        or p.shape != (len(t), 21, 3)
        or q.shape != (len(t), 21, 4)
        or not all(np.isfinite(a).all() for a in (t, p, q))
        or t[0] > -1.77
        or t[-1] < 1.24
        or np.any(np.diff(t) <= 0)
        or np.diff(t).max() > 0.022
        or np.max(abs(np.linalg.norm(q, axis=2) - 1)) > 0.01
    ):
        raise ValueError("Incomplete inertial track")
    window = (t >= -1.77) & (t <= 1.24)
    address = (t >= -1.6) & (t <= -1.3)
    base = np.median(p[address], axis=0)
    direction = base[6] - base[3]
    direction[1] = 0
    if (
        not 0.30 <= np.linalg.norm(direction) <= 0.60
        or np.max(np.linalg.norm(p[window, 6] - base[6], axis=1)) > 0.020
    ):
        raise ValueError("Unstable lead foot")
    axis = unit(direction)
    frame = np.stack([axis, np.cross(axis, [0, 1, 0]), [0, 1, 0]])
    p = (p - (base[3] + base[6]) / 2) @ frame.T
    pair = p[:, [16, 20]].mean(axis=1)
    up = (t < -0.18) & (t > -0.6)
    if (
        np.ptp(pair[window, 2]) < 0.70
        or np.median(np.linalg.norm(p[window, 16] - p[window, 20], axis=1)) > 0.16
        or np.min(pair[up, 0]) > -0.28
        or np.max(pair[(t > 0.1) & (t < 0.35), 0]) < 0.25
    ):
        raise ValueError("Expected a full right-handed swing")
    # Align the first downrange crossing of the address hand line, within
    # one small window of the front annotation. This is a body phase proxy.
    progress = pair[:, 0] - np.median(pair[address, 0])
    mask = (
        (t[:-1] > -0.05) & (t[1:] < 0.065) & (progress[:-1] <= 0) & (progress[1:] > 0)
    )
    crossing = np.flatnonzero(mask)
    if len(crossing) != 1:
        raise ValueError("Ambiguous hand crossing")
    k = crossing[0]
    offset = float(np.interp(0, progress[k : k + 2], t[k : k + 2]))
    if t[0] > -1.8 + offset or t[-1] < 1.2 + offset:
        raise ValueError("Short aligned track")

    # Compose scalar-first, parent-relative rotations before changing basis.
    mats = (
        Rotation.from_quat(q[:, :, [1, 2, 3, 0]].reshape(-1, 4))
        .as_matrix()
        .reshape(-1, 21, 3, 3)
    )
    for j, parent in enumerate(_PARENTS[1:], 1):
        mats[:, j] = mats[:, parent] @ mats[:, j]
    world = frame @ mats[:, [12, 6, 3]]
    delta = world @ world[np.argmin(abs(t + 1.45))].transpose(0, 2, 1)
    # Smooth on a uniform time base. Filtering uneven raw sample indices
    # changes the bandwidth near bursts of packets.
    grid = np.linspace(-1.8, 1.2, 361)
    channels = np.column_stack([p.reshape(len(t), -1), delta.reshape(len(t), -1)])
    values = CubicSpline(t, channels)(grid + offset)
    filtered = gaussian_filter1d(values, 1.65, axis=0, mode="nearest")
    curve = CubicSpline(grid, filtered, extrapolate=False)

    def track(seconds):
        if not np.isfinite(seconds) or not -1.8000001 <= seconds <= 1.2000001:
            raise ValueError("Outside the recorded motion")
        v = curve(np.clip(seconds, -1.8, 1.2))
        # Project filtered orientation matrices back onto proper rotations.
        u, _, vt = np.linalg.svd(v[63:].reshape(3, 3, 3))
        return v[:63].reshape(21, 3), u @ vt

    track.offset_s = offset
    return track


def load_track(manifest):
    """Read a private pilot manifest, retaining only one qualified body track."""
    import h5py

    path = Path(manifest).resolve()
    candidates = []
    with path.open(encoding="utf-8-sig", newline="") as src:
        for row in csv.DictReader(src):
            if (
                row["club"] != "7-iron"
                or row["license"] != "CC0-1.0"
                or row["clock_or_track_flags"] != "none"
                or float(row["imc_delta_max_ms"]) > 22
            ):
                continue
            file = (path.parent / row["imc_file"]).resolve()
            if not file.is_relative_to(path.parent):
                raise ValueError("Track outside the pilot directory")
            with h5py.File(file, "r") as f:
                a, b = f[STREAM], f[_QUATS]
                if not np.array_equal(a["time_s"][:], b["time_s"][:]):
                    continue
                t = a["time_s"][:].ravel() - float(row["front_impact_unix_s"])
                try:
                    candidates.append(
                        _prepare(
                            t,
                            a["data"][:].reshape(-1, 21, 3) / 100,
                            b["data"][:].reshape(-1, 21, 4),
                        )
                    )
                except ValueError:
                    continue
    if len(candidates) != 1:
        raise ValueError("Expected exactly one qualifying 7-iron track")
    return candidates[0]


def _frame(left, vertical):
    side = unit(left)
    front = unit(np.cross(vertical, side))
    return np.stack([side, front, np.cross(side, front)])


def retarget(swing, track):
    """Drive the equipped rig from one recorded body and a simulated club."""
    if getattr(swing, "specification", {}).get("loft_deg") != 30:
        raise ValueError("Retargeting requires an equipped 7 iron")
    result = copy(swing)
    s = swing.scale
    address, _ = track(-1.45)
    leg = np.linalg.norm(address[1] - address[2]) + np.linalg.norm(
        address[2] - address[3]
    )
    scale = 0.898 * s / leg
    origin = np.array([0.025, -0.88, 0.082 * s])
    neutral = facing(0.03) @ rotation(X, -0.76).T
    stance = address[[6, 3]] * scale + origin
    toe = stance + np.array([0.155 * s * facing(yaw)[1] for yaw in (0.24, -0.16)])
    toe[:, 2] = 0.029

    def landmarks(t):
        p, rot = track(t)
        raw = p * scale + origin
        j = {}
        feet = []
        for i, (side, ankle, yaw) in enumerate(
            (("left", 6, 0.24), ("right", 3, -0.16))
        ):
            forward = rot[1 + i] @ facing(yaw)[1]
            angle = np.arctan2(forward[0], forward[1])
            heel = np.arcsin(
                np.clip((raw[ankle, 2] - stance[i, 2]) / (0.155 * s), 0, 0.9)
            )
            foot = facing(angle)
            foot = foot @ rotation(foot[0], -heel).T
            feet.append(foot)
            j[side + "Toe"] = toe[i]
            j[side + "Ankle"] = toe[i] + s * (-0.155 * foot[1] + 0.053 * foot[2])
        waist = _frame(raw[4] - raw[1], raw[8] - raw[0])
        pelvis = raw[0].copy()
        for side, sign in (("left", 1), ("right", -1)):
            span = pelvis + sign * 0.094 * s * waist[0] - j[side + "Ankle"]
            limit = np.sqrt((0.896 * s) ** 2 - span[:2] @ span[:2])
            pelvis[2] -= 0.003 * np.logaddexp(0, (span[2] - limit) / 0.003)
        j["pelvis"] = pelvis
        mid = (raw[14] + raw[18]) / 2
        trunk = unit(mid - raw[0])
        upper = _frame(raw[18] - raw[14], trunk)
        chest = pelvis + 0.513 * s * trunk
        j["chest"] = chest
        j["neck"] = chest + 0.075 * s * upper[2]
        face = neutral @ rot[0].T
        head = chest + 0.204 * s * unit(raw[12] - mid + 0.036 * UP)
        j.update(
            head=head, nose=head + 0.104 * s * face[1], crown=head + 0.157 * s * face[2]
        )
        for side, sign, knee in (("left", 1, 5), ("right", -1, 2)):
            hip = pelvis + sign * 0.094 * s * waist[0]
            ankle = j[side + "Ankle"]
            j[side + "Hip"] = hip
            pole = raw[knee] - (raw[knee - 1] + raw[knee + 1]) / 2
            j[side + "Knee"] = bend(
                hip, ankle, pole + 0.025 * feet[knee == 2][1], 0.449 * s
            )
        return j, (waist, upper, face, *feet), raw

    def grip_target(j, _, raw):
        goal = j["chest"] + 1.14 * ((raw[16] + raw[20] - raw[14] - raw[18]) / 2)
        if swing.miss:
            goal[1] -= 0.16
        return goal

    address_offset = (
        swing.motion(-1.45)[:3] + swing.lift - grip_target(*landmarks(-1.45))
    )

    def constraints(j, axes, raw, grip, shaft):
        # Match fractional elbow extension rather than copying the source's
        # shorter arms. Keep a small bend even in a near-straight lead arm.
        elbows = raw[[19, 15]]
        arms = raw[[18, 14]]
        hands = raw[[20, 16]]
        length = np.linalg.norm(elbows - arms, axis=1) + np.linalg.norm(
            elbows - hands, axis=1
        )
        fraction = np.linalg.norm(hands - arms, axis=1) / length
        desired = 0.684 * s * np.minimum(0.98, fraction)
        shoulders = j["chest"] + s * (
            np.array([[0.181], [-0.181]]) * axes[1][0] + 0.026 * axes[1][1]
        )
        delta = grip + np.array([[0.041], [-0.041]]) * shaft - shoulders
        dist = np.linalg.norm(delta, axis=1)
        return shoulders, delta / dist[:, None], desired - dist

    def clock(t):
        # Earlier takeaway. The maximum clock adjustment slope is 0.424.
        return t + 0.24 * ease(-t, 0.37, 1.22)

    def motion(t, pose=None):
        data = swing.motion(clock(t)).copy()
        weight = 0.87 * ease(abs(t), 0.080, 0.235) * ease(t, -1.32, -1.04)
        if weight:
            j, axes, raw = pose if pose is not None else landmarks(t)
            target = grip_target(j, axes, raw) + address_offset * (
                1 - ease(t, -1.2, -0.74)
            )
            shift = weight * (target - data[:3] - swing.lift)
            # Solve the same path for a paired miss. Preserve the rigid 16 cm offset.
            centre = data[:3] + shift + swing.lift
            if swing.miss:
                centre[1] += 0.16
            _, direction, residual = constraints(j, axes, raw, centre, unit(data[9:12]))
            adjust = direction.T @ np.linalg.solve(
                direction @ direction.T + np.diag([0.11, 0.33]), residual
            )
            shift += (
                adjust
                / max(1, np.linalg.norm(adjust) / 0.115)
                * weight
                * ease(t, -1.20, -0.85)
            )
            if shift[2] < 0:
                shift[2] *= ease(data[5], 0.025, 0.25)
            data[:9].reshape(3, 3)[:] += shift
        return data

    def body(t):
        j, axes, raw = landmarks(t)
        m = motion(t, (j, axes, raw))
        grip = m[:3] + swing.lift
        j.update(grip=grip, club=m[3:6] + swing.lift)
        shoulders, direction, residual = constraints(j, axes, raw, grip, unit(m[9:12]))
        lever = np.cross(shoulders - j["pelvis"], direction)
        turn = -lever.T @ np.linalg.solve(
            lever @ lever.T + np.diag([0.042, 0.10]), residual
        )
        turn /= max(1, np.linalg.norm(turn) / 0.165)
        tilt = Rotation.from_rotvec(turn).as_matrix()
        axes = (axes[0], axes[1] @ tilt.T, *axes[2:])
        for key in ("chest", "neck", "head"):
            j[key] = j["pelvis"] + tilt @ (j[key] - j["pelvis"])
        j["nose"] = j["head"] + 0.104 * s * axes[2][1]
        j["crown"] = j["head"] + 0.157 * s * axes[2][2]
        for side, sign, elbow in (("left", 1, 19), ("right", -1, 15)):
            wrist = grip + sign * 0.041 * unit(m[9:12])
            shoulder = j["chest"] + s * (sign * 0.181 * axes[1][0] + 0.026 * axes[1][1])
            delta = wrist - shoulder
            shift = 0.006 * np.logaddexp(
                0, (np.linalg.norm(delta) - 0.684 * s + 0.005) / 0.006
            )
            if shift > 0.045 * s:
                raise ValueError("Retarget exceeds shoulder correction limit")
            shoulder += unit(delta) * shift
            pole = raw[elbow] - (raw[elbow - 1] + raw[elbow + 1]) / 2
            bias = sign * 0.032 * axes[1][0] - 0.02 * axes[1][1] - 0.025 * UP
            j[side + "Shoulder"] = shoulder
            j[side + "Wrist"] = wrist
            j[side + "Elbow"] = bend(shoulder, wrist, pole + bias, 0.342 * s)
        return j, axes

    result.events = {
        k: brentq(lambda t: clock(t) - event, -2, 2)
        for k, event in swing.events.items()
    }
    result.motion = motion
    result.body = body
    return result


def reference_arc(swing):
    """Sample the solver's grip in the same coordinates as the motion library."""
    from vision.omni_library import hand_landmarks

    grid = np.linspace(-1, 0, 241)
    heights = np.array([(j["grip"] - j["pelvis"])[2] for j, _ in map(swing.body, grid)])
    return hand_landmarks(grid, heights)


def phase_clock(source, target):
    """Map a recorded rise and apex onto the rig. Protect delivery and finish.

    Never use the descending half-height or any launch data to fit this clock.
    Require positive bounded rates across entire cubics, including extrema.
    """
    from scipy.interpolate import CubicHermiteSpline, PchipInterpolator

    def knots(marks):
        pair = np.asarray(marks, dtype=float)
        if (
            pair.shape != (2,)
            or not np.isfinite(pair).all()
            or not -1 < pair[0] < pair[1] < -0.08
        ):
            raise ValueError("Invalid timing landmarks")
        return np.r_[-1.8, pair, -0.08]

    x, y = knots(target), knots(source)
    slopes = PchipInterpolator(x, y).derivative()(x)
    slopes[[0, -1]] = 1
    spline = CubicHermiteSpline(x, y, slopes, extrapolate=False)
    extrema = spline.derivative(2).roots(extrapolate=False)
    rates = spline.derivative()(np.r_[x, extrema[np.isfinite(extrema)]])
    if rates.min() < 0.4 or rates.max() > 2.0:
        raise ValueError("Excessive change in tempo")

    def clock(t):
        return float(spline(t)) if -1.8 < t < -0.08 else t

    return clock


def match_timing(swing, row):
    """Retime one fitted right-handed 7-iron pose path from a development row."""
    if (
        getattr(swing, "specification", {}).get("loft_deg") != 30
        or row["club"] != "7-iron"
        or row["usage"] != "development"
        or row["clock_or_track_flags"] != "none"
        or row["status"] != "arc"
    ):
        raise ValueError("Expected a screened 7-iron timing record")
    source, _ = reference_arc(swing)
    clock = phase_clock(source[:2], [row["rise_half_s"], row["apex_s"]])
    result = copy(swing)
    result.motion = lambda t: swing.motion(clock(t))
    result.body = lambda t: swing.body(clock(t))
    result.events = {
        name: brentq(lambda t: clock(t) - event, -2, 2)
        for name, event in swing.events.items()
    }
    return result


def rigid_playback(stage):
    """Interpolate a single moving grip frame, with fixed mounts for the club.

    USD linearly interpolates matrix coefficients, shortening a rotating shaft.
    Keep the existing prim paths, but factor the common transform into a
    translation and quaternion. Apply each rigid local offset *after* interpolation.
    """
    from pxr import Gf, Usd, UsdGeom

    names = ("Hands", "Shaft", "Head", "Ball")
    prims = {
        name: UsdGeom.Xformable(stage.GetPrimAtPath("/World/" + name)) for name in names
    }
    times = prims["Hands"].GetTimeSamples()
    if not times or any(prim.GetTimeSamples() != times for prim in prims.values()):
        raise ValueError("Expected synchronized hand and club keys")
    frames = {
        name: [prim.GetLocalTransformation(t) for t in [Usd.TimeCode.Default(), *times]]
        for name, prim in prims.items()
    }
    mounts = {}
    for name in names:
        reference = frames["Ball" if name == "Ball" else "Hands"]
        local = np.array(
            [
                np.array(m) @ np.linalg.inv(np.array(g))
                for m, g in zip(frames[name], reference, strict=True)
            ]
        )
        if not np.allclose(local, local[0], rtol=0, atol=1e-7):
            raise ValueError("Club mount moves relative to the grip")
        mounts[name] = Gf.Matrix4d(*local[0].ravel())
    for name, prim in prims.items():
        old = prim.GetOrderedXformOps()
        prim.ClearXformOpOrder()
        for op in old:
            prim.GetPrim().RemoveProperty(op.GetOpName())
        pos = prim.AddTranslateOp()
        rot = prim.AddOrientOp(UsdGeom.XformOp.PrecisionDouble)
        if name in ("Head", "Shaft"):
            prim.AddTransformOp(opSuffix="mount").Set(mounts[name])
        previous = None
        for t, matrix in zip(
            [Usd.TimeCode.Default(), *times],
            frames["Ball" if name == "Ball" else "Hands"],
            strict=True,
        ):
            q = matrix.ExtractRotationQuat().GetNormalized()
            if previous is not None and Gf.Dot(previous, q) < 0:
                q = -q
            pos.Set(matrix.ExtractTranslation(), t)
            rot.Set(q, t)
            previous = q
