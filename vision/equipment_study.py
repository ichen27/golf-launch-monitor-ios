"""Route known equipment by source row and pre-impact measurements only."""

import csv
import hashlib
import io
import math
from pathlib import Path

_KEYS = ("source", "row", "setup_id")
_RATE = ("normal_rad_s", "toe_rad_s", "up_rad_s")


def registry(study):
    """Index IDs for row collection. Arc Lab validates all physical parameters."""
    if not isinstance(study, dict) or "setups" not in study:
        return None
    items = study["setups"]
    if len(study) != 1 or not isinstance(items, list) or not items:
        raise ValueError("Expected a nonempty equipment study")
    indexed = {}
    for item in items:
        if (
            not isinstance(item, dict)
            or not isinstance(item.get("id"), str)
            or not item["id"]
            or item["id"] in indexed
            or not isinstance(item.get("club"), str)
        ):
            raise ValueError("Expected unique equipment IDs and club names")
        indexed[item["id"]] = item
    return indexed


def setup_metadata(setup):
    return {
        k: setup[k] for k in ("id", "club", "headId", "ballId", "shaftId", "evidence")
    }


def _read_map(path):
    raw = Path(path).read_bytes()
    reader = csv.DictReader(
        io.StringIO(raw.decode("utf-8-sig"), newline=""), strict=True
    )
    if tuple(reader.fieldnames or ()) not in (_KEYS, _KEYS + _RATE):
        raise ValueError("Unexpected equipment map columns")
    assignments = {}
    for row in reader:
        if None in row or None in row.values() or not row["setup_id"]:
            raise ValueError("Incomplete equipment assignment")
        key = (int(row["source"]), int(row["row"]))
        if min(key) < 1 or key in assignments:
            raise ValueError("Expected a unique positive source and row")
        omega = None
        if any(row.get(k) for k in _RATE):
            omega = [float(row[k]) for k in _RATE]
            if not all(math.isfinite(w) and abs(w) <= 500 for w in omega):
                raise ValueError("Invalid pre-impact head rotation")
        assignments[key] = row["setup_id"], omega
    return assignments, hashlib.sha256(raw).hexdigest()


def assign(records, setups, path=None, *, subset=False):
    """Return copies. An explicit map selects only listed eligible source rows."""
    if setups is None:
        if path is not None or any("setupId" in r for r in records):
            raise ValueError("Equipment assignment requires a setup study")
        return records, None
    mapping, digest = _read_map(path) if path is not None else (None, None)
    output = []
    for record in records:
        row = record.copy()
        output.append(row)
        if row.get("reason"):
            continue
        delivery = row["delivery"]
        club = row.get("club") or (delivery or {}).get("club")
        if delivery and delivery.get("club") != club:
            raise ValueError("Equipment record and delivery clubs disagree")
        if mapping is not None:
            key = (row["source"], row["row"])
            if "setupId" in row:
                raise ValueError("Choose a row assignment or equipment map")
            if key not in mapping:
                row["reason"] = "no_setup_assignment"
                continue
            row["setupId"], omega = mapping.pop(key)
            if omega is not None:
                if not delivery or "headOmegaRadS" in delivery:
                    raise ValueError("Rotation needs one complete, unassigned delivery")
                row["delivery"] = dict(delivery, headOmegaRadS=omega)
        if "setupId" not in row:
            matches = [s for s in setups.values() if s["club"] == club]
            if not matches and subset:
                row["reason"] = "unsupported_setup_club"
                continue
            if len(matches) != 1:
                raise ValueError("Supply one matching setup ID for this club")
            row["setupId"] = matches[0]["id"]
        selected = row["setupId"]
        if (
            not isinstance(selected, str)
            or selected not in setups
            or setups[selected]["club"] != club
        ):
            raise ValueError("Unknown or mismatched equipment assignment")
    if mapping:
        raise ValueError("Equipment map references absent or ineligible source rows")
    return output, digest
