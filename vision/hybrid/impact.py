"""Local impulse regressions. See docs/HYBRID-IMPACT.md for units and limitations."""

import json
import subprocess
from pathlib import Path

import numpy as np

from flight import RADIUS

from . import local

NAMES = (
    "physics",
    "unfit",
    "direct",
    "contact_ridge",
    "contact_huber",
    "contact_nonlinear",
    "contact_spectral",
    "contact_stack",
    *local.NAMES,
)
_PENALTIES = {
    "direct": 0.4,
    "contact_ridge": 8.0,
    "contact_huber": 8.0,
    "contact_nonlinear": 64.0,
    "contact_spectral": 64.0,
}
_FIELDS = (
    "club_mph",
    "attack_deg",
    "path_deg",
    "face_deg",
    "loft_deg",
    "toe_mm",
    "high_mm",
)
_BALL = 0.04593
_MPH = 0.44704
_RPM = 30 / np.pi
# Nominal club categories are not measurements of the actual equipment.
_CLUBS = {
    "Driver": ("Driver", 0.203, "driver"),
    "2Wood": (None, 0.215, "wood"),
    "3Wood": ("3 wood", 0.216, "wood"),
    "5Wood": ("5 wood", 0.222, "wood"),
    **{f"{i}Hybrid": (None, 0.235, "hybrid") for i in range(1, 10)},
    **{
        f"{i}Iron": (f"{i} iron" if i >= 4 else None, 0.245 + 0.007 * (i - 4), "iron")
        for i in range(1, 10)
    },
    "PitchingWedge": ("PW", 0.291, "wedge"),
    "GapWedge": ("GW", 0.291, "wedge"),
    "SandWedge": ("SW", 0.291, "wedge"),
    "LobWedge": ("LW", 0.291, "wedge"),
    **{
        f"{i}Wedge": ("GW" if i < 54 else "SW" if i < 58 else "LW", 0.291, "wedge")
        for i in range(48, 65)
    },
}


def _read(inputs):
    x = np.array(
        [[r["delivery"].get(k) for k in _FIELDS] for r in inputs], float
    ).reshape(-1, 7)
    clubs = [
        _CLUBS.get(r["club"]) if r.get("hand") == "Right" else None for r in inputs
    ]
    valid = np.array([c is not None for c in clubs], bool) & np.isfinite(x).all(axis=1)
    valid &= (x[:, 0] > 0) & (x[:, 0] <= 200) & (abs(x[:, 1:5]) < 90).all(axis=1)
    valid &= (np.abs(x[:, 5:]) < 1000).all(axis=1)
    take = np.flatnonzero(valid)
    return take, x[take], [clubs[i] for i in take]


def _dot(a, b):
    return np.sum(a * b, axis=1)


def _unit(yaw, pitch):
    y, p = np.deg2rad([yaw, pitch])
    return np.column_stack((np.cos(y) * np.cos(p), np.sin(y) * np.cos(p), np.sin(p)))


def _frame(v):
    mag = np.linalg.norm(v, axis=1)
    u = v / np.maximum(mag[:, None], 1e-12)
    yaw = np.rad2deg(np.arctan2(u[:, 1], u[:, 0]))
    right = _unit(yaw + 90, np.zeros(len(v)))
    return mag, u, yaw, right, np.cross(u, right)


def _spin(v, w):
    mag, u, yaw, right, up = _frame(v)
    rot = np.linalg.norm(w, axis=1)
    tilt = np.rad2deg(np.arctan2(_dot(w, up), -_dot(w, right)))
    return np.column_stack(
        (
            mag / _MPH,
            np.rad2deg(np.arcsin(np.clip(u[:, 2], -1, 1))),
            yaw,
            rot * _RPM,
            np.where(rot < 1e-8, 0, tilt),
        )
    )


