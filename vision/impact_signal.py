"""Offline comparison of tee-motion rules and learned candidate detectors.

Inputs are 240 fps, 116-frame crops in the 960 by 540 coordinate system.
The resting ball is at (60, 90). No launch or club labels enter the features.
"""

import numpy as np
from numpy.lib.stride_tricks import sliding_window_view
from sklearn.ensemble import ExtraTreesClassifier
from sklearn.linear_model import LogisticRegression
from sklearn.pipeline import make_pipeline
from sklearn.preprocessing import StandardScaler


def changes(crop):
    if crop.shape != (116, 120, 120, 3) or crop.dtype != np.uint8:
        raise ValueError("Expected 116 frames of 120 x 120 RGB or BGR bytes")
    tee = crop[:, 55:113:2, 31:90:2].astype(np.int16)
    return (np.abs(np.diff(tee, axis=0)).max(-1) > 45).sum((1, 2)) * 4


def candidates(area):
    """Compare a fixed sliding pulse with a classifier on the strongest burst."""
    w = sliding_window_view(area, 21)
    peak = w[:, 4:-4].max(axis=1)
    floor = np.maximum(np.median(w[:, :4], axis=1), np.median(w[:, -4:], axis=1))
    fixed = bool(np.any((peak >= 250) & (peak >= 3 * floor)))
    k = np.argmax(peak / (40 + floor))
    features = [
        peak[k],
        floor[k],
        peak[k] / (40 + floor[k]),
        *np.percentile(w[k], [25, 50, 75, 90]),
    ]
    return fixed, features


def compare(train, labels, evaluation):
    """Fit on one block only. Return candidate flags without using evaluation labels."""
    if set(labels) != {0, 1} or len(labels) != len(train):
        raise ValueError(
            "Require a binary label for each training clip and both classes"
        )
    x = [candidates(a)[1] for a in train]
    fixed, test = zip(*(candidates(a) for a in evaluation), strict=True)
    models = {
        "logistic": make_pipeline(
            StandardScaler(), LogisticRegression(class_weight="balanced")
        ),
        "trees": ExtraTreesClassifier(
            n_estimators=64, min_samples_leaf=2, random_state=27
        ),
    }
    return {
        "pulse": np.array(fixed),
        **{
            name: model.fit(x, labels).predict(test).astype(bool)
            for name, model in models.items()
        },
    }
