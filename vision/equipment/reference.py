"""Specimen priors and construction groups, never an identification of a shot."""

from dataclasses import dataclass

import numpy as np


@dataclass(frozen=True)
class Ball:
    name: str
    kg: float
    radius_m: float


@dataclass(frozen=True)
class Head:
    name: str
    structure: str
    surface: str
    kg: float | None = None
    yaw_kg_m2: float | None = None


PRO_V1 = Ball("2025 Pro V1", 1.6091 * 0.028349523125, 1.6805 * 0.0254 / 2)
QI10 = "2024 Qi10"
IRON = "2025 P790"
WEDGE = "SM10"


def _catalog():
    heads = {
        "Driver": Head(QI10, "driver", "coated-carbon", 0.2005, 5242e-7),
        "3Wood": Head(QI10, "fairway", "C300"),
        "5Wood": Head(QI10, "fairway", "450SS"),
    }
    for i in range(3, 8):
        heads[f"{i}Hybrid"] = Head(QI10, "rescue", "450SS")
    for i in range(4, 11):
        heads[f"{i}Iron" if i < 10 else "PitchingWedge"] = Head(
            IRON,
            "tungsten" if i <= 7 else "short",
            "4340M" if i <= 7 else "4140",
            0.2558 if i == 6 else None,
        )
    # Only specific lofts supported by both the reference and the delivery reader.
    for loft in range(48, 63, 2):
        heads[f"{loft}Wedge"] = Head(
            WEDGE,
            "lower" if loft <= 52 else "higher",
            "narrow" if loft <= 54 else "wide",
        )
    return heads


HEADS = _catalog()


def effective_mass(x, clubs, heads):
    """Local point mass in kg. Strike origin assumed aligned to projected CG."""
    mass = np.array(
        [h.kg if h and h.kg else c[1] for c, h in zip(clubs, heads, strict=True)]
    )
    yaw = np.array(
        [
            h.yaw_kg_m2 if h and h.yaw_kg_m2 else m * 0.050**2
            for m, h in zip(mass, heads, strict=True)
        ]
    )
    pitch = mass * 0.038**2
    toe, high = x[:, 5:].T / 1000
    return 1 / (1 / mass + toe**2 / yaw + high**2 / pitch)
