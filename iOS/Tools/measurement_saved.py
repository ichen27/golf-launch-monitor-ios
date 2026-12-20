"""Export regulation capture-time comparison readings from a blind shot index."""

import argparse
import json
from pathlib import Path
from uuid import UUID

from iOS.Tools.validate_shared import DELIVERY, VIEWS, number, read_impact

LAUNCH = {"mph": "ball_mph", "elevation": "elevation_deg", "direction": "direction_deg"}
FIELDS = {**LAUNCH, **{key: field for field, key in DELIVERY.items()}}
EDGE = {"face": "projected_face_deg", "lateralMM": "edge_mm"}
IMAGE = {
    "trail": {"speed", "path", "attack", "lateralMM", "heightMM"},
    "lead": {"speed", "path"},
    "close": {"speed", "path", "face", "loft", "lateralMM", "heightMM"},
}


def _unique(items):
    result = dict(items)
    if len(result) != len(items):
        raise ValueError("duplicate JSON field")
    return result


def load(path):
    return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=_unique)


def _text(value):
    return isinstance(value, str) and bool(value) and value == value.strip()


def _reading(field, value, source):
    if type(value) not in (float, int) or (field == "ball_mph" and value < 0):
        raise ValueError(f"invalid {field}")
    return dict(value=number(field, value), source=source)


def _values(impact, view):
    values = {}
    for key, item in impact["readings"].items():
        field, source = FIELDS[key], item["source"]
        if item.keys() - {"source", "value", "confidence", "errorScale"}:
            raise ValueError("unexpected reading field")
        if source == "projected" and view == "lead" and key in EDGE:
            field = EDGE[key]
        elif source in ("tracked", "estimated"):
            if key in LAUNCH or key in IMAGE.get(view, ()):
                source = "image"
            elif view == "behind":
                # Only the editable portrait sidecar stores visibleClubFrames.
                source = "unknown"
            else:
                raise ValueError("unsupported image evidence for this view")
        elif source != "inferred" or key in LAUNCH:
            raise ValueError("invalid reading source")
        values[field] = _reading(field, item["value"], source)

    # The separate optical check and candidate are never the recorded spin.
    spin = impact.get("spin")
    if spin is not None:
        source = spin["source"]
        if spin.keys() - {"source", "rpm", "axisDegrees", "reason"}:
            raise ValueError("unexpected spin field")
        if (
            source == "unavailable"
            and spin.get("rpm") is None
            and spin.get("axisDegrees") is None
        ):
            return values
        if source == "estimated":
            source = "inferred"
        elif source != "optical" or view not in ("lead", "trail"):
            raise ValueError("invalid saved spin source")
        values["spin_rpm"] = _reading("spin_rpm", spin["rpm"], source)
        values["axis_deg"] = _reading("axis_deg", spin["axisDegrees"], source)
    return values


def _saved(root, uid, view):
    if uid:
        # read_impact checks camera, demo and identity. Calibration lives on Shot.
        shot = load(root / uid / "shot.json")
        if shot["calibration"].get("foam") is not None:
            raise ValueError("expected a regulation shot")
        if shot.get("portraitClipID") not in (None, uid):
            raise ValueError("portrait clip ID mismatch")
    impact, status = read_impact(root, uid, view)
    if uid and shot.get("sharedImpact") != (impact if status == "saved" else None):
        raise ValueError("saved comparison changed during export")
    if status != "saved":
        return {}, status
    values = _values(impact, view)
    count = sum(key in values for key in LAUNCH.values())
    if count == len(LAUNCH):
        return values, None
    return values, "partial_launch" if count else "missing_launch"


def export(root, index, run):
    keys = {"schema", "dataset", "version", "mode", "split", "stage", "rows"}
    if (
        not isinstance(index, dict)
        or index.keys() != keys
        or type(index["schema"]) is not int
        or index["schema"] != 1
        or index["mode"] != "live"
        or index["stage"] != "saved"
        or index["split"] not in ("dev", "test")
        or not all(map(_text, (index["dataset"], index["version"], run)))
        or not isinstance(index["rows"], list)
        or not index["rows"]
    ):
        raise ValueError("invalid blind capture index or run")
    rows, attempts, shots = [], set(), set()
    for i, row in enumerate(index["rows"], 1):
        try:
            if not isinstance(row, dict) or row.keys() != {
                "event_id",
                "view",
                "shot_id",
            }:
                raise ValueError("expected only event_id, view and shot_id")
            event, view, uid = row["event_id"], row["view"], row["shot_id"]
            if not _text(event) or view not in VIEWS or not isinstance(uid, str):
                raise ValueError("invalid event, view or shot ID")
            if uid:
                if str(UUID(uid)) != uid.lower():
                    raise ValueError("invalid shot UUID")
                uid = uid.upper()
            if (event, view) in attempts or (uid and uid in shots):
                raise ValueError("duplicate attempt or shot ID")
            attempts.add((event, view))
            shots.add(uid)
            values, reason = _saved(root, uid, view)
            result = dict(event_id=event, view=view, values=values)
            if reason:
                result["reason"] = reason
            rows.append(result)
        except (KeyError, AttributeError, TypeError, OverflowError, ValueError) as exc:
            raise ValueError(f"invalid saved row {i}: {exc}") from exc
    return dict(index, run=run, rows=rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("records", type=Path)
    parser.add_argument("inputs", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--run", required=True)
    args = parser.parse_args()
    try:
        result = export(args.records, load(args.inputs), args.run)
        with args.output.open("x", encoding="utf-8") as stream:
            json.dump(result, stream, allow_nan=False, indent=2)
            stream.write("\n")
    except (OSError, ValueError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
