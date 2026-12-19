"""Validate and encode the three synchronized RTX passes for the shared iron."""

import argparse
import json
from pathlib import Path

from .omni_pair import BG, FG, MINT, SUB, text
from .omni_swing_capture import VIEWS, frame_name, ticks
from .omni_swing_movies import _individual, _video


def validate(folder, rig, venues, views, keys):
    data = json.loads((folder / "complete.json").read_text())
    if (
        data["rig_id"] != rig
        or data["renderer"] != "PathTracing"
        or data["probe"]
        or data["fps"] != 30
        or data["spp"] != 12
        or len(data["scenes"]) != len(venues)
        or sorted(s["venue"] for s in data["scenes"]) != sorted(venues)
    ):
        raise ValueError(f"Unexpected renderer, scene or rig in {folder}")
    for s in data["scenes"]:
        if sorted(s["views"]) != sorted(views) or s["ticks"] != keys:
            raise ValueError(f"Missing frames or views in {folder}")
        for view in views:
            frames = folder / (s["venue"] + "-" + view)
            if {p.name for p in frames.glob("*.png")} != {frame_name(k) for k in keys}:
                raise ValueError(f"Incomplete frame sequence in {frames}")


def _frame(src, view, tick):
    from PIL import Image

    with Image.open(src / ("Fairway-" + view) / frame_name(tick)) as image:
        return image.convert("RGB")


def _swing(strike, arc, tick):
    """Keep the whole golfer in frame next to the two app close-ups."""
    from PIL import Image, ImageDraw

    frame = Image.new("RGB", (960, 540), BG)
    for name, pos, size in [
        ("Behind", (0, 0), (304, 540)),
        ("Trail", (312, 0), (472, 266)),
        ("Lead", (312, 274), (472, 266)),
    ]:
        frame.paste(
            _frame(strike, name, tick).resize(size, Image.Resampling.LANCZOS), pos
        )
    draw = ImageDraw.Draw(frame)
    delivery = arc["delivery"]
    text(draw, (803, 35), "AT IMPACT", 17, MINT, "bold")
    for row, (title, key, unit) in enumerate(
        [
            ("Club speed", "club_speed_mps", " m/s"),
            ("Attack angle", "attack_deg", "°"),
            ("Club path", "path_deg", "°"),
            ("Face angle", "face_deg", "°"),
            ("Dynamic loft", "dynamic_loft_deg", "°"),
        ]
    ):
        top = 91 + row * 92
        text(draw, (803, top), title, 16, SUB)
        text(draw, (803, top + 31), f"{delivery[key]:.2f}{unit}", 22, FG, "demi")
    return frame


def _stages(strike, flight, arc):
    for t in ticks():
        yield (
            _swing(strike, arc, t),
            "01    SEVEN-IRON",
            "Behind   /   Trail   /   Lead",
            t,
        )
    keys = ticks(detail=True)
    for t in keys:
        if 322 <= t <= 452:
            speed = "1/64" if t < 329 else ("1/8" if t < 356 else "1")
            yield (
                _frame(strike, "Detail", t),
                "02    CONTACT",
                f"Club and turf   /   {speed}×",
                t,
            )
    for t in flight_keys(arc):
        clock = (t - arc["impact"]) / arc["fps"]
        if clock < arc["summary"]["hang_s"]:
            label = "03    FLIGHT"
        elif clock < arc["ground"]["contacts"][-1]["t"]:
            label = "04    BOUNCE"
        else:
            label = "05    RUNOUT"
        img = _frame(flight, "Follow", t)
        yield img, label, f"{arc['positions_m'][t][2]:.2f} m above launch", t
    for _ in range(24):
        yield img, "06    REST", f"{arc['summary']['total_yd']:.1f} yd total", t


def master(strike, flight, arc):
    from PIL import Image, ImageDraw

    for img, label, detail, t in _stages(strike, flight, arc):
        frame = Image.new("RGB", (960, 604), BG)
        frame.paste(img, (0, 0))
        d = ImageDraw.Draw(frame)
        text(d, (22, 571), label, 18, MINT, "bold")
        text(d, (243, 571), detail, 19, FG)
        dt = (t - arc["impact"]) / arc["fps"]
        dt = f"{dt * 1000:+.2f} ms" if label.startswith("02") else f"{dt:+.2f} s"
        text(d, (936, 571), dt, 20, FG, "demi", "rm")
        yield frame


def flight_keys(arc):
    end = len(arc["positions_m"]) - 1
    return sorted(set(range(arc["impact"], end, 8)) | {end})


def encode(scenes, source, out, passes):
    rig = json.loads((scenes / "venues.json").read_text())["rig_id"]
    arc = json.loads((scenes / "physics.json").read_text())
    strike, flight = source / "divot", source / "flight"
    out.mkdir(exist_ok=True, parents=True)
    if "flight" in passes:
        keys = flight_keys(arc)
        validate(flight, rig, ["Fairway"], ["Follow"], keys)
        _video(
            out / "Flight.mp4", (960, 540), (_frame(flight, "Follow", t) for t in keys)
        )
        _frame(flight, "Follow", keys[len(keys) // 4]).save(
            out / "Flight.jpg", quality=95
        )
    if "divot" in passes:
        keys = ticks(detail=True)
        validate(strike, rig, ["Fairway"], [*VIEWS, "Detail"], keys)
        _video(
            out / "Divot.mp4",
            (960, 540),
            (_frame(strike, "Detail", t) for t in keys if 322 <= t <= 452),
        )
        _frame(strike, "Detail", 325).save(out / "Divot.jpg", quality=95)
    if "mats" in passes:
        validate(source / "mats", rig, ["Home", "Bay", "Range"], VIEWS, ticks())
    for name in ["Fairway", "Home", "Bay", "Range"]:
        group = "divot" if name == "Fairway" else "mats"
        if group not in passes:
            continue
        for v in VIEWS:
            stem = name + "-" + v
            size = (540, 960) if v == "Behind" else (960, 540)
            _video(out / (stem + ".mp4"), size, _individual(source / group, stem))
    if "master" in passes:
        validate(flight, rig, ["Fairway"], ["Follow"], flight_keys(arc))
        validate(strike, rig, ["Fairway"], [*VIEWS, "Detail"], ticks(detail=True))
        _video(out / "Review.mp4", (960, 604), master(strike, flight, arc))
        _frame(strike, "Detail", 325).save(out / "Review.jpg", quality=95)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ["scenes", "source", "out"]:
        p.add_argument(name, type=Path)
    p.add_argument("--passes", nargs="+", default=["flight", "divot", "mats", "master"])
    args = p.parse_args()
    encode(args.scenes, args.source, args.out, args.passes)
