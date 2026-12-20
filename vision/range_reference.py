"""Compare a single private 7-iron phone attempt with decoded range variants.

python -m vision.range_reference CASE CONDITIONS OUTPUT --hero sun-baseline

Only for the reviewed landscape setup. No camera fitting, launch scoring or training.
"""

import argparse
import csv
import json
import subprocess
from pathlib import Path

import numpy as np
from scipy import ndimage

from .omni_device import inspect_device
from .omni_lens import _edge_widths, _flat_variation

TIMES = np.arange(-12, 13) / 240
SHAPE = (len(TIMES), 540, 960, 3)
SETUP = (536, 418)


def match_times(pts, impact):
    """Assign nearest actual presentation times, without reusing video frames."""
    pts = np.asarray(pts, dtype=float)
    if (
        pts.ndim != 1
        or len(pts) < len(TIMES)
        or not np.isfinite(pts).all()
        or not np.isfinite(impact)
        or np.any(np.diff(pts) <= 0)
    ):
        raise ValueError("Invalid phone clock")
    relative = pts - impact
    nearest = np.argmin(np.abs(relative[:, None] - TIMES), axis=0)
    if (
        np.any(np.diff(nearest) != 1)
        or np.max(np.abs(relative[nearest] - TIMES)) > 1 / 480
    ):
        raise ValueError("Incomplete or discontinuous impact window")
    return nearest, relative[nearest]


def _decode(movie, start=None):
    # Use presentation order. Strip the right third of the phone recording
    # before any decoded pixels leave FFmpeg, then pad to the common raster.
    filt = (
        "null"
        if start is None
        else (
            f"trim=start_frame={start}:end_frame={start + len(TIMES)},"
            "crop=1280:1080:0:0,scale=640:540:flags=area,pad=960:540:0:0"
        )
    )
    cmd = [
        "ffmpeg",
        "-nostdin",
        "-v",
        "error",
        "-threads",
        "1",
        "-filter_threads",
        "1",
        "-i",
        str(movie),
        "-map",
        "0:v:0",
        "-vf",
        filt,
        "-an",
        "-fps_mode",
        "passthrough",
        "-frames:v",
        str(len(TIMES) + 1),
        "-pix_fmt",
        "rgb24",
        "-f",
        "rawvideo",
        "pipe:1",
    ]
    raw = subprocess.check_output(cmd, timeout=60)
    return np.frombuffer(raw, np.uint8).reshape(SHAPE)


def _clip(movie):
    probe = json.loads(
        subprocess.check_output(
            [
                "ffprobe",
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height:frame=pts_time",
                "-of",
                "json",
                str(movie),
            ],
            timeout=45,
        )
    )
    (stream,) = probe["streams"]
    pts = np.array([float(f["pts_time"]) for f in probe["frames"]])
    if (
        (stream["height"], stream["width"]) != SHAPE[1:3]
        or pts.shape != TIMES.shape
        or not np.allclose(pts - pts[12], TIMES, rtol=0, atol=1e-5)
    ):
        raise ValueError("Expected a 25-frame 960×540 clip at 240 fps")
    return _decode(movie)


def phone(case):
    """Validate development role, camera and sensor timestamps against the movie."""
    case = Path(case)
    device = inspect_device(case, {})
    if np.linalg.norm(np.subtract(device["setup_ball_px"], SETUP)) > 4:
        raise ValueError("This comparison needs the reviewed setup")
    analysis = json.loads((case / "shot.json").read_text())["analysis"]
    timing = device["timing"]
    ids, seconds = match_times(analysis["times"], timing["app_impact_s"])
    metadata = dict(
        frames=ids.tolist(),
        seconds=seconds.tolist(),
        max_alignment_ms=float(np.max(np.abs(seconds - TIMES)) * 1000),
        exposure_ms=1000 * device["phone"]["exposure_s"],
        iso=device["phone"]["iso"],
        horizontal_fov_deg=device["horizontal_fov_deg"],
        clock="Presentation timestamps relative to estimated app impact",
    )
    return _decode(case / "swing.mov", int(ids[0])), metadata


