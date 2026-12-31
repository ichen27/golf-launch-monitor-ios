"""Synthetic rear-view tracks, with a learnable inverse from pixels to launch."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import numpy as np
from sklearn.linear_model import Ridge
from sklearn.preprocessing import PolynomialFeatures

from evaluate import fit, read_records
from flight import RADIUS, launch, step

FPS = 240
FOCAL = 1440.0
FRAMES = (7, 18)


def project(shots, params, rng, frames, behind=3.0, height=1.0):
    """Ideal centered camera. Return raw (right, up, diameter) pixels and visibility."""
    v, axis, surface = launch(shots)
    p = np.zeros_like(v)
    distance = np.hypot(behind, height)
    # First exposure phase varies within the frame. It is unknown to the learner.
    t = np.zeros(len(shots))
    dt = rng.uniform(0, 1 / FPS, len(shots))
    track = []
    visible = np.ones(len(shots), bool)
    for _ in range(frames):
        p, v = step(p, v, t, dt, axis, surface, params)
        t += dt
        dt = 1 / FPS
        x, y, z = p
        depth = distance + (behind * x - height * z) / distance
        scale = FOCAL / depth
        horizontal = scale * y
        vertical = scale * (height * x + behind * z) / distance
        radius = scale * RADIUS
        visible &= (
            (z >= 0)
            & (depth > 0)
            & (abs(horizontal) + radius < 960)
            & (abs(vertical) + radius < 540)
        )
        track.append(np.column_stack((horizontal, vertical, 2 * radius)))
    if frames == 7:
        visible &= p[0] < 2.5
    return np.stack(track, axis=1), visible


def features(tracks):
    """Stable early/late slopes and apparent ball size. No world-space inputs."""
    n = tracks.shape[1]
    x, y, d = tracks.transpose(2, 0, 1)
    # Curvature of a perspective track helps separate speed and launch angle.
    t = np.linspace(-1, 1, n)
    basis = np.linalg.pinv(np.column_stack([np.ones(n), t, t * t]))
    a, b, c = (y @ basis.T).T
    u, w, _ = (x @ basis.T).T
    return np.column_stack(
        [
            a,
            b,
            u,
            w,
            c / np.maximum(b, 1),
            w / np.maximum(b, 1),
            d.mean(axis=1),
            d @ basis[1],
        ]
    )


def train(tracks, targets):
    from vision.scene_policy import deprecated

    deprecated("camera.train")


def _train_archived(tracks, targets):
    values = features(tracks)
    center = values.mean(axis=0)
    scale = values.std(axis=0).clip(min=1e-8)
    poly = PolynomialFeatures(3, include_bias=False)
    reg = Ridge(alpha=5.0).fit(poly.fit_transform((values - center) / scale), targets)
    return {
        "center": center,
        "scale": scale,
        "weights": reg.coef_,
        "bias": reg.intercept_,
        "frames": tracks.shape[1],
    }


def predict(model, tracks):
    tracks = np.asarray(tracks)
    if (
        tracks.ndim != 3
        or tracks.shape[1:] != (int(model["frames"]), 3)
        or not np.isfinite(tracks).all()
    ):
        raise ValueError("Expected finite, fixed-length pixel tracks")
    features_std = (features(tracks) - model["center"]) / model["scale"]
    design = PolynomialFeatures(3, include_bias=False).fit_transform(features_std)
    return design @ model["weights"].T + model["bias"]


def sample(train_x, rng, n):
    # Joint resampling preserves dependence without trusting club or player labels.
    synthetic = train_x[rng.integers(0, len(train_x), n)] + rng.normal(size=(n, 5)) * [
        5,
        1.5,
        1,
        300,
        4,
    ]
    synthetic = np.clip(synthetic, [15, 0.1, -50, 0, -180], [170, 60, 50, 12000, 180])
    return synthetic


def experiment(dates, x, y, out, *, broaden=False):
    out.mkdir(exist_ok=True, parents=True)
    test = dates == max(dates)
    params = fit(x[~test], y[~test])
    rng = np.random.default_rng(42)
    synthetic = sample(x[~test], rng, 20000)
    if broaden:
        # Stress coverage, not a claim that these launches are equally probable.
        extra = rng.uniform(
            [15, 0.2, -40, 300, -70], [185, 53, 40, 10000, 70], (20000, 5)
        )
        synthetic = np.vstack([synthetic, extra])
    targets = x[test]
    report = {
        "holdout": str(max(dates)),
        "broaden": broaden,
        "unique_launches": int(test.sum()),
        "scenarios": [],
    }
    repeated = np.repeat(targets, 32, axis=0)
    jitter = np.random.default_rng(211).normal(size=(len(repeated), max(FRAMES), 3))
    common = np.ones(len(repeated), bool)
    for length in FRAMES:
        _, valid = project(repeated, params, np.random.default_rng(205), length)
        common &= valid
    report["common_tracks"] = int(common.sum())
    for frames in FRAMES:
        clean, keep = project(synthetic, params, rng, frames)
        noise = rng.normal(size=clean[keep].shape) * rng.uniform(
            0.1, 1, (keep.sum(), 1, 1)
        )
        model = train(clean[keep] + noise, synthetic[keep, :3])
        np.savez(out / f"camera-{frames}.npz", **model)
        # Multiple noise draws per launch quantify sensitivity, not extra shots.

        for behind, height in [(3.0, 1.0), (3.05, 1.03)]:
            pixels, seen = project(
                repeated, params, np.random.default_rng(205), frames, behind, height
            )
            if not seen.any():
                raise ValueError("No visible held-out tracks")

            for sigma in (0.1, 0.5, 1.0):
                est = predict(model, pixels[seen] + sigma * jitter[seen, :frames])
                err = np.abs(est - repeated[seen, :3])
                shared = err[common[seen]]
                report["scenarios"].append(
                    {
                        "frames": frames,
                        "train_tracks": int(keep.sum()),
                        "behind_m": behind,
                        "height_m": height,
                        "sigma_px": sigma,
                        "visible": int(seen.sum()),
                        "paired_median_abs": np.median(shared, axis=0).tolist()
                        if len(shared)
                        else None,
                        "paired_tracks": len(shared),
                        "within_targets": int(
                            np.all(err <= [3, 1.5, 1.5], axis=1).sum()
                        ),
                        "attempts": len(seen),
                        "median_abs": np.median(err, axis=0).tolist(),
                        "p90_abs": np.quantile(err, 0.9, axis=0).tolist(),
                    }
                )
    (out / "camera.json").write_text(
        json.dumps(report, indent=2, allow_nan=False) + "\n"
    )
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument(
        "--broaden", action="store_true", help="Add broad stress cases to training"
    )
    args = parser.parse_args()
    print(
        json.dumps(
            experiment(*read_records(args.source), args.output, broaden=args.broaden),
            indent=2,
        )
    )
