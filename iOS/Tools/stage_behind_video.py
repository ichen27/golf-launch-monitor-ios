"""Deprecated. Regression fixtures only. Validate the optional Behind review classifier before copying it into Portrait."""

import json
import math
import os
import sys
from pathlib import Path


def finite(value):
    return type(value) in (float, int) and math.isfinite(value)


def stage(source, folder):
    data = source.read_bytes()
    if len(data) > 8192:
        raise ValueError("Unexpected Behind video export size")
    model = json.loads(data)
    if not isinstance(model, dict) or set(model) != {"crop", "fusion"}:
        raise ValueError("Expected crop and fusion heads")
    for head in model.values():
        if (
            not isinstance(head, dict)
            or set(head) != {"version", "mean", "scale", "weights", "bias"}
            or type(head["version"]) is not int
            or head["version"] != 1
            or not finite(head["bias"])
        ):
            raise ValueError("Invalid Behind video head")
        for key in ("mean", "scale", "weights"):
            values = head[key]
            if (
                not isinstance(values, list)
                or len(values) != 8
                or not all(map(finite, values))
            ):
                raise ValueError(f"Invalid Behind video {key}")
        if min(head["scale"]) < 0.05:
            raise ValueError("Invalid Behind video normalization")
    (folder / "BehindVideo.json").write_bytes(data)


if __name__ == "__main__":
    if not os.environ.get("DIMPLE_PARSER_FIXTURE_ROOT") or os.environ.get(
        "PLATFORM_NAME"
    ):
        raise SystemExit("Deprecated. See docs/ENVIRONMENTS.md for current models.")
    stage(Path(sys.argv[1]), Path(sys.argv[2]))
