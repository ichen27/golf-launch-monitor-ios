"""Assemble a private comparison from a device prescription, movie and renders.

Use --crop-check with a fresh private directory to inspect every crop first.
The render pass uses a separate destination and --folder with 1080p sharp PNGs.
Pillow and ffmpeg with libx264 are required only for media generation."""

import argparse
import json
import os
import subprocess
import tempfile
from functools import lru_cache
from pathlib import Path

import numpy as np

from vision.omni_comparison import TICKS

try:
    from PIL import Image, ImageDraw, ImageFont
except ModuleNotFoundError:
    Image = ImageDraw = ImageFont = None

ANCHOR = 432
FPS = 30
W, H = 1920, 1080
PW, PH = 928, 783
LEFT, RIGHT, TOP = 24, 968, 128
assert PW * 1080 == PH * 1280
BG = "#0d161c"
FG = "#f6f8f9"
SUB = "#b9c7cc"
MINT = "#72e6bc"
SKY = "#84c7ff"
DIM = "#3b505b"
MUTED = "#6b818a"


def correspondence(device, pts):
    """Check all recorded impact timestamps, then match each tick by nearest PTS."""
    phone, timing = device["phone"], device["timing"]
    camera = device["camera"]
    rate = phone["fps"]
    if (
        rate != 240
        or (camera["width"], camera["height"]) != (960, 540)
        or (phone["width"], phone["height"]) != (960, 540)
    ):
        raise ValueError(
            "Expected the 960 × 540 device prescription for a 240 fps source"
        )
    pts = np.asarray(pts, dtype=float)
    anchor = timing["anchor_frame"]
    offsets = np.asarray(timing["times_from_impact_s"], dtype=float)
    if (
        pts.shape != (timing["frame_count"],)
        or not np.isfinite(pts).all()
        or not np.all(np.diff(pts) > 0)
        or not isinstance(anchor, int)
        or anchor < 6
        or anchor + 9 >= len(pts)
        or offsets.shape != (16,)
        or not np.isclose(pts[anchor], timing["anchor_pts_s"], rtol=0, atol=1 / 60000)
        or not np.allclose(
            pts[anchor - 6 : anchor + 10] - timing["app_impact_s"],
            offsets,
            rtol=0,
            atol=1 / 60000,
        )
    ):
        raise ValueError("Movie presentation timestamps disagree with the prescription")
    rows = []
    for tick in TICKS:
        target = timing["anchor_pts_s"] + (tick - ANCHOR) / rate
        index = int(np.argmin(np.abs(pts - target)))
        error = 1000 * (pts[index] - target)
        if abs(error) > 2.1 or (
            ANCHOR - 6 <= tick <= ANCHOR + 9 and index != anchor + tick - ANCHOR
        ):
            raise ValueError(f"No matching recorded frame at tick {tick}")
        rows.append(
            dict(
                tick=tick,
                real_frame=index,
                real_pts_s=float(pts[index]),
                delta_ms=float(error),
            )
        )
    if len({r["real_frame"] for r in rows}) != len(TICKS):
        raise ValueError("The matched frames must be distinct")
    return rows


def probe(movie, device):
    command = [
        "ffprobe",
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "stream=width,height,time_base:frame=pts",
        "-of",
        "json",
        str(movie),
    ]
    result = json.loads(subprocess.check_output(command, timeout=45))
    (stream,) = result["streams"]
    if (stream["width"], stream["height"]) != (1920, 1080):
        raise ValueError("Expected a 1920 × 1080 source movie")
    n, d = map(int, stream["time_base"].split("/"))
    pts = np.array([f["pts"] for f in result["frames"]]) * n / d
    return correspondence(device, pts)


