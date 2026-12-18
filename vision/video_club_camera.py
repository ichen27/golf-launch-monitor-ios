"""Fit a static scaled orthographic display camera to retargeted swing poses.

Coordinates are metres in Y-up rig space and full-frame pixels, with v down.
The residuals describe agreement with the same estimated landmarks used to
build the skeleton. They do not measure lens calibration or 3D accuracy.
"""

import argparse
import csv
import json
import re
from pathlib import Path

import numpy as np
from scipy.optimize import least_squares
from scipy.spatial.transform import Rotation

# MediaPipe torso and limb landmarks paired with the fixed video_swing_rig.
# The midpoint of the ears approximates the head center. The tip of the
# shoe has no exact counterpart on this rig and is excluded.
_ID = [11, 12, 13, 14, 15, 16, 23, 24, 25, 26, 27, 28]
_RIG = [
    "LeftArm",
    "RightArm",
    "LeftForeArm",
    "RightForeArm",
    "LeftHand",
    "RightHand",
    "LeftUpLeg",
    "RightUpLeg",
    "LeftLeg",
    "RightLeg",
    "LeftFoot",
    "RightFoot",
    "Head",
]


def project(points, camera):
    """Project positions (..., 3) into full-frame pixel coordinates."""
    return (
        np.asarray(points)
        @ np.stack((camera["right"], -np.asarray(camera["up"]))).T
        * camera["scale"]
        + camera["center"]
    )


def fit_camera(world, pixels, weights, height_px, *, min_elevation_deg=None):
    """Fit proper rotation, positive scale and translation with a robust loss."""
    if min_elevation_deg is not None and not (0 <= min_elevation_deg < 90):
        raise ValueError("Minimum camera elevation must be in [0, 90) degrees")
    x, uv, w = [np.asarray(v, dtype=float) for v in (world, pixels, weights)]
    if (
        x.ndim != 2
        or x.shape[1] != 3
        or uv.shape != (len(x), 2)
        or w.shape != (len(x),)
        or not np.isfinite(height_px)
        or height_px <= 0
    ):
        raise ValueError(
            "Expected 3D points, pixel pairs, confidences and positive height"
        )
    ok = np.isfinite(x).all(1) & np.isfinite(uv).all(1) & np.isfinite(w) & (w > 0)
    x, uv, w = x[ok], uv[ok] * [1, -1], w[ok]
    if len(x) < 6:
        raise ValueError("Insufficient correspondences")
    # Center for conditioning, then recover the original coordinate origin.
    origin = np.average(x, axis=0, weights=w)
    target = np.average(uv, axis=0, weights=w)
    x = x - origin
    uv = (uv - target) / height_px
    a = np.sqrt(w / w.max())[:, None]
    linear, _, rank, _ = np.linalg.lstsq(x * a, uv * a, rcond=None)
    if rank < 3 or np.linalg.matrix_rank(linear) < 2:
        raise ValueError("Insufficient spatial support")
    u, scale, v = np.linalg.svd(linear.T, full_matrices=False)
    right, up = u @ v
    initial = Rotation.from_matrix(np.stack((right, up, np.cross(right, up))))

    def solve(rotation, start):
        def residual(v):
            basis = rotation(v[:-3])
            return ((x @ basis[:2].T * np.exp(v[-3]) + v[-2:] - uv) * a).ravel()

        sol = least_squares(residual, start, loss="soft_l1", f_scale=0.02, max_nfev=75)
        if not sol.success:
            raise ValueError("Camera fit did not converge")
        return rotation(sol.x[:-3]), sol.x[-3:]

    r, params = solve(
        lambda v: Rotation.from_rotvec(v).as_matrix(),
        np.r_[initial.as_rotvec(), np.log(scale.mean()), 0, 0],
    )
    # Optional display-only lower bound for scenes with an opaque floor.
    # Keep the optical fit unconstrained unless explicitly requested.
    if min_elevation_deg is not None and r[2, 1] < np.sin(
        np.deg2rad(min_elevation_deg)
    ):
        t = np.deg2rad(min_elevation_deg)

        def fixed_tilt(angles):
            yaw, roll = angles
            c, s = np.cos(yaw), np.sin(yaw)
            level = np.array([c, 0, -s])
            toward = np.array([s * np.cos(t), np.sin(t), c * np.cos(t)])
            right = level * np.cos(roll) + np.cross(toward, level) * np.sin(roll)
            return np.stack((right, np.cross(toward, right), toward))

        yaw = np.arctan2(r[2, 0], r[2, 2])
        roll = np.arctan2(r[0, 1], r[1, 1])
        r, params = solve(fixed_tilt, np.r_[yaw, roll, params])
    scale = float(np.exp(params[0]) * height_px)
    center = (target + params[1:] * height_px - scale * r[:2] @ origin) * [1, -1]
    return dict(
        right=r[0].tolist(),
        up=r[1].tolist(),
        toward=r[2].tolist(),
        scale=scale,
        center=center.tolist(),
    )


