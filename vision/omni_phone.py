"""Phone-like acquisition from sharp RGB subframes. See docs/OMNI-PHONE.md."""

import argparse
import hashlib
import json
import subprocess
from dataclasses import dataclass, fields
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory

import numpy as np

from .omni_exposure import schedule


@dataclass(frozen=True)
class PhoneProfile:
    """Parameters at output resolution. Exposure and readout are in seconds."""

    width: int
    height: int
    focal_px: float
    exposure_s: float = 0.001
    readout_s: float = 0.0025
    samples: int = 8
    scan_axis: str = "y"
    fps: float = 240
    iso: float | None = None
    k1: float = -0.015
    blur_sigma_px: float = 0.6
    gamma: float = 2.2
    rgb_gain: tuple[float, float, float] = (1.02, 1.0, 0.98)
    shot_sigma: float = 0.008
    read_sigma: float = 0.001
    observation_count: int = 0

    @classmethod
    def from_observations(cls, records, *, width, height, **assumptions):
        """Summarize one mode of development capture metadata, without retaining IDs.

        Records contain split, capture and calibration. Focal length is at
        Dimple's half resolution. Zero calibration placeholders are ignored.
        """
        rows = list(records)
        if not rows:
            raise ValueError("Provide development metadata for one camera mode")
        exposures, isos, focals, rates = [], [], [], []
        for row in rows:
            if row["split"] not in ("dev", "private development"):
                raise ValueError("Only development observations are supported")
            cap = row["capture"]
            if (cap["width"], cap["height"]) != (1920, 1080) or cap.get("demo"):
                raise ValueError("Expected a recorded Dimple 1920x1080 capture")
            exposures.append(cap["exposure"])
            isos.append(cap["iso"])
            focals.append(row["calibration"]["focal"])
            rates.append(cap["fps"])
        for values in (exposures, isos, focals, rates):
            if not np.isfinite(values).all() or min(values) <= 0:
                raise ValueError("Invalid observation")
        if (
            width * 9 != height * 16
            or len(set(rates)) != 1
            or max(exposures) > 1 / rates[0]
        ):
            raise ValueError("Use a single frame rate, valid exposure and 16:9 output")
        return cls(
            width=width,
            height=height,
            focal_px=median(focals) * width / 960,
            fps=rates[0],
            exposure_s=median(exposures),
            iso=median(isos),
            observation_count=len(rows),
            **assumptions,
        )

    def sources(self):
        """Per-parameter attribution for a render manifest."""
        info = {f.name: "illustrative or caller supplied" for f in fields(self)}
        info.update(
            width="output raster",
            height="output raster",
            samples="quadrature",
            observation_count="development record count",
        )
        if self.observation_count:
            for key in ("fps", "iso", "exposure_s"):
                info[key] = "development capture metadata median"
            info["focal_px"] = "development setup focal median scaled from 960px width"
        return info


class PhoneCamera:
    """Top-down, RGB uint8 input and output, one sharp render per offset."""

    def __init__(self, profile, seed=0):
        p = self.profile = profile
        if any(
            isinstance(n, bool) or not isinstance(n, int) or n < 1
            for n in (p.width, p.height)
        ):
            raise ValueError("Expected positive raster dimensions")
        positive = (p.focal_px, p.gamma, p.fps, *p.rgb_gain)
        if p.iso is not None:
            positive += (p.iso,)
        nonnegative = (p.shot_sigma, p.read_sigma, p.blur_sigma_px)
        if (
            not np.isfinite((*positive, *nonnegative, p.k1)).all()
            or min(positive) <= 0
            or min(nonnegative) < 0
            or len(p.rgb_gain) != 3
            or p.scan_axis not in ("x", "y")
            or p.exposure_s > 1 / p.fps
        ):
            raise ValueError("Invalid phone camera parameters")
        length = p.width if p.scan_axis == "x" else p.height
        self.offsets, weights = schedule(length, p.exposure_s, p.readout_s, p.samples)
        self.weights = weights.T.astype(np.float32).reshape(
            (p.samples, 1, p.width, 1)
            if p.scan_axis == "x"
            else (p.samples, p.height, 1, 1)
        )
        self.rng = np.random.default_rng(seed)
        self.center = np.array([(p.width - 1) / 2, (p.height - 1) / 2])
        self.lut = (np.arange(256, dtype=np.float32) / 255) ** p.gamma
        self.maps = self._inverse_maps() if p.k1 else None

    def map_points(self, xy):
        """Map ideal pixel centers to distorted centers at the same instant."""
        xy = np.asarray(xy, dtype=float)
        if xy.shape[-1:] != (2,) or not np.isfinite(xy).all():
            raise ValueError("Expected finite (..., 2) pixels")
        delta = xy - self.center
        r2 = np.sum((delta / self.profile.focal_px) ** 2, axis=-1, keepdims=True)
        return self.center + delta * (1 + self.profile.k1 * r2)

    def _inverse_maps(self):
        p = self.profile
        cx, cy = self.center
        x = np.arange(p.width, dtype=np.float32)[None, :] - float(cx)
        y = np.arange(p.height, dtype=np.float32)[:, None] - float(cy)
        # Solve s + k1 * r_distorted^2 * s^3 = 1 on the monotonic branch.
        a = (p.k1 / p.focal_px**2) * (x * x + y * y)
        if a.min() <= -4 / 27:
            raise ValueError("Distortion folds inside the output raster")
        s = np.ones_like(a)
        for _ in range(10):
            term = a * s * s
            s -= (s * (1 + term) - 1) / (1 + 3 * term)
        if not np.allclose(s * (1 + a * s * s), 1, atol=1e-6):
            raise ValueError("Distortion inversion failed")
        return (x * s + float(cx), y * s + float(cy))

    def frame(self, images):
        """Integrate in approximate linear light with timing in sensor coordinates."""
        p = self.profile
        if self.maps is not None or p.blur_sigma_px:
            import cv2

        light = np.zeros((p.height, p.width, 3), dtype=np.float32)
        for image, weight in zip(images, self.weights, strict=True):
            image = np.asarray(image)
            if image.dtype != np.uint8 or image.shape != light.shape:
                raise ValueError("Expected one HxWx3 RGB uint8 image per offset")
            sample = self.lut[image]
            if self.maps is not None:
                sample = cv2.remap(
                    sample,
                    *self.maps,
                    cv2.INTER_LINEAR,
                    borderMode=cv2.BORDER_REPLICATE,
                )
            if p.blur_sigma_px:
                sample = cv2.GaussianBlur(sample, (0, 0), p.blur_sigma_px)
            light += sample * weight
        if p.shot_sigma or p.read_sigma:
            sigma = np.sqrt(light * p.shot_sigma**2 + p.read_sigma**2)
            light += sigma * self.rng.standard_normal(light.shape, dtype=np.float32)
        light *= np.asarray(p.rgb_gain, dtype=np.float32)
        np.clip(light, 0, 1, out=light)
        np.power(light, 1 / p.gamma, out=light)
        return np.rint(light * 255).astype(np.uint8)


