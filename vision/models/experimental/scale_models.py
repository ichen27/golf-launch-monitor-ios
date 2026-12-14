"""BallNet refiners. Output corrections are in 960-by-540 image pixels."""

import torch
from torch import nn

from vision.scale_study import NAMES as NAMES


def down(cin, cout):
    return nn.Sequential(
        nn.Conv2d(cin, cout, 3, 2, 1, bias=False), nn.BatchNorm2d(cout), nn.SiLU()
    )


class Residual(nn.Module):
    def __init__(self, width, kernel):
        super().__init__()

        def conv():
            return nn.Conv2d(width, width, kernel, padding=kernel // 2, bias=False)

        self.body = nn.Sequential(
            conv(), nn.BatchNorm2d(width), nn.SiLU(), conv(), nn.BatchNorm2d(width)
        )

    def forward(self, x):
        return torch.nn.functional.silu(x + self.body(x))


class Multiscale(nn.Module):
    def __init__(self):
        super().__init__()
        self.fine = nn.Sequential(down(3, 32), down(32, 48), down(48, 32))
        self.coarse = nn.Sequential(nn.AvgPool2d(2), down(3, 32), down(32, 32))
        self.out = nn.Sequential(nn.Linear(1024, 912), nn.SiLU())

    def forward(self, x):
        frame = x[:, 2]
        return self.out(torch.cat([self.fine(frame), self.coarse(frame)], 1).flatten(1))


class Spatial(nn.Module):
    def __init__(self, name):
        super().__init__()
        self.name = name
        # The 15 input channels implement a temporal kernel spanning five RGB frames.
        channels, width = (3, 896) if name == "B" else (15, 1216)
        self.net = nn.Sequential(
            down(channels, 32),
            down(32, 64),
            Residual(64, 3),
            down(64, 128),
            Residual(128, 3),
            down(128, 256),
            nn.Conv2d(256, width, 2),
            Residual(width, 1),
            Residual(width, 1),
            Residual(width, 1),
            Residual(width, 1),
            nn.Flatten(),
        )

    def forward(self, x):
        if self.name == "B":
            return self.net(x[:, 2])
        if self.name == "C1":
            x = x[:, 2:3].expand_as(x)
        return self.net(x.flatten(1, 2))


class Video(nn.Module):
    def __init__(self, name, width, depth):
        super().__init__()
        # One token per proposal crop per frame. D embeds via a shared CNN.
        self.embed = (
            nn.Sequential(
                down(3, 32),
                down(32, 64),
                down(64, 96),
                nn.Flatten(),
                nn.Linear(1536, width),
            )
            if name == "D"
            else nn.Sequential(nn.Flatten(), nn.Linear(3072, width))
        )
        self.pos = nn.Parameter(torch.randn(1, 5, width) * 0.02)
        self.blocks = nn.Sequential(
            *[
                nn.TransformerEncoderLayer(
                    width,
                    width // 64,
                    4 * width,
                    dropout=0.0,
                    activation="gelu",
                    batch_first=True,
                    norm_first=True,
                )
                for _ in range(depth)
            ]
        )
        self.norm = nn.LayerNorm(width)

    def forward(self, x):
        tokens = self.embed(x.flatten(0, 1)).reshape(len(x), 5, -1)
        return self.norm(self.blocks(tokens + self.pos)[:, 2])


class Refiner(nn.Module):
    def __init__(self, name):
        super().__init__()
        if name == "A":
            self.encoder, width = Multiscale(), 912
        elif name in ("B", "C1", "C"):
            self.encoder, width = Spatial(name), 896 if name == "B" else 1216
        else:
            width, depth = {"D": (704, 6), "E": (896, 10), "F": (1536, 10)}[name]
            self.encoder = Video(name, width, depth)
        self.head = nn.Sequential(
            nn.Linear(width + 2, 128), nn.SiLU(), nn.Linear(128, 3)
        )
        nn.init.normal_(self.head[-1].weight, std=0.001)
        nn.init.zeros_(self.head[-1].bias)

    def forward(self, images, base):
        x = images.permute(0, 1, 4, 2, 3).float() / 255 - 0.5
        info = torch.stack(((base[:, 0] - 13) / 4, base[:, 1] - 1), dim=1)
        pred = self.head(torch.cat((self.encoder(x), info), dim=1))
        return 2 * torch.tanh(pred / 2)
