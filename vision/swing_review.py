"""Composite calibrated, key-indexed RTX views of the 7-iron study.

python -m vision.swing_review Study full Swing.mp4
python -m vision.swing_review Study proof Top.png --still 251 --views angle line

Timing is relative to the model's strike. The clock uses USD time even when
the movie holds a pose. Analysis graphics are kept out of the source images.
"""

import argparse
import json
import subprocess
from functools import lru_cache
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont

from vision.swing_orbit import measures, phases, unit
from vision.swing_stage import project
from vision.video_club_validate import fk, rigid
from vision.video_swing_rig import _NAMES

SIZE = 800
HEADER = 112
FRAME = (2 * SIZE, 1136)
RATE = 60
DARK = "#0D161F"
EDGE = "#2A3C4B"
WHITE = "#F3F8FE"
LABEL = "#B3C6D5"
MINT = "#65F5CE"
BLUE = "#99D4FF"
GOLD = "#FFC278"
VIEWS = {"front": "Face on", "line": "Down the line", "angle": "Three-quarter"}
METRICS = (
    ("Shoulder turn", "shoulders_deg", BLUE),
    ("Pelvis turn", "pelvis_deg", BLUE),
    ("Hip shift", "shift_cm", BLUE),
    ("Spine lean", "spine_deg", WHITE),
    ("Lead elbow", "lead_deg", BLUE),
    ("Trail elbow", "trail_deg", BLUE),
    ("Shaft angle", "shaft_deg", MINT),
    ("Plane offset", "plane_cm", GOLD),
)
# Exact event names are reserved for the held poses. Keep the intervals stable
# across single-frame milestones to avoid flashing text on the approach.
INTERVALS = (
    "Takeaway",
    "Backswing",
    "Backswing",
    "Transition",
    "Downswing",
    "Delivery",
    "Release",
    "Follow-through",
    "Follow-through",
)
HOLDS = {
    0: ("Address", 0.75),
    3: ("Top of backswing", 0.95),
    6: ("Impact", 1.4),
    9: ("Finish", 1.0),
}


def playback(keys, events, fps):
    """Return (USD key, number of 60 Hz frames) in capture order."""
    if not keys or any(type(k) is not int for k in keys) or keys != sorted(set(keys)):
        raise ValueError("Expected increasing capture keys")
    if not set(events).issubset(keys) or keys[0] != events[0] or keys[-1] != events[-1]:
        raise ValueError(
            "Capture must include all ten positions from address to finish"
        )
    radius = max(1, round(fps * 0.08))
    if not set(range(events[6] - radius, events[6] + radius + 1)).issubset(keys):
        raise ValueError("Missing full-rate capture near impact")
    holds = {events[i]: round(seconds * RATE) for i, (_, seconds) in HOLDS.items()}
    return [(k, holds.get(k, 2)) for k in keys]


def read(study):
    """Measure the composed take, including every intermediate clubface sample."""
    from pxr import Usd, UsdGeom

    def config(stem):
        return json.loads((study / (stem + ".json")).read_text())

    capture = config("capture")
    shot = config("shot")
    stage = Usd.Stage.Open(str(study / "animated/Iron.usdc"))
    fps = stage.GetTimeCodesPerSecond()
    n = int(stage.GetEndTimeCode()) + 1
    events = phases(config("events"), n)
    if (
        stage.GetStartTimeCode() != 0
        or stage.GetEndTimeCode() != n - 1
        or UsdGeom.GetStageMetersPerUnit(stage) != 1
        or UsdGeom.GetStageUpAxis(stage) != "Y"
        or fps != shot["fps"]
        or events[6] != shot["impact"]
        or events[3] != shot["top"]
    ):
        raise ValueError("Study units or timing disagree with the shot")
    keys = list(range(n))
    names, _, _, body, *_ = fk(stage, "/Golfer", "ClubAnimation", keys)
    if tuple(names) != tuple(_NAMES):
        raise ValueError("Unexpected skeleton")
    joint = body[:, :, 3, :3]
    equipment = UsdGeom.Xformable(stage.GetPrimAtPath("/Equipment"))
    matrices = np.array([equipment.GetLocalTransformation(k) for k in keys])
    rigid(matrices)
    grip = matrices[:, 3, :3]
    shaft = matrices[:, 2, :3]

    def mesh(name):
        return np.asarray(
            UsdGeom.Mesh.Get(stage, "/Equipment/" + name).GetPointsAttr().Get(), float
        )

    head = mesh("Head/Grooves").mean(0) @ matrices[:, :3, :3] + grip
    butt = grip + shaft * mesh("Shaft/Butt")[:, 2].max()
    hosel = grip + shaft * mesh("Shaft/Hosel")[:, 2].min()
    guide = measures(joint, shaft, head, events[0], events[6])
    return dict(
        capture=capture,
        events=events,
        fps=fps,
        joint=joint,
        club=np.stack((butt, grip, hosel, head), axis=1),
        guide=guide,
    )


