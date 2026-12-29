"""Research comparisons against the frozen hybrid shot models."""

import numpy as np


def tilt_weight(rpm):
    """Axis is undefined at zero. Transition to full tilt influence by 100 rpm."""
    fraction = np.clip(rpm / 100, 0, 1)
    return fraction**2 * (3 - 2 * fraction)
