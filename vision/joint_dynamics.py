"""Inverse dynamics for the shared iron and independent MultiSenseGolf motion.

X downrange, Z up, right-handed. Forces are on the distal subtree. The
bilateral support distribution is one bounded estimate, never a measurement.
"""

import argparse
import csv
import json
from collections import Counter
from pathlib import Path

import numpy as np
from scipy.ndimage import gaussian_filter1d

from .omni_reference import STREAM
from .swing_response import SEGMENTS

G = 9.80665
SIDES = ("Left", "Right")
WINDOW = (-0.80, 0.30)
SQRT12 = np.sqrt(12)


def _norm(v):
    return np.linalg.norm(v, axis=-1)


def _deriv(v, dt):
    return np.gradient(v, dt, axis=0, edge_order=2)


def _support(force, moment, feet, active, mu):
    """Split the required wrench between planted feet within rectangular pads.

    Nearest point on the inter-foot line gives the normal split. A common
    within-shoe shift approximates CoP. Project tangential and yaw loads back
    into a shared friction budget. Return infeasibility rather than concealing it.
    """
    left, right = feet
    line = left - right
    z = force[:, 2]
    cop = np.c_[-moment[:, 1], moment[:, 0], np.zeros_like(z)] / np.maximum(
        1e-9, z[:, None]
    )
    share = ((cop - right) * line).sum(1) / np.maximum((line**2).sum(1), 1e-8)
    share = np.where(active[0], np.where(active[1], np.clip(share, 0, 1), 1), 0)
    desired = right + share[:, None] * line
    shift = np.clip(cop - desired, [-0.050, -0.130, 0], [0.050, 0.130, 0])
    feasible = (z > 0) & (active[0] | active[1])
    projected = np.where(feasible[:, None], force, 0.0)
    demand = _norm(projected[:, :2])
    projected[:, :2] *= np.minimum(1, mu * projected[:, 2] / np.maximum(demand, 1e-9))[
        :, None
    ]
    # Opposing shear between soles supplies yaw without altering net force.
    yaw = moment[:, 2] - np.cross(desired + shift, projected)[:, 2]
    lever = np.maximum(_norm(line), 1e-9)
    axis = np.cross([0.0, 0.0, 1.0], line) / lever[:, None] * np.sign(yaw)[:, None]
    loads = [share[:, None] * projected, (1 - share[:, None]) * projected]
    couple = np.abs(yaw) / lever
    for sign, f in zip((1, -1), loads, strict=True):
        d = sign * np.sum(axis * f, axis=1)
        # |f_h + sign * couple * axis| <= mu * N
        room = (mu * f[:, 2]) ** 2 - _norm(f[:, :2]) ** 2
        couple = np.minimum(couple, np.sqrt(np.maximum(0, room + d * d)) - d)
    push = axis * np.maximum(0, couple)[:, None]
    loads[0] += push
    loads[1] -= push
    moments = [np.cross(p + shift, f) for p, f in zip(feet, loads, strict=True)]
    yaw = moment[:, 2] - moments[0][:, 2] - moments[1][:, 2]
    # The unused fraction of each friction budget limits free torsion.
    limits = [
        0.055 * np.sqrt(np.maximum(0, (mu * f[:, 2]) ** 2 - _norm(f[:, :2]) ** 2))
        for f in loads
    ]
    fraction = np.clip(yaw / np.maximum(limits[0] + limits[1], 1e-9), -1, 1)
    for m, c in zip(moments, limits, strict=True):
        m[:, 2] += fraction * c
    return [(f, m, p + shift) for f, m, p in zip(loads, moments, feet, strict=True)]


