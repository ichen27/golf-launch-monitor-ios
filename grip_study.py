"""Offline rigid and first-mode shaft comparison on a prescribed 3D grip path."""

import argparse
import json
from dataclasses import asdict, dataclass
from pathlib import Path

import numpy as np
from scipy.integrate import solve_ivp
from scipy.interpolate import CubicSpline
from scipy.spatial.transform import Rotation, RotationSpline


@dataclass(frozen=True)
class Club:
    length_m: float
    head_kg: float
    loft_deg: float
    frequency_hz: float
    damping_ratio: float

    def __post_init__(self):
        values = np.array(list(asdict(self).values()), dtype=float)
        if not np.isfinite(values).all() or not (
            0 < self.length_m <= 2
            and 0 < self.head_kg <= 1
            and 0 <= self.loft_deg < 90
            and 0 < self.frequency_hz <= 200
            and 0 <= self.damping_ratio <= 1
        ):
            raise ValueError("Invalid club or modal parameters")


# Illustrative loaded frequencies. Neither club has been bench tested.
EXAMPLES = {
    "Driver": Club(1.05, 0.203, 15, 6, 0.10),
    "7 Iron": Club(0.85, 0.266, 25, 7.5, 0.12),
}


def synthetic(name):
    """Deterministic accelerating circular swing with a translating grip."""
    end, rate = (-2, 40) if name == "Driver" else (4, 38)
    t = np.linspace(0, 0.22, 111)
    u = t / t[-1]
    theta = np.radians(end) + rate * t[-1] / 2 * (1 - u + np.sin(np.pi * u) / np.pi)
    rotation = Rotation.from_euler("y", theta)
    grip = np.column_stack((-0.4 * np.sin(theta / 3), 0.03 * u**3, np.ones_like(t)))
    return np.column_stack((t, grip, rotation.as_quat()))


def replay(samples, club, max_step=0.002):
    """Columns are seconds, XYZ meters and grip-to-world quaternion XYZW."""
    if not np.isfinite(max_step) or max_step <= 0:
        raise ValueError("Expected a positive finite integration step")
    data = np.asarray(samples, dtype=float)
    if (
        data.ndim != 2
        or data.shape[1] != 8
        or len(data) < 4
        or not np.isfinite(data).all()
    ):
        raise ValueError(
            "Expected at least four finite grip samples with eight columns"
        )
    t = data[:, 0] - data[0, 0]
    q = data[:, 4:]
    if (
        not np.all(np.diff(t) > 0)
        or t[-1] > 10
        or not np.allclose(np.linalg.norm(q, axis=1), 1, atol=1e-4)
    ):
        raise ValueError(
            "Use increasing times spanning at most 10 s and unit quaternions"
        )
    spline = CubicSpline(t, data[:, 1:4])
    angles = RotationSpline(t, Rotation.from_quat(q))
    grip = angles(t)
    axis = np.array([0.0, 0.0, -1.0])
    rest = grip.apply(axis)
    rate = np.cross(grip.apply(angles(t, 1)), rest)
    length = club.length_m
    wn = 2 * np.pi * club.frequency_hz

    def derivative(time, state):
        # Direction n has fixed length. Only tangential acceleration bends it.
        n, dn = state[:3], state[3:]
        frame = angles(time)
        omega = frame.apply(angles(time, 1))
        drive = ([0, 0, -9.80665] - spline(time, 2)) / length
        drive += wn**2 * frame.apply(axis)
        drive -= 2 * club.damping_ratio * wn * (dn - np.cross(omega, n))
        return np.concatenate((dn, drive - (n @ drive + dn @ dn) * n))

    sol = solve_ivp(
        derivative,
        (0, t[-1]),
        np.r_[rest[0], rate[0]],
        t_eval=t,
        max_step=max_step,
        rtol=1e-8,
        atol=1e-10,
        method="DOP853",
    )
    if not sol.success:
        raise ValueError(f"Integration failed: {sol.message}")
    n, dn = sol.y[:3].T, sol.y[3:].T
    alignment = np.sum(n * rest, axis=1)
    if np.min(alignment) < np.cos(np.radians(30)) or not np.allclose(
        np.linalg.norm(n, axis=1), 1, atol=1e-6
    ):
        raise ValueError("Excessive shaft bend or numerical drift")
    # Shortest rotation from straight to deflected shaft. No torsional mode.
    bend = Rotation.from_quat(np.column_stack((np.cross(rest, n), 1 + alignment)))
    return {
        "time_s": t,
        "rigid": {
            "position_m": spline(t) + length * rest,
            "velocity_m_s": spline(t, 1) + length * rate,
            "orientation_xyzw": grip.as_quat(),
        },
        "flexible": {
            "position_m": spline(t) + length * n,
            "velocity_m_s": spline(t, 1) + length * dn,
            "orientation_xyzw": (bend * grip).as_quat(),
        },
        "bend_rad": bend.magnitude(),
        "strain_j": club.head_kg * (length * wn) ** 2 * np.maximum(0, 1 - alignment),
    }


def delivery(head, club):
    """At the prescribed final time, positive path and face point right."""
    v = head["velocity_m_s"][-1]
    loft = np.radians(club.loft_deg)
    face = Rotation.from_quat(head["orientation_xyzw"][-1]).apply(
        [np.cos(loft), 0, np.sin(loft)]
    )

    def azimuth(a):
        if np.hypot(a[0], a[1]) < 1e-9:
            return None
        return float(np.degrees(np.arctan2(-a[1], a[0])))

    def elevation(a):
        if np.linalg.norm(a) < 1e-9:
            return None
        return float(np.degrees(np.arctan2(a[2], np.hypot(*a[:2]))))

    return dict(
        speed_m_s=float(np.linalg.norm(v)),
        path_deg=azimuth(v),
        attack_deg=elevation(v),
        face_deg=azimuth(face),
        dynamic_loft_deg=elevation(face),
    )


def compare(samples, club):
    trace = replay(samples, club)
    gap = trace["flexible"]["position_m"] - trace["rigid"]["position_m"]
    return {
        "assumed_club": asdict(club),
        "end_time_s": float(trace["time_s"][-1]),
        "max_bend_deg": float(np.degrees(trace["bend_rad"].max())),
        "final_offset_mm": float(1000 * np.linalg.norm(gap[-1])),
        "peak_strain_j": float(trace["strain_j"].max()),
        "rigid": delivery(trace["rigid"], club),
        "flexible": delivery(trace["flexible"], club),
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--grip", type=Path, help="CSV without header, t,x,y,z,qx,qy,qz,qw"
    )
    parser.add_argument("--club", choices=EXAMPLES, help="Required for a supplied path")
    args = parser.parse_args()
    if args.grip and not args.club:
        parser.error("--grip requires --club")
    result = {
        "source": "supplied grip" if args.grip else "synthetic grip",
        "calibrated": False,
        "cases": {},
    }
    for name in [args.club] if args.club else EXAMPLES:
        samples = np.loadtxt(args.grip, delimiter=",") if args.grip else synthetic(name)
        result["cases"][name] = compare(samples, EXAMPLES[name])
    pairs = list(result["cases"].values())
    result["summary"] = {
        "paths": len(pairs),
        "mean_offset_mm": float(np.mean([p["final_offset_mm"] for p in pairs])),
        "mean_speed_delta_m_s": float(
            np.mean(
                [p["flexible"]["speed_m_s"] - p["rigid"]["speed_m_s"] for p in pairs]
            )
        ),
    }
    print(json.dumps(result, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
