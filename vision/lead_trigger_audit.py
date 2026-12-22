"""Replay the Lead trigger in isolation using a frozen, split-checked render roster."""

import argparse
import hashlib
import json
import math
import subprocess
from pathlib import Path

import numpy as np

from . import lead_temporal as lead
from .flight_optics import project
from .flight_study import digest, write
from .lead_video import SHAPE, ffmpeg


def decode(path, clip):
    """Check the archive and Y plane before forwarding full-range Y, Cb and Cr."""
    if (
        path.suffix != ".mp4"
        or path.is_symlink()
        or clip.get("chroma_format") != "bt601-full-centered-420"
        or digest(path) != clip["sha256"]
    ):
        raise ValueError(f"Changed or incompatible render {path.name}")
    data = ffmpeg(
        "-threads",
        "1",
        "-filter_threads",
        "1",
        "-i",
        str(path),
        "-vsync",
        "0",
        "-pix_fmt",
        "yuvj420p",
        "-f",
        "rawvideo",
        "-",
    )
    count, height, width = SHAPE
    n = height * width
    planes = np.frombuffer(data, dtype=np.uint8).reshape(count, n * 3 // 2)
    luma = np.ascontiguousarray(planes[:, :n])
    if hashlib.sha256(luma).hexdigest() != clip["decoded_luma_sha256"]:
        raise ValueError(f"Unexpected decoded luma {path.name}")
    return data


def replay(tool, pixels, focal, seed):
    result = subprocess.run(
        [str(tool.resolve()), "--lead-trigger", str(focal), *map(str, seed)],
        input=pixels,
        stdout=subprocess.PIPE,
        check=True,
        timeout=60,
    )
    return json.loads(result.stdout)


def summarize(rows, mode):
    moving = [row[mode] for row in rows if not row["stationary"]]
    controls = [row[mode] for row in rows if row["stationary"]]
    triggered = [r for r in moving if r["bursts"]]
    return {
        "moving": len(moving),
        "triggered": len(triggered),
        "multiple_bursts": sum(r["bursts"] > 1 for r in moving),
        "window_available": sum(
            r["before"] >= 12 and r["after"] >= 24 for r in triggered
        ),
        "within_one_tick": sum(abs(r["departure_tick"]) <= 1 for r in triggered),
        "stationary": len(controls),
        "false_triggers": sum(r["bursts"] > 0 for r in controls),
    }


def audit(root, tool, split):
    # Inventory all manifests once. Never add late arrivals partway through
    # the comparison or decode files outside the requested motion split.
    sources, _, info = lead.inventory(root)
    selected = [s for s in sources if lead.split(s[2]) == split]
    if not selected:
        raise ValueError("Empty trigger audit split")
    rows = []
    for token, path, clip in selected:
        camera = clip["camera"]
        x, y, diameter = project(camera, lead.address(clip))
        pixels = decode(path, clip)
        row = {
            "id": token,
            "sha256": clip["sha256"],
            "venue": clip["venue"],
            "light": clip["light"],
            "ball_color": clip["ball_color"],
            "stationary": clip["stationary"],
            "address_px": [x, y, diameter],
            "render_roll": camera["roll_deg"],
            "render_tilt": camera["pitch_deg"],
        }
        for mode, seed in [("default", (320, 270)), ("centered", (round(x), round(y)))]:
            hit = replay(tool, pixels, camera["focal"], seed)
            if hit["bursts"]:
                hit["address_error_px"] = math.dist(hit["rest"][:2], [x, y])
                # A one-tick shift uses one repeated endpoint in the model window.
                hit["distinct_source_ticks"] = max(0, 37 - abs(hit["departure_tick"]))
            row[mode] = hit
        rows.append(row)
    return {
        "schema": "dimple-lead-trigger-1",
        "split": split,
        "render_sha256": info["render_sha256"],
        "tool_sha256": digest(tool),
        "fixed_pose_degrees": {"tilt": 45, "roll": 0},
        "padding": {"repeat_first": 33, "repeat_last": 18},
        "summary": {mode: summarize(rows, mode) for mode in ("default", "centered")},
        "clips": rows,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("tool", type=Path)
    parser.add_argument("report", type=Path)
    parser.add_argument("--split", choices=("train", "dev", "test"), default="train")
    args = parser.parse_args()
    if args.report.exists():
        parser.error("Choose a new report path")
    report = audit(args.root, args.tool, args.split)
    write(args.report, report)
    print(json.dumps(report["summary"], sort_keys=True))


if __name__ == "__main__":
    main()
