"""Stage matched simulator images, keeping pose families intact across views."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import numpy as np

from .indoor_bay import render
from .indoor_target import VIEWS
from .measurement_splits import check
from .transfer_study import digest


def generate(output, train_count=96, dev_count=36):
    import cv2

    cv2.setNumThreads(1)
    if min(train_count, dev_count) < 1 or max(train_count, dev_count) > 10000:
        raise ValueError("Use 1–10000 families per split")
    output.mkdir(parents=True, exist_ok=False)
    folder = output / "frames"
    folder.mkdir()
    manifest = []
    train = []
    blind = []
    truth = {}
    for split, start, n in (
        ("train", 15230000, train_count),
        ("dev", 8640000, dev_count),
    ):
        for i in range(n):
            seed = start + i
            event = f"indoor-{seed}"
            present = i % 6 != 0
            for view in VIEWS:
                reference = None
                for arm in ("simple", "indoor") if split == "train" else ("indoor",):
                    rgb, center = render(
                        view, seed, hard=arm == "indoor", present=present
                    )
                    if present != (center is not None):
                        raise ValueError(
                            f"Missing or unexpected target in {event} {view}"
                        )
                    if arm == "simple":
                        reference = center
                    elif split == "train" and reference != center:
                        raise ValueError("Render pair changed target geometry")
                    stem = f"{event}-{view}-{arm}"
                    path = folder / (stem + ".npy")
                    np.save(path, rgb, allow_pickle=False)
                    manifest.append(
                        dict(
                            dataset="indoor-bay",
                            version="v1",
                            split=split,
                            modality="rendered",
                            event_id=event,
                            family_id=event,
                            seed=seed,
                            view=view,
                            asset_sha256=digest(path),
                            variant=arm,
                        )
                    )
                    row = dict(stem=stem, event_id=event, view=view)
                    if split == "train":
                        train.append(dict(**row, arm=arm, center=center))
                    else:
                        panel = "sim_" + view
                        blind.append(dict(**row, panel=panel))
                        truth[stem] = dict(panel=panel, status="static", center=center)
            if i % 16 == 0:
                print(split, i, flush=True)
    report = check(manifest, require_hashes=True)
    for name, items in [("train", train), ("blind", blind), ("key", truth)]:
        (output / (name + ".json")).write_text(
            json.dumps(items, indent=1, allow_nan=False)
        )
    (output / "inventory.jsonl").write_text(
        "".join(json.dumps(r) + "\n" for r in manifest)
    )
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--train-count", type=int, default=96)
    parser.add_argument("--dev-count", type=int, default=36)
    print(generate(**vars(parser.parse_args())))
