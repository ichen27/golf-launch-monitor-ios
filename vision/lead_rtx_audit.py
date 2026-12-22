"""Audit retrieved Lead batches. Never infer coverage from a render plan."""

import argparse
import json
import math
from collections import Counter
from pathlib import Path

import numpy as np

from . import expansion_plan, lead_rtx, lead_temporal, sweep_plan
from .flight_optics import project
from .flight_study import digest, write


def check_geometry(clip):
    """Verify unclipped landmarks at center-of-exposure row times."""
    camera = clip["camera"]
    eye = np.asarray(camera["eye"])
    axes = np.asarray(camera["matrix"])
    if (
        eye.shape != (3,)
        or not np.isfinite(eye).all()
        or axes.shape != (3, 3)
        or not np.allclose(axes @ axes.T, np.eye(3), atol=1e-6)
        or np.linalg.det(axes) < 0
        or not math.isclose(camera["focal"], lead_rtx.FOCAL)
        or not math.isclose(camera["horizontal_fov_deg"], lead_rtx.HORIZONTAL_FOV)
        or not math.isclose(
            camera["pitch_deg"], math.degrees(math.asin(-axes[2, 2])), abs_tol=1e-5
        )
    ):
        raise ValueError("Invalid camera pose or horizontal FOV")
    rest = lead_temporal.address(clip)
    ball, club, moving, approach = lead_temporal.targets(clip)
    for prefix, pixels, xyz in (
        ("ball", ball, clip["centers_m"]),
        ("club", club, clip["club_m"]),
    ):
        xyz = np.asarray(xyz)
        if xyz.shape != (37, 3) or not np.isfinite(xyz).all():
            raise ValueError("Invalid ground truth coordinates")
        projected = project(camera, xyz)[:, : pixels.shape[1]]
        projected[(xyz - eye) @ axes[2] <= 0] = -10000
        if not np.allclose(pixels, projected, atol=1e-5, rtol=0):
            raise ValueError("Projection mismatch for " + prefix)
        times = np.asarray(clip[prefix + "_row_ticks"])
        rows = np.clip((pixels[:, 1] + 0.5) / 540, 0, 1)
        expected = lead_temporal.TICKS + (rows - 0.5) * 240 * clip["readout_s"]
        visible = projected[:, 0] != -10000
        if (
            times.shape != (37,)
            or not np.isfinite(times).all()
            or not np.allclose(times[visible], expected[visible], atol=2e-6, rtol=0)
        ):
            raise ValueError("Label time mismatch for " + prefix)
    # The nominal sweet spot differs slightly from the actual contact point.
    # A practice swing passes the stationary ball with a 21 cm lateral shift.
    points = np.asarray(clip["club_m"])
    stamps = np.asarray(clip["club_row_ticks"]) - clip["impact_tick"]
    at_hit = np.array([np.interp(0.0, stamps, axis) for axis in points.T])
    speed = np.linalg.norm(points[13] - points[11]) * 240 / (stamps[13] - stamps[11])
    gap = np.linalg.norm(at_hit - rest)
    if not (
        np.all(np.diff(stamps) > 0)
        and abs(clip["delivery"]["club_speed_mps"] - speed) < 1.0
        and (0.15 < gap < 0.27 if clip["stationary"] else gap < 0.04)
    ):
        raise ValueError("Club position or speed disagrees with the delivery")
    centers = np.asarray(clip["centers_m"])
    dt = np.asarray(clip["ball_row_ticks"]) - clip["impact_tick"]
    if not np.allclose(centers[dt <= 0], rest, atol=1e-6):
        raise ValueError("Ball moved before impact")
    wall = clip.get("first_contact_tick")
    if clip["stationary"]:
        if (
            wall is not None
            or clip["launch"] is not None
            or not np.allclose(centers, rest, atol=1e-6)
        ):
            raise ValueError("Invalid practice swing")
    else:
        if clip["venue"] in ("Home", "Bay"):
            if wall is None or not math.isfinite(wall) or wall <= clip["impact_tick"]:
                raise ValueError("Missing indoor contact")
        elif wall is not None:
            raise ValueError("Unexpected outdoor contact")
        gt = clip["launch"]
        speed = gt["speed_mps"]
        el, az = np.deg2rad([gt["elevation_deg"], gt["direction_deg"]])
        velocity = speed * np.array(
            [np.cos(el) * np.cos(az), np.cos(el) * np.sin(az), np.sin(el)]
        )
        idx = np.flatnonzero(dt > 0.7)[0]
        observed = (centers[idx] - rest) * 240 / dt[idx]
        # The trajectory includes drag and gravity from the first interval.
        if (
            not 0 < speed < 100
            or not math.isclose(speed, gt["speed_mph"] * 0.44704)
            or not np.linalg.norm(observed - velocity) < 0.6
        ):
            raise ValueError("Flight disagrees with launch")
    return dict(
        ball_rows=int(moving.sum()),
        club_rows=int(approach.sum()),
        diameter=float(ball[0, 2]),
    )


