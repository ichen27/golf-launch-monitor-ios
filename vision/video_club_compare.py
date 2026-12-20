"""Offline comparison of the original frame and its corresponding rendered key."""

import argparse
import csv
import json
import re
import subprocess
import tempfile
from fractions import Fraction
from functools import lru_cache
from pathlib import Path

W, H, D = 1920, 1080, 890
L, R, TOP = 56, 974, 95
BG = (12, 18, 26)
MUTED = (159, 180, 198)
LIGHT = (244, 248, 251)
AQUA = (103, 222, 210)
GOLD = (255, 195, 119)
FULL_RATE, CHECK_RATE = 1, 6


@lru_cache(None)
def font(size, weight):
    from PIL import ImageFont

    if weight == -1:
        return ImageFont.truetype("/System/Library/Fonts/Menlo.ttc", size)
    return ImageFont.truetype(
        "/System/Library/Fonts/Avenir Next.ttc", size, index=weight
    )


def txt(draw, xy, value, color=LIGHT, size=24, weight=5, anchor="lm"):
    draw.text(xy, str(value), anchor=anchor, font=font(size, weight), fill=color)


def bar(image):
    import numpy as np

    return np.asarray(image)[:, :, ::-1]


def head(c, number, count, label):
    from PIL import Image, ImageDraw

    im = Image.new("RGB", (W, TOP), BG)
    d = ImageDraw.Draw(im)
    d.ellipse((L, 42, L + 11, 53), fill=AQUA)
    txt(d, (L + 27, 48), "Original footage", LIGHT, 32, 2)
    d.ellipse((R, 42, R + 11, 53), fill=GOLD)
    txt(d, (R + 27, 48), label, LIGHT, 32, 2)
    txt(
        d,
        (L + D, 48),
        c["id"] + "   /   " + c["club"] + "   /   " + c["view"],
        MUTED,
        23,
        5,
        "rm",
    )
    txt(
        d,
        (W - L, 48),
        f"Estimated motion     {number:02d}  /  {count:02d}",
        MUTED,
        23,
        5,
        "rm",
    )
    if d.textlength(label, font=font(32, 2)) > 480:
        raise ValueError("Choose a shorter renderer label.")
    return bar(im)


def footer(c, j, speed, held, elapsed_ms):
    top, impact, n = c["top"], c["impact"], c["n"]
    from PIL import Image, ImageDraw

    im = Image.new("RGB", (W, H - D - TOP), BG)
    d = ImageDraw.Draw(im)
    tag = "HOLD" if held else "1×" if speed == FULL_RATE else "1/6×"
    accent = MUTED if held else AQUA if speed == FULL_RATE else GOLD
    d.rounded_rectangle(
        (L, 24, L + 113, 70),
        14,
        fill=tuple(int(a * 0.16 + b * 0.84) for a, b in zip(accent, BG)),
    )
    txt(d, (L + 57, 48), tag, accent, 24, 2, "mm")
    if j == 0:
        phase = "Setup"
    elif j == n - 1:
        phase = "Finish"
    elif j < top:
        phase = "Backswing"
    elif j == top:
        phase = "Top of swing"
    elif j < impact:
        phase = "Downswing"
    elif j == impact:
        phase = "Estimated strike"
    else:
        phase = "Follow-through"
    txt(d, (L + 137, 48), phase, LIGHT, 26, 2)
    lo, hi = (0, n - 1) if speed == FULL_RATE else slow_window(c)
    x0, x1 = 475, 1345

    def xpos(a):
        return round(x0 + (a - lo) * (x1 - x0) / (hi - lo))

    x = xpos(j)
    d.rounded_rectangle((x0, 45, x1, 50), 3, fill=(55, 72, 89))
    if j > lo:
        d.rounded_rectangle((x0, 45, x, 50), 3, fill=accent)
    for e in [top, impact]:
        if lo <= e <= hi:
            xe = xpos(e)
            d.line((xe, 36, xe, 59), fill=LIGHT, width=2)
    d.ellipse((x - 8, 40, x + 8, 56), fill=LIGHT)
    ms = round(elapsed_ms)
    timing = f"{ms:+d} ms" if ms else "0 ms"
    txt(d, (1547, 48), timing, LIGHT, 25, -1, "rm")
    txt(d, (W - L, 48), "from estimated strike", MUTED, 24, 5, "rm")
    return bar(im)