def solve(t, joints, kg, *, club=None, mu=0.7, sigma=0.030, plates=None):
    """Uniform clock in seconds, joint tracks in metres. Optional measured
    plates supply pairs of (force, moment about origin, application point).
    Club is (mass, head path, external impulses [(time, vector), ...]).
    """
    t = np.asarray(t, dtype=float)
    if t.ndim != 1 or len(t) < 21 or not np.isfinite(t).all():
        raise ValueError("Need a finite, uniform motion clock")
    dt = t[1] - t[0]
    if dt <= 0 or not np.allclose(np.diff(t), dt, rtol=1e-5, atol=1e-9):
        raise ValueError("Need a finite, uniform motion clock")
    if not (10 <= kg <= 250 and 0.005 <= sigma <= 0.080 and 0 < mu <= 2):
        raise ValueError("Invalid body or contact assumption")

    def smooth(p):
        a = np.asarray(p, dtype=float)
        if a.shape != (len(t), 3) or not np.isfinite(a).all():
            raise ValueError("Expected finite N x 3 samples")
        return gaussian_filter1d(a, sigma / dt, axis=0, mode="nearest")

    q = {k: smooth(p) for k, p in joints.items()}
    q["MidSpine"] = (q["Hips"] + q["Neck"]) * 0.5
    gravity = np.array([0.0, 0.0, -G])
    energy = np.zeros(len(t))
    power = np.zeros(len(t))
    weighted = np.zeros((len(t), 3))
    links = {}

    # Two-point exact quadrature for the moment of inertia of a line
    # segment. Use a second transverse line for the trunk's axial rotation.
    def add(name, start, end, frac, mass, width=None):
        center = start + frac * (end - start)
        weighted[:] += mass * center
        force = mass * (_deriv(_deriv(center, dt), dt) - gravity)
        moment = np.cross(center, force)
        vel = _deriv(center, dt)
        energy[:] += mass * (0.5 * _norm(vel) ** 2 - center @ gravity)
        power[:] += (force * vel).sum(1)
        for spread in [end - start, width]:
            if spread is None:
                continue
            arm = spread / SQRT12
            speed = _deriv(arm, dt)
            inertial = mass * _deriv(speed, dt)
            moment += np.cross(arm, inertial)
            energy[:] += 0.5 * mass * _norm(speed) ** 2
            power[:] += (inertial * speed).sum(1)
        links[name] = [force, moment]

    for a, b, m, f in SEGMENTS:
        if a == "Hips":
            for base, top, rail in [
                ("Hips", "MidSpine", "UpLeg"),
                ("MidSpine", "Neck", "Arm"),
            ]:
                add(
                    base,
                    q[base],
                    q[top],
                    0.50,
                    kg * m / 2,
                    q["Left" + rail] - q["Right" + rail],
                )
        else:
            add(a, q[a], q[b], f, kg * m)
    total_mass = kg
    if club is not None:
        mass, head, impulses = club
        if not 0 < mass < 2:
            raise ValueError("Invalid head mass")
        p = smooth(head)
        total_mass += mass
        add("HeadLoad", p, p, 0, mass)
        f, h = links.pop("HeadLoad")
        for when, impulse in impulses:
            j = np.asarray(impulse, float)
            if j.shape != (3,) or not np.isfinite(j).all() or not t[0] <= when <= t[-1]:
                raise ValueError("Invalid external impulse")
            w = np.exp(-0.5 * ((t - when) / sigma) ** 2)
            load = (w / (w.sum() * dt))[:, None] * j
            f -= load
            h -= np.cross(head[np.argmin(abs(t - when))], load)
        # Wrench split is indeterminate. Share equally, preserving the total.
        for side in SIDES:
            links[side + "Hand"][0] += f / 2
            links[side + "Hand"][1] += h / 2

    force, moment = np.sum(list(links.values()), axis=0)
    feet = []
    active = []
    for side in SIDES:
        ankle, toe = q[side + "Foot"], q[side + "ToeBase"]
        foot = 0.62 * ankle + 0.38 * toe
        foot[:, 2] = 0
        feet.append(foot)
        active.append((toe[:, 2] < 0.04) | (ankle[:, 2] < 0.100))
    if plates is None:
        contacts = _support(force, moment, feet, active, mu)
    else:
        if len(plates) != 2 or any(len(row) != 3 for row in plates):
            raise ValueError("Expected left and right plate wrenches")
        contacts = [[smooth(x) for x in plate] for plate in plates]
    out = {}
    for side, (load, torque, cop) in zip(SIDES, contacts, strict=True):
        links[side + "Foot"][0] -= load
        links[side + "Foot"][1] -= torque
        out[side + "GRF_N"] = load
        out[side + "CoP_m"] = cop
        out[side + "Free_Nm"] = torque - np.cross(cop, load)

    def transmit(child, parent):
        f, h = links[child]
        out[child + "_N"] = f
        out[child + "_Nm"] = h - np.cross(q[child], f)
        links[parent][0] += f
        links[parent][1] += h

    for side in SIDES:
        for a, b in [
            ("Hand", "ForeArm"),
            ("ForeArm", "Arm"),
            ("Foot", "Leg"),
            ("Leg", "UpLeg"),
        ]:
            transmit(side + a, side + b)
        transmit(side + "Arm", "MidSpine")
        transmit(side + "UpLeg", "Hips")
    transmit("Neck", "MidSpine")
    transmit("MidSpine", "Hips")
    f, h = links["Hips"]
    out.update(
        time_s=t,
        com_m=weighted / total_mass,
        energy_J=energy,
        work_residual_W=_deriv(energy, dt) - power,
        required_N=force,
        residual_N=f,
        residual_Nm=h - np.cross(q["Hips"], f),
        hands_m=(q["LeftHand"] + q["RightHand"]) / 2 - q["Hips"],
    )
    return out


