"""Foam-to-regulation fusion using predicted delivery on separate synthetic swings."""

import argparse
import json
from pathlib import Path

import numpy as np
import torch
from torch import nn

from vision.curriculum import PAIRS, VERSION
from vision.models.active import foam
from vision.models.experimental.club_study import data, fit, predict
from vision.models.experimental.delivery import CENTER, SCALE, DeliveryNet

OUTPUT = np.array([20, 8, 6, 3500, 20])


def load_club(folder):
    study = json.loads((folder / "club.json").read_text())
    if study.get("curriculum") != VERSION:
        raise ValueError(
            "Retrain the delivery model on the current club coverage first"
        )
    kind = study["selected"]
    net = DeliveryNet(kind)
    net.load_state_dict(torch.load(folder / f"{kind}.pt", weights_only=True))
    return net.eval()


def sample(club, n, seed):
    x, _, (obs, reg, grams, mm, mat) = data(n, seed)
    visible = np.random.default_rng(seed + 211).random(n) < 0.35
    base = foam.features(obs, grams, mm, mat, visible)
    guess = predict(club, x)
    delivery = guess[:, :3] * SCALE + CENTER
    # Approximate centered iron normal impulse, using launch as the face direction.
    # This is a baseline, not a measured coefficient of restitution.
    obliquity = np.deg2rad(obs[:, 1] - delivery[:, 2])
    speed = delivery[:, 0] * np.cos(obliquity) * 1.755 / (1 + 0.04593 / 0.26)
    anchor = np.column_stack([speed, obs[:, 1:3], np.full(n, 5000), np.zeros(n)])
    return np.column_stack([base, delivery, guess[:, 3:] * SCALE]), reg, anchor


def train(out):
    club = load_club(out)
    inputs, y, anchor = sample(club, *PAIRS["fusion-train"][:2])
    test, ref, prior = sample(club, *PAIRS["fusion-test"][:2])
    report = {}
    for mode in ("ball_only", "learned", "hybrid"):
        torch.manual_seed(940)
        k = 12 if mode == "ball_only" else 18
        x = inputs[:, :k]
        mean = x.mean(0)
        scale = x.std(0)
        net = nn.Sequential(
            nn.Linear(k, 64), nn.SiLU(), nn.Linear(64, 48), nn.SiLU(), nn.Linear(48, 5)
        )
        offset = anchor if mode == "hybrid" else y.mean(0)
        fit(
            net,
            torch.tensor((x - mean) / scale, dtype=torch.float32),
            torch.tensor((y - offset) / OUTPUT, dtype=torch.float32),
            30,
        )
        pred = (
            predict(
                net, torch.tensor((test[:, :k] - mean) / scale, dtype=torch.float32)
            )
            * OUTPUT
        )
        pred += prior if mode == "hybrid" else offset
        report[mode] = np.abs(pred - ref).mean(0).tolist()
        if mode == "hybrid":
            layers = [
                dict(
                    weights=layer.weight.detach().tolist(),
                    bias=layer.bias.detach().tolist(),
                )
                for layer in net
                if isinstance(layer, nn.Linear)
            ]
            payload = dict(
                version=1,
                curriculum=VERSION,
                materials=foam.MATERIALS,
                mean=mean.tolist(),
                scale=scale.tolist(),
                outputScale=OUTPUT.tolist(),
                layers=layers,
                lower=x.min(0).tolist(),
                upper=x.max(0).tolist(),
            )
            (out / "Fusion.json").write_text(
                json.dumps(payload, allow_nan=False, separators=(",", ":"))
            )
            (out / "fusion-check.json").write_text(
                json.dumps(dict(input=test[0].tolist(), output=pred[0].tolist()))
            )
    report["impulse_speed_mae"] = float(np.abs(prior[:, 0] - ref[:, 0]).mean())
    (out / "fusion-report.json").write_text(json.dumps(report, indent=2) + "\n")
    print(report)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    torch.set_num_threads(3)
    train(p.parse_args().out)
