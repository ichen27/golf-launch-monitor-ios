"""Independent aerodynamic and off-centre sensitivity checks. No personal data."""

import json

import numpy as np

from flight import INITIAL, RADIUS, simulate
from vision.impact import offset_strike


def kk(speed, ratio):
    """Lyu et al. (2018), doi:10.3390/proceedings2060238, Figs. 3b and 4b.

    Blend the overlapping drag fits smoothly. Clip Reynolds number and
    spin factor instead of extending the polynomials to extreme values.
    """
    re = np.clip(speed * (2 * RADIUS) / 1.55e-5, 50000, 200000)
    low = 1.29e-10 * re**2 - 2.59e-5 * re + 1.50
    high = 1.91e-11 * re**2 - 5.40e-6 * re + 0.56
    weight = np.clip((re - 75000) / 25000, 0, 1)
    s = np.minimum(0.32, ratio)
    return low * (1 - weight) + high * weight, 1.99 * s - 3.25 * s * s


def benchmark():
    shots = [
        [71.5 / 0.44704, 6, 0, 3000, 0],
        [160, 12, 0, 2500, 0],
        [175, 11, 0, 2400, 0],
    ]
    report = {
        "launch_mph_deg_dir_rpm_axis": shots,
        "paper_first_case_m": 268,
        "source": "https://doi.org/10.3390/proceedings2060238",
        "carry_m": {},
    }
    for name, model in [("default", INITIAL), ("kk_reconstruction", kk)]:
        report["carry_m"][name] = (
            (simulate(shots, model)[:, 0] * 0.9144).round(2).tolist()
        )
    report["strike_sweep"] = []
    for mm in [-20, -10, 0, 10, 20]:
        v, w, _, _ = offset_strike(
            [45, 0, 0],
            [1, 0, 0],
            0.203,
            [0.0003, 0.0003, 0.00045],
            [0.04, mm * 0.001, 0],
            0.8,
            0.22,
        )
        report["strike_sweep"].append(
            dict(
                offset_mm=mm,
                mph=round(float(np.linalg.norm(v) / 0.44704), 2),
                vertical_spin_rpm=round(float(w[2] * 30 / np.pi), 2),
            )
        )
    return report


if __name__ == "__main__":
    print(json.dumps(benchmark(), indent=2))
