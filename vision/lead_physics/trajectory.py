"""Replay the frozen air/turf response in a Lead camera scene. XYZ forward/right/up."""

from datetime import date
from math import atan, atan2, ceil, degrees, exp, hypot, log1p, sqrt, tan

import numpy as np
from scipy.optimize import brentq
from scipy.special import expit

import flight
from vision.hybrid import air, experiment, ground

_R = flight.RADIUS
_G = ground._G
_K = ground._K
_ZERO = np.zeros(3)
# Arc Lab low-speed restitution, damping, friction and rolling deceleration.
# Mat is a scenario assumption. Apply surface ratios to the fairway fit.
_SURFACES = {
    "fairway": (0.48, 0.030, 0.36, 1.55),
    "rough": (0.22, 0.078, 0.55, 3.8),
    "green": (0.40, 0.028, 0.41, 1.22),
    "mat": (0.58, 0.018, 0.45, 1.8),
}


def fit(rows, *, through):
    """Refit only the supported stage targets on or before the inclusive date."""
    cutoff = date.fromisoformat(through)
    history = [r for r in rows if date.fromisoformat(r["date"]) <= cutoff]
    law = experiment._fit("air", "rbf_ridge", history)
    turf = experiment._fit(
        "ground", "conditioned_turf_soft", experiment._landings(history, law)
    )
    if not turf["state"]["converged"]:
        raise RuntimeError("Ground response failed to converge")
    return {"air": law, "ground": turf, "through": cutoff.isoformat()}


def _coefficients(state, launch, elevation):
    """The frozen RBF air map with a uniform pressure ratio at fixed temperature."""
    profile = np.asarray(state["profile"], float)
    if profile.shape != (7,) or not np.all(
        (air._LOW <= profile) & (profile <= air._HIGH)
    ):
        raise ValueError("Invalid air profile")
    # Arc Lab weather.js standard pressure ratio, relative to training density.
    km = elevation / 1000
    ratio = (1 - 6.5 * km / (1 + km / 6356.766) / 288.15) ** (34.1631947 / 6.5)
    scales = np.ones(2)
    if state["name"] == "rbf_ridge":
        values = air._features(launch[None, :]) @ np.asarray(state["weights"], float)
        if values.shape != (1, 2) or not np.isfinite(values).all():
            raise ValueError("Invalid air weights")
        scales = np.exp(np.clip(values[0], -0.04, 0.04))
    elif state["name"] != "physics":
        raise ValueError("Unsupported scene air model")
    return air._forces(profile, scales * ratio), 1.184 * ratio


def _turf(state, features, surface):
    """Evaluate the existing bounded contact map once, at first landing."""
    valid, landing = ground._landing(features)
    if not valid.all() or state["name"] not in ("fairway", "conditioned_turf_soft"):
        raise ValueError("Invalid landing or unsupported turf model")
    basis = ground._features(state["name"], landing, features)[0]
    columns = list(ground._channels(state["name"]))
    w = np.asarray(state["weights"], float)
    if w.shape != (4 + len(columns) * len(basis),) or not np.isfinite(w).all():
        raise ValueError("Invalid turf weights")
    logits = ground._BIAS + w[:4]
    logits[columns] += basis @ w[4:].reshape(len(basis), len(columns))
    params = ground._LOW + (ground._HIGH - ground._LOW) * expit(logits)
    e, k, mu, a = _SURFACES[surface]
    params[:3] *= np.array([k, mu, a]) / ground._PRIOR[:3]
    return e, *params


def _interpolate(a, b, t):
    """Cubic position with matching endpoint velocities. Never span an impulse."""
    h = b[..., 0:1] - a[..., 0:1]
    u = (t - a[..., 0:1]) / h
    p, v = a[..., 1:4], a[..., 4:7]
    delta = (b[..., 1:4] - p) / h
    c = 3 * delta - 2 * v - b[..., 4:7]
    d = v + b[..., 4:7] - 2 * delta
    return (
        p + h * u * (v + u * (c + u * d)),
        v + u * (2 * c + 3 * u * d),
        a[..., 7:] + u * (b[..., 7:] - a[..., 7:]),
    )


