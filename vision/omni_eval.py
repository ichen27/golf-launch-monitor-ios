"""Check the reference Dimple scenes locally, before renting a GPU."""

import argparse
import hashlib
import json
from pathlib import Path

if __package__:
    from .shared_rig import verify
else:
    from shared_rig import verify

VENUES = ("Fairway", "Range", "Home", "Bay")
RELEASE = "coupled-7i-1"
RIG_ID = "8f37e108c64502a3a7b2257b759304e6a1f930b2b9ba7742aa4eed592002a92b"
# Each digest covers relative paths and bytes, including every venue's override
# and textures. The shared golfer and venues.json alone also match other solves.
PINNED = {
    "flight and motion": "3da0d2d614897febd98a78e30dfe2e3c102c88a02d4f124ae294f1546b756d7c",
    "Fairway": "56540c8c50d148e16acf78296fd97f1c5ee7b38168e2ffa206de5e36f8c9cdb7",
    "Range": "76701c3118b2f4d200353f4e7b9dbb3b2eb8211277ceed1aff9441c1d76051d8",
    "Home": "551c52e6c4231bb4f02ebdbd754ce75795792848bdda91f0635d379a6f326deb",
    "Bay": "39d91e9fffa05b284cf1d2b18b80e94986ccce3a59ebb840958085be942a559d",
}


def fingerprint(root, files):
    digest = hashlib.sha256()
    for path in sorted(files):
        if path.resolve() != path or not path.is_file():
            raise ValueError(
                f"Missing or indirect scene asset: {path.relative_to(root)}"
            )
        digest.update(path.relative_to(root).as_posix().encode() + b"\0")
        with path.open("rb") as stream:
            digest.update(hashlib.file_digest(stream, "sha256").digest())
    return digest.hexdigest()


def components(root):
    common = ["venues.json", "Motion.usda", "physics.json", "level.json"]
    result = {"flight and motion": fingerprint(root, [root / f for f in common])}
    for venue in VENUES:
        folder = root / venue
        for item in ("Views.usda", "Swing.usdc", "Set.usdc"):
            if not (folder / item).is_file():
                raise ValueError(f"Missing coupled layer: {venue}/{item}")
        result[venue] = fingerprint(
            root,
            [
                p
                for p in folder.rglob("*")
                if (p.is_file() or p.is_symlink())
                and p.suffix.lower() != ".md"
                and p.name != ".DS_Store"
            ],
        )
    return result


def preflight(root):
    """Fail closed on partial exports, mixed releases and historical controls."""
    root = Path(root).resolve()
    if (root / "Rig").is_symlink():
        raise ValueError("Expected a local rig inside the package")
    rig = verify(root / "Rig")
    actual = components(root)
    if actual != PINNED:
        changed = [name for name in actual if actual[name] != PINNED.get(name)]
        raise ValueError(f"Expected {RELEASE}. Check " + ", ".join(changed))
    info = json.loads((root / "venues.json").read_text())
    if (
        rig["id"] != RIG_ID
        or rig["id"] != info["rig_id"]
        or set(info["venues"]) != set(VENUES)
    ):
        raise ValueError("Wrong actor or incomplete venue set")
    return dict(release=RELEASE, rig=rig["id"], components=actual)


def require_receipt(receipt):
    if receipt != dict(release=RELEASE, rig=RIG_ID, components=PINNED):
        raise ValueError("Expected the coupled seven-iron scene receipt")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    args = parser.parse_args()
    try:
        receipt = preflight(args.root)
    except (ValueError, OSError) as exc:
        parser.error(f"Scene check failed. Do not start GPU work. {exc}")
    print(json.dumps(receipt, indent=2))


if __name__ == "__main__":
    main()
