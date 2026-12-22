"""Report ground-contact geometry for the 252 enhanced synthetic scenes."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from collections import Counter
from pathlib import Path

from vision.engine_video import read_events
from vision.omni_contact import make_interaction
from vision.omni_equipment import equip
from vision.omni_motion import wrap_swing
from vision.omni_scenes import assignments, setup

_ROSTER = (
    Path(__file__).resolve().parents[1] / "examples/omniverse/scenes/schedule.jsonl"
)
_PROFILE = "measured"


def _diagnostic(index, row, event, arc):
    swing, _ = setup(event, row, arc)
    equip(swing, row["club"])
    if row["club"] == "7i":
        swing = wrap_swing(swing, _PROFILE)
    interaction = make_interaction(swing, row)
    onset = interaction["onset"]
    return dict(
        row=index,
        split=row["split"],
        environment=row["scene"]["environment"],
        ground=row["scene"]["ground"],
        club=row["club"],
        shape=row["shape"],
        control=row["control"],
        response=interaction["kind"],
        onset_ms=None if onset is None else round(1000 * onset, 4),
        overlap_mm=round(1000 * interaction["overlap"], 4),
        clipped=interaction["clipped"],
        ground_ok=interaction["training_ok"],
        exclusions=interaction["exclusions"],
    )


def _counts(rows):
    passed = sum(r["ground_ok"] for r in rows)
    return dict(
        total=len(rows),
        passed=passed,
        rejected=len(rows) - passed,
        clipped=sum(r["clipped"] for r in rows),
        by_response=dict(Counter(r["response"] for r in rows)),
    )


def _group(rows, key):
    return {
        value: _counts([r for r in rows if r[key] == value])
        for value in sorted({r[key] for r in rows})
    }


def audit(events, arc):
    """Check every row before reporting. No trajectories, identifiers or person data."""
    roster = assignments(events)
    if len(roster) != 252 or roster != list(
        map(json.loads, _ROSTER.read_text().splitlines())
    ):
        raise ValueError("Expected exactly the 252 published scene assignments")
    lookup = {event["id"]: event for event in events}
    rows = [
        _diagnostic(i, row, lookup[row["event"]], arc) for i, row in enumerate(roster)
    ]
    return dict(
        version=1,
        scope="synthetic-ground-only",
        motion_profile_7i=_PROFILE,
        summary=_counts(rows),
        exclusions=dict(Counter(reason for r in rows for reason in r["exclusions"])),
        by_split=_group(rows, "split"),
        by_ground=_group(rows, "ground"),
        by_response=_group(rows, "response"),
        strikes=_counts([r for r in rows if not r["control"]]),
        whiffs=_counts([r for r in rows if r["control"]]),
        rows=rows,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("events", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--arc", type=Path, required=True)
    args = parser.parse_args()
    if args.output.exists():
        parser.error("Choose a new report path")
    report = audit(read_events(args.events), args.arc)
    data = json.dumps(report, allow_nan=False, separators=(",", ":"))
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("x") as out:
        out.write(data + "\n")
    print(json.dumps(report["summary"]))


if __name__ == "__main__":
    main()
