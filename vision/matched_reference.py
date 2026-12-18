"""Local-only extraction of contiguous portrait frames around a reviewed marker."""

import argparse
import json
import subprocess
from pathlib import Path

import numpy as np

from .matched_capture import STYLES, WINDOWS


def window(pts, marker):
    times = np.asarray(pts, float)
    if (
        times.ndim != 1
        or not len(times)
        or not np.isfinite(times).all()
        or not np.isfinite(marker)
        or np.any(np.diff(times) <= 0)
    ):
        raise ValueError("Need ordered unique presentation times and a finite marker")
    hit = int(np.argmin(abs(times - marker)))
    low, high = WINDOWS[30]
    if hit + low < 0 or hit + high >= len(times) or abs(times[hit] - marker) > 1 / 60:
        raise ValueError("Marker outside the complete window")
    selected = times[hit + low : hit + high + 1]
    delta = selected - times[hit]
    residual = delta - np.arange(low, high + 1) / 30
    if (
        np.max(abs(residual)) > 1 / 60
        or np.max(np.abs(np.diff(selected) - 1 / 30)) > 1 / 60
    ):
        raise ValueError("Recording skips or retimes a frame in the window")
    return selected, residual


def extract(file, out, marker, style):
    src = json.loads(
        subprocess.check_output(
            [
                "ffprobe",
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-show_entries",
                "stream=width,height:packet=pts_time:stream_side_data=rotation",
                "-of",
                "json",
                str(file),
            ]
        )
    )
    (stream,) = src["streams"]
    width = 540 if style in ("daylight", "overcast") else 720
    rotation = next(
        (s["rotation"] for s in stream.get("side_data_list", []) if "rotation" in s), 0
    )
    extent = (stream["width"], stream["height"])
    if rotation % 180:
        extent = extent[::-1]
    if extent != (2 * width, 1920):
        raise ValueError("Unexpected orientation, width or height")
    t, r = window(sorted(float(p["pts_time"]) for p in src["packets"]), marker)
    out.mkdir(exist_ok=True, parents=True)
    # Seek to a point just before the first PTS. Keep every decoded frame.
    subprocess.run(
        [
            "ffmpeg",
            "-nostdin",
            "-v",
            "error",
            "-threads",
            "1",
            "-seek_timestamp",
            "1",
            "-ss",
            f"{max(0, t[0] - 0.001):.6f}",
            "-i",
            str(file),
            "-map",
            "0:v:0",
            "-an",
            "-map_metadata",
            "-1",
            "-map_chapters",
            "-1",
            "-frames:v",
            str(len(t)),
            "-filter_threads",
            "1",
            "-vf",
            f"scale={width}:960:flags=area,settb=1/30,setpts=N",
            "-r",
            "30",
            "-fps_mode",
            "cfr",
            "-c:v",
            "libx264",
            "-crf",
            "13",
            "-threads",
            "2",
            "-movflags",
            "+faststart",
            "-pix_fmt",
            "yuv420p",
            "-n",
            str(out / "Phone.mp4"),
        ],
        check=True,
    )
    details = dict(
        reference=file.name[:8],
        style=style,
        width=width,
        height=960,
        marker_s=t[-WINDOWS[30][0]],
        pts_s=t.tolist(),
        max_cadence_residual_ms=1000 * float(abs(r).max()),
        note="Manual visual frame marker at nominal 30 fps. Actual contact unresolved within this sampling interval.",
    )
    (out / "reference.json").write_text(json.dumps(details, indent=2, allow_nan=False))
    print(style, len(t), round(details["max_cadence_residual_ms"], 3), "ms", flush=True)


if __name__ == "__main__":
    a = argparse.ArgumentParser(description=__doc__)
    for k in ["recordings", "manifest", "output"]:
        a.add_argument(k, type=Path)
    args = a.parse_args()
    refs = json.loads(args.manifest.read_text())
    for style in STYLES:
        prefix, marker = refs[style]
        if not prefix.isalnum() or len(prefix) != 8:
            raise ValueError("Use eight-character recording prefixes")
        (f,) = args.recordings.glob(prefix + "*.MP4")
        extract(f, args.output / style, marker, style)
