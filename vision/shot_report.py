"""Publish synthetic inputs, crop counts and paired tracking outcomes."""

import argparse
import json
from pathlib import Path

import numpy as np

from vision.curriculum import BAG
from vision.shot_matrix import CLUBS
from vision.shot_matrix import training_plan as plan


def build(root):
    prior, current = [
        json.loads((root / f"{key}.json").read_text()) for key in ("prior", "final")
    ]
    counts = {}
    for block in (root / "data/crops").glob("*.npz"):
        with np.load(block, allow_pickle=False) as data:
            counts.update(
                zip(data["seeds"].tolist(), data["positive"].tolist(), strict=True)
            )
    training = []
    for seed, club, kind, _ in plan("train"):
        with np.load(root / f"data/train/{seed}.npz", allow_pickle=False) as data:
            s = json.loads(str(data["info"]))
        if (seed, club, kind) != (s["seed"], s["club"], s["kind"]):
            raise ValueError("Training metadata mismatch")
        for key in ("camera", "format", "empirical", "start", "offset"):
            s.pop(key)
        for k, v in s.items():
            if isinstance(v, float):
                s[k] = round(v, 6)
        if s["shot"]:
            s["shot"] = [round(v, 6) for v in s["shot"]]
        training.append(dict(**s, positive=counts[seed]))
    tests = []
    for (seed, club, kind, _), old, new in zip(
        plan("test"), prior["trials"], current["trials"], strict=True
    ):
        for r in (old, new):
            if (seed, club, kind) != (r["seed"], r["club"], r["kind"]):
                raise ValueError("Test metadata mismatch")
        tests.append(
            dict(
                **new,
                before={
                    k: old[k]
                    for k in ("tracked", "passed", "read", "linked", "localized")
                },
            )
        )
    return dict(clubs=sorted(set(CLUBS) | set(BAG)), training=training, tests=tests)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(
        json.dumps(
            build(args.root), ensure_ascii=False, allow_nan=False, separators=(",", ":")
        )
        + "\n"
    )
    template = Path(__file__).with_suffix(".html").read_text()
    physics = Path("course/physics.js").read_text().replace("export ", "")
    args.output.with_suffix(".html").write_text(
        template.replace("/* PHYSICS */", physics).replace(
            "/* TRIALS */null", args.output.read_text().replace("</", "<\\/")
        )
    )
