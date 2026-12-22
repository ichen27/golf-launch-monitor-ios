"""Deprecated archive. Score a complete, frozen round together. Output aggregate metrics only."""

import argparse
import json
from pathlib import Path

from vision.benchmark_run import INDEX, locked
from vision.benchmark_score import GROUPS, compare, score, unique, validate
from vision.temporal_predict import sha


def report(folder, split, answers, frozen):
    lock = json.loads((INDEX / f"{split}-lock.json").read_text())
    refs = locked(answers, lock["answers_sha256"])
    arm = set(json.loads(frozen.read_text())["models"]) | {"original", "baseline"}
    if {p.stem for p in folder.glob("*.json")} != arm:
        raise ValueError("Require a complete frozen round")
    values = {}
    for name in sorted(arm):
        row = json.loads(
            (folder / f"{name}.json").read_text(), object_pairs_hook=unique
        )
        if row["freeze_sha256"] != sha(frozen) or row["model"] != name:
            raise ValueError("Submission mismatch")
        values[name] = validate(row, refs, lock["inputs_sha256"])
    summaries = {}
    pairs = {}
    for name, pred in values.items():
        scores = score(refs, pred, values["baseline"])
        summaries[name] = {
            k: {a: b for a, b in v.items() if a != "slices"} for k, v in scores.items()
        }
        summaries[name]["core_environment"] = scores["core"]["slices"]["environment"]
        summaries[name]["core_stratum"] = scores["core"]["slices"]["stratum"]
        summaries[name]["core_exposure"] = scores["core"]["slices"]["exposure"]
        if name.startswith(("hybrid-96000-", "transformer-96000-", "tcn-96000-")):
            kind, _, seed = name.split("-")
            comparisons = [f"{kind}-4000-{seed}"]
            if kind == "transformer":
                comparisons.extend([f"tcn-96000-{seed}", f"hybrid-96000-{seed}"])
            for other in comparisons:
                pairs[f"{name} vs {other}"] = {
                    g: compare(
                        {k: r for k, r in refs.items() if r["group"] == g},
                        pred,
                        values[other],
                    )
                    for g in GROUPS
                }
    return dict(split=split, freeze_sha256=sha(frozen), scores=summaries, paired=pairs)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("split", choices=["dev", "test"])
    p.add_argument("answers", type=Path)
    p.add_argument("frozen", type=Path)
    a = p.parse_args()
    print(
        json.dumps(
            report(a.folder, a.split, a.answers, a.frozen), indent=2, allow_nan=False
        )
    )
