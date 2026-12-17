"""Validate the versioned shared impact export without any training dependencies."""

import hashlib
import json
import math


def fingerprint(networks):
    return hashlib.sha256(
        json.dumps(
            networks, sort_keys=True, separators=(",", ":"), allow_nan=False
        ).encode()
    ).hexdigest()


def _vector(row, size):
    return (
        isinstance(row, list)
        and len(row) == size
        and all(
            type(x) in (int, float) and abs(x) <= 100 and math.isfinite(x) for x in row
        )
    )


def validate(model):
    if (
        type(model) is not dict
        or set(model) != {"version", "modelID", "delivery", "correction"}
        or type(model["version"]) is not int
        or model["version"] not in (1, 2)
    ):
        raise ValueError("Expected a v1 or v2 shared impact export")
    inputs = 67 if model["version"] == 2 else 57
    for key, shape in (
        ("delivery", [inputs, 64, 48, 7]),
        ("correction", [inputs + 12, 64, 48, 2]),
    ):
        layers = model[key]
        if type(layers) is not list or len(layers) != 3:
            raise ValueError(f"Invalid {key} network")
        for layer, n, m in zip(layers, shape, shape[1:]):
            if (
                type(layer) is not dict
                or set(layer) != {"bias", "weights"}
                or not _vector(layer["bias"], m)
                or type(layer["weights"]) is not list
                or len(layer["weights"]) != m
                or not all(_vector(row, n) for row in layer["weights"])
            ):
                raise ValueError(f"Invalid {key} layer {n} to {m}")
    if model["modelID"] != fingerprint(
        {k: model[k] for k in ("delivery", "correction")}
    ):
        raise ValueError("Shared impact weights do not match model ID")
