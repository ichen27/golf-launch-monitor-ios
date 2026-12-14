"""Temporal measurement heads on motion-aligned frozen CNN features."""

import numpy as np
import torch
from torch import nn

WIDTH = 9
SIZES = {
    "frame": (64, 2),
    "blur": (64, 2),
    "tcn": (80, 3),
    "geometry": (80, 3),
    "hybrid": (96, 2),
    "transformer": (192, 4),
}


def features(meta, z, lengths):
    """Construct inputs without launch labels. No temporal input for the frame control."""
    valid = np.arange(WIDTH)[None, :] < np.asarray(lengths)[:, None]
    t, u, v, exposure, readout, focal = meta.transpose(2, 0, 1)
    x, y, d = (
        z[:, :, 192:195] + meta[:, :, [1, 2, 0]] * np.array([1, 1, 0], np.float32)
    ).transpose(2, 0, 1)
    row_time = t + 240 * readout * ((y + 0.5) / 540 - 0.5)
    dt = np.diff(row_time, axis=1)
    valid_pair = valid[:, 1:] & valid[:, :-1]
    velocity = np.diff(np.stack([x, y, d * 30], 2), axis=1) / np.maximum(
        dt[:, :, None], 0.2
    )
    pair = (
        np.concatenate([velocity / 30, dt[:, :, None] / 3], 2) * valid_pair[:, :, None]
    )
    before = np.pad(pair, ((0, 0), (1, 0), (0, 0)))
    after = np.pad(pair, ((0, 0), (0, 1), (0, 0)))
    static = np.stack(
        [
            exposure * 240,
            readout * 240,
            (focal - 850) / 100,
            (x - 480) / 480,
            (y - 270) / 270,
            valid,
        ],
        2,
    )
    motion = np.concatenate([before, after, (after - before) * 3], 2)
    return (
        np.concatenate([z, static, motion], 2).clip(-8, 8).astype(np.float32)
        * valid[:, :, None]
    )


def batch(meta, z, lengths):
    idx = np.repeat(np.arange(len(lengths)), lengths)
    offsets = np.arange(len(meta)) - np.repeat(np.cumsum(lengths) - lengths, lengths)
    packed = np.zeros((len(lengths), WIDTH, 204), np.float32)
    packed[idx, offsets] = np.concatenate([meta, z], axis=1)
    return features(packed[:, :, :6], packed[:, :, 6:], lengths), idx, offsets


class Block(nn.Module):
    def __init__(self, width, kind, dilation):
        super().__init__()
        self.kind = kind
        self.norm = nn.LayerNorm(width)
        if kind == "attention":
            self.qkv = nn.Linear(width, 3 * width)
            self.proj = nn.Linear(width, width)
        elif kind == "conv":
            self.conv = nn.Conv1d(width, width, 3, padding=dilation, dilation=dilation)
        self.ff = nn.Sequential(
            nn.LayerNorm(width),
            nn.Linear(width, 2 * width),
            nn.GELU(),
            nn.Linear(2 * width, width),
        )

    def forward(self, x, mask):
        h = self.norm(x) * mask
        if self.kind == "attention":
            b, n, c = x.shape
            q, k, v = (
                self.qkv(h).reshape(b, n, 3, 4, c // 4).permute(2, 0, 3, 1, 4).unbind(0)
            )
            a = (q @ k.transpose(-1, -2)) * (c // 4) ** -0.5
            a = a + ((mask[:, :, 0] - 1) * 1e4)[:, None, None, :]
            x = x + self.proj((a.softmax(-1) @ v).transpose(1, 2).reshape(b, n, c))
        elif self.kind == "conv":
            x = x + self.conv(h.transpose(1, 2)).transpose(1, 2)
        else:
            x = x + h
        return (x + self.ff(x)) * mask


class Head(nn.Module):
    def __init__(self, kind):
        super().__init__()
        self.kind = kind
        width, depth = SIZES[kind]
        self.inp = nn.Linear(204 if kind == "frame" else 216, width)
        self.position = (
            nn.Parameter(torch.randn(1, WIDTH, width) * 0.02)
            if kind in ("hybrid", "transformer")
            else None
        )
        self.layers = nn.ModuleList()
        for i in range(depth):
            mode = (
                "frame"
                if kind == "frame"
                else "attention"
                if kind == "transformer" or (kind == "hybrid" and i)
                else "conv"
            )
            self.layers.append(
                Block(width, mode, 2**i if kind in ("tcn", "geometry") else 1)
            )
        self.out = nn.Sequential(nn.LayerNorm(width), nn.Linear(width, 5))
        nn.init.zeros_(self.out[-1].weight)
        nn.init.zeros_(self.out[-1].bias)

    def forward(self, data):
        mask = data[:, :, 203:204]
        x = self.inp(data[:, :, : self.inp.in_features]) * mask
        if self.position is not None:
            x = (x + self.position) * mask
        for layer in self.layers:
            x = layer(x, mask)
        return self.out(x) * mask


def objective(pred, target, data, kind):
    valid = data[:, :, 203:204]
    error = pred[:, :, :3] - target[:, :, :3]
    loss = error.abs().sum()
    if kind != "frame":
        loss = loss + 0.12 * ((pred[:, :, 3:] - target[:, :, 3:]).abs() * valid).sum()
    if kind == "geometry":
        # Linearized camera-space depth error, Z = focal * diameter_m / diameter_px.
        diameter = (12 + data[:, :, 194]).clamp_min(3)
        focal = 850 + data[:, :, 200] * 100
        depth = -0.04267 * focal * 0.25 * error[:, :, 2] / diameter.square()
        dt = (3 * data[:, 1:, 207]).clamp_min(0.25)
        speed_error = (depth[:, 1:] - depth[:, :-1]) * 240 / dt
        loss = loss + 0.018 * (speed_error.abs() * valid[:, 1:, 0]).sum()
    return loss / valid.sum().clamp_min(1)