def _blob(rgb, airborne):
    # Fixed search regions apply to both clips. Exclude competing orange
    # components, clipped detections, and tiny islands rather than guessing.
    x0, y0, x1, y1 = (500, 267, 610, 409) if airborne else (510, 392, 562, 444)
    patch = rgb[y0:y1, x0:x1].astype(np.int16)
    score = patch[..., 0] - np.maximum(patch[..., 1], patch[..., 2])
    labels, _ = ndimage.label(score > 50)
    candidates = []
    for k, (ys, xs) in enumerate(ndimage.find_objects(labels), 1):
        if ys.start == 0 or xs.start == 0 or ys.stop == y1 - y0 or xs.stop == x1 - x0:
            continue
        y, x = np.nonzero(labels[ys, xs] == k)
        if not 24 <= len(x) <= 360:
            continue
        u, v = float(x.mean() + xs.start + x0), float(y.mean() + ys.start + y0)
        if not airborne and np.hypot(u - SETUP[0], v - SETUP[1]) > 12:
            continue
        lo, hi = np.linalg.eigvalsh(np.cov([x, y]))
        if lo <= 0:
            continue
        candidates.append(
            dict(
                x_px=u,
                y_px=v,
                pixels=len(x),
                diameter_px=float(2 * np.sqrt(len(x) / np.pi)),
                aspect=float(np.sqrt(hi / lo)),
            )
        )
    return candidates[0] if len(candidates) == 1 else None


def _median(observations, key):
    values = [row[key] for row in observations if row]
    return float(np.median(values)) if values else None


def measure(rgb):
    """Assess a visible orange patch, not physical ball size or true blur length."""
    if rgb.shape != SHAPE or rgb.dtype != np.uint8:
        raise ValueError("Expected 25 RGB uint8 images at 960×540")
    # The same lower crop is used for the images and the scene statistics.
    # _flat_variation uses 16 frames on a fixed 960 × 540 grid and
    # excludes black tiles. Zero both excluded regions before selection.
    field = np.zeros((16, 540, 960), np.float32)
    field[:, 60:, :640] = rgb[:16, 60:, :640] @ np.array(
        [0.2126, 0.7152, 0.0722], np.float32
    )
    luma = field[0, 60:, :640]
    edges = _edge_widths(luma)
    flat = _flat_variation(field)
    setup = [_blob(frame, False) for frame in rgb[:12]]
    impact = _blob(rgb[12], False)
    flight = [_blob(frame, True) for frame in rgb[13:17]]
    baseline = _median(setup, "pixels")
    metrics = dict(
        setup_count=sum(r is not None for r in setup),
        setup_x_px=_median(setup, "x_px"),
        setup_y_px=_median(setup, "y_px"),
        diameter_px=_median(setup, "diameter_px"),
        setup_aspect=_median(setup, "aspect"),
        impact_area_ratio=impact["pixels"] / baseline if impact and baseline else None,
        flight_count=sum(r is not None for r in flight),
        flight_aspect=_median(flight, "aspect"),
        rise_at_16ms_px=(_median(setup, "y_px") - flight[-1]["y_px"])
        if flight[-1] and baseline
        else None,
        edge_count=len(edges),
        edge_width_px=float(np.median(edges)) if len(edges) >= 32 else None,
        flat_tile_count=len(flat),
        temporal_variation=float(np.median(flat)) if len(flat) >= 32 else None,
        luma_p50=float(np.median(luma)),
    )
    return dict(metrics=metrics, orange_samples=setup + [impact] + flight)


def _compare(source, render):
    a, b = source["metrics"], render["metrics"]
    return dict(
        synthetic=render,
        delta={
            name: b[name] - value if value is not None and b[name] is not None else None
            for name, value in a.items()
            if not name.endswith("_count")
        },
    )


def compare(real, synthetic):
    """Return measurements and synthetic-minus-recorded differences."""
    source = measure(real)
    return dict(phone=source, **_compare(source, measure(synthetic)))


