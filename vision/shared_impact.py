"""Shared regulation impact inference. No camera spin, truth or event ID inputs."""

import json
from pathlib import Path

import numpy as np

from iOS.Tools.shared_schema import validate
from vision.shared_contact import forward
from vision.shared_data import CLUBS, VIEWS

CENTER = np.array([110, 20, 0, 82, 0, 0, 0, 25, 0, 0])
SCALE = np.array([40, 12, 8, 25, 6, 5, 8, 12, 14, 8])
UNCERTAINTY = np.array([3, 2, 2, 5, 3, 3, 3, 4, 8, 5])
DELTA = np.array([8, 4, 3, 3, 5, 10, 6])
LOW = np.array([25, 1, -30, 25, -20, -15, -30, 3, -55, -20])
HIGH = np.array([200, 52, 30, 145, 20, 12, 30, 70, 55, 20])


def load_model(path):
    model = json.loads(Path(path).read_bytes())
    validate(model)
    return model


def inputs(view, club, values, sigma, source, confidence=None):
    """Encode the original 57 features, optionally followed by ten trust values."""
    view, club = np.asarray(view), np.asarray(club)
    values, sigma, source = map(np.asarray, (values, sigma, source))
    if (
        view.ndim != 1
        or club.shape != view.shape
        or any(x.shape != (len(view), 10) for x in (values, sigma, source))
    ):
        raise ValueError("Expected one mount, club and ten measurements per row")
    visible = (
        np.isin(source, ("tracked", "estimated", "projected"))
        & (values >= LOW)
        & (values <= HIGH)
    )
    observed = np.where(visible, values, 0)
    mounts = view[:, None] == VIEWS
    clubs = club[:, None] == CLUBS
    complete = visible[:, :3].all(1) & clubs.any(1) & mounts.any(1)
    # Close requires motion support, even when launch is available.
    complete &= (view != "close") | (clubs[:, :2].any(1) & visible[:, 3:].any(1))
    error = np.where(
        visible & np.isfinite(sigma) & (sigma > 0),
        np.minimum(sigma / UNCERTAINTY, 3),
        -1,
    )
    x = np.column_stack(
        (
            (observed - CENTER) / SCALE * visible,
            visible,
            error,
            visible & (source == "projected"),
            mounts,
            clubs,
        )
    )
    if confidence is not None:
        trust = np.asarray(confidence, dtype=float)
        if trust.shape != values.shape:
            raise ValueError("Expected ten confidence values per row")
        # Confidence never makes a missing or inferred observation usable.
        known = visible & (trust >= 0) & (trust <= 1)
        x = np.column_stack((x, np.where(known, trust, -1.0)))
    # Residual coordinates only. A zero offset here is never reported as observed.
    mph, elevation, direction = observed[:, :3].T
    zero = np.zeros(len(view))
    initial = np.column_stack(
        (mph / 1.4, direction, zero, direction, 1.22 * elevation, zero, zero)
    )
    base = np.where(visible[:, 3:], observed[:, 3:], initial)
    return x, base, complete


def run(layers, x):
    for i, layer in enumerate(layers):
        x = x @ np.asarray(layer["weights"]).T + layer["bias"]
        if i < len(layers) - 1:
            x = np.maximum(x, 0)
    return x


def components(spin):
    angle = np.deg2rad(spin[:, 1])
    return spin[:, :1] * np.column_stack((np.cos(angle), np.sin(angle)))


def delivery_gain(x):
    """Scale the seven v2 residuals. Unknown or absent fields can move freely."""
    if x.shape[1] != 67:
        raise ValueError("Expected a v2 measurement vector")
    trust = x[:, 60:67]
    return np.where((x[:, 13:20] == 1) & (trust >= 0) & (trust <= 1), 1 - trust, 1)


def physical(layers, club, values, x, base):
    residual = run(layers, x) * DELTA
    if x.shape[1] == 67:
        residual *= delivery_gain(x)
    delivery = base + residual
    ball = forward(club, delivery)
    diff = ball[:, :3] - values[:, :3]
    ok = np.isfinite(ball).all(1) & (np.abs(diff) <= [18, 8, 8]).all(1)
    spin = components(ball[:, 3:])
    features = np.column_stack(
        (
            x,
            (delivery - CENTER[3:]) / SCALE[3:],
            diff / [6, 3, 3],
            spin / [5000, 1500],
        )
    )
    return delivery, spin, features, ok


def predict(model, view, club, values, sigma, source, confidence=None):
    """N×9 delivery and corrected rpm/axis. A rejected reading stays all NaN."""
    if model["version"] == 1:
        confidence = None
    elif model["version"] == 2:
        if confidence is None:
            confidence = np.full(np.shape(values), -1.0)
    else:
        raise ValueError("Unsupported shared impact version")
    x, base, eligible = inputs(view, club, values, sigma, source, confidence)
    result = np.full((len(x), 9), np.nan)
    at = np.flatnonzero(eligible)
    delivery, spin, z, ok = physical(
        model["delivery"], np.asarray(club)[at], np.asarray(values)[at], x[at], base[at]
    )
    rows = np.flatnonzero(ok)
    corrected = spin[rows] + run(model["correction"], z[rows]) * 1000
    rpm = np.linalg.norm(corrected, axis=1)
    axis = np.rad2deg(np.arctan2(corrected[:, 1], corrected[:, 0]))
    keep = (rpm >= 250) & (rpm <= 16000) & (np.abs(axis) <= 65)
    result[at[rows[keep]]] = np.column_stack((delivery[rows], rpm, axis))[keep]
    return result
