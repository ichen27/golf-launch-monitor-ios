"""Offline readout sensitivity of a single fixed track. No timing selection."""

from dataclasses import replace

import numpy as np

from vision.contrast import estimate

# Signed frame scan in seconds, including both signed full-frame extremes.
READOUTS = (-1 / 240, *np.arange(-4, 4.01, 0.5) / 1000, 1 / 240)


def profile(camera, origin, track, times):
    """Hold positions and actual timestamps fixed across all timing hypotheses."""
    return [
        dict(
            ms=seconds * 1000,
            launch=estimate(replace(camera, readout=seconds), origin, track, times),
        )
        for seconds in READOUTS
    ]
