"""Learn regulation launch from simulated foam observations of the same club delivery."""

import argparse
import json
from pathlib import Path

import numpy as np

from flight import INITIAL, RADIUS, simulate

MATERIALS = ("Soft sponge", "EVA", "Polyurethane", "Compressed foam")
# Scenario assumptions. Rebound and compliance need physical validation by ball.
REBOUND = np.array([0.28, 0.42, 0.47, 0.56])
WEIGHT = np.array([4.0, 9.0, 9.0, 13.0])


def unit(v):
    return v / np.linalg.norm(v, axis=1, keepdims=True)


def direction(yaw, pitch):
    a, b = np.deg2rad([yaw, pitch])
    return np.column_stack([np.cos(a) * np.cos(b), np.sin(a) * np.cos(b), np.sin(b)])


def impact(velocity, normal, head_mass, mass, radius, cor, friction, grip):
    """Centered impact with a tangential impulse limited by slip and compliance."""
    vn = (velocity * normal).sum(1)
    inv = 1 / mass + 1 / head_mass
    jn = (1 + cor) * vn / inv
    jt = (velocity - normal * vn[:, None]) * (grip / (inv + 2.5 / mass))[:, None]
    jt *= np.minimum(1, friction * jn / np.maximum(1e-10, np.linalg.norm(jt, axis=1)))[
        :, None
    ]
    v = (jn[:, None] * normal + jt) / mass[:, None]
    w = np.cross(-normal, jt) * (2.5 / (radius * mass))[:, None]
    return v, w


def launch_values(v, w):
    right = unit(np.cross([0.0, 0.0, 1.0], v))
    up = np.cross(unit(v), right)
    return np.column_stack(
        [
            np.linalg.norm(v, axis=1) / 0.44704,
            np.rad2deg(np.arcsin(unit(v)[:, 2])),
            np.rad2deg(np.arctan2(v[:, 1], v[:, 0])),
            np.linalg.norm(w, axis=1) * 30 / np.pi,
            np.rad2deg(np.arctan2((w * up).sum(1), -(w * right).sum(1))),
        ]
    )


def pairs(n, seed, rebound_shift=0.0, *, extended=False, return_delivery=False):
    rng = np.random.default_rng(seed)
    club = rng.integers(0, 3, n)

    def choice(a):
        return np.array(a)[club]

    def spread(lo, hi):
        return rng.uniform(choice(lo), choice(hi))

    mph = spread([70, 50, 35], [117, 100, 83])
    path = rng.uniform(-9, 9, n)
    attack = spread([-3, -8, -10], [7, 2, 0])
    face = path + rng.uniform(-6, 6, n)
    loft = spread([11, 19, 33], [19, 32, 51])
    if extended:
        # Include partial deliveries, delofted irons and wider aim errors.
        mph = spread([35, 20, 18], [117, 100, 83])
        path = rng.uniform(-19, 19, n)
        face = path + rng.uniform(-6, 6, n)
        loft = spread([5, 4, 24], [19, 34, 55])
        attack = np.minimum(attack, loft - 2)
    velocity = direction(path, attack) * (0.44704 * mph[:, None])
    normal = direction(face, loft)
    head_mass = choice([0.203, 0.26, 0.295])
    regulation = launch_values(
        *impact(
            velocity,
            normal,
            head_mass,
            np.full(n, 0.04593),
            RADIUS,
            rng.uniform(0.68, 0.83, n),
            rng.uniform(0.09, 0.30, n),
            np.ones(n),
        )
    )
    material = rng.integers(0, len(MATERIALS), n)
    grams = np.clip(WEIGHT[material] + rng.normal(0, 1.25, n), 3, 14)
    mm = np.clip(rng.normal(42.6, 0.48, n), 40, 45)
    cor = np.clip(
        REBOUND[material] + rng.normal(0, 0.072, n) + rebound_shift, 0.05, 0.84
    )
    foam = launch_values(
        *impact(
            velocity,
            normal,
            head_mass,
            grams / 1000,
            mm / 2000,
            cor,
            rng.uniform(0.06, 0.32, n),
            rng.uniform(0.60, 1.0, n),
        )
    )
    # Camera errors are perturbations, not measurements of real hardware.
    observation = foam + rng.normal(0, [1.5, 0.75, 0.65, 150, 3], (n, 5))
    result = observation, regulation, grams, mm, material
    if return_delivery:
        return *result, np.column_stack([mph, path, attack])
    return result


def features(foam, grams, diameter, material, visible):
    return np.column_stack(
        [
            foam[:, :3],
            grams,
            diameter,
            np.eye(4)[material],
            visible,
            foam[:, 3:] * visible[:, None],
        ]
    )


def decode(foam, y):
    launch = y.copy()
    launch[:, :3] += foam[:, :3]
    return launch


