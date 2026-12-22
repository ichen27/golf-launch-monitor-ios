"""Pair RTX receipts with 3D references offline, keeping all labels out of model inputs."""

import argparse
import gzip
import hashlib
import json
from pathlib import Path

import numpy as np

from .measurement_splits import check as split_check
from .omni_eval import FPS, SETUP, TICKS, roster, write
from .omni_eval_check import RASTERS, check


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def audit_capture(key, receipt, packet_digest):
    """Audit clock, camera registration and visibility. Never use synthetic pixels as detections."""
    frames = receipt["frames"]
    if (
        receipt["id"] != key["id"]
        or receipt["packet_sha256"] != packet_digest
        or receipt["fps"] != FPS
        or receipt["probe"]
        or receipt["renderer"] != "PathTracing"
        or [r["frame"] for r in frames] != list(range(SETUP + len(TICKS)))
        or [r["tick"] for r in key["frames"]] != list(TICKS)
        or key["setup_frames"] != SETUP
        or key["impact_index"] != SETUP - TICKS.start
    ):
        raise ValueError("Inconsistent RTX packet or clock")
    result = {}
    for view in RASTERS:
        values = [frame[view] for frame in frames]
        unique = len({v["sample"] for v in values[:SETUP]})
        if unique < 2:
            raise ValueError("Frozen setup")
        labels = key["projections"][view]
        for i in [0, SETUP - 1]:
            record = values[i]
            if (
                not record["ball"]
                or record["body"]
                or record["shaft"]
                or record["head"]
                or np.linalg.norm(np.subtract(record["ball_xy"], labels["setup_xy"]))
                > 3
            ):
                raise ValueError(f"Missing or misaligned {view} calibration reference")
        segment = values[SETUP:]
        if any(
            not any(entry[obj] for entry in segment)
            for obj in ("body", "head", "shaft")
        ):
            raise ValueError(f"Missing actor or club in {view}")
        idx = labels["names"].index("ball")
        visible = np.array([entry["ball"] > 0 for entry in segment])
        # A partial silhouette can move the centroid. Compare substantial silhouettes only.
        delta = [
            np.linalg.norm(np.subtract(entry["ball_xy"], xy[idx]))
            for entry, xy in zip(segment, labels["xy"], strict=True)
            if entry["ball"] >= 12
        ]
        if not delta or np.median(delta) > 3:
            raise ValueError(f"Check camera and clock in {view}")
        after = slice(1 - TICKS.start, 25 - TICKS.start)
        inside = np.array(labels["in_frame"])[:, idx]
        result[view] = dict(
            setup_samples=unique,
            ball_median_px=float(np.median(delta)),
            ball_p95_px=float(np.percentile(delta, 95)),
            in_frame_100ms=int(inside[after].sum()),
            visible_100ms=int(visible[after].sum()),
            visible_ticks={
                k: sum(bool(v[k]) for v in segment)
                for k in ("body", "ball", "shaft", "head")
            },
        )
    return result


def audit(root, row, manifest):
    uid = row["id"]
    split = row["split"]
    inputs = root / "inputs" / split / uid
    truth = root / "private" / split / (uid + ".json.gz")
    receipt = root / "receipts" / (uid + ".json")
    packet = root / "packets" / (uid + ".json.gz")
    for kind, path in (
        ("packet", packet),
        ("truth", truth),
        ("input", inputs / "input.json"),
    ):
        if digest(path) != manifest[uid][kind]:
            raise ValueError(f"Changed {kind} for {uid}")
    key = json.loads(gzip.decompress(truth.read_bytes()))
    metadata = json.loads((inputs / "input.json").read_text())
    if (
        key["split"] != split
        or key["control"] != row["control"]
        or key["id"] != uid
        or key["club"] != row["club"]
        or metadata["id"] != uid
        or metadata["club"] != key["club"]
        or any(
            {k: v for k, v in spec.items() if k != "eye"} != metadata["cameras"][name]
            for name, spec in key["cameras"].items()
        )
    ):
        raise ValueError("Incorrect attempt or camera mapping")
    quality = audit_capture(
        key, json.loads(receipt.read_text()), manifest[uid]["packet"]
    )
    movies = check(inputs)
    inventory = [
        dict(
            dataset="omni-full-scene",
            version="1",
            event_id=uid,
            family_id=key["family"],
            split=split,
            seed=key["seed"],
            modality="rendered",
            view=v,
            asset_sha256=record["sha256"],
        )
        for v, record in movies["views"].items()
    ]
    return dict(
        inventory=inventory,
        quality=quality,
        movies=movies,
        receipt_sha256=digest(receipt),
    )


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("--only", help="Audit a single capture as it arrives")
    args = p.parse_args()
    root = args.root
    rows = roster()
    if rows != json.loads((root / "private/roster.json").read_text()):
        raise ValueError("Roster mismatch")
    manifest = json.loads((root / "private/manifest.json").read_text())
    if args.only:
        (match,) = [r for r in rows if r["id"] == args.only]
        print(json.dumps(audit(root, match, manifest), allow_nan=False))
        return
    reports = {row["id"]: audit(root, row, manifest) for row in rows}
    inventory = [item for report in reports.values() for item in report["inventory"]]
    info = split_check(inventory, three_views=True, require_hashes=True)
    if len({i["family_id"] for i in inventory}) != len(rows) or len(
        {i["asset_sha256"] for i in inventory}
    ) != len(inventory):
        raise ValueError("Repeated family or movie")
    # Evaluation-only, no training cohort. Calculate the reserve over distinct mounts.
    fraction = sum(r["split"] == "test" for r in rows) / len(rows)
    if not 0.1 <= fraction <= 0.2:
        raise ValueError("Unexpected evaluation fraction")
    write(root / "private/audit.json", reports)
    with (root / "private/inventory.jsonl").open("x") as out:
        for item in inventory:
            print(json.dumps(item, sort_keys=True), file=out)
    print(json.dumps(dict(check=info, reserved_fraction=fraction)))


if __name__ == "__main__":
    main()
