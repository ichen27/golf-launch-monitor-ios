"""Estimate whole-swing camera pose and signed sensor scan without shot labels."""

import argparse
import json
import math
from pathlib import Path

import numpy as np
from scipy.optimize import least_squares
from scipy.spatial.transform import Rotation


def project(world, eye, rotation, focal, center):
    """Metres on z=0 to displayed pixel centers. Camera axes are right, up, front."""
    local = (np.column_stack((world, np.zeros(len(world)))) - eye) @ rotation.T
    return center + local[:, :2] / local[:, 2, None] * [focal, -focal]


def geometry(size, focal, marks, checks):
    """Fit pose from floor marks, then check a separately measured target line."""
    size = np.asarray(size, float)
    center = (size - 1) / 2
    if (
        size.shape != (2,)
        or not np.isfinite([*size, focal]).all()
        or min(*size, focal) <= 0
    ):
        raise ValueError("Invalid image dimensions or focal length")

    def points(entries, n):
        a = np.asarray(entries, float)
        if (
            a.ndim != 2
            or a.shape[1] != 4
            or len(a) < n
            or not np.isfinite(a).all()
            or ((a[:, 2:] < 0).any() or (a[:, 2:] >= size).any())
        ):
            raise ValueError("Expected floor X, Y and visible image x, y for each mark")
        return a[:, :2], a[:, 2:]

    world, pixels = points(marks, 6)
    test, labels = points(checks, 2)
    if (
        len(np.unique(np.vstack((world, test)), axis=0)) != len(world) + len(test)
        or np.linalg.norm(test[1] - test[0]) < 0.5
        or np.linalg.svd(world - world.mean(0), compute_uv=False)[-1] < 0.2
    ):
        raise ValueError("Use distinct, widely distributed marks and checks")
    # Initial planar homography on centered normalized rays. The extrinsic
    # matrix has columns R[:,0], R[:,1], -R @ eye up to a single scale.
    rays = (pixels - center) / [focal, -focal]
    h = np.c_[world, np.ones(len(world))]
    z = np.zeros_like(h)
    matrix = np.vstack(
        (np.c_[h, z, -rays[:, 0, None] * h], np.c_[z, h, -rays[:, 1, None] * h])
    )
    _, sigma, v = np.linalg.svd(matrix, full_matrices=False)
    if sigma[-2] < 1e-5:
        raise ValueError("Degenerate camera geometry")
    m = v[-1].reshape(3, 3)
    m *= math.copysign(2, m[2, 2]) / (np.linalg.norm(m[:, 0]) + np.linalg.norm(m[:, 1]))
    u, _, vt = np.linalg.svd(np.column_stack((m[:, :2], np.cross(m[:, 0], m[:, 1]))))
    rotation = u @ vt
    start = np.r_[-rotation.T @ m[:, 2], Rotation.from_matrix(rotation).as_rotvec()]

    def residual(x):
        r = Rotation.from_rotvec(x[3:]).as_matrix()
        return (project(world, x[:3], r, focal, center) - pixels).ravel()

    fit = least_squares(residual, start, loss="soft_l1")
    eye = fit.x[:3]
    r = Rotation.from_rotvec(fit.x[3:]).as_matrix()
    check_pixels = project(test, eye, r, focal, center)

    def rms(v):
        return float(np.sqrt(np.mean(np.sum(v**2, axis=1))))

    train_rms = rms(fit.fun.reshape(-1, 2))
    check_rms = rms(check_pixels - labels)
    rays = np.c_[(labels - center) / [focal, -focal], np.ones(len(test))] @ r
    if (
        not fit.success
        or eye[2] <= 0
        or (rays[:, 2] >= 0).any()
        or train_rms > 3
        or check_rms > 4
    ):
        raise ValueError("Poor pose fit or inconsistent check marks")
    recovered = eye[:2] - eye[2] * rays[:, :2] / rays[:, 2, None]

    def heading(a):
        return math.degrees(math.atan2(a[1], a[0]))

    diff = heading(recovered[1] - recovered[0]) - heading(test[1] - test[0])
    angle = (diff + 180) % 360 - 180
    if abs(angle) > 1.0:
        raise ValueError(
            "Held-out line misses intended direction by more than one degree"
        )
    return dict(
        eyeMeters=eye.tolist(),
        rotation=r.tolist(),
        headingDeg=heading(r[2]),
        fitRmsPx=train_rms,
        checkRmsPx=check_rms,
        checkRmsMm=1000 * rms(recovered - test),
        checkLineDeg=angle,
    )


