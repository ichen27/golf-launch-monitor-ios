"""Package finished Lead batches as self-contained 240 Hz H.264 archives.

Run on the render host with NumPy and FFmpeg. Each input directory is immutable
after complete.json. Each tar is published atomically and includes the original
manifest, compressed clip hashes and decoded luma error. No overlay is added.
"""

import argparse
import concurrent.futures
import hashlib
import json
import math
import os
import re
import subprocess
import tarfile
import tempfile
import time
from pathlib import Path

import numpy as np

if __package__:
    from . import omni_eval
else:
    import omni_eval

SCHEMA = "dimple-lead-ultrawide-v1"
SHAPE = (37, 540, 960)
TICKS = list(range(-12, 25))
BATCH = re.compile(r"(Bay|Home|Fairway|Range)-[0-9]{6}")


def digest(path):
    result = hashlib.sha256()
    with path.open("rb") as fp:
        for part in iter(lambda: fp.read(1 << 20), b""):
            result.update(part)
    return result.hexdigest()


def ffmpeg(*args, pixels=None):
    return subprocess.run(
        [
            os.environ.get("FFMPEG", "ffmpeg"),
            "-hide_banner",
            "-loglevel",
            "error",
            *args,
        ],
        input=pixels,
        stdout=subprocess.PIPE,
        check=True,
        timeout=120,
    ).stdout


def luma(path):
    """Read the original analysis bytes, or H.264's Y plane without range scaling."""
    path = Path(path)
    if path.suffix == ".npz":
        with np.load(path, allow_pickle=False) as pack:
            frames = pack["frames"]
    elif path.suffix == ".mp4":
        data = ffmpeg(
            "-threads",
            "2",
            "-i",
            str(path),
            "-vsync",
            "0",
            "-vf",
            "extractplanes=y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "gray",
            "-",
        )
        frames = np.frombuffer(data, dtype=np.uint8).reshape(SHAPE)
    else:
        raise ValueError("Expected a 240 Hz Lead NPZ or MP4")
    if frames.dtype != np.uint8 or frames.shape != SHAPE:
        raise ValueError("Unexpected analysis raster or frame count")
    return frames


def encode(src, dest, qp):
    """No reference positions or masks enter the encoder."""
    y = luma(src)
    with np.load(src, allow_pickle=False) as pack:
        has_color = "chroma" in pack
        uv = pack["chroma"] if has_color else np.full((37, 270, 480, 2), 128, np.uint8)
    if uv.shape != (37, 270, 480, 2) or uv.dtype != np.uint8:
        raise ValueError("Expected centered 4:2:0 chroma")
    raw = np.concatenate(
        [y.reshape(37, -1), uv[..., 0].reshape(37, -1), uv[..., 1].reshape(37, -1)],
        axis=1,
    )
    ffmpeg(
        "-n",
        "-f",
        "rawvideo",
        "-pixel_format",
        "yuvj420p",
        "-video_size",
        "960x540",
        "-framerate",
        "240",
        "-i",
        "-",
        "-an",
        "-threads",
        "2",
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-qp",
        str(qp),
        "-color_range",
        "pc",
        "-colorspace",
        "smpte170m",
        "-movflags",
        "+faststart",
        str(dest),
        pixels=raw.tobytes(),
    )
    decoded = luma(dest)
    error = decoded.astype(np.float32) - y
    mse = float(np.mean(error**2))
    if mse > 8 or (qp == 0 and mse):
        raise ValueError(
            f"Excessive coding error or shifted Y range in {dest.name}: {mse}"
        )
    return dict(
        file=dest.name,
        encoded_bytes=dest.stat().st_size,
        has_color=has_color,
        qp=qp,
        sha256=digest(dest),
        decoded_luma_sha256=hashlib.sha256(decoded).hexdigest(),
        mae_y=float(np.mean(np.abs(error))),
        max_error_y=int(np.amax(np.abs(error))),
        psnr_y_db=10 * math.log10(255**2 / mse) if mse else None,
    )


def package(source, output, qp):
    """A complete, individually verifiable archive is the only success marker."""
    if not BATCH.fullmatch(source.name) or not 0 <= qp <= 16:
        raise ValueError("Expected a venue batch and QP 0–16")
    metadata = (source / "complete.json").read_bytes()
    payload = json.loads(metadata)
    if (
        payload["schema"] != SCHEMA
        or payload["clock_hz"] != 240
        or payload["probe"]
        or not payload["clips"]
        or payload["renderer"] != "PathTracing"
    ):
        raise ValueError("Only complete unmarked RTX training captures may be packed")
    omni_eval.require_receipt(payload.get("scene"))
    offset = omni_eval.BAG_OFFSETS.get(payload.get("expansion_sha256"))
    venue, start = source.name.split("-")
    first = int(start)
    manifest = source / "manifest.json"
    if (
        payload.get("face_sha256") != omni_eval.LEAD_FACE_HASH
        or offset is None
        or first < offset
        or first + len(payload["clips"]) > offset + 10000
        or not manifest.is_file()
        or manifest.read_bytes() != metadata
    ):
        raise ValueError(
            "Unapproved Lead motion package, face reference or camera batch"
        )
    target = output / (source.name + ".tar")
    if target.exists():
        raise FileExistsError(target)
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        directory = Path(tmp) / source.name
        directory.mkdir()
        (directory / "source.json").write_bytes(metadata)
        details = []
        for index, clip in enumerate(payload["clips"], first):
            name = clip["file"]
            if (
                not re.fullmatch(r"[A-Za-z0-9_-]+\.npz", name)
                or clip["ticks"] != TICKS
                or clip["view"] != "lead"
                or clip["venue"] != venue
                or clip.get("seed") != 4 * index + omni_eval.VENUES.index(venue)
            ):
                raise ValueError("Unexpected movie source")
            src = source / name
            if src.is_symlink() or digest(src) != clip["sha256"]:
                raise ValueError(f"Bad input digest for {name}")
            movie = directory / src.with_suffix(".mp4").name
            info = encode(src, movie, qp)
            details.append(info)
            clip.update(
                source_file=name,
                source_sha256=clip["sha256"],
                file=movie.name,
                sha256=info["sha256"],
                decoded_luma_sha256=info["decoded_luma_sha256"],
            )
        payload["codec"] = "H.264 4:2:0 BT.601 full range"
        packed = json.dumps(payload, allow_nan=False)
        for name in ("manifest.json", "complete.json"):
            (directory / name).write_text(packed)
        receipt = dict(
            source_sha256=digest(directory / "source.json"),
            manifest_sha256=digest(directory / "manifest.json"),
            clips=details,
        )
        (directory / "receipt.json").write_text(json.dumps(receipt, allow_nan=False))
        temp = Path(tmp) / target.name
        with tarfile.open(temp, "x") as tar:
            tar.add(directory, arcname=directory.name)
        # Do not replace an archive if another packer finished first.
        os.link(temp, target)
        print("PACKED", target.name, target.stat().st_size, digest(target), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--qp", type=int, default=13, choices=range(17))
    parser.add_argument("--workers", type=int, default=1, choices=range(1, 9))
    parser.add_argument("--watch", action="store_true")
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.workers) as pool:
        while True:
            jobs = sorted(
                path.parent
                for path in args.source.glob("*/complete.json")
                if BATCH.fullmatch(path.parent.name)
                and not (args.output / (path.parent.name + ".tar")).exists()
            )
            if jobs:
                list(pool.map(lambda path: package(path, args.output, args.qp), jobs))
            if not args.watch or (args.output / "STOP").exists():
                break
            time.sleep(3)


if __name__ == "__main__":
    main()