def group(rows):
    counts = {}

    def band(value, size):
        start = int(value // size) * size
        return f"[{start}, {start + size})"

    def count(key, values):
        counts[key] = dict(sorted(Counter(values).items()))

    for key in ("club", "light", "venue", "ball_color", "package"):
        count(key, [r[key] for r in rows])
    for key in ("tee_m", "exposure_s", "readout_s"):
        count(
            key.replace("_m", "_mm").replace("_s", "_ms"),
            [f"{r[key] * 1000:g}" for r in rows],
        )
    count("shutter_samples", [str(r["shutter_samples"]) for r in rows])
    count(
        "launch_speed_mph",
        [
            "practice" if r["stationary"] else band(r["launch"]["speed_mph"], 25)
            for r in rows
        ],
    )
    count(
        "pitch_deg",
        [band(r["camera"]["pitch_deg"], 5) for r in rows],
    )
    intervals = {}

    def limits(key, values):
        if values:
            intervals[key] = dict(
                zip(
                    ("min", "median", "max"),
                    np.percentile(values, [0, 50, 100]).tolist(),
                )
            )

    for key in ("pitch_deg", "roll_deg"):
        limits(key, [r["camera"][key] for r in rows])
    for idx, key in enumerate(("downrange_m", "lateral_m", "height_m")):
        limits(key, [r["camera"]["eye"][idx] for r in rows])
    for key in ("diameter", "club_rows", "mean_luma", "psnr_y_db"):
        limits(key, [r[key] for r in rows if r.get(key) is not None])
    strikes = [r for r in rows if not r["stationary"]]
    limits("speed_mph", [r["launch"]["speed_mph"] for r in strikes])
    limits("ball_rows", [r["ball_rows"] for r in strikes])
    return dict(
        clips=len(rows),
        strikes=len(strikes),
        practice=len(rows) - len(strikes),
        frames=len(rows) * len(lead_rtx.TICKS),
        families=len({r["id"] for r in rows}),
        counts=counts,
        range=intervals,
    )


def audit(root, verify_video=False, *, home=False):
    # inventory groups all repeats, including extra tee heights, by motion ID.
    return check_entries(
        lead_temporal.inventory(root, home=home), verify_video=verify_video, home=home
    )


def check_entries(inventory, *, verify_video, home):
    entries, _, receipt = inventory
    rows = []
    seeds = set()
    batches = {}
    for _, path, clip in entries:
        folder = path.parent
        if folder not in batches:
            manifest = folder / "manifest.json"
            if manifest.read_bytes() != (folder / "complete.json").read_bytes():
                raise ValueError("Incomplete batch")
            pack = json.loads(manifest.read_bytes())["expansion_sha256"]
            transport = {}
            if path.suffix == ".mp4":
                raw = folder / "source.json"
                details = json.loads((folder / "receipt.json").read_bytes())
                if (
                    digest(raw) != details["source_sha256"]
                    or digest(manifest) != details["manifest_sha256"]
                ):
                    raise ValueError("Archive receipt mismatch")
                original = json.loads(raw.read_bytes())
                compare = json.loads(manifest.read_bytes())
                compare.pop("codec")
                for movie in compare["clips"]:
                    movie["sha256"] = movie.pop("source_sha256")
                    movie["file"] = movie.pop("source_file")
                    movie.pop("decoded_luma_sha256")
                if original != compare:
                    raise ValueError("Compression changed capture metadata")
                transport = {item["file"]: item for item in details["clips"]}
            batches[folder] = (pack, transport)
        pack, transport = batches[folder]
        if clip["seed"] in seeds or clip["seed"] % 4 != lead_rtx.VENUES.index(
            clip["venue"]
        ):
            raise ValueError("Repeated or mismatched camera seed")
        lead_rtx.batches(pack, start=clip["seed"] // 4, size=1)
        seeds.add(clip["seed"])
        club = tuple(expansion_plan.CLUB_NAMES)[int(clip["id"][1:3])]
        high = pack == lead_temporal.HIGH_BAG
        raised = pack == lead_temporal.RAISED_BAG
        driver = pack == lead_temporal.DRIVER_BAG
        tee, _ = sweep_plan.strike_heights(
            club,
            int(clip["id"][-1]),
            lead_tees=raised,
            lead_high_tees=high,
            lead_driver_tees=driver,
        )
        if (
            clip["club"] != club
            or clip["tee_m"] != tee
            or clip["ball_color"] not in lead_rtx.COLORS
            or clip["light"] not in lead_rtx.sweep.LEVELS
            or type(clip["stationary"]) is not bool
            or type(clip["shutter_samples"]) is not int
            or not 3 <= clip["shutter_samples"] <= 28
            or abs(clip["readout_s"]) + clip["exposure_s"]
            > clip["shutter_samples"] * clip["exposure_s"] + 1e-10
        ):
            raise ValueError("Unexpected delivery or rendering conditions")
        row = dict(
            clip,
            package="driver"
            if driver
            else "high"
            if high
            else "raised"
            if raised
            else "base",
            **check_geometry(clip),
        )
        if verify_video:
            frames = lead_temporal.read(path, clip)
            row["mean_luma"] = float(frames.mean())
            if np.any(frames.max(axis=(1, 2)) == frames.min(axis=(1, 2))):
                raise ValueError("Blank frame")
        elif path.is_symlink() or digest(path) != clip["sha256"]:
            raise ValueError("Changed video")
        if path.suffix == ".mp4":
            info = transport[path.name]
            if (
                info["sha256"] != clip["sha256"]
                or info["decoded_luma_sha256"] != clip["decoded_luma_sha256"]
            ):
                raise ValueError("Movie digest mismatch")
            row["psnr_y_db"] = info["psnr_y_db"]
        rows.append(row)
    return dict(
        receipt=receipt,
        scope="home_diagnostic" if home else "model",
        decoded=verify_video,
        batches=len(batches),
        all=group(rows),
        by_split={
            s: group([r for r in rows if lead_temporal.split(r) == s])
            for s in ("train", "dev", "test")
        },
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("out", type=Path)
    parser.add_argument("--verify-video", action="store_true")
    parser.add_argument(
        "--home",
        action="store_true",
        help="Audit only the occlusion-prone Home venue, excluded from model selection",
    )
    args = parser.parse_args()
    result = audit(args.root, args.verify_video, home=args.home)
    write(args.out, result)
    print(json.dumps(result["all"], sort_keys=True))


if __name__ == "__main__":
    main()
