"""Direct TrackMan range import for private replay, in forward/right coordinates.

Only a normalized ball flight is paired with its normalized landmarks. Delivery
readings come from the original measurement. A separate equipment log can
correct a selected club without changing any measured numbers.
The returned record index is safe to use in filenames. Measurement IDs are
compared in memory and never exported.
"""

import csv
import hashlib
import io
import json
import math
from pathlib import Path

_MPH = 0.44704
_YARD = 0.9144
_FOOT = 0.3048

# Each key maps to a column and the multiplier to obtain the native JSON unit.
_BALL = {
    "ballSpeed": ("ball_speed_mph", _MPH),
    "launchAngle": ("launch_angle_deg", 1),
    "launchDirection": ("launch_direction_deg", 1),
    "spinRate": ("spin_rate_rpm", 1),
    "spinAxis": ("spin_axis_deg", 1),
    "carry": ("carry_yd", _YARD),
    "carrySide": ("carry_side_yd", _YARD),
    "maxHeight": ("max_height_ft", _FOOT),
    "hangTime": ("hang_time_s", 1),
    "landingAngle": ("landing_angle_deg", 1),
    "total": ("total_yd", _YARD),
    "totalSide": ("total_side_yd", _YARD),
}
_CLUB = {
    "clubSpeed": ("club_speed_mph", _MPH),
    "attackAngle": ("attack_angle_deg", 1),
    "clubPath": ("club_path_deg", 1),
    "faceAngle": ("face_angle_deg", 1),
    "dynamicLoft": ("dynamic_loft_deg", 1),
    "impactOffset": ("impact_offset_mm", 0.001),
    "impactHeight": ("impact_height_mm", 0.001),
}
_GEOMETRY = {
    "dynamicLie": ("dynamic_lie_deg", 1),
    "swingRadius": ("swing_radius_m", 1),
}
_NAMES = {
    "Driver": "Driver",
    **{f"{n}Iron": f"{n} Iron" for n in range(4, 10)},
    **{f"{n}Wood": f"{n} Wood" for n in (3, 5)},
    "PitchingWedge": "Pitching wedge",
    "GapWedge": "Gap wedge",
    "SandWedge": "Sand wedge",
    "LobWedge": "Lob wedge",
    "50Wedge": "Gap wedge",
    "54Wedge": "Sand wedge",
    "56Wedge": "Sand wedge",
    "60Wedge": "Lob wedge",
}
_HYBRIDS = {f"{n}Hybrid": f"{n} Hybrid" for n in range(1, 10)}
_CORRECTION_COLUMNS = (
    "measurement_id",
    "expected_club",
    "replacement_club",
    "evidence",
)
_EVIDENCE = {"equipment_log", "verified_video", "player_recollection"}


def _read_corrections(path):
    raw = Path(path).read_bytes()
    digest = hashlib.sha256(raw).hexdigest()
    reader = csv.DictReader(
        io.StringIO(raw.decode("utf-8-sig"), newline=""), strict=True
    )
    if tuple(reader.fieldnames or ()) != _CORRECTION_COLUMNS:
        raise ValueError("Unexpected club correction columns")
    changes = {}
    for row in reader:
        if None in row or None in row.values():
            raise ValueError("Incomplete club correction")
        identity = row.pop("measurement_id")
        if not identity or identity != identity.strip() or identity in changes:
            raise ValueError("Expected unique nonempty correction IDs")
        old, new = row["expected_club"], row["replacement_club"]
        if old not in _NAMES or new not in _NAMES or _NAMES[old] == _NAMES[new]:
            raise ValueError("Expected distinct supported clubs")
        if row["evidence"] not in _EVIDENCE:
            raise ValueError("Expected independent club evidence")
        changes[identity] = dict(row, map_sha256=digest)
    if not changes:
        raise ValueError("Empty club correction map")
    return changes


