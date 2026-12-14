"""Ball detection architectures exported to the iOS recorder."""

import torch
from torch import nn


class BallNet(nn.Module):
    def __init__(self):
        super().__init__()
        self.layers = nn.Sequential(
            nn.Conv2d(3, 12, 3, padding=1),
            nn.ReLU(),
            nn.MaxPool2d(2),
            nn.Conv2d(12, 20, 3, padding=1),
            nn.ReLU(),
            nn.MaxPool2d(2),
            nn.Conv2d(20, 24, 3, padding=1),
            nn.ReLU(),
            nn.MaxPool2d(2),
            nn.Flatten(),
            nn.Linear(24 * 4 * 4, 64),
            nn.ReLU(),
            nn.Linear(64, 4),
        )

    def forward(self, x):
        return self.layers(x.permute(0, 3, 1, 2).float() / 255.0 - 0.5)


def block(i, o, stride=1):
    return nn.Sequential(
        nn.Conv2d(i, o, 3, stride, 1, bias=False), nn.BatchNorm2d(o), nn.SiLU()
    )


class DenseBall(nn.Module):
    def __init__(self):
        super().__init__()
        self.encoder = nn.Sequential(
            block(6, 24, 2),
            block(24, 32),
            block(32, 40, 2),
            block(40, 56),
            block(56, 64),
            block(64, 64),
            block(64, 64),
        )
        self.head = nn.Sequential(block(64, 48), nn.Conv2d(48, 4, 1))

    def forward(self, x):
        frame, reference = (x.permute(0, 3, 1, 2).float() / 255 - 0.5).chunk(2, 1)
        return self.head(
            self.encoder(torch.cat([frame, frame - reference], dim=1))
        ).permute(0, 2, 3, 1)


class PrecisionNet(nn.Module):
    def __init__(self):
        super().__init__()
        self.encoder = nn.Sequential(
            block(6, 24, 2),
            block(24, 32),
            block(32, 48, 2),
            block(48, 48),
            block(48, 64, 2),
            block(64, 64),
            nn.Flatten(),
            nn.Linear(1024, 192),
            nn.SiLU(),
            nn.Linear(192, 6),
        )

    def forward(self, x):
        a, b = (x.permute(0, 3, 1, 2).float() / 255 - 0.5).chunk(2, dim=1)
        result = self.encoder(torch.cat([a, a - b], dim=1))
        return result[:, :3], result[:, 3:].clamp(-4.5, 2)
