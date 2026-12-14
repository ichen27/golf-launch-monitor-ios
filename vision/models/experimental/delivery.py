"""Simulated pre-impact club tracks and two temporal delivery regressors."""

import numpy as np
import torch
from torch import nn

STEPS = 12
CENTER = [70, 0, -3]
SCALE = [25, 9, 5]


def tracks(delivery, seed, *, batch=None):
    """Perspective projection into the tangent plane at the resting ball.

    Coordinates are forward, right and up. The phone supplies the corresponding
    camera basis via Calibration.solve(). No ball flight enters these features.
    """
    rng = np.random.default_rng(seed)
    n = len(delivery)
    speed, path, attack = delivery.T
    a, b = np.deg2rad([attack, path])
    az = np.deg2rad(rng.uniform(-55, 55, n))
    distance = rng.uniform(1.4, 3.8, n)
    height = rng.uniform(0.28, 1.25, n)
    if batch is not None:
        height -= batch["tee"] + batch["diameter"] / 2000
    eye = np.column_stack([-distance * np.cos(az), distance * np.sin(az), height])

    def unit(x):
        return x / np.linalg.norm(x, axis=1, keepdims=True)

    view = unit(-eye)
    horizontal = unit(np.cross([0, 0, 1], view))
    vertical = np.cross(view, horizontal)
    travel = np.column_stack([np.cos(a) * np.cos(b), np.cos(a) * np.sin(b), np.sin(a)])
    tilt = np.deg2rad(rng.uniform(18, 42, n))
    rise = np.column_stack([-np.sin(a) * np.cos(b), -np.sin(a) * np.sin(b), np.cos(a)])
    side = np.column_stack([-np.sin(b), np.cos(b), np.zeros(n)])
    arm = rise * np.cos(tilt[:, None]) - side * np.sin(tilt[:, None])
    radius = rng.uniform(1.1, 1.75, (n, 1))
    accel = rng.uniform(-60, 60, (n, 1))
    if batch is not None:
        radius = (batch["length"] + rng.uniform(0.37, 0.53, n))[:, None]
        accel *= 0.27 / batch["downswing"][:, None]
        # Avoid reversing the head during the last 50 ms of a gentle chip.
        accel *= np.minimum(1.0, speed[:, None] / 18)
    t = (np.arange(1 - STEPS, 1) - rng.uniform(0.5, 1.5, (n, 1))) / 240
    actual = t + rng.normal(0, 0.0009, (n, 1))
    angle = (speed[:, None] * 0.44704 * actual + accel * actual**2 / 2) / radius
    offset = rng.uniform([-0.07, -0.016, -0.012], [-0.018, 0.016, 0.018], (n, 3))
    if batch is not None:
        offset[:, 1] -= batch["side"] / 1000
        offset[:, 2] -= batch["height"] / 1000
    xyz = (
        offset[:, None, :]
        + (radius * np.sin(angle))[:, :, None] * travel[:, None, :]
        + (radius * (1 - np.cos(angle)))[:, :, None] * arm[:, None, :]
    )
    depth = np.linalg.norm(eye, axis=1)[:, None]
    projection = depth / np.maximum(0.35, depth + (xyz * view[:, None, :]).sum(2))
    xy = np.stack(
        [
            (xyz * axis[:, None, :]).sum(2) * projection
            for axis in (horizontal, vertical)
        ],
        2,
    )
    # Approximate the effects of localization error, camera scale and missing early frames.
    xy *= rng.normal(1, 0.025, (n, 1, 1))
    sigma = rng.uniform(0.003, 0.022, (n, 1, 1))
    if batch is not None:
        sigma *= (1 + 0.45 * (batch["light"] == "dim") + 0.25 * batch["clutter"])[
            :, None, None
        ]
    xy += rng.normal(0, 0.009, (n, 1, 2)) + rng.normal(size=xy.shape) * sigma
    valid = np.arange(STEPS) >= rng.integers(0, 8, (n, 1))
    delta = np.diff(xy, axis=1, prepend=xy[:, :1]) * 10
    delta[:, 1:] *= valid[:, :-1, None]
    angles = np.broadcast_to(view[:, None, :], xyz.shape)
    x = np.concatenate([xy, delta, t[:, :, None] * 20, angles, valid[:, :, None]], 2)
    return (x * valid[:, :, None]).astype("float32")


class DeliveryNet(nn.Module):
    """CNN over tracked motion, followed by dilated temporal filters or attention."""

    def __init__(self, kind):
        super().__init__()
        if kind not in ("tcn", "transformer"):
            raise ValueError(kind)
        self.stem = nn.Sequential(nn.Conv1d(9, 32, 3, padding=1), nn.ReLU())
        self.temporal = kind == "tcn"
        if self.temporal:
            self.context = nn.Sequential(
                nn.Conv1d(32, 32, 3, padding=2, dilation=2),
                nn.ReLU(),
                nn.Conv1d(32, 32, 3, padding=4, dilation=4),
                nn.ReLU(),
            )
        else:
            self.q, self.k, self.v = (nn.Linear(32, 32) for _ in range(3))
            self.ff = nn.Sequential(nn.Linear(32, 64), nn.ReLU(), nn.Linear(64, 32))
        self.head = nn.Sequential(
            nn.Flatten(), nn.Linear(32 * STEPS, 64), nn.ReLU(), nn.Linear(64, 6)
        )

    def forward(self, x):
        h = self.stem(x.transpose(1, 2))
        if self.temporal:
            h = h + self.context(h)
        else:
            h = h.transpose(1, 2)
            weights = torch.softmax(
                (self.q(h) @ self.k(h).transpose(1, 2)) * (32**-0.5), dim=2
            )
            h = h + weights @ self.v(h)
            h = h + self.ff(h)
        out = self.head(h)
        return torch.cat(
            [out[:, :3], torch.nn.functional.softplus(out[:, 3:]) + 0.02], dim=1
        )
