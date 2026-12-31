"""Compare delivery heads on identical pre-impact tracks."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import numpy as np
import torch
from torch import nn

from vision.curriculum import BAG, MIN_PAIRS, PAIRS, VERSION, require_count
from vision.models.experimental.delivery import CENTER, SCALE, DeliveryNet, tracks
from vision.paired_contact import direction
from vision.paired_impact import generate, pairs

DELIVERY_VERSION = VERSION + "-short-game-v1"


def load_club(folder):
    study = json.loads((folder / "club.json").read_text())
    if study.get("curriculum") != DELIVERY_VERSION:
        raise ValueError(
            "Retrain the delivery model on the current club coverage first"
        )
    kind = study["selected"]
    net = DeliveryNet(kind)
    net.load_state_dict(torch.load(folder / f"{kind}.pt", weights_only=True))
    return net.eval()


def validate_short_game(batch):
    speed = batch["speed"][batch["kind"] == "chip"]
    if (
        not len(speed)
        or speed.min() < 3
        or speed.max() > 40
        or not np.histogram(speed, [3, 10, 18, 25, 32, 40])[0].all()
    ):
        raise ValueError("Missing chip speeds")
    for club, spec in BAG.items():
        if spec.family not in ("driver", "wood"):
            continue
        tee = batch["tee"][batch["club"] == club]
        limit = 0.070 if spec.family == "driver" else 0.035
        if (
            not len(tee)
            or tee.min() != 0
            or tee.max() > limit
            or not np.histogram(tee, np.linspace(0, limit, 5))[0].all()
        ):
            raise ValueError(f"Missing tee heights for {club}")


def data(n, seed):
    batch = generate(n, seed, extended=True, strict=n >= MIN_PAIRS, short_game=True)
    if n >= MIN_PAIRS:
        validate_short_game(batch)
    obs, reg, g, mm, m, labels = pairs(batch, return_delivery=True)
    x = tracks(labels, seed + 100, batch=batch)
    return (
        torch.from_numpy(x),
        torch.tensor((labels - CENTER) / SCALE, dtype=torch.float32),
        (obs, reg, g, mm, m),
    )


def fit(net, x, y, epochs, delivery=False):
    from vision.scene_policy import deprecated

    deprecated("club_study.fit")


def _fit_archived(net, x, y, epochs, delivery=False):
    require_count(len(x))
    opt = torch.optim.AdamW(net.parameters(), lr=0.003)
    for epoch in range(epochs):
        if epoch == epochs * 3 // 4:
            opt.param_groups[0]["lr"] = 0.0007
        for idx in torch.randperm(len(x)).split(512):
            out = net(x[idx])
            if delivery:
                err = out[:, :3] - y[idx]
                loss = (err.abs() * torch.tensor([3, 1, 1])).mean()
                loss = loss + (out[:, 3:] - err.detach().abs()).square().mean()
            else:
                loss = nn.functional.smooth_l1_loss(out, y[idx], beta=0.35)
            opt.zero_grad()
            loss.backward()
            opt.step()
    return net.eval()


@torch.no_grad()
def predict(net, x):
    return torch.cat([net(b) for b in x.split(512)]).numpy()


def delivery_score(net, d):
    x, y, _ = d
    pred = predict(net, x)
    err = np.abs(pred[:, :3] - y.numpy()) * SCALE
    return dict(
        mae=err.mean(0).tolist(),
        within3=float((err[:, 0] <= 3).mean()),
        predicted_mae=(pred[:, 3:] * SCALE).mean(0).tolist(),
    )


def constant_direction_score(d):
    """Control only. Assume zero path and a fixed three-degree descending strike."""
    x, y, _ = d
    last = x[:, -5:].numpy()
    t = last[:, :, 4] / 20
    t = t - t.mean(1, keepdims=True)
    velocity = (last[:, :, :2] * t[:, :, None]).sum(1) / (t * t).sum(1)[:, None]
    view = last[:, -1, 5:8]
    h = np.cross([0, 0, 1], view)
    h /= np.linalg.norm(h, axis=1, keepdims=True)
    v = np.cross(view, h)
    axis = direction(np.array([0.0]), np.array([-3.0]))[0]
    projected = np.column_stack([h @ axis, v @ axis])
    speed = (
        (velocity * projected).sum(1) / (projected**2).sum(1).clip(min=1e-6) / 0.44704
    )
    err = abs(speed - (y[:, 0].numpy() * SCALE[0] + CENTER[0]))
    return dict(speed_mae=float(err.mean()), within3=float((err <= 3).mean()))


def train_club(out):
    from vision.scene_policy import deprecated

    deprecated("club_study.train_club")


def _train_club_archived(out):
    train = data(*PAIRS["delivery-train"][:2])
    models = {}
    for kind in ("tcn", "transformer"):
        torch.manual_seed(71)
        net = fit(DeliveryNet(kind), *train[:2], 30, True)
        torch.save(net.state_dict(), out / f"{kind}.pt")
        models[kind] = net
    score_club(out, models)


def score_club(out, models):
    dev = data(*PAIRS["delivery-dev"][:2])
    report = {"curriculum": DELIVERY_VERSION}
    for kind, net in models.items():
        report[kind] = dict(dev=delivery_score(net, dev))
        print(kind, report[kind], flush=True)
    winner = min(models, key=lambda k: report[k]["dev"]["mae"][0])
    test = data(*PAIRS["delivery-test"][:2])
    for kind, net in models.items():
        report[kind]["test"] = delivery_score(net, test)
    report["constant_direction"] = dict(
        dev=constant_direction_score(dev), test=constant_direction_score(test)
    )
    report["selected"] = winner
    (out / "club.json").write_text(json.dumps(report, indent=2) + "\n")
    print(report, flush=True)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    args = p.parse_args()
    args.out.mkdir(parents=True, exist_ok=True)
    torch.set_num_threads(3)
    train_club(args.out)
