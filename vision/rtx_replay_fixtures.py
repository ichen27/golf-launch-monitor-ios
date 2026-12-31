"""Prepare private development-only inputs for the iOS camera integration tests."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
from pathlib import Path

from vision.rtx_data import decode, labels, settings, sources
from vision.temporal_stream import read, write

CLUBS = {"Driver", "5 hybrid", "7 iron", "PW"}


def prepare(root, output, phone=False):
    output.mkdir(mode=0o700, parents=True, exist_ok=False)
    setup = settings(root, "dev")
    groups = labels(root, "dev")
    rows = []
    for path in sorted((root / "video/dev").glob("club??.mp4")):
        for token, view, poses in decode(path):
            if setup[token]["club"] not in CLUBS:
                continue
            shot = groups[token]
            if shot["split"] != "dev":
                raise ValueError("Expected development data")
            kind = shot["kind"]
            # These fields test persistence after inference. Never passed to the encoder.
            launch = (
                shot["event"]["launch"]
                if kind == "strike"
                else dict(speed=0, loft=0, direction=0, spin=0, axis=0)
            )
            file = output / f"{token}-{view}.rgb"
            file.write_bytes(poses.tobytes())
            rows.append(
                dict(setup[token], view=view, kind=kind, name=file.name, **launch)
            )
    if len(rows) != 48 or sum(row["kind"] == "strike" for row in rows) != 24:
        raise ValueError("Incomplete development panel")
    write(output / "manifest.json", sorted(rows, key=lambda row: row["view"]))
    if phone:
        old = sources(root)[0] / "provenance/real"
        recipe = {r["file"]: r for r in read(old / "recipe.json")}
        items = []
        for event in read(old / "truth.json"):
            if not event["strike"]:
                continue
            row = recipe[event["file"]]
            times = row["times"]
            items.append(
                dict(
                    movie=row["path"],
                    view=event["view"],
                    club=event["club"],
                    tee=row["tee_mm"],
                    anchor=row["setup"],
                    impact=(times[event["last_rest"]] + times[event["first_departure"]])
                    / 2,
                )
            )
        write(output / "replay.json", items)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--phone", action="store_true")
    prepare(**vars(parser.parse_args()))