def _points(stage_path, keys):
    from pxr import Usd, UsdSkel

    stage = Usd.Stage.Open(str(stage_path))
    if stage.GetStartTimeCode() != 0 or stage.GetEndTimeCode() != keys[-1]:
        raise ValueError("Stage range disagrees with source frame indices")
    cache = UsdSkel.Cache()
    cache.Populate(UsdSkel.Root.Get(stage, "/Swing"), Usd.PrimDefaultPredicate)
    skeleton = UsdSkel.Skeleton.Get(stage, "/Swing/Skeleton")
    query = cache.GetSkelQuery(skeleton)
    names = [str(v).split("/")[-1] for v in query.GetJointOrder()]
    ix = [names.index(name) for name in _RIG]
    return np.stack(
        [np.asarray(query.ComputeJointSkelTransforms(int(t)))[ix, 3, :3] for t in keys]
    )


def fit_motion(points, obs, keys, impact_key, *, min_elevation_deg=None):
    """Compare like-for-like landmarks only at supported source frames."""
    obs = np.asarray(obs, dtype=float)
    points = np.asarray(points, dtype=float)
    keys = np.asarray(keys)
    if (
        obs.shape != (len(keys), 33, 7)
        or points.shape != (len(keys), len(_RIG), 3)
        or keys.ndim != 1
        or np.any(np.diff(keys) <= 0)
    ):
        raise ValueError("Mismatched pose samples")
    uv = np.concatenate(
        (obs[:, _ID, 3:5], obs[:, 7:9, 3:5].mean(axis=1, keepdims=True)), axis=1
    )
    vis = np.column_stack((obs[:, _ID, 5], obs[:, 7:9, 5].min(axis=1)))
    valid = (
        (vis >= 0.3)
        & np.isfinite(uv).all(2)
        & np.isfinite(points).all(2)
        & np.isfinite(vis)
    )
    support = valid.sum(1) >= 6
    valid &= support[:, None]
    if support.sum() < 3:
        raise ValueError("Insufficient reliable frames")
    # A consistent visual size proxy from ear center to ankle midpoint.
    height = uv[:, 10:12, 1].mean(1) - uv[:, -1, 1]
    height = height[valid[:, 10:13].all(1) & (height > 0)]
    if len(height) < 3:
        raise ValueError("Insufficient head and ankle observations")
    href = float(np.median(height))
    fit = fit_camera(
        points[valid],
        uv[valid],
        np.clip(vis[valid], 0, 1) ** 2,
        href,
        min_elevation_deg=min_elevation_deg,
    )
    error = np.linalg.norm(project(points, fit) - uv, axis=2)
    e = error[valid]
    wrist = np.linalg.norm(
        project(points[:, 4:6].mean(1), fit) - uv[:, 4:6].mean(1), axis=1
    )
    both = valid[:, 4:6].all(1)
    event = both & (keys == impact_key)
    return dict(
        **fit,
        median_px=float(np.median(e)),
        p90_px=float(np.percentile(e, 90)),
        rmse_px=float(np.sqrt(np.mean(e**2))),
        height_px=href,
        median_pct=float(100 * np.median(e) / href),
        samples=int(support.sum()),
        correspondences=len(e),
        wrist_samples=int(both.sum()),
        wrist_median_px=float(np.median(wrist[both])) if both.any() else None,
        impact_wrist_px=float(wrist[event][0]) if event.any() else None,
    )


def fit_clip(
    row, stage_path, observation_path, width, height, *, min_elevation_deg=None
):
    with np.load(observation_path, allow_pickle=False) as z:
        obs, keys, crop = (
            z["obs"],
            z["frame"] - int(row["source_start"]),
            z["crop"].tolist(),
        )
    if not (
        len(keys) >= 3
        and keys[0] == 0
        and keys[-1] == int(row["frames"]) - 1
        and 0 <= crop[0] < crop[2] <= width
        and 0 <= crop[1] < crop[3] <= height
    ):
        raise ValueError("Invalid observation range or crop")
    fit = fit_motion(
        _points(stage_path, keys),
        obs,
        keys,
        int(row["impact_key"]),
        min_elevation_deg=min_elevation_deg,
    )
    return dict(**fit, width=width, height=height, crop=crop)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("shortlist", "motions", "observations", "sizes", "out"):
        parser.add_argument(
            "--" + name,
            type=Path,
            required=True,
            help="JSON mapping ID to [full width, full height]"
            if name == "sizes"
            else None,
        )
    parser.add_argument(
        "--min-elevation-deg",
        type=float,
        help="Optional camera elevation floor for display, in degrees",
    )
    args = parser.parse_args()
    dims = json.loads(args.sizes.read_text())
    result = {}
    with args.shortlist.open(encoding="utf-8-sig", newline="") as fp:
        for row in csv.DictReader(fp):
            if row["speed"] != "Real-time":
                continue
            key = row["id"]
            if not re.fullmatch(r"[A-Za-z][0-9]+", key) or key in result:
                raise ValueError("Unsafe or duplicate ID")
            try:
                result[key] = fit_clip(
                    row,
                    args.motions / (key + ".usdc"),
                    args.observations / (key + ".npz"),
                    *dims[key],
                    min_elevation_deg=args.min_elevation_deg,
                )
            except ValueError as exc:
                raise ValueError(f"{key} {exc}") from exc
    args.out.write_text(json.dumps(result, allow_nan=False, indent=2) + "\n")


if __name__ == "__main__":
    main()