def _phase(times, profiles, hz):
    # Unknown row brightness, gain and source phase. Recover phase jointly
    # over time at each raw row, and unwrap only along the sensor scan.
    clock = 2 * np.pi * hz * (times - times[0])
    basis = np.column_stack((np.ones(len(times)), np.cos(clock), np.sin(clock)))
    if np.linalg.cond(basis) > 4:
        raise ValueError(
            "Too little temporal phase diversity. Change the light frequency."
        )
    fit = np.linalg.lstsq(basis, profiles, rcond=None)[0]
    residual = np.mean((profiles - basis @ fit) ** 2, axis=0)
    modulation = np.hypot(fit[1], fit[2])
    if (
        np.quantile(modulation, 0.05) < 8
        or np.quantile(residual / np.maximum(np.var(profiles, axis=0), 1e-6), 0.95)
        > 0.2
    ):
        raise ValueError(
            "Weak or irregular illumination. Check exposure and source frequency."
        )
    phase = np.unwrap(np.arctan2(-fit[2], fit[1]))
    y = (np.arange(len(phase)) + 0.5) / len(phase) - 0.5
    slope, intercept = np.polyfit(y, phase, 1)
    scatter = float(np.std(phase - (slope * y + intercept)))
    if scatter > 0.12:
        raise ValueError("Phase varies nonlinearly over the sensor")
    return float(slope / (2 * np.pi * hz)), scatter


def timing(times, profiles, hz, fps, portrait):
    """Profiles are raw top-to-bottom row means on an 8-bit intensity scale."""
    times = np.asarray(times, float)
    profiles = np.asarray(profiles, float)
    if (
        times.ndim != 1
        or profiles.ndim != 2
        or profiles.shape[0] != len(times)
        or len(times) < 64
        or profiles.shape[1] < 128
        or fps not in (120, 240)
        or not np.isfinite(times).all()
        or not np.isfinite(profiles).all()
        or not 100 <= hz <= 1000
        or (np.diff(times) <= 0).any()
        or abs(np.median(np.diff(times)) * fps - 1) > 0.03
    ):
        raise ValueError("Invalid timing trace, clock or cadence")
    n = len(times) // 2
    a, _ = _phase(times[:n], profiles[:n], hz)
    b, _ = _phase(times[n:], profiles[n:], hz)
    delay, scatter = _phase(times, profiles, hz)
    if abs(delay) > 1.05 / fps or abs(a - b) > 0.00010:
        raise ValueError("Unphysical scan or inconsistent halves")
    return dict(
        scanSeconds=delay,
        scanAxis="-x" if portrait else "+y",
        splitDifferenceUs=abs(a - b) * 1e6,
        phaseRmsRad=scatter,
        sampledFrames=len(times),
        gaps=int((np.diff(times) > 1.5 / fps).sum()),
    )


def read_metadata(folder):
    d = json.loads((folder / "capture.json").read_text())
    c = d["capture"]
    if (
        d.get("mountChanged")
        or d.get("interrupted")
        or d["mount"] not in ("portrait", "landscape")
        or not d.get("clock")
        or c["width"] <= c["height"]
    ):
        raise ValueError(
            "Need an uninterrupted FullSwings take with verified timestamps"
        )
    return d


def sensor_frames(folder, metadata, start, count):
    import cv2

    c = metadata["capture"]
    clip = cv2.VideoCapture(str(folder / "swing.mov"))
    try:
        clip.set(cv2.CAP_PROP_ORIENTATION_AUTO, 0)
        for i in range(start + count):
            if not clip.grab():
                raise ValueError("Not enough frames in capture")
            if i >= start:
                ok, bgr = clip.retrieve()
                if not ok or bgr.shape[:2] != (c["height"], c["width"]):
                    raise ValueError("Expected native landscape sensor pixels")
                yield bgr
    finally:
        clip.release()


def still(folder, frame, path):
    import cv2

    d = read_metadata(folder)
    if not 0 <= frame < len(d["clock"]["seconds"]):
        raise ValueError("Bad frame index")
    image = next(sensor_frames(folder, d, frame, 1))
    if d["mount"] == "portrait":
        image = cv2.rotate(image, cv2.ROTATE_90_CLOCKWISE)
    with path.open("xb") as out:
        out.write(cv2.imencode(".png", image)[1].tobytes())


