"""Prepare the private full-scene edition. Render packets and scoring keys stay off the inference path."""

import argparse
import gzip
import hashlib
import json
import random
from pathlib import Path

import numpy as np

from .matched_camera import basis
from .omni_eval_motion import CLUBS, motion
from .omni_lens import matched_profile

FPS = 240
SETUP = 300
TICKS = range(-FPS, 37)
REST = [0.0, 0.0, 0.021335]
FOCAL = 2 * matched_profile().focal_px


def roster():
    """Eight six-family blocks. Reserve one family in each before creating any poses."""
    rng = random.Random(2026122201)
    first = ["7 iron", "Driver", "SW", "4 hybrid", "3 wood"]
    other = sorted(set(CLUBS) - set(first)) + ["7 iron"]
    rng.shuffle(other)
    strikes = first + other
    controls = [
        "7 iron",
        "Driver",
        "PW",
        "5 wood",
        "3 hybrid",
        "LW",
        "4 iron",
        "9 iron",
    ]
    rows = []
    for group, club in enumerate(controls):
        choices = strikes[group * 5 : group * 5 + 5] + [club]
        for slot, selected in enumerate(choices):
            # Hold out seven launches and one nonstrike. Keep all cameras together.
            reserved = slot == (4, 1, 5, 0, 2, 3, 1, 4)[group]
            seed = 1222202600 + 6 * group + slot
            uid = hashlib.sha256(f"omni-full-v1/{seed}".encode()).hexdigest()[:16]
            rows.append(
                dict(
                    id=uid,
                    seed=seed,
                    club=selected,
                    control=slot == 5,
                    split="test" if reserved else "dev",
                )
            )
    return rows


def cameras(seed):
    """Static mounts for a single attempt, in metres. Place the mat in the setup zone."""
    rng = random.Random(seed)
    height = (0.64, 0.85, 1.04, 1.27, 1.52, 1.14)[(seed // 6 + seed) % 6] + rng.uniform(
        -0.04, 0.04
    )
    distance = rng.uniform(3.1, 3.85)
    offset = rng.uniform(-0.52, -0.18)
    yaw = np.arctan2(-offset, distance) - rng.uniform(0.046, 0.092)
    pitch = np.arctan2(REST[2] - height, np.hypot(distance, offset)) + np.arctan(
        344 / FOCAL
    )
    trail_h = rng.uniform(1.12, 1.57)
    lead_h = rng.uniform(1.62, 1.86)
    lead_distance = rng.uniform(4.0, 4.65)
    stations = {
        "behind": ([-distance, offset, height], yaw, pitch),
        "trail": (
            [-3.78, 1.29, trail_h],
            np.deg2rad(-20),
            np.arctan2(1.04 - trail_h, 4.1),
        ),
        "lead": (
            [0.4, lead_distance, lead_h],
            np.deg2rad(-76),
            np.arctan2(1.03 - lead_h, lead_distance),
        ),
    }
    result = {}
    for name, (eye, a, b) in stations.items():
        w, h = (1080, 1920) if name == "behind" else (1920, 1080)
        matrix = basis(a, b, np.deg2rad(rng.uniform(-0.8, 0.8)))
        result[name] = dict(
            eye=eye, matrix=matrix.tolist(), width=w, height=h, focal=FOCAL
        )
    return result


def project(cam, points):
    """Geometric frustum only. Segmentation in the renderer tests actual visibility."""
    local = (np.asarray(points) - cam["eye"]) @ np.asarray(cam["matrix"]).T
    depth = local[..., 2]
    valid = depth > 0.01
    size = np.array([cam["width"], cam["height"]])
    pixels = (size - 1) / 2 + local[..., :2] * [cam["focal"], -cam["focal"]] / np.where(
        valid, depth, 1
    )[..., None]
    inside = valid & ((pixels >= -0.5) & (pixels < size - 0.5)).all(axis=-1)
    return pixels, inside


def build(row, arc):
    rejected = []
    for attempt in range(16):
        seed = row["seed"] + 1000 * attempt
        try:
            plan, key = motion(
                row["club"], seed, row["split"], row["control"], arc, TICKS
            )
            break
        except ValueError as exc:
            if not str(exc).startswith(
                ("Grip outside bounded arm reach", "No valid mat clearance")
            ):
                raise
            rejected.append(dict(seed=seed, reason=str(exc)))
    else:
        raise ValueError(f"No physically supported pose for {row['id']}")
    key["rejectedMotion"] = rejected
    mounts = cameras(row["seed"])
    plan.update(
        id=row["id"], camera=mounts["behind"], cameras=mounts, setup_frames=SETUP
    )
    # A single sharp midpoint render per tick. No measured sensor exposure integration.
    plan["exposure"] = 0.0
    key.update(
        id=row["id"],
        cameras=mounts,
        setup_ball=REST,
        setup_frames=SETUP,
        impact_index=SETUP - TICKS.start,
        fps=FPS,
    )
    names = list(key["frames"][0]["points"])
    points = [[f["points"][n] for n in names] for f in key["frames"]]
    key["projections"] = {}
    for view, cam in mounts.items():
        uv, inside = project(cam, points)
        setup, ok = project(cam, REST)
        if not ok:
            raise ValueError(f"Setup ball outside {view}")
        key["projections"][view] = dict(
            names=names,
            xy=uv.round(4).tolist(),
            in_frame=inside.tolist(),
            setup_xy=setup.tolist(),
        )
    # Only the orientation, focal and raster are exposed, never the camera position.
    public = dict(
        id=row["id"],
        club=row["club"],
        fps=FPS,
        setup_frames=SETUP,
        swing_frames=len(TICKS),
        cameras={
            v: {k: x for k, x in camera.items() if k != "eye"}
            for v, camera in mounts.items()
        },
    )
    return plan, key, public


def write(path, obj):
    data = json.dumps(
        obj, sort_keys=True, allow_nan=False, separators=(",", ":")
    ).encode()
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.suffix == ".gz":
        data = gzip.compress(data, compresslevel=2, mtime=0)
    with path.open("xb") as out:
        out.write(data)
    return hashlib.sha256(data).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("arc", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    rows = roster()
    write(args.out / "private" / "roster.json", rows)
    manifest = {}
    for row in rows:
        uid = row["id"]
        plan, key, public = build(row, args.arc.resolve())
        manifest[uid] = dict(
            packet=write(args.out / "packets" / (uid + ".json.gz"), plan),
            truth=write(args.out / "private" / row["split"] / (uid + ".json.gz"), key),
            input=write(
                args.out / "inputs" / row["split"] / uid / "input.json", public
            ),
        )
        print(len(manifest), uid, flush=True)
    write(args.out / "private" / "manifest.json", manifest)


if __name__ == "__main__":
    main()
