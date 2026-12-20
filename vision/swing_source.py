"""Prepare one private, right-handed 7-iron body track for the swing study.

Input is a MultiSenseGolf trajectory exported by vision.omni_library. The
resampled positions use video_swing_rig joint order in metres with +X toward
the lead side, +Y up and +Z toward the ball. The ankle height and toe offsets
are staging assumptions. Neither hand crossing nor hand apex measures club
contact or shaft transition. No footage, source identifiers or outcomes are
carried into the output.
"""

import argparse
from pathlib import Path

import numpy as np
from scipy.interpolate import PchipInterpolator
from scipy.ndimage import gaussian_filter1d

# Pelvis to head, left arm, right arm, left leg, right leg. The suit supplies
# no toe joints. Start each one at its corresponding ankle and offset below.
_JOINTS = (0, 8, 9, 10, 12, 17, 18, 19, 20, 13, 14, 15, 16, 4, 5, 6, 6, 1, 2, 3, 3)
_ANKLE_M = 0.083


def normalize(time_s, joints_m):
    """Return a filtered 240 Hz pose reference for fitting, before rig constraints."""
    t = np.asarray(time_s, dtype=float)
    p = np.asarray(joints_m, dtype=float)
    if (
        t.ndim != 1
        or len(t) < 3
        or p.shape != (len(t), 21, 3)
        or not np.isfinite(t).all()
        or not np.isfinite(p).all()
        or np.any(np.diff(t) <= 0)
        or t[0] > -1.45
        or t[-1] < 0.69
    ):
        raise ValueError(
            "Expected a complete 21-joint track on a strictly increasing clock"
        )
    gaps = np.diff(t)[(t[1:] >= -1.5) & (t[:-1] <= 1.22)]
    if np.any(gaps > 0.050001):
        raise ValueError("Source gap exceeds 50 ms")

    address = (t >= -1.5) & (t < -1.22)
    stance = np.median(p[address], axis=0)
    axis = stance[6] - stance[3]
    axis[1] = 0
    width = np.linalg.norm(axis)
    if not 0.20 <= width <= 0.85:
        raise ValueError("Expected a standing address in metres")
    axis /= width
    up = [0, 1, 0]
    basis = np.stack([axis, up, np.cross(axis, up)])
    origin = (stance[3] + stance[6]) / 2
    origin[1] -= _ANKLE_M
    p = (p - origin) @ basis.T

    # Set zero at the midpoint crossing of the address hand line. Retain
    # its signed offset relative to the front-camera impact annotation.
    x = p[:, [16, 20], 0].mean(axis=1)
    line = x[address].mean()
    crossing = np.flatnonzero((x[:-1] < line) & (x[1:] >= line) & (abs(t[:-1]) < 0.12))
    if len(crossing) != 1:
        raise ValueError("Expected one downrange hand crossing near the annotation")
    i = crossing[0]
    offset = np.interp(line, x[i : i + 2], t[i : i + 2])
    if abs(offset) > 0.10:
        raise ValueError("Hand crossing lies outside the alignment window")

    # Filter on a uniform 5 ms grid with a 15 ms Gaussian. Interpolated
    # samples preserve the motion clock, they do not add observations.
    relative = t - offset
    grid = np.arange(-1.35, min(1.12, relative[-1]), 0.005)
    uniform = PchipInterpolator(relative, p, axis=0, extrapolate=False)(grid)
    poses = gaussian_filter1d(uniform, 3, axis=0)
    hands_y = poses[:, [16, 20], 1].mean(axis=1)
    search = np.flatnonzero((grid > -0.68) & (grid < -0.17))
    peak = search[np.argmax(hands_y[search])]
    if (
        peak in (search[0], search[-1])
        or hands_y[peak] < hands_y[grid < -1.1].mean() + 0.15
    ):
        raise ValueError("Missing backswing hand apex")

    clock = np.arange(-324, int(grid[-1] * 240) + 1) / 240
    xyz = PchipInterpolator(grid, poses, axis=0, extrapolate=False)(clock)[
        :, _JOINTS
    ].copy()
    xyz[:, [16, 20]] += [0, -_ANKLE_M, 0.155]
    return dict(t=clock, xyz=xyz, hand_offset_s=offset, top_s=grid[peak])


def prepare(source, output):
    """Read the body channels and write a new private numerical archive."""
    with np.load(source, allow_pickle=False) as recording:
        result = normalize(recording["time_s"], recording["joints_m"])
    with Path(output).open("xb") as stream:
        np.savez_compressed(stream, **result)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("track", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    prepare(args.track, args.output)