def predict(payload, x):
    z = (x - payload["mean"]) / payload["scale"]
    for i, layer in enumerate(payload["layers"]):
        z = z @ np.array(layer["weights"]).T + layer["bias"]
        if i < 2:
            z = z / (1 + np.exp(-z))
    return decode(x, z * payload["outputScale"] + payload["outputMean"])


def train(n, coefficients, *, extended=False):
    import torch
    from torch import nn

    torch.manual_seed(2026)
    torch.set_num_threads(2)
    foam, real, g, mm, m = pairs(n, 412, extended=extended)
    visible = np.random.default_rng(54).random(n) < 0.5
    x = features(foam, g, mm, m, visible)
    y = real.copy()
    y[:, :3] -= foam[:, :3]
    mean = x.mean(0)
    std = x.std(0)
    ym = y.mean(0)
    ys = y.std(0)
    X = torch.tensor((x - mean) / std, dtype=torch.float32)
    Y = torch.tensor((y - ym) / ys, dtype=torch.float32)
    model = nn.Sequential(
        nn.Linear(12, 48), nn.SiLU(), nn.Linear(48, 32), nn.SiLU(), nn.Linear(32, 5)
    )
    opt = torch.optim.AdamW(model.parameters(), lr=0.004)
    for epoch in range(45):
        for ids in torch.randperm(n).split(512):
            loss = nn.functional.smooth_l1_loss(model(X[ids]), Y[ids], beta=0.4)
            opt.zero_grad()
            loss.backward()
            opt.step()
    layers = [
        dict(
            weights=model[i].weight.detach().numpy().tolist(),
            bias=model[i].bias.detach().numpy().tolist(),
        )
        for i in (0, 2, 4)
    ]
    return dict(
        version=2 if extended else 1,
        layers=layers,
        materials=MATERIALS,
        mean=mean.tolist(),
        scale=std.tolist(),
        outputMean=ym.tolist(),
        outputScale=ys.tolist(),
        coefficients=list(coefficients),
        lower=foam[:, :3].min(0).tolist(),
        upper=foam[:, :3].max(0).tolist(),
    )


def audit(payload, n=4000):
    report = {}
    for shift in [0, 0.15]:
        foam, y, g, mm, m = pairs(
            n, 805, rebound_shift=shift, extended=payload["version"] == 2
        )
        real = simulate(y, payload["coefficients"], dt=0.025)
        for optical in [False, True]:
            x = features(foam, g, mm, m, np.full(n, optical))
            est = predict(payload, x)
            valid = np.all(
                (x[:, :3] >= payload["lower"]) & (x[:, :3] <= payload["upper"]), axis=1
            )
            valid &= np.all(
                (est >= [10, 0.1, -45, 100, -65]) & (est <= [210, 65, 45, 16000, 65]),
                axis=1,
            )
            if optical:
                valid &= (
                    (foam[:, 3] >= 600)
                    & (foam[:, 3] <= 10000)
                    & (abs(foam[:, 4]) <= 45)
                )
            flight = simulate(est[valid], payload["coefficients"], dt=0.025)
            errors = abs(
                np.column_stack(
                    [est[valid] - y[valid], flight[:, :2] - real[valid, :2]]
                )
            )
            report[f"{'optical' if optical else 'plain'}_rebound_shift_{shift}"] = dict(
                attempts=n,
                returned=int(valid.sum()),
                mae=errors.mean(0).round(2).tolist(),
                p90=np.percentile(errors, 90, axis=0).round(2).tolist(),
                carry_within_10yd=int((errors[:, 5] <= 10).sum()),
                same_speed_baseline_mae=round(
                    float(np.abs(foam[valid, 0] - y[valid, 0]).mean()), 2
                ),
            )
    return report


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("model", type=Path)
    p.add_argument("report", type=Path)
    p.add_argument("--flight", type=Path)
    p.add_argument(
        "--extended",
        action="store_true",
        help="Train additional low and wide launch coverage",
    )
    p.add_argument(
        "--pairs", type=int, help="Override training size for learning curves"
    )
    args = p.parse_args()
    if args.pairs is not None and args.pairs < 100:
        p.error("Use at least 100 training pairs")
    coef = (
        json.loads(args.flight.read_text())["coefficients"] if args.flight else INITIAL
    )
    count = args.pairs or (72000 if args.extended else 36000)
    payload = train(count, coef, extended=args.extended)
    result = dict(
        training_pairs=count,
        error_order=[
            "mph",
            "elevation_deg",
            "direction_deg",
            "rpm",
            "axis_deg",
            "carry_yd",
            "side_yd",
        ],
        tests=audit(payload),
    )
    args.model.write_text(json.dumps(payload, allow_nan=False))
    args.report.write_text(json.dumps(result, indent=2, allow_nan=False) + "\n")
    print(result)


if __name__ == "__main__":
    main()
