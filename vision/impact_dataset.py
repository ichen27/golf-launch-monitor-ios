"""Collect raw launch evidence for all activities, independently of solver support."""

import json
from collections import Counter, defaultdict
from hashlib import sha256
from pathlib import Path

from .face_outline import classify_strike
from .impact_sources import read_shots

# Warnings apply only to the named fields. Quarantine unrecognized warnings
# and possible false triggers until their meaning has been reviewed.
_WARNINGS = {
    "BallSpeed": "speed_mph",
    "LaunchAngle": "elevation_deg",
    "LaunchDirection": "direction_deg",
    "SpinRate": "spin_rpm",
    "SpinRateFit": "spin_rpm",
    "SpinAxis": "axis_deg",
    "Carry": None,
    "MaxHeight": None,
}
_VELOCITY = ("speed_mph", "elevation_deg", "direction_deg")


def evidence(shot, *, head_id=None, outline=None):
    """Keep both reported values and per-target masks. Never clip a strike."""
    flags = shot["flags"]
    launch = shot["launch"]
    usable = flags is not None and all(f in _WARNINGS for f in flags)
    blocked = {_WARNINGS[f] for f in flags} if usable else set()
    mask = {k: usable and v is not None and k not in blocked for k, v in launch.items()}
    delivery = shot["delivery"]
    complete = bool(shot["club"]) and all(v is not None for v in delivery.values())
    velocity = all(mask[k] for k in _VELOCITY)
    side, height = delivery["toe_mm"], delivery["high_mm"]
    state = classify_strike(side, height, head_id=head_id, outline=outline)
    return {
        **shot,
        "launch_mask": mask,
        "delivery_complete": complete,
        "velocity_candidate": velocity,
        "impact_velocity_candidate": complete and velocity,
        "impact_full_candidate": complete and all(mask.values()),
        "head_id": head_id,
        "strike": state,
    }


def inventory(paths, *, heads=None, outlines=None):
    """Only a separately recorded shot-to-head mapping can select a survey."""
    heads = {} if heads is None else heads
    outlines = {} if outlines is None else outlines
    seen = set()
    for shot in read_shots(paths):
        key = shot["key"]
        seen.add(key)
        head_id = heads.get(key)
        if key in heads and (not isinstance(head_id, str) or not head_id.strip()):
            raise ValueError("Expected a nonempty equipment identifier")
        outline = outlines.get(head_id)
        if outline is not None and outline.get("head_id") != head_id:
            raise ValueError("Survey does not match the specified equipment")
        yield evidence(shot, head_id=head_id, outline=outline)
    if set(heads) - seen:
        raise ValueError("Equipment log refers to unknown shots")


def summarize(rows):
    """Report denominators before any model-specific exclusions."""
    by_activity = defaultdict(Counter)
    dates = Counter()
    for row in rows:
        counts = by_activity[row["activity"]]
        counts["total"] += 1
        counts["warning"] += int(bool(row["flags"]))
        counts["quality_unknown"] += int(row["flags"] is None)
        counts["strike_" + row["strike"]] += 1
        for key in (
            "delivery_complete",
            "velocity_candidate",
            "impact_velocity_candidate",
            "impact_full_candidate",
        ):
            counts[key] += int(row[key])
        dates[row["date"]] += 1
    return dict(
        total=sum(dates.values()), by_date=dict(dates), by_activity=dict(by_activity)
    )


def write_inventory(paths, folder, *, heads=None, outlines=None):
    """Write a fresh private development set after validating every source."""
    paths = list(map(Path, paths))
    hashes = [sha256(p.read_bytes()).hexdigest() for p in paths]
    rows = list(inventory(paths, heads=heads, outlines=outlines))
    if not rows:
        raise ValueError("Empty inventory")
    if hashes != [sha256(p.read_bytes()).hexdigest() for p in paths]:
        raise ValueError("Input changed during import")
    report = dict(schema="impact-evidence-v1", sources_sha256=hashes, **summarize(rows))
    folder = Path(folder)
    folder.mkdir(mode=0o700, exist_ok=False)
    with (folder / "shots.jsonl").open("x", encoding="utf-8") as out:
        for row in rows:
            print(json.dumps(row, sort_keys=True, allow_nan=False), file=out)
    report["shots_sha256"] = sha256((folder / "shots.jsonl").read_bytes()).hexdigest()
    if heads or outlines:
        mapping = dict(heads=heads or {}, outlines=outlines or {})
        (folder / "surveys.json").write_text(
            json.dumps(mapping, sort_keys=True, allow_nan=False, indent=2) + "\n",
            encoding="utf-8",
        )
        report["surveys_sha256"] = sha256(
            (folder / "surveys.json").read_bytes()
        ).hexdigest()
    (folder / "summary.json").write_text(
        json.dumps(report, sort_keys=True, indent=2) + "\n", encoding="utf-8"
    )
    return report
