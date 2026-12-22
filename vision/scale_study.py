"""Run each scaling experiment in its own process to release GPU memory."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import subprocess
import sys
from pathlib import Path

NAMES = ("A", "B", "C1", "C", "D", "E", "F")


def select_teachers(records):
    """Pick two larger models on dev pixels alone. C1 is an ablation."""

    def dev_error(label):
        data = records[label]
        best = data["history"][data["best_epoch"] - 1]
        return sum(best["dev_mae_px"]) / 3

    return sorted(("B", "C", "D", "E", "F"), key=dev_error)[:2]


def run(root, output, device, replay=None):
    published = json.loads(replay.read_text()) if replay else None

    def execute(module, *args):
        subprocess.run(
            [
                sys.executable,
                "-u",
                "-m",
                "vision." + module,
                root,
                *args,
                "--device",
                device,
            ],
            check=True,
        )

    def fit(label, teachers=()):
        name = "A" if teachers else label
        path = root / f"{label}.json"
        weights = root / f"{label}.pt"
        if published is None and not path.exists():
            if weights.exists():
                raise ValueError(
                    f"Interrupted run. Move partial {weights} aside before retrying"
                )
            execute(
                "scale_train", name, *(["--teachers", *teachers] if teachers else [])
            )
        record = json.loads(path.read_text()) if published is None else published[label]
        if (
            record["name"] != name
            or list(record["teachers"] or []) != list(teachers)
            or (published is None and record["device"] != device)
            or len(record["history"]) != 4
            or record["batch"] != 256
        ):
            raise ValueError(f"Incompatible training record for {label}")
        with weights.open("rb") as f:
            digest = hashlib.file_digest(f, "sha256").hexdigest()
        if published is not None and record["sha256"] != digest:
            raise ValueError(f"Unexpected checkpoint for {label}")
        record["sha256"] = digest
        return record

    output.mkdir(exist_ok=True, parents=True)
    training = {name: fit(name) for name in NAMES}
    if len({(r["train"], r["dev"]) for r in training.values()}) != 1:
        raise ValueError("Inconsistent training or development sample counts")
    teachers = select_teachers(training)
    print("Teachers", teachers, flush=True)
    training["student"] = fit("student", teachers)
    (output / "training.json").write_text(json.dumps(training, indent=2) + "\n")
    for split in ("regression", "fresh", "benchmark"):
        execute(
            "scale_score",
            split,
            output / f"{split}.json",
            *training,
            "--teachers",
            *teachers,
        )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--device", default="mps")
    p.add_argument(
        "--replay",
        type=Path,
        help="Verify and score the checkpoints listed in training.json without training",
    )
    a = p.parse_args()
    run(a.root, a.output, a.device, a.replay)
