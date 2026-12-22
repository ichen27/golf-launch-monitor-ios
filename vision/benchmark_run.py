"""Run the released regulation research pipeline on sanitized launch-v1 inputs."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from hashlib import sha256
from pathlib import Path

import numpy as np

from vision.scene import Camera
from vision.trajectory_fit import measure

INDEX = Path(__file__).resolve().parents[1] / "examples" / "benchmark"


def locked(path, digest):
    data = path.read_bytes()
    if sha256(data).hexdigest() != digest:
        raise ValueError(f"Wrong benchmark file: {path.name}")
    return json.loads(data)


def inputs(directory, lock):
    manifest = locked(
        directory / (lock["split"] + "-inputs.json"), lock["inputs_sha256"]
    )
    if len(manifest) != lock["count"] or set(
        p.stem for p in directory.glob("*.npz")
    ) != set(manifest):
        raise ValueError("Need exactly one split in the input directory")
    for uid, setup in manifest.items():
        path = directory / (uid + ".npz")
        if sha256(path.read_bytes()).hexdigest() != setup["sha256"]:
            raise ValueError(f"Changed clip {uid}")
        yield uid, setup, path


def run(directory, lock, dense, precision, device):
    from vision.trajectory import (
        DenseBall,
        PrecisionNet,
        detect,
        downsample,
        load_model,
        refine,
    )
    from vision.trajectory_detect import read_frames

    detector = load_model(DenseBall(), dense, device)
    detail = load_model(PrecisionNet(), precision, device)
    predictions = {}
    for uid, setup, path in inputs(directory, lock):
        frames = read_frames(path)
        hits = detect(detector, downsample(frames), device)
        points = refine(detail, frames, hits, device)
        config = dict(setup["camera"])
        for name in ("eye", "aim"):
            config[name] = np.array(config[name])
        _, est = measure(Camera(**config), points)
        predictions[uid] = est[:3] if est else None
        if len(predictions) % 50 == 0:
            print(len(predictions), flush=True)
    return dict(
        inputs_sha256=lock["inputs_sha256"],
        predictions=predictions,
        model="DenseBall + PrecisionNet / regulation fit",
        device=device,
        weights=[sha256(path.read_bytes()).hexdigest() for path in [dense, precision]],
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("split", choices=["dev", "test"])
    parser.add_argument("dense", type=Path)
    parser.add_argument("precision", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--device", default="cpu")
    args = parser.parse_args()
    lock = json.loads((INDEX / f"{args.split}-lock.json").read_text())
    report = run(args.directory, lock, args.dense, args.precision, args.device)
    with args.output.open("x") as f:
        json.dump(report, f, allow_nan=False, indent=2)
        f.write("\n")
