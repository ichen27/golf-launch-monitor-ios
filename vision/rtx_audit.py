"""Deprecated archive. Verify RTX video bundles and split history without opening answer keys.

The container hash authenticates the encoded bytes against the packing receipt.
The entry hashes identify pre-encoding RGB clips, not lossy decoded pixels.
"""

import argparse
from pathlib import Path

from vision.measurement_splits import check
from vision.rtx_data import COUNTS, VIEWS, sources, verify
from vision.rtx_edition import lines
from vision.temporal_stream import checksum, read, write

CLUBS = 39


def inspect_split(root, split, inventory):
    """Bind every expected event and view to exactly one checked video entry."""
    folder = root / "video" / split
    stems = {f"club{i:02d}" for i in range(CLUBS)}
    for suffix in (".json", ".mp4"):
        if {p.stem for p in folder.glob("club*" + suffix)} != stems:
            raise ValueError(f"Unexpected video roster for {split} {suffix}")
    expected = {(r["event_id"], r["view"]): r for r in inventory if r["split"] == split}
    if len(expected) != COUNTS[split] * len(VIEWS):
        raise ValueError(f"Unexpected inventory count for {split}")
    files = {}
    for name in sorted(stems):
        path = folder / (name + ".mp4")
        info = verify(path)
        files[f"{split}/{name}"] = dict(
            video=info["sha256"], receipt=checksum(path.with_suffix(".json"))
        )
        entries = info["entries"]
        if len(entries) * CLUBS != COUNTS[split] * len(VIEWS):
            raise ValueError(f"Wrong camera count for {split}/{name}")
        for i, (token, view, digest) in enumerate(entries):
            if view != VIEWS[i % len(VIEWS)] or token != entries[i - i % len(VIEWS)][0]:
                raise ValueError(f"Invalid camera order in {split}/{name}")
            row = expected.pop((token, view), None)
            if row is None:
                raise ValueError(f"Unknown or duplicate entry in {split}/{name}")
            if split != "test" or "asset_sha256" in row:
                if row.get("asset_sha256") != digest:
                    raise ValueError(f"RGB hash mismatch for {split}/{name}")
            row["asset_sha256"] = digest
    if expected:
        raise ValueError(f"Missing entries in {split}")
    return files


def camera_history(old, variants):
    """Keep numeric exposure in the design check and require every camera digest."""

    def key(row):
        return tuple(
            row[k]
            for k in ("dataset", "version", "split", "event_id", "family_id", "view")
        )

    covered = {key(row) for row in variants}
    assets = []
    required = set()
    for row in old:
        if row["modality"] == "numeric":
            continue
        if "asset_sha256" not in row:
            required.add(key(row))
        else:
            assets.append(row)
    if not required.issubset(covered):
        raise ValueError("Incomplete camera exposure history")
    return assets + variants


def audit(root, full=False, exposed=(), camera_assets=()):
    protocol = root / "protocol"
    previous, _ = sources(root)
    old = read(previous / "protocol/assets.json")
    for path in exposed:
        old.extend(read(path) if path.suffix == ".json" else lines(path))
    inventory = read(protocol / "inventory.json")
    supplement = read(protocol / "supplement.json")
    design = dict(
        main=check(inventory, three_views=True, check_holdout=True, exposed=old),
        combined=check(inventory + supplement, exposed=old),
    )
    if (
        design != read(protocol / "design.json")
        or design["main"]["test_fraction"] != 0.15
    ):
        raise ValueError("Changed split design or exposure history")

    selected = ("train", "dev", "test") if full else ("train", "dev")
    files = {}
    for split in selected:
        files.update(inspect_split(root, split, inventory))
    if len({r["video"] for r in files.values()}) != len(files):
        raise ValueError("Repeated encoded video")
    fit_report = protocol / "verified-fit.json"
    if full and fit_report.exists():
        fit_files = {k: v for k, v in files.items() if not k.startswith("test/")}
        if fit_files != read(fit_report)["files"]:
            raise ValueError("Training or development files changed after verification")

    checked = [r for r in inventory if r["split"] in selected]
    variants = [row for path in camera_assets for row in read(path)]
    history = camera_history(old, variants) if full else None
    options = dict(require_hashes=True, exposed=history)
    report = dict(
        main=check(checked, three_views=True, check_holdout=full, **options),
        combined=check(checked + supplement, **options),
        files=files,
        design_sha256=checksum(protocol / "design.json"),
    )
    if full:
        write(protocol / "assets.json", checked)
    write(protocol / "verified-full.json" if full else fit_report, report)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--full", action="store_true")
    parser.add_argument("--camera-assets", nargs="*", type=Path, default=[])
    parser.add_argument("--exposed", nargs="*", type=Path, default=[])
    result = audit(**vars(parser.parse_args()))
    print(result["main"], flush=True)


if __name__ == "__main__":
    main()
