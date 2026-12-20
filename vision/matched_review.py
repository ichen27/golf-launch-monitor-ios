"""Build a private offline review of the four matched range scenes.

python -m vision.matched_review STUDY NEW_FOLDER
Keep the exported directory private. Add Study.zip beside index.html separately.
"""

import argparse
import json
import math
import re
import shutil
import subprocess
from fractions import Fraction
from pathlib import Path

WIDTHS = {"daylight": 540, "overcast": 540, "olive": 720, "dusk": 720}
HEIGHT = 960
STRIP = 4
CLOCKS = {"Phone": (30, 61), "Render": (30, 61), "Fast": (240, 25)}


def _number(value, maximum, *, optional=False):
    if value is None and optional:
        return None
    if (
        not isinstance(value, (float, int))
        or isinstance(value, bool)
        or not math.isfinite(value)
        or not 0 <= value <= maximum
    ):
        raise ValueError("Invalid numeric field in scene metrics")
    return value


def scene(style, row):
    """Allow only display fields. Exclude paths, ancillary IDs and source metadata."""
    width = WIDTHS[style]
    if row["style"] != style or not re.fullmatch(r"[a-zA-Z0-9]{8}", row["reference"]):
        raise ValueError("Unexpected recording or scene")
    data = dict(
        style=style,
        reference=row["reference"],
        marker_s=_number(row["marker_s"], 86400),
        offset_px=_number(row["offset_px"], math.hypot(HEIGHT, width), optional=True),
        width=width,
    )
    if "foot_rmse_px" in row:
        data["foot_rmse_px"] = _number(row["foot_rmse_px"], math.hypot(HEIGHT, width))
    for view in ("phone", "render"):
        sample = row[view]
        data[view] = dict(
            u=_number(sample["u"], width - 1),
            v=_number(sample["v"], HEIGHT - 1),
            diameter_px=_number(sample["diameter_px"], width, optional=True),
            luma=_number(sample["luma"], 255, optional=True),
        )
        if "coverage" in sample or "observations" in sample:
            hits, total = sample.get("coverage"), sample.get("observations")
            if (
                type(hits) is not int
                or type(total) is not int
                or not (0 <= hits <= total and total > 0)
            ):
                raise ValueError("Invalid sample coverage")
            data[view].update(coverage=hits, observations=total)
    return data


def check_clip(info, width, fps, count):
    """The phone comparison clock is nominal, independent of the model burst."""
    if (
        (info["width"], info["height"], int(info["nb_frames"]))
        != (width, HEIGHT, count)
        or not math.isclose(float(Fraction(info["avg_frame_rate"])), fps, rel_tol=0.002)
        or any(d.get("rotation", 0) for d in info.get("side_data_list", []))
    ):
        raise ValueError(
            f"Expected {count} upright {width}×{HEIGHT} frames at {fps} fps"
        )


def _strips(target, name, width):
    # Store at most four frames per JPEG to stay below 4096 px. Use explicit
    # presentation order so the last incomplete strip cannot shift the clock.
    clip = target / (name + ".mp4")
    info = json.loads(
        subprocess.check_output(
            [
                "ffprobe",
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height,nb_frames,avg_frame_rate:stream_side_data=rotation",
                "-of",
                "json",
                str(clip),
            ]
        )
    )["streams"][0]
    fps, count = CLOCKS[name]
    check_clip(info, width, fps, count)
    strips = target / "frames"
    subprocess.run(
        [
            "ffmpeg",
            "-v",
            "error",
            "-nostdin",
            "-threads",
            "1",
            "-i",
            str(clip),
            "-an",
            "-filter_threads",
            "1",
            "-vf",
            f"format=yuvj420p,tile=1x{STRIP}",
            "-threads",
            "1",
            "-fps_mode",
            "passthrough",
            "-q:v",
            "2",
            "-start_number",
            "0",
            str(strips / (name + "-%d.jpg")),
        ],
        check=True,
    )
    for i in range(math.ceil(count / STRIP)):
        if not (strips / f"{name}-{i}.jpg").stat().st_size:
            raise ValueError("Empty preview strip")


def export(study, output):
    """Create a static, offline copy containing the private reference clips."""
    cases = [
        scene(
            key, json.loads((study / key / "metrics.json").read_text(encoding="utf-8"))
        )
        for key in WIDTHS
    ]
    output.mkdir(parents=True, exist_ok=False)
    for item in cases:
        key = item["style"]
        target = output / key
        (target / "frames").mkdir(parents=True)
        for name in [*(k + ".mp4" for k in CLOCKS), "Pair.mp4", "Impact.jpg"]:
            shutil.copyfile(study / key / name, target / name)
        (target / "metrics.json").write_text(
            json.dumps(item, indent=2, allow_nan=False), encoding="utf-8"
        )
        for name in CLOCKS:
            _strips(target, name, item["width"])
    template = Path(__file__).with_suffix(".html").read_text(encoding="utf-8")
    data = json.dumps(cases, allow_nan=False, separators=(",", ":"))
    (output / "index.html").write_text(
        template.replace("__MATCHED_CASES__", data), encoding="utf-8"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("study", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    export(args.study, args.output)