def recorded(movie, rows, size):
    """Select by presentation order, crop before scaling, never return the full source."""
    select = "+".join(f"eq(n,{r['real_frame']})" for r in rows)
    filt = (
        f"select='{select}',crop=1280:1080:0:0,scale={size[0]}:{size[1]}:flags=lanczos"
    )
    cmd = [
        "ffmpeg",
        "-nostdin",
        "-v",
        "error",
        "-threads",
        "2",
        "-filter_threads",
        "1",
        "-i",
        str(movie),
        "-map",
        "0:v:0",
        "-vf",
        filt,
        "-frames:v",
        str(len(rows)),
        "-fps_mode",
        "passthrough",
        "-an",
        "-pix_fmt",
        "rgb24",
        "-f",
        "rawvideo",
        "pipe:1",
    ]
    with subprocess.Popen(cmd, stdout=subprocess.PIPE) as proc:
        for r in rows:
            block = proc.stdout.read(size[0] * size[1] * 3)
            if len(block) != size[0] * size[1] * 3:
                raise ValueError(f"Missing iPhone frame {r['real_frame']}")
            yield r["tick"], Image.frombytes("RGB", size, block)
        if proc.wait(timeout=30):
            raise RuntimeError("Failed iPhone decode")


def panel(tick, folder, burst=None):
    if burst is not None and 426 <= tick <= 441:
        source = Image.fromarray(burst[tick - 426])
    else:
        with Image.open(folder / f"sharp-{tick:03}-00.png") as img:
            if img.size != (1920, 1080) or img.mode not in ("RGB", "RGBA"):
                raise ValueError(
                    f"Unexpected RGB format at tick {tick}, got {img.size} {img.mode}"
                )
            if img.mode == "RGBA" and img.getextrema()[3] != (255, 255):
                raise ValueError(f"Transparent render at tick {tick}")
            source = img.convert("RGB")
    return source.crop((0, 0, source.width * 2 // 3, source.height))


def _soften(rgb, sigma):
    if not sigma:
        return rgb
    import cv2

    return cv2.GaussianBlur(rgb, (0, 0), sigma)


def _edge_stats(rgb):
    from vision.omni_lens import _edge_widths

    y = np.einsum("...c,c->...", rgb, np.array([0.2126, 0.7152, 0.0722], np.float32))
    widths = _edge_widths(y)
    if len(widths) < 100:
        raise ValueError("Too few isolated edges to estimate relative sharpness")
    return dict(count=len(widths), median_px=float(np.median(widths)))


def fit_edges(reference, candidate, sigma=None):
    """Match rendered edge softness, in display RGB, to one crop of equal scale."""
    if (
        reference.shape != candidate.shape
        or reference.ndim != 3
        or reference.shape[2] != 3
    ):
        raise ValueError("Expected equal-size RGB crops")
    observed = _edge_stats(reference)
    raw = _edge_stats(candidate)

    def score(item):
        return abs(observed["median_px"] - item[1]["median_px"])

    if sigma is None:
        # A coarse search avoids assuming that different edges survive the
        # isolation check at every scale. Never sharpen or fit a spatial warp.
        options = [(0.0, raw)] + [
            (i / 20, _edge_stats(_soften(candidate, i / 20))) for i in range(8, 31)
        ]
        sigma, matched = min(options, key=score)
    else:
        matched = _edge_stats(_soften(candidate, sigma))
    return dict(sigma_px=sigma, recorded=observed, rendered=raw, matched=matched)


def check_edges(movie, rows, folder, burst):
    # Estimate one value using only the first address frame. Hold that value
    # fixed at contact and throughout playback. The phone remains unchanged.
    report = {}
    sigma = None
    selected = [r for r in rows if r["tick"] in (TICKS[0], ANCHOR)]
    for tick, image in recorded(movie, selected, (1280, 1080)):
        frame = panel(tick, folder, burst)
        stats = fit_edges(np.asarray(image), np.asarray(frame), sigma)
        sigma = stats["sigma_px"]
        report["contact" if tick == ANCHOR else "address"] = stats
    return report


def rendered(tick, folder, burst=None, sigma=0.0):
    image = panel(tick, folder, burst)
    if sigma:
        image = Image.fromarray(_soften(np.asarray(image), sigma))
    return image.resize((PW, PH), Image.Resampling.LANCZOS)


@lru_cache(None)
def font(size, weight="normal"):
    if weight == "mono":
        candidates = [
            ("Menlo.ttc", 1),
            ("DejaVuSansMono-Bold.ttf", 0),
            ("consolab.ttf", 0),
        ]
    else:
        bold = weight != "normal"
        candidates = [
            ("Avenir Next.ttc", {"bold": 0, "demi": 2, "normal": 5}[weight]),
            ("DejaVuSans-Bold.ttf" if bold else "DejaVuSans.ttf", 0),
            ("arialbd.ttf" if bold else "arial.ttf", 0),
        ]
    for face, index in candidates:
        try:
            return ImageFont.truetype(face, size, index=index)
        except OSError:
            pass
    return ImageFont.load_default(size=size)


def text(draw, pos, content, size, color=FG, weight="normal", anchor="lm"):
    draw.text(pos, content, font=font(size, weight), fill=color, anchor=anchor)


def caps(draw, pos, content, size, color):
    x, y = pos
    for ch in content:
        text(draw, (x, y), ch, size, color, "bold")
        x += font(size, "bold").getlength(ch) + 2.3


def heading(canvas, camera_name="iPhone", matched=False):
    draw = ImageDraw.Draw(canvas)
    for x, color, tag, title, context in [
        (LEFT, MINT, "RECORDED", camera_name, "7-iron   ·   Indoors"),
        (
            RIGHT,
            SKY,
            "RENDERED   ·   EDGE SOFTNESS MATCHED AT ADDRESS"
            if matched
            else "RENDERED",
            "NVIDIA Omniverse",
            "7-iron   ·   Indoors",
        ),
    ]:
        draw.ellipse((x + 14, 27, x + 28, 41), fill=color)
        caps(draw, (x + 43, 35), tag, 20, color)
        text(draw, (x + 12, 82), title, 47, FG, "demi")
        text(draw, (x + PW - 16, 84), context, 26, SUB, "normal", "rm")


def period(t):
    msec = round((t - ANCHOR) * 1000 / 240)
    if msec < 0:
        return f"−{abs(msec):,} ms"
    if msec > 0:
        return f"+{msec:,} ms"
    return "0 ms"


def footer(canvas, tick, mode, detail):
    draw = ImageDraw.Draw(canvas)
    text(draw, (38, 971), mode, 38, FG, "demi")
    text(draw, (1880, 973), period(tick), 38, FG, "mono", "rm")
    x0, x1 = 420, 1500
    start, end = (416, 448) if detail else (72, 448)

    def loc(t):
        return x0 + round((t - start) / (end - start) * (x1 - x0))

    pos, mark = loc(tick), loc(ANCHOR)
    y = 979
    draw.rounded_rectangle((x0, y - 3, x1, y + 3), 3, fill=DIM)
    if pos > x0:
        draw.rounded_rectangle((x0, y - 3, pos, y + 3), 3, fill=MINT)
    for t in np.linspace(start, end, 17):
        x = loc(t)
        draw.line((x, y + 9, x, y + 15), fill=MUTED, width=2)
    draw.line((mark, y - 16, mark, y + 14), fill=FG, width=3)
    text(draw, (mark, y - 32), "IMPACT", 19, MINT, "bold", "mm")
    draw.ellipse((pos - 10, y - 10, pos + 10, y + 10), fill=FG, outline=BG, width=3)
    text(
        draw,
        (W // 2, 1039),
        "Different golfers and swings, aligned at impact.",
        28,
        SUB,
        "normal",
        "mm",
    )


def pair(real, synth, tick, mode, detail=False, camera_name="iPhone", matched=False):
    canvas = Image.new("RGB", (W, H), BG)
    heading(canvas, camera_name, matched)
    canvas.paste(real, (LEFT, TOP))
    canvas.paste(synth, (RIGHT, TOP))
    footer(canvas, tick, mode, detail)
    return canvas


def still(images, camera_name="iPhone", matched=False):
    canvas = Image.new("RGB", (W, 1940), BG)
    heading(canvas, camera_name, matched)
    draw = ImageDraw.Draw(canvas)
    for i, (tick, label) in enumerate([(72, "Address"), (432, "Impact")]):
        y = TOP + i * (PH + 74)
        real, synth = images(tick)
        canvas.paste(real, (LEFT, y))
        canvas.paste(synth, (RIGHT, y))
        h = y + PH + 35
        draw.line((LEFT, h, 718, h), fill=DIM, width=2)
        draw.line((1202, h, W - LEFT, h), fill=DIM, width=2)
        text(draw, (934, h), label, 32, FG, "demi", "rm")
        text(draw, (973, h + 1), period(tick), 27, MINT, "mono")
    text(
        draw,
        (W // 2, 1892),
        "Different golfers and swings, aligned at impact.",
        30,
        SUB,
        "normal",
        "mm",
    )
    return canvas


def playlist():
    # Playback durations are expressed in exact 30 fps output frames.
    yield 72, "Address", False, 33
    for tick in range(72, 448, 8):
        yield tick, "1× speed", False, 1
    yield 448, "After impact", False, 10
    yield 72, "Address", False, 15
    for tick in range(72, 448, 2):
        yield tick, "¼ speed", False, 1
    yield 448, "After impact", False, 10
    for tick in range(416, 449):
        if tick == 432:
            yield tick, "Impact", True, 50
        else:
            yield tick, "1/16 speed", True, 2
    yield 448, "After impact", True, 14


def video(path, images, camera_name="iPhone", crf=17, matched=False):
    command = [
        "ffmpeg",
        "-nostdin",
        "-v",
        "error",
        "-filter_threads",
        "1",
        "-f",
        "rawvideo",
        "-pixel_format",
        "rgb24",
        "-video_size",
        f"{W}x{H}",
        "-framerate",
        str(FPS),
        "-i",
        "pipe:0",
        "-map_metadata",
        "-1",
        "-an",
        "-vf",
        "scale=out_color_matrix=bt709:out_range=limited,format=yuv420p",
        "-c:v",
        "libx264",
        "-preset",
        "fast",
        "-threads",
        "2",
        "-crf",
        str(crf),
        "-colorspace",
        "bt709",
        "-color_trc",
        "bt709",
        "-color_primaries",
        "bt709",
        "-profile:v",
        "high",
        "-movflags",
        "+faststart",
        "-f",
        "mp4",
        str(path),
    ]
    with subprocess.Popen(command, stdin=subprocess.PIPE) as proc:
        for tick, mode, detail, repeats in playlist():
            rgb = pair(
                *images(tick), tick, mode, detail, camera_name, matched
            ).tobytes()
            for _ in range(repeats):
                proc.stdin.write(rgb)
        proc.stdin.close()
        if proc.wait(timeout=60):
            raise RuntimeError("MP4 encoding failed")
    probe = subprocess.check_output(
        [
            "ffprobe",
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name,width,height,pix_fmt,avg_frame_rate,nb_frames,duration",
            "-of",
            "json",
            str(path),
        ],
        timeout=30,
    )
    streams = json.loads(probe)["streams"]
    expected = {
        "codec_type": "video",
        "codec_name": "h264",
        "width": W,
        "height": H,
        "pix_fmt": "yuv420p",
        "avg_frame_rate": f"{FPS}/1",
        "nb_frames": str(sum(r[-1] for r in playlist())),
    }
    if len(streams) != 1 or any(streams[0].get(k) != v for k, v in expected.items()):
        raise RuntimeError(f"Unexpected output streams {streams}")
    if path.stat().st_size >= 40_000_000:
        raise RuntimeError("Output exceeds size target")
    return streams[0]


def montage(movie, rows, destination):
    thumb = (192, 162)
    images = dict(recorded(movie, rows, thumb))
    sheet = Image.new(
        "RGB", (thumb[0] * 8, (thumb[1] + 21) * ((len(rows) + 7) // 8)), BG
    )
    draw = ImageDraw.Draw(sheet)
    for idx, row in enumerate(rows):
        x, y = (idx % 8) * thumb[0], (idx // 8) * (thumb[1] + 21)
        sheet.paste(images[row["tick"]], (x, y))
        text(
            draw,
            (x + 3, y + thumb[1] + 10),
            f"{row['tick']:03}  /  {row['real_frame']:03}",
            13,
            SUB,
            "mono",
        )
    sheet.save(destination / "crop-check.jpg", quality=92, subsampling=0)


def load_burst(path):
    if path is None:
        return None
    burst = np.load(path, allow_pickle=False, mmap_mode="r")
    if burst.dtype != np.uint8 or burst.shape not in (
        (16, 540, 960, 3),
        (16, 1080, 1920, 3),
    ):
        raise ValueError("Expected 16 RGB uint8 frames at 960×540 or 1920×1080")
    return burst


def assemble(args, stage, rows):
    burst = load_burst(args.burst)
    active = {TICKS[0], ANCHOR} if args.stills_only else set(TICKS)
    missing = [
        tick
        for tick in sorted(active)
        if not (args.folder / f"sharp-{tick:03}-00.png").is_file()
        and not (burst is not None and 426 <= tick <= 441)
    ]
    if missing:
        raise FileNotFoundError(f"Missing render ticks {missing}")

    edges = (
        check_edges(args.movie, rows, args.folder, burst) if args.match_edges else None
    )
    sigma = edges["address"]["sigma_px"] if edges else 0.0
    # The three passes reuse phone frames. Keep only a few pairs in RAM.
    with tempfile.TemporaryDirectory(dir=stage) as tmp:
        cache = Path(tmp)
        selected = [r for r in rows if r["tick"] in active]
        for tick, image in recorded(args.movie, selected, (PW, PH)):
            image.save(cache / f"{tick}.ppm")

        @lru_cache(maxsize=4)
        def images(tick):
            with Image.open(cache / f"{tick}.ppm") as source:
                return source.copy(), rendered(tick, args.folder, burst, sigma)

        for tick, title in [(TICKS[0], "Address"), (ANCHOR, "Impact")]:
            pair(
                *images(tick),
                tick,
                title,
                camera_name=args.camera_name,
                matched=bool(sigma),
            ).save(stage / (title.lower() + ".png"))
        still(images, args.camera_name, matched=bool(sigma)).save(
            stage / "comparison.png"
        )
        report = dict(
            anchor_tick=ANCHOR,
            frame_pairs=rows,
            display_edge_fit=edges,
            max_pair_error_ms=max(abs(item["delta_ms"]) for item in rows),
            synthetic_burst_ticks=[426, 441] if burst is not None else None,
            crop_xywh=[0, 0, 1280, 1080],
        )
        if not args.stills_only:
            report["playback"] = [
                dict(tick=t, mode=m, frames=r) for t, m, _, r in playlist()
            ]
            report["stream"] = video(
                stage / "comparison.mp4", images, args.camera_name, matched=bool(sigma)
            )
            report["video_bytes"] = (stage / "comparison.mp4").stat().st_size
        (stage / "timing.json").write_text(
            json.dumps(report, indent=2, allow_nan=False) + "\n"
        )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "device", type=Path, help="Private JSON from vision.omni_device"
    )
    parser.add_argument("movie", type=Path, help="Matching original Dimple recording")
    parser.add_argument("dest", type=Path, help="A fresh local-only directory")
    parser.add_argument(
        "--folder", type=Path, help="Full-resolution sharp render folder"
    )
    parser.add_argument(
        "--burst", type=Path, help="Optional decoded RGB .npy covering ticks 426–441"
    )
    parser.add_argument(
        "--camera-name",
        default="iPhone",
        help="Verified camera label for the recording",
    )
    parser.add_argument(
        "--match-edges",
        action="store_true",
        help="Fit one presentation blur at address using native-width crops",
    )
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument(
        "--crop-check",
        action="store_true",
        help="Only write a contact sheet of all phone crops",
    )
    mode.add_argument("--stills-only", action="store_true")
    args = parser.parse_args()
    if args.match_edges:
        import cv2

        cv2.setNumThreads(2)
    if Image is None:
        parser.error("Install the vision requirements for Pillow")
    if not args.crop_check and not args.folder:
        parser.error("--folder is required for assembly")
    if (
        not args.camera_name.strip()
        or "\n" in args.camera_name
        or font(47, "demi").getlength(args.camera_name) > 600
    ):
        parser.error("Use a short supported camera label")
    if args.dest.exists():
        parser.error("Choose a fresh private destination")
    rows = probe(args.movie, json.loads(args.device.read_text()))
    args.dest.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    with tempfile.TemporaryDirectory(dir=args.dest.parent) as tmp:
        stage = Path(tmp)
        if args.crop_check:
            montage(args.movie, rows, stage)
        else:
            assemble(args, stage, rows)
        stage.rename(args.dest)
    print(f"Wrote {args.dest} for {len(rows)} matched ticks")


if __name__ == "__main__":
    os.umask(0o077)
    main()