def _correct_club(record, stroke, changes, applied):
    # Check both IDs, even on rejected attempts. A second occurrence in a
    # flagged or unpaired row makes a requested match ambiguous.
    if not isinstance(stroke, dict):
        return
    for key in ("measurement", "normalizedMeasurement"):
        data = stroke.get(key)
        identity = data.get("id") if isinstance(data, dict) else None
        if not isinstance(identity, str) or identity not in changes:
            continue
        if identity in applied or record["reason"] or not record["delivery"]:
            raise ValueError("Club correction needs one eligible, complete delivery")
        # _parse has verified a single, identical raw and normalized ID.
        change = changes[identity]
        if stroke.get("club") != change["expected_club"]:
            raise ValueError("Club correction disagrees with the source selection")
        record["club_correction"] = change
        record["club"] = _NAMES[change["replacement_club"]]
        record["delivery"]["club"] = record["club"]
        applied.add(identity)
        return


def _unique(items):
    result = dict(items)
    if len(result) != len(items):
        raise ValueError("Duplicate key in TrackMan JSON")
    return result


def _csv_fields(row, spec, prefix=""):
    values = {}
    for key, (column, scale) in spec.items():
        try:
            values[key] = float(row[prefix + column]) * scale
        except (KeyError, TypeError, ValueError):
            values[key] = None
    flag = row[prefix + "reduced_accuracy"]
    return {
        **values,
        "id": row[prefix + "measurement_id"],
        "reducedAccuracy": None if flag in ("", "[]") else True,
    }


def _records(path):
    with path.open(encoding="utf-8-sig", newline="") as f:
        if path.suffix.lower() == ".csv":
            reader = csv.DictReader(f, strict=True)
            names = reader.fieldnames or []
            required = {
                "activity",
                "club",
                "measurement_id",
                "normalized_measurement_id",
                "reduced_accuracy",
                "normalized_reduced_accuracy",
                "normalized_ball_speed_mph",
            }
            if not required.issubset(names) or len(set(names)) != len(names):
                raise ValueError("Expected Trackman-Shots.csv with unique columns")
            for row in reader:
                if None in row or None in row.values():
                    raise ValueError("Inconsistent TrackMan CSV column count")
                yield (
                    row["activity"] == "Virtual range",
                    {
                        "club": row["club"],
                        "measurement": {
                            **_csv_fields(row, _CLUB | _GEOMETRY),
                            "playerDexterity": row.get("player_dexterity"),
                        },
                        "normalizedMeasurement": _csv_fields(row, _BALL, "normalized_"),
                    },
                )
            return
        data = json.load(f, object_pairs_hook=_unique)
        if (
            not isinstance(data, dict)
            or not isinstance(data.get("strokes"), list)
            or not isinstance(data.get("kind"), str)
        ):
            raise ValueError("Expected a TrackMan activity with strokes")
        strokes = data["strokes"]
        if "strokeCount" in data and (
            type(data["strokeCount"]) is not int or data["strokeCount"] != len(strokes)
        ):
            raise ValueError("TrackMan stroke count does not match records")
        for stroke in strokes:
            yield data["kind"] == "VIRTUAL_RANGE", stroke


def _finite(value):
    if type(value) not in (int, float):
        return False
    try:
        return math.isfinite(value)
    except OverflowError:
        return False


def _point(radial, right):
    if not (_finite(radial) and _finite(right) and 0 < radial and abs(right) < radial):
        return None
    return {"forward": radial * math.sqrt(1 - (right / radial) ** 2), "right": right}