def describe(out, kg):
    t = out["time_s"]
    window = (t >= WINDOW[0]) & (t <= WINDOW[1])
    if not window.any() or min(t) > 0 or max(t) < 0:
        raise ValueError("Missing impact window")
    i = int(np.argmin(abs(t)))
    force_error = _norm(out["residual_N"])
    torque_error = _norm(out["residual_Nm"])
    closed = (force_error < 1.0e-5) & (torque_error < 1.0e-5)
    return dict(
        samples=int(window.sum()),
        mass_kg=kg,
        closed_fraction=float(closed[window].mean()),
        closed_at_impact=bool(closed[i]),
        impact_residual_N=float(force_error[i]),
        impact_residual_Nm=float(torque_error[i]),
        vertical_peak_BW=float(out["required_N"][window, 2].max() / (kg * G)),
        impact_vertical_BW=float(out["required_N"][i, 2] / (kg * G)),
        impact_left_N=float(out["LeftGRF_N"][i, 2]),
        impact_right_N=float(out["RightGRF_N"][i, 2]),
        work_error_J=float(
            np.trapezoid(np.abs(out["work_residual_W"][window]), t[window])
        ),
        impact_moments_Nm={
            k[:-3]: round(float(_norm(v[i])), 4)
            for k, v in out.items()
            if k.endswith("_Nm") and k != "residual_Nm" and "Free" not in k
        },
    )


