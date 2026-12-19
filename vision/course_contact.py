"""Drape an Arc Lab flight over the synthetic golf hole.

Terrain and material come from the continuous fairway functions. Heights are
ball-center displacements from the center at launch. Resolve the sphere against
the local tangent, neglecting curvature across its diameter. Bounces use Arc
Lab's experimental rebound in that tangent frame. Like its flat rollout,
short hops omit aerodynamic forces. Skid and roll below add slope gravity.
"""

import hashlib
import json
import subprocess
from contextlib import contextmanager
from copy import deepcopy
from pathlib import Path
from select import select

import numpy as np

from .omni_fairway import PIN, _height, _sand

# Sliding coefficients mirror the private turf table in Arc Lab ground.js.
MU = {"Fairway": 0.36, "Rough": 0.55, "Green": 0.41, "Bunker": 0.7}
INERTIA = 0.4
YARD = 0.9144


def _surface(f, r):
    if _sand(r, f) < 0:
        return "Bunker"
    green = np.hypot((r - PIN[0]) / 10.7, (f - PIN[1]) / 9.7)
    if green < 1:
        return "Green"
    center = 3.6 * np.sin(f * 0.067) + 0.041 * f
    edge = 13.5 + 1.8 * np.cos(f * 0.104) + 1.2 * np.sin(f * 0.166)
    if green >= 1.09 and (abs(r - center) > edge + 1.4 or f > 113):
        return "Rough"
    return "Fairway"  # includes collar and fringe


def _terrain(f, r, radius):
    if not (-90 < f < 167 and -96 < r < 96):
        raise ValueError("Ball left the modeled terrain")
    h = 0.01
    z, a, b, c, d = _height(
        r + np.array([0, 0, 0, h, -h]), f + np.array([0, h, -h, 0, 0])
    )
    df, dr = (a - b) / (2 * h), (c - d) / (2 * h)
    normal = np.array([-df, -dr, 1.0])
    normal /= np.linalg.norm(normal)
    forward = np.array([1, 0, df]) / np.hypot(1, df)
    frame = np.array([forward, np.cross(normal, forward), normal])
    return z + radius * (1 / normal[2] - 1), frame


@contextmanager
def _arc_solver(checkout):
    """Keep the trusted local Arc Lab solver alive for one shot's bounces."""
    script = """
    import {createInterface} from 'node:readline'
    const {rebound} = await import(process.argv[1])
    const {surfaces} = await import(new URL('../../src/physics.js', process.argv[1]))
    for await (const line of createInterface({input: process.stdin})) {
      console.log(JSON.stringify([rebound(...JSON.parse(line)), surfaces]))
    }
    """
    path = (Path(checkout) / "packages/physics/ground.js").resolve(strict=True)
    with subprocess.Popen(
        ["node", "--input-type=module", "-e", script, path.as_uri()],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        text=True,
    ) as worker:

        def rebound(velocity, spin, surface):
            inputs = json.dumps(
                [velocity.tolist(), spin.tolist(), surface], allow_nan=False
            )
            print(inputs, file=worker.stdin, flush=True)
            if not select([worker.stdout], [], [], 10)[0]:
                raise TimeoutError("Arc Lab rebound timed out")
            line = worker.stdout.readline()
            if not line:
                raise RuntimeError("Arc Lab exited before returning a rebound")
            return json.loads(line)

        try:
            yield rebound
        finally:
            worker.stdin.close()
            try:
                worker.wait(timeout=2)
            except subprocess.TimeoutExpired:
                worker.kill()


def _crossing(at, duration, radius):
    """Within a frame bracketing touchdown, find the center at tangency."""
    a, b = 0.0, duration
    for _ in range(24):
        m = (a + b) / 2
        f, r, z = at(m)
        if z > _terrain(f, r, radius)[0]:
            a = m
        else:
            b = m
    return b, at(b)


def _landing(arc):
    fps, impact = arc["fps"], arc["impact"]
    model = arc["model"]
    radius = model["radius_m"]
    end = int(arc["summary"]["hang_s"] * fps)
    points = np.array(arc["positions_m"][impact : impact + end + 1], float)
    if (
        fps != 240
        or impact < 0
        or points.shape != (end + 1, 3)
        or end < 2
        or not np.isfinite(points).all()
        or not 0 < radius < 0.1
        or not 0 < model["gravity_mps2"] < 100
    ):
        raise ValueError("Expected a complete 240 Hz flight and physical ball")
    f, r, z = points.T
    near = np.flatnonzero((z <= _height(r, f) + radius) & (np.arange(len(z)) > 0))
    for i in near:
        if z[i] > _terrain(f[i], r[i], radius)[0]:
            continue
        v = (points[i] - points[i - 1]) * fps
        dt, p = _crossing(lambda h: points[i - 1] + v * h, 1 / fps, radius)
        t = (i - 1) / fps + dt
        # Undo only the extra air time in Arc Lab's exponential spin decay.
        first = arc["ground"]["contacts"][0]
        w = np.array(first["incomingOmega"]) * np.exp(
            model["spin_decay_percent_per_s"] * (first["t"] - t) / 100
        )
        return t, p, v, w
    raise ValueError("No course contact before the end of the supplied flight")