def slow_window(c):
    return max(0, c["impact"] - 13), min(c["n"] - 1, c["impact"] + 11)


def events(c):
    yield 0, 1, True, 18
    for i in range(c["n"]):
        yield i, 1, False, 1
    yield c["n"] - 1, 1, True, 12
    a, b = slow_window(c)
    for j in range(a, b + 1):
        yield j, CHECK_RATE, False, CHECK_RATE
        if j == c["impact"]:
            yield j, CHECK_RATE, True, 16
    yield b, CHECK_RATE, True, 8


def frame_rate(value):
    rate = Fraction(value)
    if not 1 <= rate <= 240:
        raise ValueError("Invalid frame rate")
    for n in (24000, 30000, 60000, 120000):
        if abs(rate - Fraction(n, 1001)) < 0.0002:
            return Fraction(n, 1001)
    return rate.limit_denominator(10000)


def plan(index, views, source, ids):
    """Resolve each basename once. Reject ambiguous or nonlocal sources."""
    if (
        not ids
        or len(set(ids)) != len(ids)
        or any(not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]*", k) for k in ids)
    ):
        raise ValueError("Provide unique safe clip IDs")
    cameras = json.loads(views.read_text())
    with index.open(encoding="utf-8-sig", newline="") as fp:
        rows = [r for r in csv.DictReader(fp) if r["id"] in ids]
    if sorted(r["id"] for r in rows) != sorted(ids):
        raise ValueError("Missing or duplicated clip in index")
    root = source.resolve()
    paths = {}
    wanted = {r["source_file"] for r in rows}
    for path in root.rglob("*"):
        if path.name in wanted and path.is_file():
            if path.name in paths or not path.resolve().is_relative_to(root):
                raise ValueError("Ambiguous or nonlocal video")
            paths[path.name] = path.resolve()
    jobs = {}
    for row in rows:
        key = row["id"]
        if key not in cameras or row["source_file"] not in paths:
            raise ValueError(f"Missing view or local source for {key}")
        view = cameras[key]
        start, end, top, hit, n = map(
            int,
            (
                row["source_start"],
                row["source_end"],
                row["top_key"],
                row["impact_key"],
                row["frames"],
            ),
        )
        if not (
            0 <= start
            and end - start + 1 == n
            and 0 < top < hit < n - 1
            and top == view["top"]
            and hit == view["impact"]
        ):
            raise ValueError(f"Invalid key range for {key}")
        x, y = view["crop_center"]
        side = view["side_px"]
        if not (
            side > 0
            and float(side).is_integer()
            and (x - side / 2) % 1 == 0
            and (y - side / 2) % 1 == 0
        ):
            raise ValueError("Expected square crop with integral pixel edges")
        jobs[key] = dict(
            id=key,
            path=paths[row["source_file"]],
            start=start,
            n=n,
            top=top,
            impact=hit,
            fps=frame_rate(row["fps"]),
            box=(int(x - side / 2), int(y - side / 2), int(side)),
            club=row["club"].replace("-", " ").capitalize(),
            view=row["view"],
        )
    if len({j["fps"] for j in jobs.values()}) != 1:
        raise ValueError("Supply clips sharing one frame rate")
    return [jobs[k] for k in ids]


def strike_time(c):
    """Read the actual strike timestamp before labeling frames that precede it."""
    import cv2 as cv

    cap = cv.VideoCapture(str(c["path"]))
    try:
        for _ in range(c["start"] + c["impact"] + 1):
            if not cap.grab():
                raise ValueError("Source truncated before strike")
        return cap.get(cv.CAP_PROP_POS_MSEC)
    finally:
        cap.release()