class _Trace:
    """Piecewise smooth motion with distinct incoming and outgoing event states."""

    def __init__(self, tee, slope):
        self.slope = slope
        self.t, self.p, self.v, self.w = 0.0, np.array([0, 0, _R + tee]), _ZERO, _ZERO
        self.path, self.labels, self.events = [], [], []

    def support(self, p):
        return _R + self.slope * p[0]

    def step(self, dt, p, v, w, phase):
        self.t += dt
        self.p, self.v, self.w = p, v, w
        self.path.append([self.t, *p, *v, *w])
        self.labels.append(phase)

    def change(self, kind, v, w, phase):
        self.events.append(
            dict(
                kind=kind,
                time_s=self.t,
                position_m=self.p.tolist(),
                incoming_mps=self.v.tolist(),
                outgoing_mps=v.tolist(),
                incoming_rad_s=self.w.tolist(),
                outgoing_rad_s=w.tolist(),
            )
        )
        self.step(0, self.p, v, w, phase)

    def screen(self, net):
        """Clip at the first sphere/screen crossing, even during bounce or roll."""
        limit = net - _R
        for i, row in enumerate(self.path):
            if row[1] >= limit:
                break
        else:
            return False
        a, b = np.asarray(self.path[i - 1 : i + 1])
        hit = brentq(lambda x: _interpolate(a, b, x)[0][0] - limit, a[0], b[0])
        p, v, w = _interpolate(a, b, hit)
        p[0] = limit
        self.t, self.p, self.v, self.w = hit, p, v, w
        self.events = [e for e in self.events if e["time_s"] < hit]
        del self.path[i:]
        del self.labels[i:]
        self.step(0, p, v, w, self.labels[-1])
        self.change("net", _ZERO, _ZERO, "drop")
        z = self.support(p)
        dt = sqrt(2 * max(0, p[2] - z) / _G)
        if dt:
            self.step(
                dt, np.array([*p[:2], z]), np.array([0, 0, -_G * dt]), _ZERO, "drop"
            )
        if not any(e["kind"] == "landing" for e in self.events):
            self.change("landing", _ZERO, _ZERO, "rest")
        return True

    def output(self, fps, net_hit, environment):
        self.change("rest", _ZERO, _ZERO, "rest")
        end = ceil(self.t * fps) / fps
        self.step(end - self.t + 1 / fps, self.p, _ZERO, _ZERO, "rest")
        path = np.asarray(self.path)
        if not np.isfinite(path).all() or (np.diff(path[:, 0]) < 0).any():
            raise ValueError("Invalid trajectory samples")
        times = np.arange(round(end * fps) + 1) / fps
        i = np.searchsorted(path[:, 0], times, side="right") - 1
        p, v, w = _interpolate(path[i], path[i + 1], times[:, None])
        first = next(e for e in self.events if e["kind"] == "landing")
        x, y, _ = first["position_m"]
        summary = dict(
            carry_yd=hypot(x, y) / 0.9144,
            carry_side_yd=y / 0.9144,
            landing_m=first["position_m"],
            hang_s=first["time_s"],
            apex_m=float(path[:, 3].max() - _R),
            total_yd=hypot(*self.p[:2]) / 0.9144,
            rest_s=self.events[-1]["time_s"],
            rest_m=self.p.tolist(),
            net_hit=net_hit,
        )
        return dict(
            fps=fps,
            times_s=times.tolist(),
            positions_m=p.tolist(),
            velocities_mps=v.tolist(),
            angular_rates_rad_s=w.tolist(),
            phases=[self.labels[k] for k in i],
            events=self.events,
            summary=summary,
            environment=environment,
        )