def _basis(x, clubs):
    speed, attack, path, face, loft, toe, high = x.T
    normal = _unit(face, loft)
    right = _unit(face + 90, np.zeros(len(x)))
    up = np.cross(normal, right)
    incoming = _unit(path, attack)
    mass = np.array([c[1] for c in clubs])
    # Effective point mass from the Dimple / Arc Lab contact model.
    head = mass / (1 + (toe / 50) ** 2 + (high / 38) ** 2)
    approach = _dot(incoming, normal)
    # Frozen normal restitution and dry tangent response from course/range/impact.js.
    base = 1.8 * approach / (1 + _BALL / head)
    slip = 0.78 / (3.5 + _BALL / head)
    tangent = slip[:, None] * (incoming - approach[:, None] * normal)
    tangent *= np.minimum(
        1,
        0.23 * np.maximum(base, 0) / np.maximum(np.linalg.norm(tangent, axis=1), 1e-12),
    )[:, None]
    velocity = base[:, None] * normal + tangent
    return incoming, head, normal, right, up, velocity


def _features(x, clubs, name):
    speed, attack, path, face, loft, toe, high = x.T
    family = np.array([c[2] for c in clubs])
    club = (family[:, None] == ["driver", "wood", "hybrid", "iron", "wedge"]).astype(
        float
    )
    a, b = toe / 20, high / 15
    turn = np.deg2rad(face - path)
    angle = np.deg2rad(loft - attack)
    z = np.column_stack(
        ((speed - 70) / 25, attack / 6, np.sin(turn) * 8, np.sin(angle) * 3 - 1, a, b)
    )
    base = np.column_stack(
        (
            z,
            club,
            path / 8,
            loft / 25,
            a * a,
            b * b,
            a * b,
            np.cos(angle) * np.cos(turn),
            z[:, 0] * z[:, 3],
            z[:, 0] * z[:, 2],
            (club[:, :, None] * z[:, None, :]).reshape(len(x), -1),
        )
    )
    if name == "contact_spectral":
        # Paired random Fourier features approximate a stationary kernel without
        # a training-example dictionary or a quadratic-size kernel matrix.
        phase = np.column_stack((z, club)) @ np.random.default_rng(17).normal(
            0, 0.8, (11, 48)
        )
        base = np.column_stack((base, np.cos(phase), np.sin(phase)))
    if name in ("direct", "contact_nonlinear"):
        i, j = np.triu_indices(z.shape[1])
        base = np.column_stack(
            (
                base,
                z[:, i] * z[:, j],
                np.tanh(z * 2),
                np.maximum(0, -b - 1),
                np.maximum(0, a - 1),
                np.maximum(0, -a - 1),
            )
        )
    return np.column_stack((np.ones(len(x)), base))


def _encode(x, basis, y):
    """Residual in local velocity and angular impulse per unit club speed."""
    _, _, normal, right, up, prior = basis
    v = _unit(y[:, 2], y[:, 1]) * y[:, 0, None] / x[:, 0, None]
    _, _, _, lat, vert = _frame(prior)
    w = np.cross(prior, normal)
    spin = y[:, 3] * RADIUS / (_RPM * 2.5 * x[:, 0] * _MPH)
    tilt = np.deg2rad(y[:, 4])
    diff = v - prior
    return np.column_stack(
        (
            _dot(diff, normal),
            _dot(diff, right),
            _dot(diff, up),
            spin * np.cos(tilt) + _dot(w, lat),
            spin * np.sin(tilt) - _dot(w, vert),
        )
    )


