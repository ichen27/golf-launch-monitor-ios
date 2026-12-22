"""Run the iOS portrait detector and solver on calibrated, unlabeled impact bursts."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import os
import shutil
import struct
import subprocess
import tempfile
from pathlib import Path

from vision.dual_features import read_window
from vision.portrait_export import MAGIC

FIELDS = (
    "mode",
    "station",
    "club",
    "eye",
    "matrix",
    "focal",
    "offset",
    "address",
    "scan",
    "exposure",
)


def validate_models(models):
    for name in (
        "PortraitSetup",
        "PortraitDense",
        "PortraitPrecision",
        "PortraitSolver",
    ):
        path = models / (name + ".bin")
        if not path.is_file() or not path.stat().st_size:
            raise ValueError(f"Missing asset {path}")
    with (models / "PortraitSolver.bin").open("rb") as f:
        if f.read(len(MAGIC)) != MAGIC:
            raise ValueError("Expected a trail-arm solver")


def predict(runner, path):
    meta, frames = read_window(path)
    if meta["mode"] != "portrait" or meta.get("station") != "trailArm":
        raise ValueError(f"Expected trail-arm camera metadata in {path}")
    payload = {key: meta[key] for key in FIELDS}
    if "teeMM" in meta:
        payload["teeMM"] = meta["teeMM"]
    data = json.dumps(dict(payload, id=path.stem), allow_nan=False).encode()
    runner.stdin.write(struct.pack("<I", len(data)))
    runner.stdin.write(data)
    runner.stdin.write(frames.tobytes())
    runner.stdin.flush()
    line = runner.stdout.readline()
    if not line or json.loads(line)["id"] != path.stem:
        raise ValueError(f"Incomplete native prediction for {path.name}")
    return line


def run(inputs, models, destination, binary):
    import cv2

    cv2.setNumThreads(1)
    validate_models(models)
    files = sorted(inputs.glob("*.json"))
    if not files:
        raise ValueError("Expected calibrated JSON and JPEG windows")
    if destination.exists():
        raise FileExistsError(destination)
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as scratch:
        # Bundle.main resolves beside the binary. Bind all four model files to
        # the same directory, even if a previous shell set an override.
        root = Path(scratch)
        executable = root / "native"
        shutil.copy(binary, executable)
        (root / "Portrait").symlink_to(models.resolve(), target_is_directory=True)
        env = os.environ.copy()
        env.pop("DIMPLE_PORTRAIT_DIR", None)
        result = root / "predictions.jsonl"
        with (
            result.open("xb") as out,
            subprocess.Popen(
                [executable], stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=env
            ) as runner,
        ):
            for i, path in enumerate(files, 1):
                out.write(predict(runner, path))
                if i % 100 == 0:
                    print(i, len(files), flush=True)
            runner.stdin.write(bytes(4))
            runner.stdin.close()
            if runner.wait():
                raise RuntimeError("Portrait burst evaluation failed")
        # Keep partial runs private and never replace a previous evaluation.
        os.link(result, destination)
    print(len(files), destination)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("inputs", type=Path)
    p.add_argument("models", type=Path)
    p.add_argument("destination", type=Path)
    p.add_argument("--binary", type=Path, default=Path("private/native/portrait-burst"))
    a = p.parse_args()
    run(a.inputs, a.models, a.destination, a.binary)
