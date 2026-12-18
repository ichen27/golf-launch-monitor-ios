"""Finger chains for the right-handed 7-iron study, in the final shaft frame.

These are authored joint centres, not estimates extracted from video. Distances
are in mm internally. +Z is towards the butt, +X downrange, +Y underneath the
grip at address. The open-hand sequence is a separate range-of-motion study.
"""

import argparse
import json
from pathlib import Path

import numpy as np

from vision.video_club_assets import wrist_offsets

CORE_MM = 14.315

# Ordered CMC/MCP/IP/tip for thumbs. Base/MCP/PIP/DIP/tip for long fingers.
# The lead thumb points down the handle. The right thenar pad lies over it.
# Right little finger crosses the groove between left index and middle.
LEFT = {
    "Thumb": [[39, 6, 46], [18, -29, 25], [-5, -25, -5], [-8, -23, -34]],
    "Index": [[40, 16, 48], [41, -10, -6], [18, 23, -11], [-9, 25, -11], [-22, 9, -7]],
    "Middle": [[39, 15, 54], [41, -14, 13], [17, 23, 9], [-10, 25, 9], [-24, 6, 11]],
    "Ring": [[35, 15, 58], [37, -15, 32], [17, 22, 29], [-9, 25, 29], [-23, 8, 31]],
    "Little": [[31, 17, 63], [32, -15, 48], [20, 19, 49], [0, 25, 49], [-18, 15, 51]],
}
RIGHT = {
    "Thumb": [[-38, 11, -24], [-27, -37, -33], [-2, -32, -56], [14, -20, -82]],
    "Index": [
        [-40, 19, -36],
        [-41, -9, -67],
        [-18, 23, -72],
        [9, 25, -72],
        [23, 7, -69],
    ],
    "Middle": [
        [-40, 17, -30],
        [-42, -11, -45],
        [-17, 23, -48],
        [10, 25, -48],
        [24, 6, -46],
    ],
    "Ring": [
        [-37, 18, -24],
        [-40, -10, -27],
        [-18, 23, -29],
        [8, 25, -29],
        [23, 8, -28],
    ],
    "Little": [[-44, 21, -20], [-44, -8, -17], [-34, 25, -4], [-9, 41, 1], [10, 40, 6]],
}


def layout():
    names, parents, roles, points, radii = [], [], [], [], []
    for i, hand in enumerate([LEFT, RIGHT]):
        prefix = ("Left", "Right")[i]
        root = len(names)
        names.append(prefix + "Wrist")
        parents.append(-1)
        roles.append("wrist")
        points.append(wrist_offsets(False)[i] * 1000)
        radii.append(6.5)
        for digit, chain in hand.items():
            labels = (
                ["CMC", "MCP", "IP", "Tip"]
                if digit == "Thumb"
                else ["Base", "MCP", "PIP", "DIP", "Tip"]
            )
            sizes = [5, 5, 4, 3.25] if digit == "Thumb" else [3.5, 4.5, 4, 3.5, 3]
            for j, (point, label, size) in enumerate(
                zip(chain, labels, sizes, strict=True)
            ):
                parents.append(len(names) - 1 if j else root)
                names.append(prefix + digit + label)
                roles.append("base" if label in ("CMC", "Base") else label.lower())
                points.append(point)
                radii.append(size)
    return names, np.array(parents), roles, np.asarray(points), np.asarray(radii)


def open_hand(points, steps=31):
    """Forward kinematics. Reuse every rest length when relaxing the grip."""
    keys = np.linspace(0, 1, steps)[:, None]
    poses = np.repeat(points[None], steps, axis=0)
    for root, sign in [(0, 1), (25, -1)]:
        for digit in range(5):
            thumb = digit == 0
            first = root + 2 if thumb else root + 7 + 5 * (digit - 1)
            for link in range(3):
                child = first + link
                delta = points[child] - points[child - 1]
                length = np.linalg.norm(delta)
                theta = np.arctan2(delta[1], sign * delta[0])
                if thumb and theta > 0:
                    theta -= 2 * np.pi
                if not thumb and theta < 0:
                    theta += 2 * np.pi
                phi = np.arcsin(delta[2] / length)
                if thumb:
                    goal = np.deg2rad(-68 - 8 * link)
                    lift = np.deg2rad(-22 - 4 * link)
                else:
                    goal = np.deg2rad(22 + digit * 11 + link * 5)
                    lift = np.deg2rad(-52 + 11 * digit - 2 * link)
                # Release the overlying hand before opening the covered thumb.
                delay = 0.17 if not root else 0.0
                u = np.clip((keys - delay - 0.018 * (2 - link)) / 0.79, 0, 1)
                u = u * u * (3 - 2 * u)
                yaw = theta + (goal - theta) * u
                pitch = phi + (lift - phi) * u
                ray = np.hstack(
                    [
                        sign * np.cos(yaw) * np.cos(pitch),
                        np.sin(yaw) * np.cos(pitch),
                        np.sin(pitch),
                    ]
                )
                poses[:, child] = poses[:, child - 1] + ray * length
    return poses


def frame():
    names, parents, roles, xyz, sizes = layout()
    poses = open_hand(xyz)
    edges = np.flatnonzero(parents >= 0)
    vectors = xyz[edges] - xyz[parents[edges]]
    lengths = np.linalg.norm(vectors, axis=1)
    posed = poses[:, edges] - poses[:, parents[edges]]
    if not np.allclose(np.linalg.norm(posed, axis=2), lengths, atol=1e-8):
        raise ValueError("Finger link lengths changed")
    return dict(
        names=names,
        parents=parents.tolist(),
        role=roles,
        xyz_m=(xyz * 0.001).tolist(),
        radius_m=(sizes * 0.001).tolist(),
        open_xyz_m=(poses * 0.001).round(9).tolist(),
        child=edges.tolist(),
        length_m=(lengths * 0.001).tolist(),
        unit_vector=(vectors / lengths[:, None]).tolist(),
        note="Authored right-handed overlap. Coordinates relative to the grip in metres. Opening is an inspection exercise independent of the swing. Radii are diagram markers.",
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", type=Path)
    args = parser.parse_args()
    args.path.write_text(
        json.dumps(frame(), separators=(",", ":"), allow_nan=False) + "\n"
    )
