"""Optical scoring network shared by SpinNet and the iOS spin export."""

from torch import nn


def ranker(n):
    return nn.Sequential(
        nn.Linear(n, 32), nn.SiLU(), nn.Linear(32, 16), nn.SiLU(), nn.Linear(16, 1)
    )
