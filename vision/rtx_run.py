"""Lock the complete RTX refit before inference and all returns before scoring."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import importlib.metadata
import subprocess
import sys
from pathlib import Path

from vision.temporal_stream import checksum, read, write

ARMS = ("ball", "register", "temporal", "metrics", "control", "setup", "shared")


def digest_files(root, paths):
    return {
        p.relative_to(root).as_posix(): checksum(p)
        for p in sorted(paths)
        if p.is_file()
    }


def fingerprint(root):
    proof = read(root / "protocol/verified-full.json")
    if proof["main"]["test_fraction"] != 0.15 or len(proof["files"]) != 117:
        raise ValueError("Unverified evaluation assets")
    for key, row in proof["files"].items():
        path = root / "video" / key
        if (
            checksum(path.with_suffix(".mp4")) != row["video"]
            or checksum(path.with_suffix(".json")) != row["receipt"]
        ):
            raise ValueError("Changed camera bundle")
    previous = Path(read(root / "protocol/sources.json")["previous"])
    history = digest_files(
        previous,
        [
            previous / "protocol/references.json",
            previous / "provenance/real/recipe.json",
            previous / "provenance/real/truth.json",
        ],
    )
    if (
        len(history) != 3
        or history["provenance/real/truth.json"]
        != read(previous / "protocol/references.json")["phone"]
    ):
        raise ValueError("Changed historical replay")
    files = [root / "RUN.md"]
    for section in ("settings", "timeline", "protocol"):
        files.extend((root / section).glob("*.json"))
    for arm in ARMS:
        folder = root / arm
        if not (folder / "training.json").is_file():
            raise ValueError("Missing fit for " + arm)
        files.extend(
            p
            for p in folder.rglob("*")
            if p.name not in {"predictions.json", "receipt.json", "scores.json"}
        )
    repo = Path(__file__).resolve().parents[1]
    code = [*(repo / "vision").glob("*.py"), repo / "iOS/Tools/shared_schema.py"]
    code.extend((repo / "vision/models/active").glob("*.py"))
    code.extend(
        repo / "iOS/Core" / (name + ".swift")
        for name in ("Ball", "Calibration", "Launch", "Spin", "HorizontalDelivery")
    )
    code.extend(
        [repo / "iOS/Tools/SharedContact.swift", repo / "iOS/Tools/portable/simd.swift"]
    )
    if not all(p.is_file() for p in code):
        raise ValueError("Incomplete code snapshot")
    import cv2

    code.extend((repo / "examples/dimple-camera").glob("*.json"))
    return dict(
        history=history,
        assets=digest_files(root, files),
        code=digest_files(repo, code),
        python=sys.version,
        opencv=cv2.__version__,
        versions={
            k: importlib.metadata.version(k)
            for k in ("numpy", "scipy", "scikit-learn", "torch")
        },
    )


def freeze(root):
    if any((root / k / "predictions.json").exists() for k in ARMS):
        raise ValueError("Pre-existing returns")
    write(root / "frozen.json", fingerprint(root))


def seals(root):
    files = [root / "frozen.json"]
    for arm in ARMS:
        folder = root / arm
        files.append(folder / "predictions.json")
        if arm != "temporal":
            files.append(folder / "receipt.json")
    if not all(f.is_file() for f in files):
        raise ValueError("Missing blind predictions")
    return digest_files(root, files)


def execute(root, action):
    if action not in ("predict", "score"):
        raise ValueError("Invalid run stage")
    frozen = read(root / "frozen.json")
    if fingerprint(root) != frozen:
        raise ValueError("Changed submission")
    returns = root / "predictions.json"
    if action == "predict" and returns.exists():
        raise ValueError("Evaluation already sealed")
    if action == "score" and read(returns) != seals(root):
        raise ValueError("Changed predictions")
    for arm in ARMS:
        print(action, arm, flush=True)
        subprocess.run(
            [sys.executable, "-B", "-u", "-m", "vision.rtx_" + arm, str(root), action],
            check=True,
        )
    if fingerprint(root) != frozen:
        raise ValueError("Changed inputs during evaluation")
    if action == "predict":
        write(returns, seals(root))
    elif read(returns) != seals(root):
        raise ValueError("Changed returns during scoring")


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("action", choices=("freeze", "predict", "score"))
    args = p.parse_args()
    if args.action == "freeze":
        freeze(args.root)
    else:
        execute(args.root, args.action)


if __name__ == "__main__":
    main()
