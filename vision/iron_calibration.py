"""Export a private seven-iron history prior for the shared iOS impact model."""

import argparse
import json
import math
from pathlib import Path

from iOS.Tools.shared_schema import fingerprint, validate_iron
from vision.iron_history import history
from vision.measurement_splits import check, read_rows


def export(root):
    """Only historical training events may contribute to this calibration.

    The second experiment promoted the older development days into history.
    Its revised split manifest, not the original filenames, controls admission.
    """
    manifest = list(read_rows([root / "historical.jsonl"]))
    check(manifest, holdout_session=True)
    permitted = {
        (r["event_id"], r["day"])
        for r in manifest
        if r["split"] == "train" and r["modality"] == "monitor"
    }
    future = [
        r["day"]
        for r in manifest
        if r["split"] != "train" and r["modality"] in ("monitor", "phone")
    ]
    rows = [
        row
        for split in ("train", "dev")
        for row in json.loads((root / f"{split}.json").read_text())
    ]
    if {(r["id"], r["day"]) for r in rows} != permitted:
        raise ValueError("Historical deliveries do not match the split inventory")
    if not future or any(r["day"] >= min(future) for r in rows):
        raise ValueError("Expected training observations before the replay days")

    # Never include recording IDs, days, original spin or data from replay.
    # Missing inverse smash or loft deltas must stay missing in the median.
    samples = [
        [None if math.isnan(value) else float(value) for value in row]
        for row in history(rows)["data"]
    ]
    profile = dict(version=1, samples=samples)
    profile["modelID"] = fingerprint(profile)
    validate_iron(profile)
    return profile


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("destination", type=Path)
    args = parser.parse_args()
    model = export(args.root)
    with args.destination.open("x") as out:
        json.dump(model, out, allow_nan=False, separators=(",", ":"))
        out.write("\n")
    print(f"Exported {len(model['samples'])} calibration rows, {model['modelID']}")
