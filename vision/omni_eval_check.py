"""Audit three upright evaluation movies using only public inputs and decoded pixels."""

import argparse
import hashlib
import json
import math
import subprocess
from fractions import Fraction
from pathlib import Path

import numpy as np

RASTERS = {"behind": (1080, 1920), "trail": (1920, 1080), "lead": (1920, 1080)}
SETUP, SWING, FPS = 300, 277, 240


def _inputs(data):
    if not isinstance(data, dict) or set(data) != {
        "id",
        "club",
        "fps",
        "setup_frames",
        "swing_frames",
        "cameras",
    }:
        raise ValueError("Unexpected input.json fields")
    for name in ("id", "club"):
        if not isinstance(data[name], str) or not data[name].strip():
            raise ValueError(f"Expected a nonempty {name}")
    for key, expected in (
        ("fps", FPS),
        ("setup_frames", SETUP),
        ("swing_frames", SWING),
    ):
        if type(data[key]) is not int or data[key] != expected:
            raise ValueError(f"Expected {key} = {expected}")
    cameras = data["cameras"]
    if not isinstance(cameras, dict) or cameras.keys() != RASTERS.keys():
        raise ValueError("Expected behind, trail and lead cameras")
    for view, (width, height) in RASTERS.items():
        c = cameras[view]
        if not isinstance(c, dict) or set(c) != {"width", "height", "focal", "matrix"}:
            raise ValueError(f"Unexpected {view} camera fields")
        if (
            type(c["width"]) is not int
            or type(c["height"]) is not int
            or (c["width"], c["height"]) != (width, height)
            or type(c["focal"]) not in (float, int)
            or not math.isclose(c["focal"], 1354.5454, abs_tol=0.001)
        ):
            raise ValueError(f"Invalid {view} raster or focal length")
        mat = np.asarray(c["matrix"])
        if (
            mat.shape != (3, 3)
            or mat.dtype.kind not in "iuf"
            or not np.isfinite(mat).all()
            or not np.allclose(mat @ mat.T, np.eye(3), atol=1e-6, rtol=0)
            or np.linalg.det(mat) < 0
        ):
            raise ValueError(f"Invalid {view} rotation")


def _clock(info, size):
    streams = info["streams"]
    if len(streams) != 1 or "mp4" not in info["format"]["format_name"].split(","):
        raise ValueError("Expected a silent, single-track MP4")
    stream = streams[0]
    if (
        stream.get("codec_name") != "h264"
        or (stream.get("width"), stream.get("height")) != size
        or stream.get("sample_aspect_ratio", "1:1") not in ("1:1", "N/A")
        or any(d.get("rotation", 0) for d in stream.get("side_data_list", []))
    ):
        raise ValueError("Expected upright H.264 at the declared raster")
    # B frames may reorder packets. Check each presentation time, including
    # the final frame duration, without rounding through decimal seconds.
    step = Fraction(1, FPS) / Fraction(stream["time_base"])
    packets = info["packets"]
    if (
        step.denominator != 1
        or step <= 0
        or len(packets) != SETUP + SWING
        or sorted(p["pts"] for p in packets)
        != [i * step.numerator for i in range(len(packets))]
        or any(p["duration"] != step for p in packets)
    ):
        raise ValueError("Incorrect frame count, timestamp or duration")


def _segment(frames, name):
    """Duplicate counts refer to luma samples. They cannot certify render independence."""
    low_contrast = frames.std(axis=(1, 2), dtype=np.float32) < 2
    if low_contrast.any():
        raise ValueError(f"Blank {name} frame {int(low_contrast.argmax())}")
    samples = [hashlib.sha256(f).digest() for f in frames]
    distinct = len(set(samples))
    if distinct < 2:
        raise ValueError(f"Frozen {name}")
    # Average 60 x 60 sensor-pixel regions to discount compression noise.
    # Setup is stationary by design. During a swing the golfer must move.
    n, h, w = frames.shape
    blocks = frames.reshape(n, h // 6, 6, w // 6, 6).mean((2, 4), dtype=np.float32)
    change = float(np.ptp(blocks, axis=0).max())
    if name == "swing" and change < 5:
        raise ValueError("Frozen swing despite pixel noise")
    adjacent = sum(a == b for a, b in zip(samples, samples[1:]))
    return dict(
        frames=n,
        distinct_samples=distinct,
        adjacent_duplicates=adjacent,
        duplicate_fraction=(n - distinct) / n,
        peak_block_change=change,
    )


def _movie(path, size):
    info = json.loads(
        subprocess.check_output(
            [
                "ffprobe",
                "-v",
                "error",
                "-show_entries",
                "format=format_name:stream=codec_name,width,height,sample_aspect_ratio,time_base:"
                "stream_side_data=rotation:packet=pts,duration",
                "-of",
                "json",
                str(path),
            ]
        )
    )
    _clock(info, size)
    # Decode all frames exactly once, with timestamp repair and autorotation
    # disabled. Point sampling keeps low-level setup noise visible.
    pixels = subprocess.check_output(
        [
            "ffmpeg",
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-err_detect",
            "explode",
            "-threads",
            "2",
            "-filter_threads",
            "1",
            "-noautorotate",
            "-i",
            str(path),
            "-map",
            "0:v:0",
            "-vf",
            "scale=iw/10:ih/10:flags=neighbor,format=gray",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "-",
        ]
    )
    width, height = size
    frames = np.frombuffer(pixels, dtype=np.uint8).reshape(
        SETUP + SWING, height // 10, width // 10
    )
    with path.open("rb") as src:
        digest = hashlib.file_digest(src, "sha256").hexdigest()
    return dict(
        sha256=digest,
        sampled_luma_sha256=hashlib.sha256(pixels).hexdigest(),
        setup=_segment(frames[:SETUP], "setup"),
        swing=_segment(frames[SETUP:], "swing"),
    )


def check(folder: Path) -> dict:
    """Return JSON-compatible results or raise on the first invalid input."""
    data = json.loads((folder / "input.json").read_text())
    _inputs(data)
    views = {}
    for view, size in RASTERS.items():
        path = folder / f"{view}.mp4"
        try:
            views[view] = _movie(path, size)
        except (
            ValueError,
            KeyError,
            ZeroDivisionError,
            subprocess.CalledProcessError,
        ) as error:
            raise ValueError(f"{path.name}: {error}") from error
    if len({v["sampled_luma_sha256"] for v in views.values()}) != len(views):
        raise ValueError("Duplicate camera movies")
    return dict(id=data["id"], club=data["club"], fps=FPS, views=views)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    print(json.dumps(check(parser.parse_args().folder), indent=2, allow_nan=False))