def calibrate(path):
    setup = json.loads(path.read_text())
    board, lamp = (path.parent / setup[k] for k in ("board", "lamp"))
    a, b = read_metadata(board), read_metadata(lamp)
    c = a["capture"]
    if (
        board.resolve() == lamp.resolve()
        or a["mount"] != b["mount"]
        or any(c[k] != b["capture"][k] for k in ("width", "height", "fps", "camera"))
        or abs(a["focalPixels"] / b["focalPixels"] - 1) > 0.005
    ):
        raise ValueError("Use separate takes at the same mount, camera and format")
    portrait = a["mount"] == "portrait"
    dims = [c["width"], c["height"]]
    if portrait:
        dims.reverse()
    alignment = geometry(dims, a["focalPixels"], setup["marks"], setup["checks"])
    start = setup["firstFrame"]
    if type(start) is not int or start < 0:
        raise ValueError("Invalid first frame")
    times = b["clock"]["seconds"][start : start + 96]
    margin = c["width"] // 4
    rows = [
        image[:, margin:-margin, 1].mean(axis=1)
        for image in sensor_frames(lamp, b, start, len(times))
    ]
    scan = timing(times, rows, setup["frequencyHz"], c["fps"], portrait)
    return dict(
        mount=a["mount"],
        displaySize=dims,
        focalPixels=a["focalPixels"],
        camera=c["camera"],
        fps=c["fps"],
        frequencyHz=setup["frequencyHz"],
        alignment=alignment,
        timing=scan,
    )


def trial(n=60, seed=613):
    """Synthetic recovery. Only the observations are passed to the estimators."""
    if n < 1:
        raise ValueError("Expected positive sample count")
    rng = np.random.default_rng(seed)
    world = np.array(
        [[x, y] for x in (-0.50, 0, 0.50) for y in (-0.34, 0.34)]
        + [[-0.24, -0.11], [0.21, 0.16]]
    )
    checks = np.array([[-0.45, 0], [0.45, 0]])
    report = {}
    for portrait in (False, True):
        dims = np.array([1080, 1920] if portrait else [1920, 1080])
        rows = []
        for i in range(n):
            heading = (0 if portrait else -18) + rng.uniform(-2, 2)
            pitch = (-3 if portrait else -16) + rng.uniform(-0.5, 0.5)
            yaw = math.radians(heading)
            radius = (2.5 if portrait else 1.86) + rng.uniform(-0.03, 0.03)
            eye = np.array(
                [
                    -radius * math.cos(yaw),
                    -radius * math.sin(yaw),
                    (0.90 if portrait else 0.89) + rng.uniform(-0.02, 0.02),
                ]
            )
            side = np.array([-math.sin(yaw), math.cos(yaw), 0.0])
            if portrait:
                eye -= 0.48 * side
            front = np.array(
                [math.cos(yaw), math.sin(yaw), math.tan(math.radians(pitch))]
            )
            front /= np.linalg.norm(front)
            rotation = np.array([side, np.cross(front, side), front])
            f = 1354.5

            def pixels(x):
                if portrait:
                    x = x - [0.0, 0.25]
                p = project(x, eye, rotation, f, (dims - 1) / 2)
                return np.c_[x, p + rng.normal(0, 0.75, p.shape)]

            # Independent clock, quantized PTS, integration blur and row noise.
            hz = 317
            sensor = np.arange(256) / 256
            t = np.arange(96) / 239.5 + rng.normal(0, 1e-5, 96)
            t[40:] += 1 / 239.5
            delay = (-1 if i % 2 else 1) * rng.uniform(0.0017, 0.0041)
            phase = 2 * np.pi * hz * (t[:, None] + sensor * delay) + rng.uniform(
                -np.pi, np.pi
            )
            data = (
                115
                + 15 * sensor
                + 55 * np.sinc(hz * 0.001) * np.cos(phase)
                + rng.normal(0, 4, phase.shape)
            ).round()
            try:
                scan = timing(np.round(t * 60000) / 60000, data, hz, 240, portrait)
                fit = geometry(
                    dims, f * rng.uniform(0.998, 1.002), pixels(world), pixels(checks)
                )
            except ValueError:
                continue
            rows.append(
                [
                    abs(scan["scanSeconds"] - delay) * 1e6,
                    abs(fit["headingDeg"] - heading),
                    1000 * np.linalg.norm(fit["eyeMeters"] - eye),
                ]
            )
        report["portraitTrailArm" if portrait else "landscape18"] = dict(
            attempts=n,
            accepted=len(rows),
            errors={
                key: dict(mean=float(np.mean(col)), p95=float(np.percentile(col, 95)))
                for key, col in zip(
                    ("readoutUs", "headingDeg", "positionMm"), zip(*rows)
                )
            },
        )
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    p = sub.add_parser("still")
    p.add_argument("folder", type=Path)
    p.add_argument("frame", type=int)
    p.add_argument("image", type=Path)
    sub.add_parser("fit").add_argument("setup", type=Path)
    sub.add_parser("trial")
    args = parser.parse_args()
    if args.command == "still":
        still(args.folder, args.frame, args.image)
        return
    report = trial() if args.command == "trial" else calibrate(args.setup)
    print(json.dumps(report, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