def rig_motion(path):
    from pxr import Usd, UsdGeom, UsdSkel

    from .video_club_assets import _face

    path = Path(path).resolve()
    stage = Usd.Stage.Open(str(path))
    cache = UsdSkel.Cache()
    cache.Populate(UsdSkel.Root.Get(stage, "/Golfer"), Usd.PrimDefaultPredicate)
    query = cache.GetSkelQuery(UsdSkel.Skeleton.Get(stage, "/Golfer/Skeleton"))
    names = [str(n).split("/")[-1] for n in query.GetJointOrder()]
    arc = json.loads((path.parent.parent / "physics.json").read_text())
    t = np.arange(int(stage.GetEndTimeCode()) + 1)
    if stage.GetTimeCodesPerSecond() != arc["fps"] or path.parent.name != "Fairway":
        raise ValueError("Expected the corresponding fairway reaction layer")
    points = np.array(
        [np.asarray(query.ComputeJointSkelTransforms(int(k)))[:, 3, :3] for k in t]
    )

    def rotate(p):
        return p[..., [0, 2, 1]] * [1.0, -1.0, 1.0]

    joints = dict(zip(names, rotate(points).transpose(1, 0, 2), strict=True))
    blade = UsdGeom.Mesh.Get(stage, "/Equipment/Head/Blade")
    base = _face("7i", False)[0] - np.asarray(blade.GetPointsAttr().Get()[0])

    def center(k):
        m = np.array(blade.ComputeLocalToWorldTransform(k))
        return (base + blade.GetPointsAttr().Get(k)[0]) @ m[:3, :3] + m[3, :3]

    head = rotate(np.array([center(int(k)) for k in t]))
    event, model = arc["impact_result"], arc["response"]
    mass = event["effective_mass_kg"]
    world = np.array([1.0, -1.0, 1.0])
    soil = (
        mass
        * np.array(event["post_club_velocity_mps"])
        * (np.sqrt(model["head_after_cut_j"] / event["post_club_j"]) - 1)
    )
    loads = [
        (0, -world * event["impulse_vector_ns"]),
        (model["soil_at_ms"] / 1000, soil * world),
    ]
    return (
        (t - arc["impact"]) / arc["fps"],
        joints,
        model["body_mass_kg"],
        (mass, head, loads),
    )


# The capture's right hip is joint 1. The left upper limb runs from 18 to 20.
IMC_INDEX = dict(
    Hips=0,
    RightUpLeg=1,
    RightLeg=2,
    RightFoot=3,
    LeftUpLeg=4,
    LeftLeg=5,
    LeftFoot=6,
    Neck=11,
    Head=12,
    RightArm=14,
    RightForeArm=15,
    RightHand=16,
    LeftArm=18,
    LeftForeArm=19,
    LeftHand=20,
)


def recording(stream, impact):
    """Resample small timing jitter, rejecting failures before using the motion."""
    t = stream["time_s"][:].ravel() - impact
    samples = np.asarray(stream["data"][:], float)
    if samples.shape != (len(t), 63):
        raise ValueError("invalid_imu_shape")
    x = samples.reshape(len(t), 21, 3) * 0.01
    if not np.isfinite(t).all() or not np.isfinite(x).all() or np.any(np.diff(t) < 0):
        raise ValueError("invalid_imu")
    tied = np.diff(t) == 0
    take = ~(np.r_[tied, False] | np.r_[False, tied])
    t, x = t[take], x[take]
    if not len(t) or t[0] > -1 or t[-1] < 0.50:
        raise ValueError("short_imu")
    k = np.searchsorted(t, [-1, 0.50])
    if np.diff(t[max(0, k[0] - 1) : k[1] + 1]).max() > 0.05001:
        raise ValueError("clock_gap")
    grid = np.arange(-100, 51) * 0.01
    x = np.array(
        [np.interp(grid, t, row) for row in x.reshape(len(t), 63).T]
    ).T.reshape(-1, 21, 3)
    feet = np.median(x[:21, [6, 3]], axis=0)
    line = feet[0] - feet[1]
    line[1] = 0
    if not 0.18 < _norm(line) < 0.65:
        raise ValueError("narrow_or_invalid_stance")
    if np.max(_norm(x[:, 6] - feet[0])) > 0.100:
        raise ValueError("unstable_lead_foot")
    forward = line / _norm(line)
    up = np.array([0.0, 1.0, 0.0])
    x = (x - [feet[:, 0].mean(), 0, feet[:, 2].mean()]) @ np.stack(
        (forward, np.cross(up, forward), up)
    ).T
    if np.min(x[:, 0, 2]) < 0.45 or np.max(_norm(x[:, 16] - x[:, 20])) > 0.40:
        raise ValueError("invalid_landmarks")
    q = {name: x[:, idx] for name, idx in IMC_INDEX.items()}
    for side in SIDES:
        ankle = q[side + "Foot"]
        # The inertial body skeleton ends at the ankle. Without measured toe
        # positions, keep the virtual toe on ground only within reach.
        toe = ankle.copy()
        toe[:, 2] = np.maximum(ankle[:, 2] - 0.16, 0)
        toe[:, 1] -= np.sqrt(np.maximum(0.17**2 - (toe[:, 2] - ankle[:, 2]) ** 2, 0))
        q[side + "ToeBase"] = toe
    return grid, q


