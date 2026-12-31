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
# Each reviewed plan pins the actual motion, equipment, flight and indoor
# contact files via its "files" digest. An internally consistent, rehashed
# folder alone is not enough to establish that those derivatives were approved.
EXPANSION_PLAN = "b55931bb24fc6ef9c3e26e07db3161f679e4eff9ea5a8a2e866884cc207be01e"
SWEEP_PLAN = "1baf571c1da177bde83b3a702658c52c7acfa12136bc01278bd72dd191826a71"
LEAD_FACE_HASH = "26f4b21fce783d10f6b16d49ee580546fce2ff671f650a06e35869a48fb1d7d7"
# Lead uses disjoint camera seeds for base, raised, high, and driver tees.
BAG_OFFSETS = {
    SWEEP_PLAN: 0,
    "2a074dd3864b46d23ea988eea179a9de63e2c712d9e089dc494d2ff819144454": 10000,
    "91dd1d32213417039c3ae2cd35aeaf5f9a6ee2a41005d8b97a8f32c0e19ad51f": 20000,
    "91c4b97503b1a5c3ff0c26cbb7ac8bbcec4d11822513abd3fe6a82c4d76c8a04": 30000,
}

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


def checked_plan(folder, approved):
    """Verify the scene, the exact reviewed plan and all derived files."""
    folder = Path(folder).resolve()
    variants = folder / "Variants"
    manifest = variants / "plan.json"
    if manifest.resolve() != manifest or (folder / "Release").is_symlink():
        raise ValueError("Expected local scene and motion assets")
    scene = preflight(folder / "Release")
    raw = manifest.read_bytes()
    signature = hashlib.sha256(raw).hexdigest()
    if signature not in approved:
        raise ValueError(f"Unapproved or deprecated {RELEASE} motion plan")
    plan = json.loads(raw)
    if plan["scene"] != scene or plan["files"] != fingerprint(
        variants, [p for p in variants.iterdir() if p != manifest]
    ):
        raise ValueError("Mixed scene, motion or physics assets")
    return scene, signature, plan["shots"]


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
