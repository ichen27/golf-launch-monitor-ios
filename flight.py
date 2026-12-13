"""Flat-ground, still-air flight. Axes are downrange, right, up. SI internally."""

import argparse
import json
import math
from pathlib import Path

import numpy as np

RADIUS = 0.021335
FORCE_SCALE = 0.5 * 1.184 * math.pi * RADIUS**2 / 0.04593
# Engineering priors. Fit on launch records before treating as calibrated.
INITIAL = np.array([0.21, 0.18, 0.10, 1.6, 3.0])
LOW = np.array([0.12, 0.0, 0.0, 0.4, 0.25])
HIGH = np.array([0.38, 0.55, 0.35, 3.0, 10.0])
OUTPUTS = (
    "carry_yd",
    "carry_side_yd",
    "max_height_ft",
    "hang_time_s",
    "landing_angle_deg",
)


def launch(shots):
    s = np.atleast_2d(np.asarray(shots, dtype=float))
    if s.ndim != 2 or s.shape[1] != 5 or not len(s) or not np.isfinite(s).all():
        raise ValueError(
            "Expected finite rows of speed, elevation, direction, rpm, tilt"
        )
    speed, elevation, heading, rpm, tilt = s.T
    if (
        np.any((speed <= 0) | (speed > 230))
        or np.any((elevation <= 0) | (elevation >= 90))
        or np.any(abs(heading) >= 90)
        or np.any((rpm < 0) | (rpm > 16000))
        or np.any(abs(tilt) > 180)
    ):
        raise ValueError("Shot outside forward, airborne simulation bounds")
    a, b, c = np.deg2rad([elevation, heading, tilt])
    forward = np.array([np.cos(a) * np.cos(b), np.cos(a) * np.sin(b), np.sin(a)])
    right = np.array([-np.sin(b), np.cos(b), np.zeros_like(b)])
    up = np.cross(forward.T, right.T).T
    axis = -np.cos(c) * right + np.sin(c) * up
    return forward * (speed * 0.44704), axis, rpm * (2 * np.pi / 60) * RADIUS


def acceleration(v, t, axis, surface_speed, params):
    u = np.sqrt((v * v).sum(axis=0)).clip(min=1e-7)
    ratio = (surface_speed * np.exp(-0.04 * t) / u).clip(max=0.6)
    if callable(params):
        drag, lift = params(u, ratio)
    else:
        base, spin_drag, slow_drag, slope, saturation = params
        drag = base + spin_drag * ratio + slow_drag / (1 + (u / 28) ** 6)
        lift = slope * ratio / (1 + saturation * ratio)
    a, b, c = axis
    x, y, z = v
    cross = np.array([b * z - c * y, c * x - a * z, a * y - b * x])
    acc = FORCE_SCALE * u * (lift * cross - drag * v)
    acc[2] -= 9.80665
    return acc


def step(p, v, t, dt, axis, surface, params):
    mid = v + 0.5 * dt * acceleration(v, t, axis, surface, params)
    return p + dt * mid, v + dt * acceleration(mid, t + 0.5 * dt, axis, surface, params)


def simulate(shots, params=INITIAL, dt=0.01, trajectory=None):
    """Midpoint integration with interpolated first landing. Optional one-shot trace."""
    v, axis, surface = launch(shots)
    if not callable(params):
        params = np.asarray(params, float)
        if params.shape != (5,) or not np.all((params >= LOW) & (params <= HIGH)):
            raise ValueError("Invalid aerodynamic coefficients")
    if not 0.0001 <= dt <= 0.1 or (trajectory is not None and v.shape[1] != 1):
        raise ValueError("Check integration step or single-shot trace request")
    p = np.zeros_like(v)
    n = v.shape[1]
    result = np.zeros((n, 5))
    peak = np.zeros(n)
    active = np.ones(n, bool)
    if trajectory is not None:
        trajectory.append([0.0, 0.0, 0.0, 0.0])
    for i in range(math.ceil(20 / dt)):
        t = i * dt
        q, w = step(p, v, t, dt, axis, surface, params)
        peak = np.maximum(peak, q[2])
        hit = active & (q[2] <= 0)
        if hit.any():
            # Quadratic vertical interpolation also handles flight under one step.
            vz = v[2, hit]
            az = (w[2, hit] - vz) / dt
            terminal = np.sqrt(np.maximum(0, vz * vz - 2 * az * p[2, hit]))
            h = np.where(
                vz > 0,
                (vz + terminal) / np.maximum(-az, 1e-10),
                2 * p[2, hit] / np.maximum(terminal - vz, 1e-10),
            ).clip(0, dt)
            end = p[:, hit] + h * (v[:, hit] + 0.5 * (h / dt) * (w[:, hit] - v[:, hit]))
            speed = v[:, hit] + (h / dt) * (w[:, hit] - v[:, hit])
            horizontal = np.hypot(speed[0], speed[1])
            result[hit] = np.column_stack(
                (
                    np.hypot(end[0], end[1]) / 0.9144,
                    end[1] / 0.9144,
                    peak[hit] / 0.3048,
                    t + h,
                    np.rad2deg(np.arctan2(-speed[2], horizontal)),
                )
            )
            active[hit] = False
            if trajectory is not None:
                trajectory.append(
                    [float(t + h[0]), float(end[0, 0]), float(end[1, 0]), 0.0]
                )
            if not active.any():
                return result
        if trajectory is not None:
            trajectory.append([t + dt, *q[:, 0].tolist()])
        p, v = q, w
        # Freeze landed balls while the remaining shots fly.
        v[:, ~active] = 0
    raise RuntimeError("No landing within 20 seconds")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "shot", nargs=5, type=float, help="mph elevation_deg heading_deg rpm tilt_deg"
    )
    parser.add_argument("--model", type=Path)
    parser.add_argument(
        "--trace",
        type=Path,
        help="Save time and position samples at 240 Hz plus landing",
    )
    args = parser.parse_args()
    pars = json.loads(args.model.read_text())["coefficients"] if args.model else INITIAL
    trace = [] if args.trace else None
    numbers = simulate(args.shot, pars, 1 / 240, trace)[0]
    if args.trace:
        with args.trace.open("x") as out:
            np.savetxt(
                out,
                trace,
                delimiter=",",
                header="seconds,forward_m,right_m,up_m",
                comments="",
                fmt="%.8f",
            )
    print(json.dumps(dict(zip(OUTPUTS, numbers.round(4).tolist())), indent=2))
