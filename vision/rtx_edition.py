"""Assemble a new, grouped three-camera benchmark without recycling scored tests."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
import json
import shutil
from pathlib import Path

import numpy as np

from vision.measurement_splits import check
from vision.tee_study import VIEWS, engine
from vision.temporal_stream import checksum, read, write


def lines(path):
    return [json.loads(s) for s in path.read_text().splitlines()]


def delivery_key(event):
    d = event["delivery"]
    values = [
        d[k]
        for k in (
            "clubSpeed",
            "path",
            "attack",
            "face",
            "dynamicLoft",
            "side",
            "height",
        )
    ]
    return hashlib.sha256(np.asarray(values, dtype="<f8").tobytes()).hexdigest()


def edition(root, previous, fresh, phone, prior):
    root.mkdir(exist_ok=True, parents=True)
    protocol = root / "protocol"
    archive = read(previous / "protocol/assets.json")
    rows = [dict(r, version="refit") for r in archive if r["split"] != "test"]
    pending = [
        dict(r, version="refit")
        for r in read(fresh / "keys/inventory.json")
        if r["split"] == "test"
    ]
    if (len(rows), len(pending)) != (3978, 702):
        raise ValueError(
            "Expected full training, development and replacement evaluation cohorts"
        )
    rows += pending
    old = archive[:]
    for path in prior:
        old.extend(read(path) if path.suffix == ".json" else lines(path))
    info = check(rows, check_holdout=True, three_views=True, exposed=old)
    if info["test_fraction"] != 0.15:
        raise ValueError("Incorrect test fraction")
    pilot = []
    for v in VIEWS:
        fp = phone / v / ("frames.gray" if v == "lead" else "recorded.npz")
        pilot.append(
            dict(
                dataset="phone-capture",
                version="1",
                event_id="indoor-shared-7i",
                family_id="indoor-shared-7i",
                view=v,
                seed=4060000000,
                modality="rendered",
                split="train",
                asset_sha256=checksum(fp),
            )
        )
    replay = previous / "provenance/real"
    reviewed = lines(replay / "source.jsonl") + lines(replay / "inventory.jsonl")
    combined = check(rows + pilot + reviewed, exposed=old)
    write(
        protocol / "sources.json",
        dict(previous=str(previous.resolve()), phone=str(phone.resolve())),
    )
    write(protocol / "inventory.json", rows)
    write(protocol / "supplement.json", pilot + reviewed)
    write(protocol / "design.json", dict(main=info, combined=combined))
    newids = {r["event_id"] for r in pending}
    for src in sorted((fresh / "plans").glob("club??.json")):
        plan = read(src)
        plan["shots"] = [r for r in plan["shots"] if r["id"] in newids]
        if len(plan["shots"]) != 6 or any(
            len(s["frames"]) != 27 for s in plan["shots"]
        ):
            raise ValueError("Incomplete new club")
        write(root / "plans" / src.name, plan)
    shutil.copyfile(fresh / "keys/salt.json", protocol / "salt.json")
    for split in ("train", "dev", "test"):
        src = fresh if split == "test" else previous
        labs = [
            r for f in sorted((src / "keys" / split).glob("*.json")) for r in read(f)
        ]
        if {r["id"] for r in labs} != {
            r["event_id"] for r in rows if r["split"] == split
        }:
            raise ValueError("Unpaired deliveries")
        write(
            root / "settings" / (split + ".json"),
            {r["id"]: dict(club=r["club"], teeMM=r["teeMM"]) for r in labs},
        )
        write(
            root / "timeline" / (split + ".json"), {r["id"]: r["ticks"] for r in labs}
        )
        write(root / "keys" / (split + ".json"), labs)
    write(
        protocol / "keys.json",
        {f.name: checksum(f) for f in (root / "keys").glob("*.json")},
    )
    print(info, flush=True)


def targets(root):
    """Recover simulation labels only during authoring. Preserve signed definitions."""
    known = set()
    for split in ("train", "dev", "test"):
        rows = read(root / "keys" / (split + ".json"))
        entries = []
        for i in range(0, len(rows), 150):
            entries.extend(engine(rows[i : i + 150]))
        labels = {}
        for r, event in zip(rows, entries, strict=True):
            key = delivery_key(event)
            if event["id"] != r["id"] or key != r["delivery_sha256"] or key in known:
                raise ValueError("Repeated or stale physical delivery")
            known.add(key)
            labels[r["id"]] = {
                k: event[k] for k in ("delivery", "launch", "carry", "offline", "total")
            }
        write(root / "keys" / (split + "-metrics.json"), labels)
        print("verified", split, len(rows), flush=True)
    write(
        root / "protocol/targets.json",
        {f.name: checksum(f) for f in sorted((root / "keys").glob("*.json"))},
    )


def main():
    a = argparse.ArgumentParser(description=__doc__)
    a.add_argument("root", type=Path)
    a.add_argument("--author", nargs=3, type=Path, metavar=("PRIOR", "FRESH", "INDOOR"))
    a.add_argument("--exposed", nargs="*", type=Path, default=[])
    args = a.parse_args()
    if args.author:
        edition(args.root, *args.author, args.exposed)
    else:
        targets(args.root)


if __name__ == "__main__":
    main()