def insole_comparison(source, impact, out):
    """No calibration to newtons. Use only timestamped pressure-map changes."""
    traces = []
    for side in ("left", "right"):
        key = "wireless-insole-" + side + "/pressure-data"
        if key not in source:
            return dict(status="missing_insole")
        group = source[key]
        if "time_s" not in group or "data" not in group:
            return dict(status="invalid_insole")
        t = group["time_s"][:].ravel() - impact
        a = group["data"][:]
        if (
            a.shape != (len(t), 24, 10)
            or np.any(np.diff(t) <= 0)
            or not np.isfinite(t).all()
            or not np.isfinite(a).all()
            or a.min(initial=0) < 0
            or a.max(initial=0) > 4095
        ):
            return dict(status="invalid_insole")
        traces.append((t, a.mean(axis=(1, 2))))
    t, left = traces[0]
    other, right = traces[1]
    if t.shape != other.shape or not np.allclose(t, other, atol=0.01):
        return dict(status="unpaired_insole")
    selected = (t >= WINDOW[0]) & (t <= WINDOW[1])
    adc = (left - right)[selected]
    t = t[selected]
    if len(t) < 8 or np.min(abs(t)) > 0.060:
        return dict(status="short_insole")
    rate = np.interp(t, out["time_s"], out["LeftGRF_N"][:, 2] - out["RightGRF_N"][:, 2])
    if min(adc.std(), rate.std()) <= 1e-6:
        return dict(status="constant_insole_or_force")
    return dict(
        status="paired",
        sample_count=len(t),
        nearest_ms=float(np.min(abs(t)) * 1000),
        signed_r=float(np.corrcoef(adc, rate)[0, 1]),
        adc_range=float(np.ptp(adc)),
    )


def alignment(body, rig):
    """Compare pelvis-relative hand midpoint motion, keeping impact clocks intact."""

    def crossing(track):
        t = track["time_s"]
        x = track["hands_m"][:, 0]
        i = np.flatnonzero(
            (x[:-1] <= 0) & (x[1:] > 0) & (t[:-1] >= -0.15) & (t[1:] <= 0.15)
        )
        if len(i) == 1:
            a = int(i[0])
            return float(np.interp(0, x[a : a + 2], t[a : a + 2]))
        return None

    t = body["time_s"]

    def distance(lag):
        u = t - lag
        use = (
            (u >= WINDOW[0])
            & (u <= WINDOW[1])
            & (u >= rig["time_s"][0])
            & (u <= rig["time_s"][-1])
        )
        if not use.any():
            raise ValueError("No shared motion window")
        pos = np.stack(
            [np.interp(u[use], rig["time_s"], a) for a in rig["hands_m"].T], axis=1
        )
        return float(100 * _norm(pos - body["hands_m"][use]).mean())

    a, b = crossing(body), crossing(rig)
    result = dict(hands_error_cm=distance(0), recording_crossing_s=a, rig_crossing_s=b)
    if a is not None and b is not None:
        result.update(
            crossing_lag_ms=1000 * (a - b), shifted_hands_error_cm=distance(a - b)
        )
    return result


