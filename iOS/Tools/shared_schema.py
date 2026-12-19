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


def validate_iron(model):
    """Check shape, units, optional values and provenance before staging."""
    if (
        type(model) is not dict
        or set(model) != {"version", "modelID", "samples"}
        or type(model["version"]) is not int
        or model["version"] != 1
        or type(model["samples"]) is not list
        or not 12 <= len(model["samples"]) <= 2048
    ):
        raise ValueError("Expected a v1 seven-iron calibration")
    # A monitor can report strikes beyond our modeled face. These are valid
    # historical features. The live strike must still pass the contact bounds.
    bounds = [(-80, 80), (-50, 50), (-30, 30), (0, 90), (-10, 80)]
    for row in model["samples"]:
        if not (
            type(row) is list
            and len(row) == 7
            and _vector(row[:5], 5)
            and all(low <= x <= high for x, (low, high) in zip(row, bounds))
            and (
                row[5] is None
                or (type(row[5]) in (int, float) and 1 / 1.65 < row[5] < 1.25)
            )
            and (row[6] is None or (type(row[6]) in (int, float) and 0 < row[6] < 14))
        ):
            raise ValueError("Invalid seven-iron calibration row")
    if model["modelID"] != fingerprint({k: model[k] for k in ("version", "samples")}):
        raise ValueError("Seven-iron calibration does not match model ID")
