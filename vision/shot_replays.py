"""Separate, fixed camera demonstrations. These seeds never enter training or scoring."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from pathlib import Path

from vision.ios_fixture import fixture
from vision.shot_scenes import trial

DEMOS = [("HalfIron", 4300000, "6i", "50%"), ("Chip", 4320001, "PW", "chip")]


def generate(root, fixtures):
    root.mkdir(parents=True, exist_ok=True)
    for name, seed, club, kind in DEMOS:
        trial((root, (seed, club, kind, False)), demo=True)
        fixture(root / f"{seed}.npz", fixtures / name)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("fixtures", type=Path)
    a = p.parse_args()
    generate(a.root, a.fixtures)
