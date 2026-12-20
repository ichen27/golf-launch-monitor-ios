"""Verify a returned RTX burst against its local synthetic plan and make a slow replay."""

import argparse
import json
from pathlib import Path

import numpy as np

from vision.engine_video import digest
from vision.omni_render import CLASSES


def inspect_frame(rgb, coverage, label):
    """Exposure-weighted silhouette centers can differ from the projected sphere center."""
    if any(a.dtype != np.uint8 or a.shape != (540, 960, 3) for a in (rgb, coverage)):
        raise ValueError("Expected 960 x 540 byte RGB and coverage")
    if np.ptp(rgb) < 10:
        raise ValueError("Empty or constant frame")
    mass = coverage.astype(np.float64).sum(axis=(0, 1)) / 255
    center = None
    error = None
    if mass[0] > 0:
        ball = coverage[:, :, 0].astype(float)
        center = [
            float((ball.sum(axis=axis) @ np.arange(ball.shape[1 - axis])) / ball.sum())
            for axis in (0, 1)
        ]
        error = float(np.linalg.norm(np.subtract(center, label["ballXYDiameter"][:2])))
    return dict(
        coveragePixels=dict(zip(CLASSES, mass.tolist(), strict=True)),
        ballCentroid=center,
        offsetPixels=error,
    )


def read_burst(root, rtx):
    plan = json.loads((root / "plan.json").read_text())
    answers = json.loads((root / "answers.json").read_text())
    complete = json.loads((rtx / "complete.json").read_text())
    if not (
        complete["planHash"] == answers["planHash"] == digest(plan)
        and tuple(complete["classes"]) == CLASSES
        and complete["frames"] == len(answers["frames"]) == len(plan["frames"]) == 16
    ):
        raise ValueError("Render, plan and local answers do not match")
    baseline = np.load(root / "baseline.npy", allow_pickle=False, mmap_mode="r")
    if baseline.shape != (16, 540, 960, 3) or baseline.dtype != np.uint8:
        raise ValueError("Missing baseline frames")
    for index, label in enumerate(answers["frames"]):
        with np.load(rtx / f"{index:03d}.npz", allow_pickle=False) as data:
            rgb, coverage = data["rgb"], data["coverage"]
        stats = inspect_frame(rgb, coverage, label)
        yield baseline[index], rgb, coverage, label, stats


def panel(baseline, rgb, coverage, label, stats, heading):
    import cv2

    out = np.full((900, 1600, 3), [16, 22, 25], dtype=np.uint8)

    def text(line, x, y, scale=0.68, color=(225, 232, 229)):
        cv2.putText(
            out, line, (x, y), cv2.FONT_HERSHEY_SIMPLEX, scale, color, 1, cv2.LINE_AA
        )

    text(heading, 40, 52, 0.88)
    text(f"{label['seconds'] * 1000:+06.2f} ms", 1350, 52, 0.86, (147, 225, 189))
    # Use the same projected ball patch for both views, even during occlusion.
    x, y, _ = label["ballXYDiameter"]
    cx = int(np.clip(round(x), 125, 835))
    cy = int(np.clip(round(y), 64, 476))
    for left, img, title in ((40, baseline, "Dimple"), (810, rgb, "Omniverse RTX")):
        text(title, left, 100, 0.62)
        out[120:542, left : left + 750] = cv2.resize(
            img, (750, 422), interpolation=cv2.INTER_AREA
        )
        crop = img[cy - 64 : cy + 64, cx - 125 : cx + 125]
        out[570:826, left : left + 500] = cv2.resize(
            crop, (500, 256), interpolation=cv2.INTER_NEAREST
        )
    text("2x ball detail", 564, 605, 0.61)
    text("240 fps source", 564, 650, 0.55)
    text("60x slower", 564, 684, 0.55)
    text("Visible ball area", 564, 754, 0.55)
    text(f"{stats['coveragePixels']['ball']:.1f} px", 564, 791, 0.65, (252, 239, 152))
    mask = coverage[cy - 64 : cy + 64, cx - 125 : cx + 125]
    colors = np.array([[252, 239, 152], [101, 201, 238], [200, 151, 247]], float)
    out[570:698, 1310:1560] = np.clip(mask @ colors / 255, 0, 255).astype(np.uint8)
    for j, name in enumerate(CLASSES):
        text(name.title(), 1330, 730 + 32 * j, 0.53, tuple(colors[j]))
    text(
        "Synthetic impact study    /    Simulated camera and visibility    /    No phone footage",
        40,
        871,
        0.61,
        (158, 176, 178),
    )
    return out


def review(root, rtx, out):
    import subprocess

    from PIL import Image

    plan = json.loads((root / "plan.json").read_text())
    answers = json.loads((root / "answers.json").read_text())
    outcome = "Practice swing" if answers["control"] else "Strike"
    title = f"{plan['club']}    /    {outcome}    /    {plan['light'].title()} light"
    out.mkdir(parents=True, exist_ok=False)
    report = []
    cmd = [
        "ffmpeg",
        "-v",
        "error",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-s",
        "1600x900",
        "-r",
        "4",
        "-i",
        "-",
        "-c:v",
        "libx264",
        "-threads",
        "2",
        "-crf",
        "16",
        "-pix_fmt",
        "yuv420p",
        "-movflags",
        "+faststart",
        str(out / "review.mp4"),
    ]
    with subprocess.Popen(cmd, stdin=subprocess.PIPE) as writer:
        for i, row in enumerate(read_burst(root, rtx)):
            report.append(row[-1])
            image = panel(*row, title)
            if i == 7:
                Image.fromarray(image).save(out / "departure.jpg", quality=94)
            writer.stdin.write(image.tobytes())
        writer.stdin.close()
        if writer.wait():
            raise RuntimeError("Movie encoding failed")
    if any(not any(r["coveragePixels"][k] for r in report) for k in CLASSES):
        raise ValueError("A class is missing throughout the burst")
    (out / "visibility.json").write_text(
        json.dumps(report, indent=2, allow_nan=False) + "\n"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for path in ("root", "rtx", "out"):
        parser.add_argument(path, type=Path)
    args = parser.parse_args()
    review(args.root, args.rtx, args.out)
