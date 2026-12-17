"""Weight camera measurements for SharedImpact v2. Mirrored in SharedImpact.swift.

These weights express trust in a measurement, not the probability it is
correct. Nominal camera strengths are provisional until device calibration.
"""

import numpy as np

from vision.shared_data import FIELDS, VIEWS

# Rows follow VIEWS. Columns follow FIELDS. An absent or inferred field is
# never promoted to evidence just because its camera has a nominal weight.
_PRIOR = np.array(
    [
        [0.88, 0.82, 0.88, 0.84, 0.68, 0.52, 0.50, 0.58, 0.44, 0.42],  # Behind
        [0.90, 0.87, 0.82, 0.76, 0.71, 0.65, 0, 0, 0.50, 0.43],  # Standard Trail
        [0.88, 0.85, 0.82, 0.69, 0.78, 0, 0.74, 0, 0.50, 0],  # Lead
        [0.93, 0.91, 0.89, 0.78, 0.79, 0, 0.91, 0.94, 0.81, 0.79],  # Close Trail
    ]
)
# Error scales (mph, degrees or mm) giving equal weight to a reported
# observation and the proposed change, before track-quality attenuation.
_HALF = np.array([3, 1.5, 1.5, 4, 3, 3, 2, 2, 5, 5])


def confidence(view, source, sigma, quality=None):
    """Return N×10 trust weights. Missing quality leaves nominal trust alone."""
    view, source, sigma = (
        np.asarray(view),
        np.asarray(source),
        np.asarray(sigma, dtype=float),
    )
    shape = (len(view), len(FIELDS))
    if view.ndim != 1 or source.shape != shape or sigma.shape != shape:
        raise ValueError(
            "Expected one camera and ten observation tags and errors per shot"
        )
    weights = np.full(shape, np.nan)
    for i, name in enumerate(VIEWS):
        weights[view == name] = _PRIOR[i]
    usable = np.isin(source, ["estimated", "tracked", "projected"]) & (weights > 0)
    measured = np.isfinite(sigma) & (sigma > 0)
    with np.errstate(over="ignore"):
        weights[measured] = (1 / (1 + (sigma / _HALF) ** 2))[measured]
    if quality is not None:
        q = np.asarray(quality, dtype=float)
        if q.shape != shape:
            raise ValueError("Expected ten optional quality measurements per shot")
        weights *= np.where(np.isfinite(q) & (q >= 0) & (q <= 1), q, 1)
    weights[source == "projected"] *= 0.65
    return np.where(usable, weights, np.nan)


def simulated_confidence(data):
    """Only measurement metadata is eligible. No label, event or whiff inputs."""
    return confidence(data.view, data.source, data.sigma, data.quality)
