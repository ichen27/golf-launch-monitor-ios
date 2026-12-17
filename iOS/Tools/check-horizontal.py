"""Pixel smoke tests for the Swift audit. Synthetic controls only, no trained models."""

import json
import math
import os
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

# Pinhole projections from StrikeTrackerTests. No club or optical markings.
LEAD = [
    (319.50, 269.50, 17.26),
    (364.02, 264.14, 17.53),
    (449.97, 253.81, 18.14),
    (543.01, 242.66, 18.93),
    (644.03, 230.61, 19.96),
    (754.04, 217.52, 21.29),
    (874.25, 203.26, 22.97),
]
CLOSE = [
    (396.033, 330.722, 23.670),
    (483.984, 291.394, 23.225),
    (620.693, 230.300, 22.905),
    (751.772, 171.766, 22.966),
    (877.508, 115.661, 23.269),
]
MAT = bytes(65 + (7 * x + 13 * y) % 17 for y in range(540) for x in range(960))


def disk(x, y, diameter):
    frame = bytearray(MAT)
    radius = diameter / 2
    for v in range(int(y - radius - 1), int(y + radius + 1) + 1):
        for u in range(int(x - radius - 1), int(x + radius + 1) + 1):
            alpha = min(1, max(0, radius + 0.5 - math.hypot(u - x, v - y)))
            k = v * 960 + u
            frame[k] = round(frame[k] * (1 - alpha) + 224 * alpha)
    return bytes(frame)


def audit(executable, close=False, fit=None):
    # Send a launch then a stationary-ball control through the same process.
    frames = [disk(*p) for p in (CLOSE if close else LEAD)]
    fov = math.degrees(2 * math.atan(480 / 750))
    camera = [52.38, 400, 335, 1] if close else [60, 321, 271]
    header = struct.pack("<7d" if close else "<6d", 45, 240, fov, *camera)
    moving = frames[:1] * 22 + frames + [MAT] * (23 - len(frames))
    env = {k: v for k, v in os.environ.items() if not k.startswith("STRIKE_")}
    env.pop("TRAIL_FIT", None)
    env["HORIZONTAL_CLOSE"] = str(int(close))
    if fit is not None:
        env["STRIKE_FIT"] = str(fit)
    result = subprocess.run(
        [executable],
        env=env,
        input=b"".join([header, *moving, header, *([frames[0]] * 45)]),
        stdout=subprocess.PIPE,
        check=True,
    )
    shot, still = map(json.loads, result.stdout.splitlines())
    assert set(still) == {"processing_ms"}, still
    assert shot["positions"] == len(frames) - 1, shot
    labels = (74, 9, -4) if close else (55, 19, 4)
    for key, expected in zip(("speed_mps", "elevation_deg", "azimuth_deg"), labels):
        assert abs(shot[key] - expected) <= 1, (key, shot[key], expected)
    assert "club_mps" not in shot and "optical_rpm" not in shot, shot
    if fit is None:
        assert "spin_rpm" not in shot and "carry_yd" not in shot, shot
    else:
        assert shot["spin_rpm"] == 4000 and shot["axis_deg"] == 5, shot
        # NativePhysics.project at the nominal lead launch and default profile.
        assert abs(shot["carry_yd"] - 190.72) < 6, shot
        assert abs(shot["side_yd"] - 19.35) < 2, shot
    carry = "unavailable" if fit is None else f"{shot['carry_yd']:.2f} yd (fixed spin)"
    print(
        f"Synthetic {'close' if close else 'lead'} + still control passed. "
        f"{shot['speed_mps']:.2f} m/s, {shot['elevation_deg']:.2f}° up, "
        f"{shot['azimuth_deg']:+.2f}° azimuth, carry {carry}"
    )


if __name__ == "__main__":
    audit(sys.argv[1])
    audit(sys.argv[1], close=True)
    # A constant stub feeds the actual spin -> JS flight path. This checks
    # the integration contract only. No private fit or accuracy claim.
    with tempfile.TemporaryDirectory() as folder:
        fit = Path(folder) / "StrikeFit.json"
        branch = {"count": 9, "rpm": [4000] + [0] * 8, "axis": [5] + [0] * 8}
        fit.write_text(
            json.dumps(
                {
                    "version": 1,
                    "branches": [branch],
                    "scaleWeights": [],
                    "clubWeights": {},
                }
            )
        )
        audit(sys.argv[1], fit=fit)