def _delivery(club, raw):
    if (
        club is None
        or raw.get("playerDexterity") != "Right"
        or not all(_finite(raw.get(k)) for k in _CLUB)
    ):
        return None
    values = {
        "clubSpeed": raw["clubSpeed"] / _MPH,
        "attack": raw["attackAngle"],
        "path": raw["clubPath"],
        "face": raw["faceAngle"],
        "dynamicLoft": raw["dynamicLoft"],
        "side": raw["impactOffset"] * 1000,
        "height": raw["impactHeight"] * 1000,
    }
    # Converting metres to millimetres can overflow even for finite inputs.
    if not all(_finite(n) for n in values.values()):
        return None
    # Optional study routing only. Use the raw degree/metre pair exclusively.
    # The separate impactLocation object can report radians or zero placeholders.
    lie, radius = raw.get("dynamicLie"), raw.get("swingRadius")
    if _finite(lie) and 20 <= lie <= 90 and _finite(radius) and 0.25 <= radius <= 3:
        values.update(dynamicLie=lie, swingRadius=radius)
    return {"club": club, **values}


def _parse(record, on_range, stroke, seen):
    if not on_range:
        return "other_activity"
    if not isinstance(stroke, dict):
        return "invalid_stroke"
    key = stroke.get("club")
    if not isinstance(key, str):
        key = ""
    name = _NAMES.get(key)
    record["club"] = name or _HYBRIDS.get(key, "Unknown")
    raw = stroke.get("measurement")
    norm = stroke.get("normalizedMeasurement")
    if not isinstance(raw, dict) or not isinstance(norm, dict):
        return "missing_measurement"
    identity = raw.get("id")
    if (
        not isinstance(identity, str)
        or not identity.strip()
        or norm.get("id") != identity
    ):
        return "unpaired_measurement"
    if identity in seen:
        return "duplicate"
    if any("reducedAccuracy" not in m for m in (raw, norm)):
        return "unknown_quality"
    if any(m["reducedAccuracy"] not in (None, []) for m in (raw, norm)):
        return "reduced_accuracy"
    if not all(
        _finite(norm.get(k))
        for k in ("ballSpeed", "launchAngle", "launchDirection", "spinRate", "spinAxis")
    ):
        return "incomplete_launch"
    speed = norm["ballSpeed"] / _MPH
    if not (
        0 < speed <= 300
        and 0 < norm["launchAngle"] < 90
        and abs(norm["launchDirection"]) < 90
        and 0 <= norm["spinRate"] <= 30000
        and abs(norm["spinAxis"]) <= 180
    ):
        return "invalid_launch"
    landing = _point(norm.get("carry"), norm.get("carrySide"))
    if (
        landing is None
        or not all(
            _finite(norm.get(k)) and norm[k] > 0
            for k in ("maxHeight", "hangTime", "landingAngle")
        )
        or norm["landingAngle"] >= 90
        or norm["hangTime"] > 90
    ):
        return "invalid_landmarks"
    seen.add(identity)
    record["launch"] = {
        "speed": speed,
        "loft": norm["launchAngle"],
        "direction": norm["launchDirection"],
        "spin": norm["spinRate"],
        "axis": norm["spinAxis"],
    }
    record["target"] = {
        **landing,
        "peak": norm["maxHeight"],
        "hang": norm["hangTime"],
        "descent": norm["landingAngle"],
    }
    record["total"] = _point(norm.get("total"), norm.get("totalSide"))
    record["delivery"] = _delivery(name, raw)
    return None


def read_exports(
    paths: list[Path], *, club_corrections: Path | None = None
) -> list[dict]:
    """Keep all attempts. An optional private CSV corrects only named clubs."""
    changes = (
        _read_corrections(club_corrections) if club_corrections is not None else {}
    )
    applied = set()
    seen = set()
    result = []
    for source, path in enumerate(paths, 1):
        for row, (on_range, stroke) in enumerate(_records(Path(path)), 1):
            record = dict(
                shot=len(result) + 1,
                source=source,
                row=row,
                club="Unknown",
                launch=None,
                delivery=None,
                target=None,
                total=None,
            )
            record["reason"] = _parse(record, on_range, stroke, seen)
            if changes:
                _correct_club(record, stroke, changes, applied)
            result.append(record)
    if applied != changes.keys():
        raise ValueError("Club correction references an absent measurement")
    return result
