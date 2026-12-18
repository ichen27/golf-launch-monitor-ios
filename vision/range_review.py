"""Package the offline range inspector for one private camera sweep.

python -m vision.range_review STUDY NEW_FOLDER
Place the separate Study.zip and Range.jpg downloads beside index.html.
"""

import argparse
import csv
import json
import math
import shutil
import subprocess
from pathlib import Path

from .range_camera import FPS, FRAMES, LIGHTS, MODES

POSE_FIELDS = (
    "ball_u_px",
    "ball_v_px",
    "ball_diameter_paraxial_px",
    "clubhead_u_px",
    "clubhead_v_px",
    "butt_u_px",
    "butt_v_px",
    "hosel_u_px",
    "hosel_v_px",
    "clubhead_speed_mps",
    "ball_speed_mps",
)
PHOTO_FIELDS = ("diameter_px", "edge_width_px", "setup_count", "flight_count")


def _read(path):
    with path.open(newline="", encoding="utf-8") as f:
        return list(csv.DictReader(f))


def payload(root):
    """Embed only the displayed numeric summaries. Leave original media private."""
    names = [f"{light}-{mode}" for light in LIGHTS for mode in MODES]
    rows = _read(root / "answers" / "labels.csv")
    if len(rows) != FRAMES or any(
        int(row["frame"]) != i
        or int(row["sample"]) != -1
        or not math.isclose(float(row["t_s"]), (i - FRAMES // 2) / FPS, abs_tol=1e-7)
        for i, row in enumerate(rows)
    ):
        raise ValueError("Expected ordered centre poses at 240 Hz about frame 12")
    poses = [{k: float(r[k]) for k in POSE_FIELDS} for r in rows]
    metrics = {}
    for row in _read(root / "comparison" / "metrics.csv"):
        name = row["condition"]
        if name in metrics:
            raise ValueError("Duplicate condition in metrics")
        metrics[name] = {k: float(row[k]) if row[k] else None for k in PHOTO_FIELDS}
    if set(metrics) != {*names, "iPhone"}:
        raise ValueError("Expected the phone and all lighting and shutter combinations")
    reference = json.loads(
        (root / "comparison" / "metrics.json").read_text(encoding="utf-8")
    )
    if reference["hero"] not in names:
        raise ValueError("Unknown condition in reference clip")
    shutter = json.loads((root / "plan.json").read_text())["shutter"]
    exposure = {mode: shutter[mode]["exposure_s"] * 1000 for mode in MODES}
    return dict(
        names=names,
        poses=poses,
        metrics=metrics,
        hero=reference["hero"],
        exposure=exposure,
        readout=1000 * shutter["rolling"]["readout_s"],
    )


def _strips(clip, dest, name):
    """Decode five frames per strip so scrubbing never depends on browser seeking."""
    info = json.loads(
        subprocess.check_output(
            [
                "ffprobe",
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height,nb_frames,avg_frame_rate",
                "-of",
                "json",
                str(clip),
            ]
        )
    )["streams"][0]
    if (
        info["width"],
        info["height"],
        int(info["nb_frames"]),
        info["avg_frame_rate"],
    ) != (960, 540, FRAMES, f"{FPS}/1"):
        raise ValueError(f"Unexpected dimensions or clock for {name}")
    subprocess.run(
        [
            "ffmpeg",
            "-nostdin",
            "-v",
            "error",
            "-threads",
            "1",
            "-i",
            str(clip),
            "-an",
            "-filter_threads",
            "1",
            "-vf",
            "format=yuvj420p,tile=1x5",
            "-threads",
            "1",
            "-fps_mode",
            "passthrough",
            "-q:v",
            "2",
            "-start_number",
            "0",
            str(dest / f"{name}-%d.jpg"),
        ],
        check=True,
    )
    if not all((dest / f"{name}-{i}.jpg").is_file() for i in range(5)):
        raise ValueError(f"Missing preview strip for {name}")


def contact_sheet(root, output, data):
    """Place the same pixel window beside the full camera for each daylight."""
    from PIL import Image, ImageDraw

    from .omni_pair import BG, FG, MINT, SKY, SUB, text
    from .range_reference import _clip

    rows = _read(root / "comparison" / "metrics.csv")
    visible = {r["condition"]: r["impact_area_ratio"] for r in rows}
    sheet = Image.new("RGB", (1800, 1380), BG)
    ink = ImageDraw.Draw(sheet)
    text(ink, (36, 47), "7-iron   /   At contact", 42, FG, "bold")
    text(
        ink,
        (1764, 47),
        "ONE STRIKE     /     240 FPS     /     FRAME 12",
        22,
        MINT,
        "demi",
        "rm",
    )
    text(
        ink,
        (36, 103),
        "Rows change the sunlight. Columns change the shutter. Each percentage compares the visible orange area at contact with the resting ball.",
        24,
        SUB,
    )
    text(ink, (36, 167), "Baseline view", 25, FG, "demi")
    order = ("short", "baseline", "long", "rolling")
    for i, mode in enumerate(order):
        x = 430 + 336 * i
        text(
            ink, (x, 167), mode.title(), 25, MINT if mode == "baseline" else FG, "demi"
        )
        text(
            ink,
            (x + 318, 167),
            f"{data['exposure'][mode]:.4g} ms",
            22,
            SUB,
            "normal",
            "rm",
        )
    for j, light in enumerate(LIGHTS):
        y = 198 + j * 222
        for i, mode in enumerate(order):
            name = f"{light}-{mode}"
            frame = Image.fromarray(_clip(root / "conditions" / name / "clip.mp4")[12])
            if mode == "baseline":
                sheet.paste(frame.resize((368, 207), Image.Resampling.LANCZOS), (36, y))
                ink.rectangle((36, y, 186, y + 36), fill=BG)
                text(ink, (44, y + 17), light.title(), 21, SKY, "demi")
            x = 430 + 336 * i
            patch = frame.crop((484, 376, 590, 445))
            sheet.paste(patch.resize((318, 207), Image.Resampling.LANCZOS), (x, y))
            value = visible[name]
            ink.rectangle((x + 244, y + 166, x + 317, y + 206), fill=BG)
            text(
                ink,
                (x + 281, y + 186),
                f"{float(value):.0%}" if value else "—",
                22,
                FG,
                "demi",
                "mm",
            )
    pct = visible["iPhone"]
    phone = f"{float(pct):.0%}" if pct else "unmeasured"
    text(
        ink,
        (36, 1336),
        f"Indoor iPhone reference    /    {phone} at estimated contact in a different swing",
        23,
        SKY,
        "demi",
    )
    text(
        ink,
        (1764, 1336),
        "3× crops    /    Rolling readout simulated",
        22,
        SUB,
        "normal",
        "rm",
    )
    sheet.save(output / "Grid.jpg", quality=96, subsampling=0)


def export(root, output):
    data = payload(root)
    template = Path(__file__).with_suffix(".html").read_text(encoding="utf-8")
    html = template.replace(
        "__RANGE_DATA__", json.dumps(data, allow_nan=False, separators=(",", ":"))
    )
    output.mkdir(parents=True, exist_ok=False)
    clips, frames = output / "clips", output / "frames"
    clips.mkdir()
    frames.mkdir()
    for name in data["names"]:
        clip = clips / f"{name}.mp4"
        shutil.copyfile(root / "conditions" / name / "clip.mp4", clip)
        _strips(clip, frames, name)
    for folder, name in (("comparison", "Reference.mp4"), ("answers", "Overlay.mp4")):
        shutil.copyfile(root / folder / name, output / name)
    contact_sheet(root, output, data)
    if (root / "Swing.mp4").is_file():
        shutil.copyfile(root / "Swing.mp4", output / "Swing.mp4")
        html = html.replace('href="Range.jpg">Wide view', 'href="Swing.mp4">Full swing')
    (output / "index.html").write_text(html, encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    export(args.root, args.output)