def h264_roundtrip(frames, fps=240, crf=18):
    """Encode then decode a short RGB clip with ffmpeg's libx264, no files."""
    return _codec(frames, fps, crf)


def _codec(frames, fps, crf, mp4=None):
    frames = np.asarray(frames)
    if (
        frames.ndim != 4
        or frames.shape[-1] != 3
        or frames.dtype != np.uint8
        or not frames.size
    ):
        raise ValueError("Expected nonempty NxHxWx3 RGB uint8 frames")
    _, h, w, _ = frames.shape
    if w % 2 or h % 2 or not np.isfinite(fps) or fps <= 0 or not 1 <= crf <= 51:
        raise ValueError("Expected even dimensions, positive fps and CRF in [1, 51]")

    def run(args, data, destination="pipe:1"):
        result = subprocess.run(
            [
                "ffmpeg",
                "-nostdin",
                "-v",
                "error",
                "-filter_threads",
                "1",
                *args,
                destination,
            ],
            input=data,
            capture_output=True,
            timeout=120,
        )
        if result.returncode:
            raise RuntimeError(result.stderr.decode(errors="replace"))
        return result.stdout

    mux = (
        [
            "-map_metadata",
            "-1",
            "-movflags",
            "+faststart",
            "-video_track_timescale",
            "60000",
            "-f",
            "mp4",
        ]
        if mp4 is not None
        else ["-f", "h264"]
    )
    encoded = run(
        [
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-video_size",
            f"{w}x{h}",
            "-framerate",
            str(fps),
            "-i",
            "pipe:0",
            "-an",
            "-c:v",
            "libx264",
            "-threads",
            "2",
            "-preset",
            "veryfast",
            "-profile:v",
            "high",
            "-bf",
            "0",
            "-crf",
            str(crf),
            "-pix_fmt",
            "yuv420p",
            *mux,
        ],
        frames.tobytes(),
        str(mp4) if mp4 is not None else "pipe:1",
    )
    if mp4 is not None:
        encoded = mp4.read_bytes()
    decoded = run(
        [
            "-threads",
            "2",
            "-f",
            "mp4" if mp4 is not None else "h264",
            "-i",
            "pipe:0",
            "-fps_mode",
            "passthrough",
            "-threads",
            "1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
        encoded,
    )
    if len(decoded) != frames.nbytes:
        raise RuntimeError("Decoded frame count mismatch")
    return np.frombuffer(decoded, dtype=np.uint8).reshape(frames.shape)


def _quality(path, frames, decoded, crf):
    probe = subprocess.run(
        [
            "ffprobe",
            "-v",
            "error",
            "-show_entries",
            "stream=codec_name,profile,width,height,pix_fmt,has_b_frames,avg_frame_rate,nb_frames",
            "-of",
            "json",
            str(path),
        ],
        check=True,
        capture_output=True,
    )
    streams = json.loads(probe.stdout)["streams"]
    expected = dict(
        codec_name="h264",
        profile="High",
        width=frames.shape[2],
        height=frames.shape[1],
        pix_fmt="yuv420p",
        has_b_frames=0,
        avg_frame_rate="240/1",
        nb_frames=str(len(frames)),
    )
    if len(streams) != 1 or any(streams[0].get(k) != v for k, v in expected.items()):
        raise ValueError(f"Unexpected MP4 stream layout {streams}")
    error = np.subtract(frames, decoded, dtype=np.float32)
    np.abs(error, out=error)
    return dict(
        stream=streams[0],
        crf=crf,
        sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
        codec_mae_rgb=float(error.mean()),
        codec_max_error_rgb=int(error.max()),
        mean_decoded_rgb=decoded.mean(axis=(0, 1, 2)).tolist(),
        repeated_adjacent_frames=sum(
            np.array_equal(a, b) for a, b in zip(decoded, decoded[1:], strict=False)
        ),
    )


def process_folder(source, destination, *, frames=16, crf=18, answers=None):
    """Build a blind video and separate local diagnostics from a sharp render plan."""
    import cv2

    source, destination = Path(source), Path(destination)
    plan = json.loads((source / "plan.json").read_text())
    if answers is not None and (plan.get("review_only") or plan.get("scan")):
        raise ValueError("Visual comparisons cannot be paired with training labels")
    if plan.get("interaction", {}).get("training_ok") is False:
        raise ValueError(
            "Ground screen failed. Keep the stage for geometry inspection only."
        )
    p = PhoneProfile(**plan["phone"])
    if (
        (p.width, p.height) not in ((960, 540), (1920, 1080))
        or p.fps != 240
        or frames < 1
    ):
        raise ValueError(
            "The pilot requires a nonempty 960x540 or 1920x1080 clip at 240 fps"
        )
    camera = PhoneCamera(p, seed=plan["scene"]["seed"])
    intrinsics = plan["camera"]
    if intrinsics.get("focal", p.focal_px) != p.focal_px:
        raise ValueError("Sharp and phone focal lengths disagree")
    if (intrinsics["width"], intrinsics["height"]) != (p.width, p.height):
        raise ValueError("Sharp camera and phone dimensions disagree")
    if "frames" in plan and len(plan["frames"]) != frames:
        raise ValueError("Frame count differs from plan")
    for key, value in (
        ("samples", p.samples),
        ("fps", p.fps),
        ("exposure", p.exposure_s),
        ("readout", p.readout_s),
    ):
        if key in plan and plan[key] != value:
            raise ValueError(f"Plan and phone disagree on {key}")
    expected = [
        [source / f"sharp-{i:03d}-{s:02d}.png" for s in range(p.samples)]
        for i in range(frames)
    ]
    if set(source.glob("sharp-*.png")) != {
        path for group in expected for path in group
    }:
        raise ValueError(f"Expected exactly {frames} groups of {p.samples} sharp PNGs")
    mapped = None
    if answers is not None:
        data = json.loads(Path(answers).read_text())
        mapped = {name: camera.map_points(xy).tolist() for name, xy in data.items()}
    destination.mkdir(parents=True, exist_ok=True)
    names = ["blind.mp4", "decoded.npy", "quality.json", "mapped_answers.json"]
    if any((destination / name).exists() for name in names):
        raise FileExistsError("Use a destination without previous clip outputs")

    def read_rgb(path):
        image = cv2.imread(str(path), cv2.IMREAD_UNCHANGED)
        if (
            image is None
            or image.dtype != np.uint8
            or image.ndim != 3
            or image.shape[-1] not in (3, 4)
        ):
            raise ValueError(f"Expected an 8-bit RGB PNG at {path.name}")
        if image.shape[-1] == 4 and np.any(image[:, :, 3] != 255):
            raise ValueError("Composite transparent inputs against the scene first")
        return image[:, :, 2::-1]

    integrated = np.stack([camera.frame(map(read_rgb, group)) for group in expected])
    with TemporaryDirectory(dir=destination) as temporary:
        folder = Path(temporary)
        mp4 = folder / "blind.mp4"
        decoded = _codec(integrated, p.fps, crf, mp4)
        report = _quality(mp4, integrated, decoded, crf)
        np.save(folder / "decoded.npy", decoded, allow_pickle=False)
        (folder / "quality.json").write_text(
            json.dumps(report, indent=2, allow_nan=False) + "\n"
        )
        if mapped is not None:
            (folder / "mapped_answers.json").write_text(
                json.dumps(mapped, allow_nan=False) + "\n"
            )
        for output in folder.iterdir():
            output.rename(destination / output.name)
    return report


def main():
    parser = argparse.ArgumentParser(
        description="Expose sharp subframes and encode a blind 540p or 1080p H.264 clip."
    )
    parser.add_argument("source", type=Path)
    parser.add_argument("destination", type=Path)
    parser.add_argument("--frames", type=int, default=16)
    parser.add_argument("--crf", type=int, default=18)
    parser.add_argument(
        "--answers", type=Path, help="Separate JSON mapping names to ideal pixel arrays"
    )
    print(json.dumps(process_folder(**vars(parser.parse_args())), indent=2))


if __name__ == "__main__":
    main()
