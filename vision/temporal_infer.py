"""Predict from opaque video inputs. This entrypoint never reads the answer keys."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
from pathlib import Path

import numpy as np

from vision.temporal_clock import estimate
from vision.temporal_features import STRIKE, peaks, signals, window
from vision.temporal_model import MODELS, Forest
from vision.temporal_sequences import PANELS
from vision.temporal_stream import checksum, decode, read, write


def fingerprint(root):
    files = ["models/" + name + ".npz" for name in MODELS]
    files += [
        "models/training.json",
        "models/thresholds.json",
        "protocol/RUN.md",
        "protocol/features.json",
        "protocol/streams.json",
        "protocol/coverage.json",
        "protocol/assets.json",
        "protocol/references.json",
    ]
    return dict(
        assets={name: checksum(root / name) for name in files},
        code={
            f.name: checksum(f)
            for f in sorted(Path(__file__).parent.glob("*.py"))
            if f.name.startswith("temporal_")
            or f.name
            in {
                "tee_registration.py",
                "measurement_score.py",
                "trajectory_score.py",
                "measurement_splits.py",
            }
        },
    )


def freeze(root):
    write(root / "frozen.json", fingerprint(root))


def decisions(raw, frames, times, models, thresholds):
    """Threshold the same ordered stream in both arms. Cache shared optical fits."""
    out = {}
    fits = {}
    for name, history in MODELS.items():
        probabilities = models[name].predict(window(raw, history))
        p = probabilities[:, STRIKE]
        alerts = []
        for i in peaks(p, thresholds[name]["threshold"]):
            if i not in fits:
                # The optical clock is retrospective. It may examine up to
                # six more frames; the classifier itself has zero lookahead.
                fit = estimate(frames, i, times=times)
                fits[i] = dict(trigger=i, **fit)
            alerts.append(dict(fits[i], prob=float(p[i])))
        out[name] = alerts
    return out


def predict(root, role, real=None):
    if role not in ("real", "dev", "test"):
        raise ValueError("Unknown role")
    if read(root / "frozen.json") != fingerprint(root):
        raise ValueError("Changed submission")
    dest = root / "returns" / role
    dest.mkdir(parents=True, exist_ok=False)
    models = {name: Forest(root / "models" / (name + ".npz")) for name in MODELS}
    thresholds = read(root / "models/thresholds.json")
    if role == "real":
        if real is None:
            raise ValueError("Real inputs required")
        output = {}
        for f in sorted(real.glob("*.npz")):
            with np.load(f, allow_pickle=False) as clip:
                frames, times = clip["pixels"], clip["times"]
            x, _ = signals(frames)
            output[f.name] = dict(
                results=decisions(x, frames, times, models, thresholds),
                times=times.tolist(),
                sha256=checksum(f),
            )
        if not output:
            raise ValueError("No phone inputs")
        write(dest / "replay.json", output)
        write(dest / "receipt.json", {"replay": checksum(dest / "replay.json")})
        return
    manifest = [s for s in read(root / "protocol/features.json") if s["split"] == role]
    for panel in PANELS:
        result = {}
        for s in manifest:
            if s["panel"] != panel:
                continue
            code = s["file"]
            f = root / "features" / role / panel / (code + ".npz")
            if checksum(f) != s["features"]:
                raise ValueError("Changed feature stream")
            frames = decode(root / "streams" / role / f.name, panel == "covered")

            if hashlib.sha256(frames.tobytes()).hexdigest() != s["pixels"]:
                raise ValueError("Changed RGB input")
            with np.load(f, allow_pickle=False) as features:
                raw = features["raw"]
            if len(frames) != len(raw):
                raise ValueError("Unexpected frame count")
            result[code] = decisions(raw, frames, None, models, thresholds)
            if len(result) % 50 == 0:
                print(role, panel, len(result), flush=True)
        if len(result) != {"dev": 234, "test": 351}[role]:
            raise ValueError("Incomplete predictions")
        write(dest / (panel + ".json"), result)
    write(dest / "receipt.json", {k: checksum(dest / (k + ".json")) for k in PANELS})


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("action", choices=("freeze", "dev", "real", "test"))
    parser.add_argument("--inputs", type=Path)
    args = parser.parse_args()
    if args.action == "freeze":
        freeze(args.root)
    else:
        predict(args.root, args.action, args.inputs)
