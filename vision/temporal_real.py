"""Prepare fixed, setup-conditioned 192 px crops from historical development movies.

The decoder deliberately accepts no strike reference. Pass the saved setup in
the unrotated 960 x 540 working coordinate system. Keep outputs private.
"""

import argparse
import csv
import hashlib
import json
import math
import re
import subprocess
from itertools import product
from pathlib import Path

import numpy as np

from vision.measurement_splits import check


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def crop_box(view, setup):
    """Return even raw-pixel bounds, prior to the clockwise portrait rotation."""
    if view not in ("behind", "trail"):
        raise ValueError("Expected a calibrated Behind or Trail movie")
    # Half-resolution sample centers correspond to a 2 x 2 sensor footprint.
    # Crop widths reflect nominal setup scale. No observed departure is used.
    side, tx, ty = (300, 108, 95) if view == "behind" else (384, 90, 114)
    x, y = setup
    if not (math.isfinite(x) and math.isfinite(y)):
        raise ValueError("Nonfinite setup")
    left = 2 * round((2 * x + 1 - (tx + 0.5) * side / 192) / 2)
    top = 2 * round((2 * y + 1 - (ty + 0.5) * side / 192) / 2)
    if not (0 <= left <= 1920 - side and 0 <= top <= 1080 - side):
        raise ValueError("Setup crop leaves the frame")
    return left, top, side


def clock(probe, expected):
    """Compare presentation timestamps with the acquisition clock, including gaps."""
    streams = probe["streams"]
    if len(streams) != 1 or (streams[0]["width"], streams[0]["height"]) != (1920, 1080):
        raise ValueError("Expected 1920 x 1080 encoded sensor pixels")
    pts = np.sort(np.array([float(p["pts_time"]) for p in probe["packets"]]))
    times = np.asarray(expected, dtype=np.float64)
    if (
        times.ndim != 1
        or len(times) < 2
        or times.shape != pts.shape
        or not np.all(np.diff(times) > 0)
        or not np.all(np.diff(pts) > 0)
    ):
        raise ValueError("Missing, duplicate or unordered camera timestamps")
    times = times - times[0]
    if not np.isfinite(times).all() or not np.allclose(
        times, pts - pts[0], rtol=0, atol=1.1e-6
    ):
        raise ValueError("Movie timestamps disagree with acquisition clock")
    return times


def decode(path, view, setup, expected):
    probe = json.loads(
        subprocess.check_output(
            [
                "ffprobe",
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height:packet=pts_time",
                "-of",
                "json",
                str(path),
            ]
        )
    )
    times = clock(probe, expected)
    x, y, width = crop_box(view, setup)
    filters = f"crop={width}:{width}:{x}:{y},scale=192:192:flags=area"
    if view == "behind":
        filters += ",transpose=clock"
    raw = subprocess.check_output(
        [
            "ffmpeg",
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-filter_threads",
            "1",
            "-threads",
            "1",
            "-noautorotate",
            "-i",
            str(path),
            "-map",
            "0:v:0",
            "-vf",
            filters,
            "-fps_mode",
            "passthrough",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "pipe:1",
        ]
    )
    if len(raw) != len(times) * 192 * 192 * 3:
        raise ValueError("Decoder dropped or inserted frames")
    return np.frombuffer(raw, dtype=np.uint8).reshape(len(times), 192, 192, 3), times


def lineage(rows, recipes):
    check(rows, require_hashes=True, holdout_session=True)
    lookup = {row["family_id"]: row for row in rows}
    if not rows or len(rows) != len(lookup) or len(lookup) != len(recipes):
        raise ValueError("Require one distinct movie per family")
    seen = set()
    names = set()
    for r in recipes:
        row = lookup.get(r["family"])
        name = r["file"]
        if (
            not row
            or r["family"] in seen
            or row["split"] != "dev"
            or row["modality"] != "phone"
            or row["view"] != r["view"]
        ):
            raise ValueError("Recipe does not match a unique phone development input")
        if not re.fullmatch(r"[a-f0-9]{24}\.npz", name) or name in names:
            raise ValueError("Expected a unique opaque file name")
        if digest(Path(r["path"])) != row["asset_sha256"]:
            raise ValueError("Original movie changed")
        crop_box(r["view"], r["setup"])
        seen.add(r["family"])
        names.add(name)
    return lookup


