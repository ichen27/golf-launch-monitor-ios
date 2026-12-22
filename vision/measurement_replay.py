"""Deprecated archive. Adapt frozen paired renders to the measurement scorecard."""

import argparse
import json
import math
from pathlib import Path

from vision import paired_score
from vision.measurement_score import score
from vision.measurement_splits import paired_panel
from vision.paired_score import FIELDS
from vision.paired_spin_review import evidence

HEADER = dict(
    schema=1,
    dataset="paired",
    version="spin-pilot-v1",
    mode="rendered",
    split="dev",
    stage="raw",
)
NAMES = {"mph": "ball_mph", "toe_mm": "lateral_mm"}


def _club_source(view, raw):
    if view == "Behind":
        station = raw.get("station")
        if station is None:
            return "unknown"
        if not isinstance(station, list) or len(station) != 128:
            raise ValueError("invalid Behind station length")
        # PortraitSolver records the launch fallback flag and eight silhouettes.
        visible = station[56::10]
        if station[39] == 1:
            return "inferred"
        if station[39] != 0 or any(x is None for x in visible):
            return "unknown"
        if not any(x > 0 for x in visible):
            return "inferred"
    elif view == "Trail":
        club = raw.get("club") or {}
        required = ("speed", "count", "speedError", "path", "attack")
        if any(club.get(k) is None for k in required):
            return "unknown"
        # Reuse the native replay's reliability gate without discarding raw values.
        if not math.isfinite(evidence(view, raw)[0][3]):
            return "unknown"
    return "image"


def _spin_source(view, raw):
    # Behind returns its fitted spin and Lead replay disables optical markings.
    if view != "Trail":
        return "inferred"
    source = raw["spin"].get("source")
    if source is None:
        return "unknown"
    if source not in ("estimated", "optical"):
        raise ValueError("inconsistent Trail spin source")
    return "optical" if source == "optical" else "inferred"


def prediction(event_id, view, raw):
    """Use only one native result. Even a quiet control gets a runner-based reason."""
    if view == "Behind" and raw.get("values") is not None:
        if not isinstance(raw["values"], list) or len(raw["values"]) != len(FIELDS):
            raise ValueError("invalid Behind values length")
    readings = paired_score.values(view, raw)
    club_source = _club_source(view, raw)
    observed = {}
    for key, value in zip(FIELDS, readings, strict=True):
        if value is None:
            continue
        if key in FIELDS[:3]:
            source = "image"
        elif key in ("spin_rpm", "axis_deg"):
            source = _spin_source(view, raw)
        elif view == "Trail" and key in ("path_deg", "attack_deg"):
            # These archived runners did not record the two angular error scales.
            source = "unknown"
        else:
            source = club_source
        observed[NAMES.get(key, key)] = dict(value=value, source=source)
    if view == "Lead":
        for field, key in (
            ("projected_face_deg", "face_deg"),
            ("edge_mm", "lateral_mm"),
        ):
            if raw.get(key) is not None:
                observed[field] = dict(value=raw[key], source="projected")
    result = dict(event_id=event_id, view=view.lower(), values=observed)
    if any(x is None for x in readings[:3]):
        result["reason"] = (
            "incomplete launch"
            if any(x is not None for x in readings[:3])
            else "no saved launch"
        )
    return result


def documents(render, results, run):
    """Keep all three cameras per event, including failed fits and unstruck controls."""
    cases = paired_score.read(render / "roster.json")
    version, split = paired_panel(cases)
    header = dict(HEADER, version=version, split=split)
    predictions = []
    for i, case in enumerate(cases):
        if case["grams"] != 45.93:
            raise ValueError("expected regulation spin-pilot-v1 ball")
        key = f"{i:03d}"
        for view in paired_score.VIEWS:
            raw = paired_score.read(results / f"{key}-{view}.json")
            if raw.get("id", key) != key:
                raise ValueError("mismatched native result ID")
            predictions.append(prediction(case["id"], view, raw))

    # Read labels only after adapting every prediction. The paired scorer verifies
    # the 500 strikes, 50 controls, event keys, families and reference values.
    roster = []
    for row in paired_score.rows(render, results):
        case = cases[row["case"]]
        reference = {
            NAMES.get(k, k): row["ref_" + k]
            for k in FIELDS
            if row["ref_" + k] is not None
        }
        roster.append(
            dict(
                event_id=case["id"],
                family_id=case["family"],
                view=row["view"].lower(),
                ball="regulation",
                kind="control" if case["group"] == "control" else "strike",
                club=row["club"],
                scene=row["scene"],
                shape=row["shape"],
                reference=reference,
            )
        )
    return dict(header, rows=roster), dict(header, run=run, rows=predictions)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("render", type=Path)
    parser.add_argument("results", type=Path)
    parser.add_argument("output_dir", type=Path)
    parser.add_argument("--run", required=True)
    args = parser.parse_args()
    try:
        roster, predictions = documents(args.render, args.results, args.run)
        files = dict(
            roster=roster, predictions=predictions, score=score(roster, predictions)
        )
        encoded = {
            k: json.dumps(v, allow_nan=False, indent=2) + "\n" for k, v in files.items()
        }
        args.output_dir.mkdir(parents=True, exist_ok=False)
        for name, text in encoded.items():
            (args.output_dir / f"{name}.json").write_text(text, encoding="utf-8")
    except (OSError, ValueError, KeyError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