def display(name, value):
    """Match the orbit viewer's signs and suppress negative zero."""
    value = round(float(value), 1)
    signed = name in ("shoulders_deg", "pelvis_deg", "plane_cm", "shift_cm")
    prefix = "−" if value < 0 else "+" if signed and value > 0 else ""
    return prefix + f"{abs(value):.1f}" + (" cm" if name.endswith("_cm") else "°")


@lru_cache(None)
def font(size, bold=False):
    # Prefer system faces. Never redistribute a host's font files.
    mac = Path("/System/Library/Fonts/Avenir Next.ttc")
    if mac.exists():
        return ImageFont.truetype(str(mac), size, index=2 if bold else 5)
    try:
        return ImageFont.truetype(
            "DejaVuSans-Bold.ttf" if bold else "DejaVuSans.ttf", size
        )
    except OSError:
        return ImageFont.load_default(size=size)


def label(draw, xy, text, size, color=WHITE, bold=False, anchor="mm"):
    draw.text(xy, text, font=font(size, bold), fill=color, anchor=anchor)


def line(draw, points, color, width=1):
    draw.line(
        [tuple(p) for p in np.asarray(points).round().astype(int)],
        fill=color,
        width=width,
        joint="curve",
    )


def dash(draw, ends, color, width, dash, gap):
    a, b = np.asarray(ends, float)
    length = np.linalg.norm(b - a)
    if length < 1e-5:
        return
    axis = (b - a) / length
    for x in np.arange(0, length, dash + gap):
        line(draw, [a + x * axis, a + min(length, x + dash) * axis], color, width)


def dot(draw, point, radius, color, edge=None, border=1):
    x, y = np.rint(point).astype(int)
    draw.ellipse(
        (x - radius, y - radius, x + radius, y + radius),
        fill=color,
        outline=edge,
        width=border,
    )


def plane(guide):
    """Return a target-parallel surface through the head at impact, in metres."""
    origin = np.array(guide["origin"])
    _, y, z = guide["normal"]
    rise = np.array([0, z, -y])
    base = origin - rise * origin[1] / z
    top = base + rise * 2.22 / z
    return np.array([base, top])


def _reference(draw, guide, view, mode, scale):
    if mode == "front":
        return
    bounds = plane(guide)

    def uv(p):
        return project(p, view, SIZE) * scale

    if mode == "angle":
        across = np.array([1.40, 0, 0])
        points = uv(np.vstack((bounds - across, (bounds + across)[::-1])))
        draw.polygon([tuple(p) for p in points], GOLD + "18")
        for i in np.linspace(-0.8, 0.8, 9):
            line(draw, uv(bounds + i * across), GOLD + "25", scale)
        for t in np.linspace(0.125, 0.875, 7):
            mid = bounds[0] * (1 - t) + bounds[1] * t
            line(draw, uv([mid - across, mid + across]), GOLD + "25", scale)
        line(draw, np.vstack((points, points[0])), GOLD + "AA", scale + 1)
    else:
        # Centre section of the 3D surface at the strike. Draw the inclination
        # from ground in the same X section, also through the camera projection.
        angle = np.deg2rad(guide["angle"])
        arc = np.linspace(0, angle, 54)
        xyz = bounds[0] + 0.22 * np.column_stack(
            (np.zeros_like(arc), np.sin(arc), -np.cos(arc))
        )
        line(draw, uv(bounds), GOLD + "EA", 2 * scale)
        line(draw, uv([bounds[0], bounds[0] - [0, 0, 0.49]]), GOLD + "E8", scale + 1)
        line(draw, uv(xyz), GOLD, scale + 1)


