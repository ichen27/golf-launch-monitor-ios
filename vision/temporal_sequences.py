"""Stream audit, measured features and training-only annotations."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import hashlib
from pathlib import Path

import numpy as np

from vision.measurement_splits import check
from vision.temporal_features import STATES, signals
from vision.temporal_stream import checksum, decode, pack, read, write

PANELS = ("original", "covered")


def extracted(path, dest, stress):
    frames = decode(path, stress)
    raw, anchor = signals(frames)
    dest.parent.mkdir(parents=True, exist_ok=True)
    with dest.open("xb") as f:
        np.savez(f, raw=raw, anchor=anchor)
    return hashlib.sha256(frames.tobytes()).hexdigest(), checksum(dest)


def prepare(root, number):
    if not (root / "receipts" / f"club{number:02d}.json").exists():
        pack(root, number)
    receipt = read(root / "receipts" / f"club{number:02d}.json")
    audit = []
    for row in receipt["streams"]:
        code = row["file"] + ".npz"
        src = root / "streams" / row["split"] / code
        if row["sha256"] != checksum(src):
            raise ValueError("Playback input changed")
        for panel in PANELS:
            dest = root / "features" / row["split"] / panel / code
            pix, feat = extracted(src, dest, panel == "covered")
            audit.append(
                dict(
                    file=row["file"],
                    panel=panel,
                    split=row["split"],
                    pixels=pix,
                    features=feat,
                )
            )
    write(root / "audit" / f"club{number:02d}.json", audit)


def seal_keys(root, phone=None):
    """Bind the separate reference files without disclosing them to the model."""
    keys = {
        str(p.relative_to(root)): checksum(p)
        for p in sorted((root / "keys").glob("*/*.json"))
    }
    if len(keys) != 780:
        raise ValueError("Expected 780 reference files")
    out = dict(keys=keys, phone=checksum(phone) if phone else None)
    write(root / "protocol/references.json", out)


def audit(root):
    """Require exact pixel isolation at both physical pass and stream level."""
    rows = read(root / "keys/inventory.json")
    manifest = []
    assets = {}
    hashes = set()
    inputs = {}
    for i in range(39):
        key = f"club{i:02d}.json"
        receipt = read(root / "receipts" / key)
        if receipt["source"] != checksum(root / "captures" / f"club{i:02d}.npz"):
            raise ValueError("Panel digest mismatch")
        for s in receipt["streams"]:
            file = s["file"]
            if (
                file in inputs
                or checksum(root / "streams" / s["split"] / (file + ".npz"))
                != s["sha256"]
            ):
                raise ValueError("Stream missing, duplicate or changed")
            inputs[file] = s
            for event in s["events"]:
                k = (event["id"], s["view"])
                if k in assets:
                    raise ValueError("Repeated event/view")
                assets[k] = (event["asset_sha256"], s["split"], s["family"])
        for m in read(root / "audit" / key):
            code = m["file"]
            if m["pixels"] in hashes:
                raise ValueError("Repeated video")
            hashes.add(m["pixels"])
            f = root / "features" / m["split"] / m["panel"] / (code + ".npz")
            if inputs[code]["split"] != m["split"] or checksum(f) != m["features"]:
                raise ValueError("Feature mismatch")
            manifest.append(m)
    if len(inputs) != 2340 or len(assets) != len(rows) or len(hashes) != 4680:
        raise ValueError("Incomplete study")
    if {(r["file"], r["panel"]) for r in manifest} != {
        (k, p) for k in inputs for p in PANELS
    }:
        raise ValueError("Missing paired sensitivity test")
    for r in rows:
        sha, role, family = assets[r["event_id"], r["view"]]
        if (role, family) != (r["split"], r["family_id"]):
            raise ValueError("Group reassignment")
        r["asset_sha256"] = sha
    summary = check(rows, three_views=True, check_holdout=True, require_hashes=True)
    if summary["test_fraction"] != 0.15:
        raise ValueError("Unexpected split fraction")
    write(root / "protocol/assets.json", rows)
    write(root / "protocol/streams.json", inputs)
    write(root / "protocol/features.json", manifest)
    write(root / "protocol/coverage.json", dict(**summary, unique_streams=len(hashes)))


def labels(actions, panel, path):
    """Training targets. Occlusion denotes a pass near the ball, not a pixel mask."""
    if path.parent.name != "train" or any(a["split"] != "train" for a in actions):
        raise ValueError("Only train labels may enter a fit")
    with np.load(path, allow_pickle=False) as data:
        covers = data["cover"]
    y = []
    for a in actions:
        t = np.arange(a["frames"])
        phase = t - a["frame"]
        idx = np.asarray(a["ticks"])
        state = np.full(len(t), STATES.index("empty"))
        state[idx == 0] = STATES.index("stationary")
        state[(idx >= 5) & (idx <= 10)] = STATES.index("obstructed")
        state[(phase >= -7) & (phase < 1)] = STATES.index("obstructed")
        if a["kind"] == "strike":
            state[(phase >= 1) & (phase < 6)] = STATES.index("strike")
            state[(phase >= 6) & (phase < 10)] = STATES.index("departing")
        else:
            state[(phase >= 1) & (phase < 10)] = STATES.index("practice")
        if panel == "covered":
            mid, _, _, width, *_ = covers[len(y)]
            reveal = mid + width - sum(map(len, y))
            hidden = (t >= reveal - 2 * width) & (t <= reveal)
            state[hidden] = STATES.index("obstructed")
            after = max(int(np.ceil(a["frame"] + 1)), reveal + 1)
            # Restore only the previous pass labels. Keep the later removal
            # and empty turf distinct from a stationary ball after a whiff.
            end_of_pass = (phase >= 1) & (phase < 10) & ~hidden
            state[end_of_pass] = STATES.index(
                "empty" if a["kind"] == "strike" else "stationary"
            )
            state[after : after + 5] = STATES.index(
                "strike" if a["kind"] == "strike" else "practice"
            )
            if a["kind"] == "strike":
                state[after + 5 : after + 9] = STATES.index("departing")
        y.append(state)
    return np.concatenate(y)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("panel")
    parser.add_argument("--truth", type=Path)
    args = parser.parse_args()
    if args.panel == "seal":
        seal_keys(args.root, args.truth)
    elif args.panel == "audit":
        audit(args.root)
    else:
        prepare(args.root, int(args.panel))