def _media(real, synthetic, metadata, name, out):
    from PIL import Image, ImageDraw

    from .omni_pair import BG, FG, MINT, SKY, SUB, font, text

    # Use the same crop and timing on both sides. The lower strips stay
    # fixed at the strike point so that motion and scale are directly visible.
    title = "Range   /   " + name.replace("-", " ").title()
    sources = [(real, "iPhone   /   Indoor", SKY), (synthetic, title, MINT)]

    def label(draw, x, y, string, size, color, anchor="lm"):
        text(draw, (x, y), string, size, color, "demi", anchor)

    def stamp(k):
        return f"{1000 * TIMES[k]:+.1f} ms" if k != 12 else "Estimated strike"

    def frame(k):
        sheet = Image.new("RGB", (1288, 876), BG)
        d = ImageDraw.Draw(sheet)
        for i, (rgb, tag, color) in enumerate(sources):
            x = i * 648
            label(d, 1264 if i else 24, 32, tag, 28, color, "rm" if i else "lm")
            photo = Image.fromarray(rgb[k])
            sheet.paste(photo.crop((0, 60, 640, 540)), (x, 67))
            detail = photo.crop((414, 371, 627, 442)).resize(
                (639, 213), Image.Resampling.LANCZOS
            )
            sheet.paste(detail, (x, 592))
            label(d, x + 24, 569, "IMPACT AREA   /   3×", 17, SUB)
            sec = metadata["seconds"][k] if i == 0 else TIMES[k]
            label(d, x + 616, 569, f"{1000 * sec:+.2f} ms", 18, color, "rm")
        d.line((0, 808, round(1287 * k / 24), 808), fill=MINT, width=4)
        label(d, 644, 32, stamp(k), 25, FG, "mm")
        label(d, 24, 843, "7-iron    /    240 fps", 20, FG)
        label(
            d, 644, 843, "Different swings aligned at estimated impact", 20, SUB, "mm"
        )
        label(d, 1264, 843, "64× slower", 20, FG, "rm")
        return sheet

    with subprocess.Popen(
        [
            "ffmpeg",
            "-nostdin",
            "-v",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            "1288x876",
            "-framerate",
            "30",
            "-i",
            "pipe:0",
            "-an",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-threads",
            "2",
            "-crf",
            "15",
            "-movflags",
            "+faststart",
            str(out / "Reference.mp4"),
        ],
        stdin=subprocess.PIPE,
    ) as pipe:
        with pipe.stdin:
            for k in range(len(TIMES)):
                pixels = frame(k).tobytes()
                for _ in range(8):
                    pipe.stdin.write(pixels)
        if pipe.wait():
            raise RuntimeError("Comparison movie encode failed")

    # Still sheet explicitly avoids showing faces or bystanders.
    sheet = Image.new("RGB", (1488, 864), BG)
    d = ImageDraw.Draw(sheet)
    for j, k in enumerate((10, 12, 14)):
        x = 16 + 488 * j
        label(d, x + 240, 33, stamp(k), 24, FG, "mm")
        for i, (rgb, tag, color) in enumerate(sources):
            y = 65 + 380 * i
            tile = Image.fromarray(rgb[k, 275:515, 320:640])
            sheet.paste(tile.resize((480, 360), Image.Resampling.LANCZOS), (x, y))
            w = round(d.textlength(tag, font=font(19, "demi"))) + 32
            d.rectangle((x, y, x + w, y + 36), fill=BG)
            label(d, x + 16, y + 17, tag, 19, color)
    label(d, 16, 836, "7-iron    /    240 fps    /    1.5× detail", 20, SUB)
    label(d, 1472, 836, "Different swings aligned at estimated impact", 20, SUB, "rm")
    sheet.save(out / "Reference.jpg", quality=96, subsampling=0)


def evaluate(case, conditions, out, hero):
    clips = {p.parent.name: p for p in sorted(conditions.glob("*/clip.mp4"))}
    if hero not in clips:
        raise ValueError("Hero condition missing from clip folders")
    real, metadata = phone(case)
    ref = measure(real)
    results = {}
    for name, movie in clips.items():
        rgb = _clip(movie)
        results[name] = _compare(ref, measure(rgb))
        if name == hero:
            selected = rgb
    out.mkdir(parents=True, exist_ok=False)
    report = dict(
        basis="Development only. One indoor foam-ball 7-iron recording compared to variations of a different outdoor synthetic swing. Differences are synthetic minus recorded. No blind test or camera fitting.",
        units="Decoded 960×540 analysis pixels. Time relative to separate impact events. Frame 12 is the nominal strike. Frame 0 is 50 ms before it.",
        method="One isolated orange patch where red exceeds both other channels by >50. A missing or ambiguous patch is unmeasured. Diameter is the median area-equivalent diameter over 12 pre-impact frames. Impact area ratio is the area at the strike divided by the median pre-impact area. Aspect is the major/minor axis ratio of the patch, a shape cue affected by motion and lighting. Flight covers four frames after impact. Rise is positive up at the fourth frame. Luma and 10–90% edge widths describe the same left 640×480 crop at frame 0. Temporal variation is the median RMS luma difference divided by √2 on eligible quiet 16×16 tiles over the first 16 frames. Edge and variation medians require at least 32 observations each. Scene content and compression affect these measures.",
        anchor=metadata,
        hero=hero,
        phone=ref,
        conditions=results,
    )
    (out / "metrics.json").write_text(
        json.dumps(report, indent=2, allow_nan=False) + "\n"
    )
    with (out / "metrics.csv").open("w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=["condition", *ref["metrics"]])
        writer.writeheader()
        writer.writerow(dict(condition="iPhone", **ref["metrics"]))
        for name, result in results.items():
            writer.writerow(dict(condition=name, **result["synthetic"]["metrics"]))
    _media(real, selected, metadata, hero, out)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("case", "conditions", "output"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--hero", required=True)
    args = parser.parse_args()
    evaluate(args.case, args.conditions, args.output, args.hero)