def _contact(x, basis, delta):
    """Constrain the inferred contact normal, restitution, friction and work."""
    incoming, head, normal, right, up, prior = basis
    proposed = (
        prior
        + delta[:, 0, None] * normal
        + delta[:, 1, None] * right
        + delta[:, 2, None] * up
    )
    mag, u, _, lat, vert = _frame(proposed)
    _, _, _, lat0, vert0 = _frame(prior)
    w0 = np.cross(prior, normal)
    omega = (_dot(w0, lat0) - delta[:, 3])[:, None] * lat + (
        _dot(w0, vert0) + delta[:, 4]
    )[:, None] * vert
    # Angular impulse: omega = (5/2R) v x n. Recover the forward normal
    # and bound its angular correction around the original local face.
    offset = np.cross(omega, u) / np.maximum(mag[:, None], 1e-12)
    bound = np.sqrt(np.maximum(0, 1 - _dot(offset, offset)))
    guess = offset + bound[:, None] * u
    tangent = guess - _dot(guess, normal)[:, None] * normal
    sine = np.sin(np.deg2rad(7))
    tangent *= np.minimum(1, sine / np.maximum(np.linalg.norm(tangent, axis=1), 1e-12))[
        :, None
    ]
    n = normal * np.sqrt(np.maximum(0, 1 - _dot(tangent, tangent)))[:, None] + tangent

    # J / (m * club_speed) = normal + tangent. Enforce 0 <= e <= 1.
    approach = _dot(incoming, n)
    inv = 1 + _BALL / head
    normal_gain = np.clip(_dot(proposed, n), approach / inv, 2 * approach / inv)
    t = proposed - _dot(proposed, n)[:, None] * n
    size = np.linalg.norm(t, axis=1)
    axis = t / np.maximum(size[:, None], 1e-12)
    # Quadratic solution for the largest tangential impulse with E_after <=
    # E_before. Includes recoil of the effective mass and spin of a solid ball.
    remaining = np.maximum(0, 2 * approach * normal_gain - inv * normal_gain**2)
    work = _dot(incoming, axis)
    max_t = (work + np.sqrt(work**2 + (inv + 2.5) * remaining)) / (inv + 2.5)
    t = axis * np.minimum.reduce([size, 0.45 * normal_gain, max_t])[:, None]
    velocity = (n * normal_gain[:, None] + t) * x[:, 0, None] * _MPH
    omega = np.cross(velocity, n) * (2.5 / RADIUS)
    result = _spin(velocity, omega)
    result[(approach <= 0) | (_dot(incoming, normal) <= 0) | (mag < 1e-10)] = np.nan
    return result


def _gear_prior(x, clubs):
    """Half-strength legacy gear offsets inside the impulse projection."""
    basis = _basis(x, clubs)
    raw = _contact(x, basis, np.zeros((len(x), 5)))
    rate = np.array([0.5 if c[2] in ("driver", "wood") else 0.12 for c in clubs])
    raw[:, 3] = np.maximum(0, raw[:, 3] - 17.5 * x[:, 6])
    raw[:, 4] -= 0.5 * x[:, 5] * rate
    return _encode(x, basis, raw)


def _regress(f, y, robust, penalty):
    # IRLS downweights residuals independently for each contact coordinate.
    weights = []
    regularizer = penalty * np.eye(f.shape[1])
    regularizer[0, 0] = 0
    for response in y.T:
        ok = np.isfinite(response)
        a, b = f[ok], response[ok]
        if not len(a):
            raise ValueError("Missing training targets for impact")
        w = np.ones(len(a))
        for _ in range(6 if robust else 1):
            at = a.T * w
            beta = np.linalg.solve(at @ a + regularizer, at @ b)
            err = np.abs(a @ beta - b)
            w = np.minimum(1, max(1e-7, 1.5 * np.median(err)) / np.maximum(1e-12, err))
        weights.append(beta)
    return np.array(weights).T.tolist()