def _fly(trace, shot, forces, wind):
    v, axis, rim = flight.launch(shot)
    v, axis, rim = v[:, 0], axis[:, 0], rim[0]
    spin = axis * (rim / _R)
    trace.change("launch", v, spin, "flight")
    if trace.p[2] <= _R and v[2] <= trace.slope * v[0]:
        raise ValueError("Launch below the terrain tangent")

    def advance(h):
        # Integrate in the uniformly moving air frame, then translate back.
        p, v = flight.step(trace.p, trace.v - wind, trace.t, h, axis, rim, forces)
        return p + h * wind, v + wind

    def gap(h):
        p, _ = advance(h)
        return p[2] - trace.support(p)

    for _ in range(2000):
        dt = 0.01
        p, v = advance(dt)
        hit = p[2] <= trace.support(p)
        if hit:
            # An unteed ball already touches the surface at time zero.
            lo = 1e-10 if trace.t == 0 and trace.p[2] == _R else 0.0
            if gap(lo) < 0:
                raise ValueError("Unresolved flight above terrain")
            dt = brentq(gap, lo, dt)
            p, v = advance(dt)
            p[2] = trace.support(p)
        trace.step(dt, p, v, spin * exp(-0.04 * (trace.t + dt)), "flight")
        if hit:
            return
    raise ValueError("No landing in 20 seconds")


def _rebound(v, w, params):
    """Arc Lab's two-dimensional slip, using the fitted scalar impulse law."""
    elasticity, damping, mu, _, _ = params
    down = max(0.0, -v[2])
    slip = v[:2] + _R * np.array([-w[1], w[0]])
    speed = hypot(*slip)
    # _rebound treats the difference between forward and rim speed as slip.
    # Apply that scalar impulse in the true slip direction on this tangent.
    factor = (1 + elasticity / (1 + 0.03 * down)) / (1 + 0.48 / (1 + 0.03 * down))
    _, up, lost = ground._rebound(speed, down, 0.0, damping, mu * factor)
    impulse = -_K * lost * slip / max(speed, 1e-15)
    keep = 1 / (1 + damping * down)
    out = np.array([*(keep * v[:2] + impulse), up * (elasticity / 0.48)])
    rotated = w * keep + np.array([impulse[1], -impulse[0], 0]) / (_K * _R)
    return out, rotated