def _ground_step(v, w, gravity, radius, surface, resistance, dt):
    # Local tangent frame. A no-slip sphere accelerates downhill at g_t/(1+I*).
    v, w = v.copy(), w.copy()
    v[2] = 0
    start = v.copy()
    slip = v[:2] + radius * np.array([-w[1], w[0]])
    if np.linalg.norm(slip) > 1e-6:
        v[:2] += gravity[:2] * dt
        slip += gravity[:2] * dt
        delta = -slip * min(
            INERTIA / (1 + INERTIA),
            MU[surface] * abs(gravity[2]) * dt / max(1e-12, np.linalg.norm(slip)),
        )
        v[:2] += delta
        w[:2] += np.array([delta[1], -delta[0]]) / (INERTIA * radius)
    else:
        v[:2] += gravity[:2] * dt / (1 + INERTIA)
        speed = np.linalg.norm(v)
        factor = max(0, 1 - (resistance + 0.025 * speed**2) * dt / max(speed, 1e-12))
        v *= factor
        w = np.array([-v[1] / radius, v[0] / radius, w[2] * factor])
    return v, w, (v + start) * dt / 2


def on_course(arc, checkout):
    """Replace the plane tail, preserving the original flight and its clock."""
    landing = _landing(arc)
    for key, source in (
        ("ground_sha256", "packages/physics/ground.js"),
        ("physics_sha256", "src/physics.js"),
    ):
        expected = arc["model"].get(key)
        if (
            expected
            and hashlib.sha256((Path(checkout) / source).read_bytes()).hexdigest()
            != expected
        ):
            raise ValueError(f"Flight and ground solvers use different {source}")
    with _arc_solver(checkout) as rebound:
        return _rollout(arc, landing, rebound)


def _rollout(arc, landing, rebound):
    t, p, v, w = landing
    fps, impact = arc["fps"], arc["impact"]
    radius = arc["model"]["radius_m"]
    gravity = np.array([0.0, 0.0, -arc["model"]["gravity_mps2"]])
    output = deepcopy(arc)
    positions = output["positions_m"][: impact + int(t * fps) + 1]
    contacts = []
    rolling = False
    # At most one normal update per frame plus 24 sub-frame crossings.
    for _ in range(60 * fps + 24):
        if t >= 60 or len(contacts) >= 24:
            raise ValueError("Ground integration exceeded replay limits")
        height, frame = _terrain(*p[:2], radius)
        surface = _surface(*p[:2])
        if not rolling and p[2] <= height + 1e-8 and (frame @ v)[2] < 0:
            p[2] = height
            bounce, surfaces = rebound(frame @ v, frame @ w, surface)
            record = dict(
                bounce,
                t=t,
                position_m=p.tolist(),
                surface=surface,
                incomingVelocity=v.tolist(),
                incomingOmega=w.tolist(),
                normal=frame[2].tolist(),
            )
            v, w = frame.T @ bounce["velocity"], frame.T @ bounce["omega"]
            record.update(velocity=v.tolist(), omega=w.tolist())
            contacts.append(record)
            rolling = bounce["velocity"][2] ** 2 < 0.002 * abs(frame[2] @ gravity)
        target = (len(positions) - impact) / fps
        dt = target - t
        if rolling:
            local_v, local_w, step = _ground_step(
                frame @ v,
                frame @ w,
                frame @ gravity,
                radius,
                surface,
                surfaces[surface][2],
                dt,
            )
            p += frame.T @ step
            p[2], next_frame = _terrain(*p[:2], radius)
            v, w = next_frame.T @ local_v, next_frame.T @ local_w
        else:

            def at(h):
                return p + h * (v + 0.5 * h * gravity)

            next_p = at(dt)
            if next_p[2] < _terrain(*next_p[:2], radius)[0]:
                h, p = _crossing(at, dt, radius)
                if (
                    t + h <= t
                    or (_terrain(*p[:2], radius)[1] @ (v + gravity * h))[2] >= 0
                ):
                    raise ValueError("Invalid terrain crossing")
                v += gravity * h
                t += h
                continue
            p = next_p
            v += gravity * dt
        t = target
        positions.append(p.tolist())
        if rolling and np.linalg.norm(v) == 0 and np.linalg.norm(w) == 0:
            break
    else:
        raise ValueError("Ground integration exceeded replay limits")
    first = contacts[0]
    carry = float(np.linalg.norm(first["position_m"][:2]))
    total = float(np.linalg.norm(p[:2]))
    output["positions_m"] = positions
    output["model"]["surface"] = first["surface"]
    output["summary"].update(
        carry_m=carry,
        carry_yd=carry / YARD,
        total_m=total,
        total_yd=total / YARD,
        roll_yd=(total - carry) / YARD,
        hang_s=first["t"],
        rest_s=t,
        rest_tick=len(positions) - 1,
    )
    output["ground"] = dict(
        profile="Arc Lab experimental rebound on synthetic terrain",
        contacts=contacts,
        first_position_m=first["position_m"],
        first_velocity_mps=first["incomingVelocity"],
        rest_position_m=p.tolist(),
        first_surface=first["surface"],
        rest_surface=surface,
    )
    return output