def evaluate(manifest, participants, shot, folder, rig):
    import h5py

    with Path(participants).open(encoding="utf-8-sig") as f:
        masses = {
            r["Participant Number"]: float(r["Body Mass (kg)"])
            for r in csv.DictReader(f)
            if r["Swing Handedness"] == "Right"
        }
    with Path(manifest).open(encoding="utf-8-sig") as f:
        rows = list(csv.DictReader(f))
    root = Path(manifest).resolve().parent
    attempts = []
    for r in rows:
        record = dict(shot=r["shot"], group=r["golfer"])
        attempts.append(record)
        path = (root / r["imc_file"]).resolve()
        if not path.is_relative_to(root):
            raise ValueError("Motion file outside dataset")
        if r["golfer"] not in masses or r["club"] != "7-iron":
            record["rejected"] = "missing_mass_or_unsupported"
            continue
        try:
            with h5py.File(path, "r") as f:
                impact = float(r["front_impact_unix_s"])
                t, q = recording(f[STREAM], impact)
                kg = masses[r["golfer"]]
                body = solve(t, q, kg)
                record["dynamics"] = describe(body, kg)
                record["timing"] = alignment(body, rig)
                record["pressure"] = insole_comparison(f, impact, body)
        except (OSError, KeyError):
            record["rejected"] = "unreadable"
            continue
        except ValueError as err:
            record["rejected"] = str(err)
            continue
        if r["shot"] == shot:
            np.savez_compressed(folder / "recording.npz", **body)
    valid = [r for r in attempts if "dynamics" in r and "rejected" not in r]
    pairs = [
        r["pressure"]["signed_r"] for r in valid if r["pressure"]["status"] == "paired"
    ]

    timed = [
        r["timing"]["crossing_lag_ms"]
        for r in valid
        if "crossing_lag_ms" in r["timing"]
    ]

    def median(k):
        return float(np.median([r["dynamics"][k] for r in valid])) if valid else None

    (folder / "attempts.json").write_text(json.dumps(attempts, allow_nan=False))
    return dict(
        attempts=len(rows),
        accepted=len(valid),
        groups=len({r["group"] for r in valid}),
        rejected=Counter(r["rejected"] for r in attempts if "rejected" in r),
        closures=sum(r["dynamics"]["closed_at_impact"] for r in valid),
        median_required_peak_BW=median("vertical_peak_BW"),
        median_impact_BW=median("impact_vertical_BW"),
        insole=Counter(r["pressure"]["status"] for r in valid),
        insole_signed_r_median=float(np.median(pairs)) if pairs else None,
        unambiguous_hand_crossings=len(timed),
        median_crossing_lag_ms=float(np.median(timed)) if timed else None,
        selected=next((r for r in attempts if r["shot"] == shot), None),
    )


def analyze(path, folder, manifest=None, participants=None, shot=None):
    t, q, kg, club = rig_motion(path)
    rig = solve(t, q, kg, club=club)
    folder = Path(folder)
    folder.mkdir(parents=True)
    np.savez_compressed(folder / "rig.npz", **rig)
    result = dict(
        rig=describe(rig, kg),
        scope="Inverse dynamics under estimated foot contact. Neither a force plate nor muscle activation.",
        axes=["forward", "left", "up"],
        filter_sigma_ms=30,
        friction=0.7,
        window_s=WINDOW,
    )
    result["rig_filter_sigma_ms"] = {}
    for ms in (20, 30, 40):
        metrics = (
            result["rig"]
            if ms == 30
            else describe(solve(t, q, kg, club=club, sigma=ms / 1000), kg)
        )
        result["rig_filter_sigma_ms"][str(ms)] = {
            k: metrics[k]
            for k in (
                "vertical_peak_BW",
                "impact_vertical_BW",
                "closed_fraction",
                "closed_at_impact",
            )
        }
    if manifest is not None:
        result["recordings"] = evaluate(manifest, participants, shot, folder, rig)
    (folder / "summary.json").write_text(json.dumps(result, indent=2, allow_nan=False))
    return result


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("path", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--manifest", type=Path)
    p.add_argument("--participants", type=Path)
    p.add_argument("--shot")
    args = p.parse_args()
    if bool(args.manifest) != bool(args.participants):
        p.error("Provide both --manifest and --participants")
    print(
        json.dumps(
            analyze(args.path, args.out, args.manifest, args.participants, args.shot),
            indent=2,
        )
    )
