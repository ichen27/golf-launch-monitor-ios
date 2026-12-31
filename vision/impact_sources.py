"""Read raw TrackMan shots, preserving missing values and per-field accuracy flags."""

import csv
import hashlib
import json
import math
from datetime import date, datetime
from pathlib import Path
from zoneinfo import ZoneInfo

# CSV is already in the target units. Native JSON uses m/s and metres.
_DELIVERY = {
    "club_mph": ("club_speed_mph", "clubSpeed", 1 / 0.44704),
    "attack_deg": ("attack_angle_deg", "attackAngle", 1),
    "path_deg": ("club_path_deg", "clubPath", 1),
    "face_deg": ("face_angle_deg", "faceAngle", 1),
    "loft_deg": ("dynamic_loft_deg", "dynamicLoft", 1),
    "toe_mm": ("impact_offset_mm", "impactOffset", 1000),
    "high_mm": ("impact_height_mm", "impactHeight", 1000),
}
_LAUNCH = {
    "speed_mph": ("ball_speed_mph", "ballSpeed", 1 / 0.44704),
    "elevation_deg": ("launch_angle_deg", "launchAngle", 1),
    "direction_deg": ("launch_direction_deg", "launchDirection", 1),
    "spin_rpm": ("spin_rate_rpm", "spinRate", 1),
    "axis_deg": ("spin_axis_deg", "spinAxis", 1),
}
DELIVERY_FIELDS = tuple(_DELIVERY)
LAUNCH_FIELDS = tuple(_LAUNCH)
_KINDS = {"VIRTUAL_RANGE": "Virtual range", "SIMULATOR": "Course play"}
_ACTIVITIES = {*_KINDS.values(), "Range practice", "Bullseye"}


def _token(value):
    if value is None or value == "":
        return None
    if not isinstance(value, str) or value != value.strip():
        raise ValueError("Expected a text token")
    return value


def _flags(row, native):
    field = "reducedAccuracy" if native else "reduced_accuracy"
    if field not in row:
        return None
    flags = row[field]
    if native and flags is None or not native and flags == "":
        return []
    if not native:
        flags = json.loads(flags)
    if (
        not isinstance(flags, list)
        or not all(_token(s) for s in flags)
        or len(set(flags)) != len(flags)
    ):
        raise ValueError("Malformed reduced accuracy flags")
    return flags


def _values(row, spec, native):
    result = {}
    for name, (column, field, factor) in spec.items():
        key = field if native else column
        if key not in row:
            raise ValueError(f"Missing raw field {key}")
        raw = row[key]
        if raw is None or (not native and raw == ""):
            result[name] = None
            continue
        if native and type(raw) not in (float, int):
            raise ValueError(f"Invalid number in {key}")
        try:
            value = float(raw) * (factor if native else 1)
        except (ValueError, OverflowError):
            raise ValueError(f"Invalid number in {key}") from None
        if not math.isfinite(value):
            raise ValueError(f"Nonfinite number in {key}")
        result[name] = value
    return result


def _csv_rows(stream):
    reader = csv.DictReader(stream, strict=True)
    columns = reader.fieldnames or []
    if len(set(columns)) != len(columns) or not {"activity", "activity_date_et"} <= set(
        columns
    ):
        raise ValueError("Invalid CSV header")
    for record in reader:
        if None in record or None in record.values():
            raise ValueError("Invalid CSV row length")
        day = date.fromisoformat(record["activity_date_et"]).isoformat()
        yield day, record["activity"], record, record


def _unique(items):
    obj = dict(items)
    if len(obj) != len(items):
        raise ValueError("Duplicate JSON field")
    return obj


def _json_rows(stream):
    export = json.load(stream, object_pairs_hook=_unique)
    if not isinstance(export, dict) or export.get("kind") not in tuple(_KINDS):
        raise ValueError("Unknown TrackMan activity")
    strokes = export.get("strokes")
    if not isinstance(strokes, list) or export.get("strokeCount", len(strokes)) != len(
        strokes
    ):
        raise ValueError("Invalid stroke inventory")
    for stroke in strokes:
        if not isinstance(stroke, dict) or not isinstance(
            stroke.get("measurement"), dict
        ):
            raise ValueError("Missing raw measurement")
        raw = stroke["measurement"]
        timestamp = export.get("time") or raw.get("time") or stroke.get("time")
        if not isinstance(timestamp, str):
            raise ValueError("Missing activity time")
        instant = datetime.fromisoformat(timestamp)
        if instant.tzinfo is None:
            raise ValueError("Activity time requires a UTC offset")
        day = instant.astimezone(ZoneInfo("America/New_York")).date().isoformat()
        yield day, _KINDS[export["kind"]], stroke, raw


def read_shots(paths):
    """Yield shots in source order with 1-based source and row numbers.

    A missing quality field is unknown. A blank CSV cell or JSON null is
    the archive's explicit absence of warnings. Do not merge normalized
    measurements or alternate strike locations into the raw observations.
    """
    seen = set()
    for source, filename in enumerate(paths, 1):
        path = Path(filename)
        suffix = path.suffix.lower()
        if suffix not in (".csv", ".json"):
            raise ValueError("Expected TrackMan CSV or JSON")
        native = suffix == ".json"
        with path.open(encoding="utf-8-sig", newline="") as stream:
            records = _json_rows(stream) if native else _csv_rows(stream)
            count = 0
            for count, (day, activity, stroke, raw) in enumerate(records, 1):
                if activity not in _ACTIVITIES:
                    raise ValueError("Unknown TrackMan activity")
                identity = _token(raw.get("id" if native else "measurement_id"))
                if identity:
                    token = "measurement:" + identity
                else:
                    fallback = _token(stroke.get("shot_key"))
                    if not fallback:
                        raise ValueError("Missing shot identity")
                    token = "shot:" + fallback
                key = hashlib.sha256(token.encode()).hexdigest()
                if key in seen:
                    raise ValueError("Duplicate raw shot identity")
                seen.add(key)
                yield {
                    "key": key,
                    "date": day,
                    "activity": activity,
                    "club": _token(stroke.get("club")),
                    "hand": _token(
                        raw.get("playerDexterity" if native else "player_dexterity")
                    ),
                    "delivery": _values(raw, _DELIVERY, native),
                    "launch": _values(raw, _LAUNCH, native),
                    "flags": _flags(raw, native),
                    "source": source,
                    "row": count,
                }
            if not count:
                raise ValueError("Empty TrackMan source")