def _ground(trace, launch, model, surface):
    slope = trace.slope
    c = 1 / hypot(1, slope)
    frame = np.array([[c, 0, c * slope], [0, 1, 0], [-c * slope, 0, c]])
    gravity = frame @ np.array([0, 0, -_G])
    v, w = frame @ trace.v, frame @ trace.w
    angle = degrees(atan2(-v[2], hypot(*v[:2])))
    # The ground feature map ignores carry and apex. Supply actual descent,
    # flight time and contact speed, never the reference landing or total.
    inputs = np.array([[*launch, 0, 0, 0, trace.t, angle, hypot(*v)]])
    params = _turf(model, inputs, surface)
    _, _, mu, a, b = params
    for i in range(16):
        v, w = _rebound(v, w, params)
        rolling = v[2] ** 2 < 0.002 * -gravity[2]
        if rolling:
            v[2] = 0
        trace.change(
            "landing" if i == 0 else "bounce",
            frame.T @ v,
            frame.T @ w,
            "skid" if rolling else "bounce",
        )
        if rolling:
            break
        duration = -2 * v[2] / gravity[2]
        q = trace.p + frame.T @ (duration * (v + 0.5 * duration * gravity))
        q[2] = trace.support(q)
        v = v + duration * gravity
        trace.step(duration, q, frame.T @ v, frame.T @ w, "bounce")
    else:
        raise ValueError("Excessive rebounds")

    def move(dt, vel, omega, phase):
        world = frame.T @ vel
        q = trace.p + 0.5 * dt * (trace.v + world)
        q[2] = trace.support(q)
        trace.step(dt, q, world, frame.T @ omega, phase)

    gravity[2] = 0
    for _ in range(5000):
        slip = v[:2] + _R * np.array([-w[1], w[0]])
        if hypot(*slip) < 1e-10:
            break
        dt = min(0.01, ground._STICK * hypot(*slip) / (mu * c * _G))
        slip += gravity[:2] * dt
        j = -slip * min(ground._STICK, mu * c * _G * dt / max(hypot(*slip), 1e-15))
        v = v + gravity * dt
        v[:2] += j
        w = w + np.array([j[1], -j[0], 0]) / (_K * _R)
        move(dt, v, w, "skid")
    else:
        raise ValueError("Excessive skid duration")
    # Gravity along the tangent supplies both translation and rolling rotation.
    gravity /= 1 + _K
    if hypot(*gravity) >= a:
        raise ValueError("Grade exceeds rolling resistance")
    # Dissipate the remaining twist about the surface normal on entry to roll.
    w = np.array([-v[1] / _R, v[0] / _R, 0])
    trace.change("roll", trace.v, frame.T @ w, "roll")
    root, rate = sqrt(a / b), sqrt(a * b)
    for _ in range(10000):
        speed = hypot(*v)
        if speed <= 1e-10:
            return
        # Closed-form speed for the shared law dv/dt = -(a + b v²).
        # On a grade apply a short gravity kick before each resistance step.
        dt = min(0.01, speed / (a - hypot(*gravity)))
        v = v + dt * gravity
        speed = hypot(*v)
        remaining = atan(speed / root) / rate
        if not slope:
            dt = min(dt, remaining)
        end_speed = root * tan(max(0.0, remaining - dt) * rate)
        direction = v / max(speed, 1e-15)
        v = direction * end_speed
        w = np.array([-v[1] / _R, v[0] / _R, 0])
        if slope:
            move(dt, v, w, "roll")
        else:
            # The analytical integral matches ground._rollout on level turf.
            distance = log1p(b * (speed**2 - end_speed**2) / (a + b * end_speed**2)) / (
                2 * b
            )
            trace.step(dt, trace.p + direction * distance, v, w, "roll")
    raise ValueError("Excessive roll duration")


def simulate(
    state,
    launch,
    *,
    tee_m=0.0,
    elevation_m=0.0,
    surface="fairway",
    wind_mps=(0.0, 0.0),
    slope=0.0,
    net_m=None,
    fps=240,
):
    """Generate metric center tracks on a fixed clock and independent event times.

    Supply an air/ground bundle from fit, or None for the explicit unfitted control.
    Launch units are mph, elevation degrees, direction degrees, rpm, tilt degrees.
    Tee height is the gap below the ball. Grade is rise per metre downrange.
    """
    shot = np.asarray(launch, float)
    if shot.shape != (5,) or not flight.valid_launch(shot)[0]:
        raise ValueError("Invalid airborne launch")
    wind = np.asarray(wind_mps, float)
    if (
        wind.shape != (2,)
        or not (np.abs(wind) <= 20).all()
        or not -500 <= elevation_m <= 5000
        or not 0 <= tee_m <= 0.09
        or not -0.08 <= slope <= 0.08
        or surface not in _SURFACES
        or type(fps) is not int
        or not 24 <= fps <= 1000
        or (net_m is not None and not _R < net_m <= 500)
    ):
        raise ValueError("Invalid trajectory environment")
    models = experiment.controls()["models"] if state is None else state
    forces, density = _coefficients(models["air"]["state"], shot, elevation_m)
    trace = _Trace(tee_m, slope)
    _fly(trace, shot, forces, np.array([*wind, 0]))
    net_hit = net_m is not None and trace.screen(net_m)
    if not net_hit:
        _ground(trace, shot, models["ground"]["state"], surface)
        net_hit = net_m is not None and trace.screen(net_m)
    environment = dict(
        tee_m=tee_m,
        elevation_m=elevation_m,
        density_kg_m3=density,
        surface=surface,
        wind_mps=wind.tolist(),
        slope=slope,
        net_m=net_m,
        air_model=models["air"]["state"]["name"],
        ground_model=models["ground"]["state"]["name"],
    )
    return trace.output(fps, net_hit, environment)