def originals(c):
    """Sequential decode keeps frame offsets stable. Reject variable timing."""
    import cv2 as cv

    cap = cv.VideoCapture(str(c["path"]))
    try:
        x, y, side = c["box"]
        if (
            not cap.isOpened()
            or min(x, y) < 0
            or x + side > cap.get(3)
            or y + side > cap.get(4)
        ):
            raise ValueError("Source missing or crop outside original frame")
        for _ in range(c["start"]):
            if not cap.grab():
                raise ValueError("Source truncated before setup")
        for j in range(c["n"]):
            ok, frame = cap.read()
            if not ok:
                raise ValueError("Source truncated during swing")
            time = cap.get(cv.CAP_PROP_POS_MSEC)
            if not j:
                first = time
            if abs(time - first - 1000 * j / float(c["fps"])) > 1:
                raise ValueError("Source clock does not match the indexed frame rate")
            yield (
                time,
                cv.resize(
                    frame[y : y + side, x : x + side],
                    (D, D),
                    interpolation=cv.INTER_LANCZOS4,
                ),
            )
    finally:
        cap.release()


def frames(c, header, renders):
    import cv2 as cv
    import numpy as np

    strike_ms = strike_time(c)
    source = originals(c)
    # Only retain the replay window and the endpoints, even for long clips.
    cache = {}
    lo, hi = slow_window(c)
    try:
        for j, speed, hold, repeats in events(c):
            if j in cache:
                time, left, right = cache[j]
            else:
                time, left = next(source)
                path = (renders / c["id"] / f"{j:04d}.png").resolve()
                if not path.is_relative_to(renders.resolve()):
                    raise ValueError("Nonlocal render")
                img = cv.imread(str(path))
                if img is None or img.shape[0] != img.shape[1]:
                    raise ValueError(f"Expected square PNG at {path}")
                right = cv.resize(img, (D, D), interpolation=cv.INTER_LANCZOS4)
                if lo <= j <= hi or j in (0, c["n"] - 1):
                    cache[j] = time, left, right
            frame = np.empty((H, W, 3), np.uint8)
            frame[:TOP] = header
            frame[TOP : TOP + D] = BG[::-1]
            frame[TOP : TOP + D, L : L + D] = left
            frame[TOP : TOP + D, R : R + D] = right
            frame[TOP + D :] = footer(c, j, speed, hold, time - strike_ms)
            yield frame, repeats
    finally:
        source.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("index", "views", "source", "renders", "out"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--ids", nargs="+", required=True)
    parser.add_argument("--label", default="Omniverse render")
    args = parser.parse_args()
    jobs = plan(args.index, args.views, args.source, args.ids)
    if args.out.suffix.lower() != ".mp4" or args.out.exists():
        raise ValueError("Choose a new private .mp4 file")
    args.out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.out.parent) as temp:
        tmp = Path(temp) / "review.mp4"
        cmd = [
            "ffmpeg",
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pixel_format",
            "bgr24",
            "-video_size",
            f"{W}x{H}",
            "-framerate",
            str(jobs[0]["fps"]),
            "-i",
            "-",
            "-an",
            "-map_metadata",
            "-1",
            "-vf",
            "scale=out_color_matrix=bt709",
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-c:v",
            "libx264",
            "-profile:v",
            "high",
            "-threads",
            "2",
            "-crf",
            "16",
            "-preset",
            "veryfast",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
            str(tmp),
        ]
        with subprocess.Popen(cmd, stdin=subprocess.PIPE) as proc:
            for m, c in enumerate(jobs, 1):
                hdr = head(c, m, len(jobs), args.label)
                for frame, num in frames(c, hdr, args.renders):
                    for _ in range(num):
                        proc.stdin.write(frame.data)
        if proc.returncode:
            raise RuntimeError("Encoding failed")
        tmp.chmod(0o600)
        tmp.rename(args.out)


if __name__ == "__main__":
    main()