def graphics(data, mode, key, scale=2):
    """Transparent supersampled film layer. No blur or bleed onto the RTX plate."""
    view = data["capture"]["views"][mode]

    def uv(p):
        return project(p, view, SIZE) * scale

    def segment(points, color, w, dark="#06182790"):
        if dark:
            line(draw, points, dark, round((w + 1.7) * scale))
        line(draw, points, color, round(w * scale))

    layer = Image.new("RGBA", (SIZE * scale,) * 2)
    draw = ImageDraw.Draw(layer)
    _reference(draw, data["guide"], view, mode, scale)
    joint = data["joint"]
    j = uv(joint[key])
    start = data["events"][0]
    club = data["club"]
    path = uv(club[start : key + 1, 3])
    if len(path) > 1:
        segment(path, MINT + "DC", 2.4, "#092A2F99")
        count = max(2, round(0.05 * data["fps"]))
        line(draw, path[-count:], "#CBFFEE", 3 * scale)
    if mode != "front":
        signed = data["guide"]["series"]["plane_cm"][key] * 0.01
        normal = np.array(data["guide"]["normal"])
        foot = uv(club[key, 3] - signed * normal)
        if np.linalg.norm(foot - path[-1]) > 13 * scale:
            dash(draw, [path[-1], foot], GOLD, scale + 1, 4 * scale, 3 * scale)
            dot(draw, foot, 3 * scale, GOLD, DARK, scale)

    # The original setup axis is fixed, the spine segment follows the model.
    hip = joint[start, 0]
    axis = unit(joint[start, [6, 10]].mean(0) - hip)
    fixed = uv([hip - 0.23 * axis, hip + 0.98 * axis])
    dash(draw, fixed, "#0A1B2E99", 4 * scale, 7 * scale, 5 * scale)
    dash(draw, fixed, WHITE + "E8", 2 * scale, 7 * scale, 5 * scale)
    for ids in [[17, 18, 19], [13, 14, 15], [10, 11, 12], [6, 7, 8]]:
        segment(j[ids], BLUE + "E8", 1.9)
    for ids in [[6, 10], [13, 17]]:
        segment(j[ids], BLUE, 3.7)
    segment([j[0], uv(joint[key, [6, 10]].mean(0))], WHITE, 2.5)
    for i in (4, 6, 7, 8, 10, 11, 12, 13, 14, 15, 17, 18, 19, 0):
        dot(draw, j[i], round(4.2 * scale), WHITE if i in (0, 4) else BLUE, DARK, scale)
    tool = uv(club[key])
    segment(tool, "#CDFDF3", 2.4)
    for p in tool[:3]:
        dot(draw, p, 3 * scale, MINT, DARK, scale)
    dot(draw, path[-1], 9 * scale, "#0A2A2DE8", MINT, 2 * scale)
    dot(draw, path[-1], 4 * scale, MINT)
    return layer.resize((SIZE, SIZE), Image.Resampling.LANCZOS)


def _header(draw, data, key):
    events = data["events"]
    position = np.interp(key, events, np.arange(10))
    stage = int(position)
    phase = (
        HOLDS[stage][0]
        if stage in HOLDS and key == events[stage]
        else INTERVALS[min(stage, 8)]
    )
    label(
        draw,
        (34, 30),
        "DIMPLE    /    7-IRON    /    RIGHT-HANDED",
        17,
        MINT,
        True,
        "lm",
    )
    label(draw, (32, 72), phase, 40, WHITE, True, "lm")
    label(draw, (1565, 30), "TIME FROM IMPACT", 17, LABEL, True, "rm")
    ms = round((key - events[6]) * 1000 / data["fps"])
    sign = "−" if ms < 0 else "+" if ms > 0 else ""
    label(draw, (1566, 72), sign + str(abs(ms)) + " ms", 38, WHITE, True, "rm")
    x = np.linspace(529, 1177, 10)
    pos = x[0] + (x[1] - x[0]) * position
    y = 70
    draw.line((x[0], y, x[-1], y), fill=EDGE, width=3)
    draw.line((x[0], y, pos, y), fill=MINT, width=3)
    for i, p in enumerate(x):
        color = MINT if i <= stage else LABEL
        label(draw, (p, 35), f"P{i + 1}", 18, color, i == stage)
        dot(draw, [p, y], 5, MINT if i <= stage else "#566F82")
    dot(draw, [pos, y], 10, DARK, MINT, 2)
    dot(draw, [pos, y], 5, MINT)


def _footer(draw, data, key):
    y = HEADER + SIZE + 32
    plane_angle = data["guide"]["angle"]
    legend = (
        (37, "Clubhead path", MINT),
        (326, "Body joints", BLUE),
        (587, "Spine", WHITE),
        (797, "Setup axis", WHITE),
        (1065, f"Impact plane   {plane_angle:.1f}°", GOLD),
    )
    for i, (x, text, color) in enumerate(legend):
        points = [(x, y), (x + 39, y)]
        if i == 3:
            dash(draw, points, color, 2, 6, 5)
        else:
            line(draw, points, color, 3)
            if i < 2:
                dot(draw, (x + 20, y), 6, color, DARK, 1)
        label(draw, (x + 53, y), text, 21, WHITE, False, "lm")
    label(draw, (1565, y), "3D MODEL", 16, LABEL, True, "rm")
    draw.line((32, 977, 1568, 977), fill=EDGE, width=1)
    for i, (text, name, color) in enumerate(METRICS):
        x = 100 + i * 200
        if i:
            draw.line((x - 100, 999, x - 100, 1108), fill=EDGE, width=1)
        values = data["guide"]["series"][name]
        label(draw, (x, 1009), text, 21, LABEL)
        label(draw, (x, 1052), display(name, values[key]), 34, color, True)
        # Tiny motion histories put each value in context. Use the same 3D
        # samples and horizontal time axis for every strip, independent of holds.
        spark = Image.new("RGBA", (300, 78))
        sd = ImageDraw.Draw(spark)
        times = np.linspace(10, 290, len(values))
        trace = np.column_stack(
            (times, 63 - 48 * (values - values.min()) / max(0.01, np.ptp(values)))
        )
        line(sd, trace, color + "59", 3)
        line(sd, trace[: key + 1], color + "C9", 3)
        dot(sd, trace[key], 8, color)
        scaled = spark.resize((150, 39), Image.Resampling.LANCZOS)
        draw.bitmap((x - 75, 1077), scaled.getchannel("A"), fill=color)


