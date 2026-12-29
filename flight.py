"""Flat-ground, still-air flight. Axes are downrange, right, up. SI internally."""

import argparse
import json
import math
from dataclasses import dataclass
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


def valid_launch(shots):
    """Forward airborne domain of launch(), one boolean per shot."""
    x = np.atleast_2d(np.asarray(shots, dtype=float))
    if x.ndim != 2 or x.shape[1] != 5:
        raise ValueError("Expected five launch inputs per shot")
    speed, elevation, heading, rpm, tilt = x.T
    return (
        np.isfinite(x).all(1)
        & (speed > 0)
        & (speed <= 230)
        & (elevation > 0)
        & (elevation < 90)
        & (abs(heading) < 90)
        & (rpm >= 0)
        & (rpm <= 16000)
        & (abs(tilt) <= 180)
    )


def launch(shots):
    s = np.atleast_2d(np.asarray(shots, dtype=float))
    if s.ndim != 2 or s.shape[1] != 5 or not len(s) or not np.isfinite(s).all():
        raise ValueError(
            "Expected finite rows of speed, elevation, direction, rpm, tilt"
        )
    speed, elevation, heading, rpm, tilt = s.T
    if not valid_launch(s).all():
        raise ValueError("Shot outside forward, airborne simulation bounds")
    a, b, c = np.deg2rad([elevation, heading, tilt])
    forward = np.array([np.cos(a) * np.cos(b), np.cos(a) * np.sin(b), np.sin(a)])
    right = np.array([-np.sin(b), np.cos(b), np.zeros_like(b)])
    up = np.cross(forward.T, right.T).T
    axis = -np.cos(c) * right + np.sin(c) * up
    return forward * (speed * 0.44704), axis, rpm * (2 * np.pi / 60) * RADIUS


@dataclass(frozen=True)
class FoamAir:
    """Uncalibrated practice-ball priors. Wind is forward/right m/s.

    Surface spans smooth (0) to textured (1), independently of polymer.
    Scalar settings broadcast over a batch. Each row can also have its own.
    """

    grams: float
    diameter_mm: float
    surface: float = 0.5
    wind_forward: float = 0.0
    wind_right: float = 0.0
    decay: float = 0.24

    def prepare(self, n):
        def field(value, lo, hi):
            a = np.broadcast_to(np.asarray(value, float), (n,))
            if not np.all((a >= lo) & (a <= hi)):
                raise ValueError("Invalid practice ball or weather")
            return a

        radius = field(self.diameter_mm, 40, 45) / 2000
        mass = field(self.grams, 3, 14) / 1000
        wind = np.array(
            [
                field(self.wind_forward, -20, 20),
                field(self.wind_right, -20, 20),
                np.zeros(n),
            ]
        )
        return _FoamForces(
            radius,
            0.5 * 1.184 * np.pi * radius**2 / mass,
            field(self.surface, 0, 1),
            wind,
            field(self.decay, 0, 2),
        )


@dataclass(frozen=True)
class _FoamForces:
    radius: np.ndarray
    scale: np.ndarray
    texture: np.ndarray
    wind: np.ndarray
    decay: np.ndarray


def acceleration(v, t, axis, surface_speed, params):
    foam = isinstance(params, _FoamForces)
    if foam:
        v = v - params.wind
    u = np.sqrt((v * v).sum(axis=0)).clip(min=1e-7)
    decay = params.decay if foam else 0.04
    ratio = (surface_speed * np.exp(-decay * t) / u).clip(max=0.6)
    scale = FORCE_SCALE
    if foam:
        # Smooth transition with Reynolds number. Values are scenario
        # parameters, not a wind-tunnel fit. See docs/FOAM-PHYSICS.md.
        re = u * 2 * params.radius / 1.5e-5
        transition = 140000 - 85000 * params.texture
        drag = 0.48 - (0.10 + 0.16 * params.texture) / (1 + (transition / re) ** 4)
        drag += 0.08 * ratio
        lift = (0.6 + 0.6 * params.texture) * ratio / (1 + 3 * ratio)
        scale = params.scale
    elif callable(params):
        drag, lift = params(u, ratio)
    else:
        base, spin_drag, slow_drag, slope, saturation = params
        drag = base + spin_drag * ratio + slow_drag / (1 + (u / 28) ** 6)
        lift = slope * ratio / (1 + saturation * ratio)
    a, b, c = axis
    x, y, z = v
    cross = np.array([b * z - c * y, c * x - a * z, a * y - b * x])
    acc = scale * u * (lift * cross - drag * v)
    acc[2] -= 9.80665
    return acc


def step(p, v, t, dt, axis, surface, params):
    mid = v + 0.5 * dt * acceleration(v, t, axis, surface, params)
    return p + dt * mid, v + dt * acceleration(mid, t + 0.5 * dt, axis, surface, params)


def simulate(
    shots,
    params=INITIAL,
    dt=0.01,
    trajectory=None,
    *,
    tee_m=0.0,
    include_forward=False,
    include_speed=False,
):
    """Return OUTPUTS at first landing, then optional forward yards and speed in m/s."""
    v, axis, surface = launch(shots)
    if isinstance(params, FoamAir):
        params = params.prepare(v.shape[1])
        surface = surface * params.radius / RADIUS
        if dt > 0.01:
            raise ValueError("Foam requires a step of at most 10 ms")
    elif not callable(params):
        params = np.asarray(params, float)
        if params.shape != (5,) or not np.all((params >= LOW) & (params <= HIGH)):
            raise ValueError("Invalid aerodynamic coefficients")
    if not 0.0001 <= dt <= 0.1 or (trajectory is not None and v.shape[1] != 1):
        raise ValueError("Check integration step or single-shot trace request")
    p = np.zeros_like(v)
    p[2] = tee_m
    if not np.all((p[2] >= 0) & (p[2] <= 0.09)):
        raise ValueError("Invalid height above level landing surface")
    n = v.shape[1]
    result = np.zeros((n, 5 + int(include_forward) + int(include_speed)))
    peak = p[2].copy()
    active = np.ones(n, bool)
    if trajectory is not None:
        trajectory.append([0.0, 0.0, 0.0, float(p[2, 0])])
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
            result[hit, :5] = np.column_stack(
                (
                    np.hypot(end[0], end[1]) / 0.9144,
                    end[1] / 0.9144,
                    peak[hit] / 0.3048,
                    t + h,
                    np.rad2deg(np.arctan2(-speed[2], horizontal)),
                )
            )
            if include_forward:
                # A forward launch can still curve behind the starting line.
                result[hit, 5] = end[0] / 0.9144
            if include_speed:
                result[hit, -1] = np.hypot(horizontal, speed[2])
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