def prepare(root):
    rows = [
        json.loads(line) for line in (root / "source.jsonl").read_text().splitlines()
    ]
    recipes = json.loads((root / "recipe.json").read_text())
    lookup = lineage(rows, recipes)
    dest = root / "inputs"
    dest.mkdir(mode=0o700)
    crops = []
    summary = []
    for i, r in enumerate(recipes):
        pixels, times = decode(Path(r["path"]), r["view"], r["setup"], r["times"])
        target = dest / r["file"]
        with target.open("xb") as f:
            np.savez(f, pixels=pixels, times=times)
        h = digest(target)
        crops.append(
            dict(
                lookup[r["family"]],
                dataset="temporal-phone",
                variant="temporal-192",
                asset_sha256=h,
            )
        )
        summary.append(
            dict(
                file=target.name,
                sha256=h,
                view=r["view"],
                frames=len(times),
                gaps=int(np.count_nonzero(np.diff(times) > 1.5 / 240)),
                duration=float(times[-1]),
                box=crop_box(r["view"], r["setup"]),
            )
        )
        print(i + 1, r["view"], target.name, len(times), flush=True)
    checks = check(rows + crops, require_hashes=True, holdout_session=True)
    for name, content in {
        "inventory.jsonl": "".join(json.dumps(r) + "\n" for r in crops),
        "crop-check.json": json.dumps(checks, indent=2) + "\n",
        "diagnostics.json": json.dumps(summary, indent=2) + "\n",
    }.items():
        with (root / name).open("x") as f:
            f.write(content)


# These are coverage slots, never recorded or fictitious outcomes. A single
# physical attempt may fill several views only with synchronized cameras.
SCENARIOS = ("ground", "tee", "covered", "practice", "whiff", "setup")
VIEWS = ("behind", "trail", "lead")
ATTEMPT_FIELDS = (
    "slot",
    "event_id",
    "family_id",
    "view",
    "session_id",
    "participant_id",
    "venue_id",
    "day",
    "club",
    "tee_mm",
    "cover",
    "outcome",
    "triggered",
    "clip_sha256",
    "monitor_id",
    "contact_s",
    "clock_uncertainty_ms",
    "notes",
)
SESSION_FIELDS = (
    "session_id",
    "view",
    "app_build",
    "model_sha256",
    "unit",
    "fps",
    "scene",
    "light",
    "surface",
    "lens_cm",
    "idle_seconds",
    "false_idle_triggers",
)


def reserve(root, labels):
    """Create a prospective sampling frame and empty logs in a fresh directory."""
    if len(labels) != 39 or len(set(labels)) != 39:
        raise ValueError("Expected 39 unique picker labels")
    root.mkdir(mode=0o700)
    with (root / "slots.csv").open("x", encoding="utf-8", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["slot", "club", "scenario", "view"])
        for index, fields in enumerate(product(labels, SCENARIOS, VIEWS), 1):
            writer.writerow([f"slot-{index:03d}", *fields])
    for name, fields in (
        ("attempts.csv", ATTEMPT_FIELDS),
        ("sessions.csv", SESSION_FIELDS),
    ):
        with (root / name).open("x", encoding="utf-8", newline="") as f:
            csv.writer(f).writerow(fields)
    plan = dict(
        schema=1,
        split="test",
        status="uncollected",
        observed_at_reservation=0,
        slots_sha256=digest(root / "slots.csv"),
        views=VIEWS,
        scenarios=SCENARIOS,
        planned_view_slots=len(labels) * len(VIEWS) * len(SCENARIOS),
    )
    with (root / "reservation.json").open("x") as f:
        json.dump(plan, f, indent=2)
        f.write("\n")
    return plan


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument(
        "--reserve",
        action="store_true",
        help="Create a prospective field plan instead of decoding movies",
    )
    args = parser.parse_args()
    if args.reserve:
        from vision.tee_study import engine

        print(json.dumps(reserve(args.root, engine(None)), indent=2))
    else:
        prepare(args.root)
