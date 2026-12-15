"""Export only the five-target flight fit from a private calibration report."""

import argparse
import json
import math
from pathlib import Path


def export(summary, output):
    report = json.loads(summary.read_text())
    values = report["session"]["settings"]["older_refit"]
    bounds = ((0.12, 0.38), (0, 0.55), (0, 0.35), (0.4, 3), (0.25, 10))
    if (
        not isinstance(values, list)
        or len(values) != len(bounds)
        or not all(
            type(v) in (int, float) and math.isfinite(v) and lo <= v <= hi
            for v, (lo, hi) in zip(values, bounds, strict=True)
        )
    ):
        raise ValueError("Expected five bounded aerodynamic coefficients")
    profile = {"kind": "primary-flight-v1", "coefficients": values}
    with output.open("x") as f:
        output.chmod(0o600)
        json.dump(profile, f, allow_nan=False)
        f.write("\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("summary", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    export(args.summary, args.output)