def compose(data, source, views, key):
    result = Image.new("RGB", FRAME, DARK)
    draw = ImageDraw.Draw(result)
    _header(draw, data, key)
    _footer(draw, data, key)
    for i, mode in enumerate(views):
        with Image.open(source / mode / f"{key:04d}.png") as plate:
            if plate.width != plate.height:
                raise ValueError("Expected square RTX plates")
            rgb = plate.convert("RGB")
        if rgb.width != SIZE:
            rgb = rgb.resize((SIZE, SIZE), Image.Resampling.LANCZOS)
        layer = graphics(data, mode, key)
        rgb.paste(layer, mask=layer)
        local = ImageDraw.Draw(rgb, "RGBA")
        label(local, (30, 33), VIEWS[mode], 23, WHITE, True, "lm")
        if mode == "line":
            guide = data["guide"]
            foot = project(plane(guide)[0], data["capture"]["views"][mode], SIZE)
            xy = tuple(foot + [-75, 27])
            label(local, xy, f"{guide['angle']:.1f}°", 22, GOLD, True)
        result.paste(rgb, (i * SIZE, HEADER))
    draw.line((SIZE - 1, HEADER, SIZE - 1, HEADER + SIZE - 1), fill=DARK, width=3)
    return result


def render(study, source, output, views=("front", "line"), still=None):
    data = read(study)
    capture = data["capture"]
    if (
        len(views) != 2
        or views[0] == views[1]
        or not set(views) <= set(capture["views"])
    ):
        raise ValueError("Choose two distinct captured views")
    report = source / "complete.json"
    if report.exists():
        logged = json.loads(report.read_text())
        if logged["fps"] != data["fps"] or any(
            logged["views"].get(mode) != capture["views"][mode] for mode in views
        ):
            raise ValueError("Camera or timebase mismatch between capture and model")
    if still is not None:
        if still not in capture["keys"] or output.suffix.lower() != ".png":
            raise ValueError("Use a captured USD key and a PNG path")
        if output.resolve() in {
            (source / view / f"{still:04d}.png").resolve() for view in capture["views"]
        }:
            raise ValueError("Keep the analysis separate from the source frame")
        compose(data, source, views, still).save(output)
        return
    if output.suffix.lower() != ".mp4":
        raise ValueError("Expected an MP4 output path")
    if output.exists():
        raise FileExistsError(output)
    plan = playback(capture["keys"], data["events"], data["fps"])
    for k, _ in plan:
        for view in views:
            plate = source / view / f"{k:04d}.png"
            if not plate.is_file():
                raise FileNotFoundError(plate)
    command = [
        "ffmpeg",
        "-loglevel",
        "error",
        "-n",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-s",
        f"{FRAME[0]}x{FRAME[1]}",
        "-r",
        str(RATE),
        "-i",
        "pipe:0",
        "-an",
        "-c:v",
        "libx264",
        "-threads",
        "3",
        "-preset",
        "fast",
        "-crf",
        "15",
        "-pix_fmt",
        "yuv420p",
        "-movflags",
        "+faststart",
        str(output),
    ]
    with subprocess.Popen(command, stdin=subprocess.PIPE) as proc:
        for key, repeats in plan:
            frame = compose(data, source, views, key).tobytes()
            for _ in range(repeats):
                proc.stdin.write(frame)
        proc.stdin.close()
        if proc.wait():
            raise subprocess.CalledProcessError(proc.returncode, command)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("study", "source", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--views", nargs=2, choices=VIEWS, default=("front", "line"))
    parser.add_argument(
        "--still", type=int, help="USD key, e.g. 324 for a strike still"
    )
    args = parser.parse_args()
    render(**vars(args))


if __name__ == "__main__":
    main()