def _blend_weights(inputs, y, dates):
    """Estimate five convex mixing fractions only from date-held-out predictions."""
    folds = np.unique(dates, return_inverse=True)[1] % 3
    scores = np.zeros((5, 11))
    fractions = np.linspace(0, 1, 11)
    for k in np.unique(folds):
        train = folds != k
        if not np.any(np.isfinite(y[train, 3:]).all(axis=1)):
            continue
        a = [inputs[i] for i in np.flatnonzero(train)]
        b = [inputs[i] for i in np.flatnonzero(~train)]
        _, x, clubs = _read(b)
        basis = _basis(x, clubs)
        truth = _encode(x, basis, y[~train])

        def inferred(name):
            model = fit(name, a, y[train], dates[train])
            return _encode(x, basis, predict(model, b))

        direct = inferred("direct")
        contact = inferred("contact_spectral")
        error = (contact - truth)[:, :, None] + (direct - contact)[
            :, :, None
        ] * fractions
        # Both submodels must read a row for it to influence the mix.
        scores += np.nansum(abs(error), axis=0)
    return fractions[np.argmin(scores, axis=1)].tolist()


def fit(name, inputs, y, dates):
    """Fit on one training fold. Unusable spin pairs must both be masked."""
    if name not in NAMES:
        raise ValueError("Unknown impact model")
    if name in ("physics", "unfit"):
        return {"name": name}
    take, x, clubs = _read(inputs)
    y = np.asarray(y, float)
    if (
        not len(take)
        or y.shape != (len(inputs), 5)
        or np.shape(dates) != (len(inputs),)
    ):
        raise ValueError(
            "Expected dates, N x 5 impact targets and supported deliveries"
        )
    y = y[take]
    y[~np.isfinite(y[:, 3:]).all(axis=1), 3:] = np.nan
    if name == "contact_stack":
        supported = [inputs[i] for i in take]
        dates = np.asarray(dates)[take]
        return {
            "name": name,
            "mix": _blend_weights(supported, y, dates),
            "direct": fit("direct", supported, y, dates),
            "contact": fit("contact_spectral", supported, y, dates),
        }
    if name == "direct":
        rpm = y[:, 3].copy()
        tilt = np.deg2rad(y[:, 4])
        y[:, 3:] = np.column_stack((rpm * np.cos(tilt), rpm * np.sin(tilt)))
    else:
        y = _encode(x, _basis(x, clubs), y)
    if name in local.NAMES:
        if name == "contact_gear":
            y -= _gear_prior(x, clubs)
        return local.fit(name, x, clubs, y)
    return {
        "name": name,
        "weights": _regress(
            _features(x, clubs, name), y, name != "contact_ridge", _PENALTIES[name]
        ),
    }


def predict(state, inputs):
    """Return mph, elevation, direction, rpm and axis in degrees. No reads are NaN."""
    name = state["name"]
    if name not in NAMES:
        raise ValueError("Unknown impact model")
    take, x, clubs = _read(inputs)
    result = np.full((len(inputs), 5), np.nan)
    if not len(x):
        return result
    if name == "physics":
        rows = [[c[0], *r] for c, r in zip(clubs, x.tolist(), strict=True)]
        script = Path(__file__).with_name("impact_control.mjs")
        proc = subprocess.run(
            ["node", str(script)],
            input=json.dumps(rows),
            text=True,
            capture_output=True,
            check=True,
        )
        result[take] = np.array(json.loads(proc.stdout), float)
        return result
    if name == "unfit":
        p = np.zeros((len(take), 5))
    elif name in local.NAMES:
        p = local.predict(state, x, clubs)
        if name == "contact_gear":
            p += _gear_prior(x, clubs)
    elif name == "contact_stack":
        basis = _basis(x, clubs)
        direct = _encode(x, basis, predict(state["direct"], inputs)[take])
        contact = _encode(x, basis, predict(state["contact"], inputs)[take])
        p = contact + (direct - contact) * np.asarray(state["mix"])
    else:
        p = _features(x, clubs, name) @ np.asarray(state["weights"])
    if name == "direct":
        p[:, 3:] = np.column_stack(
            (np.hypot(p[:, 3], p[:, 4]), np.rad2deg(np.arctan2(p[:, 4], p[:, 3])))
        )
        result[take] = p
    else:
        result[take] = _contact(x, _basis(x, clubs), p)
    return result
