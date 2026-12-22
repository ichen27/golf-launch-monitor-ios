"""Count evidence in one local Dimple library against a prelogged roster."""

import argparse
import csv
import json
import math
import re
from collections import Counter
from pathlib import Path
from uuid import UUID

POSITIONS = ("behind", "trail", "lead")
COLUMNS = ["attempt", "position", "outcome", "capture"]
MODEL = "ball-3d-v1"


def uid(value):
    if not isinstance(value, str):
        raise ValueError("Missing capture or session identity")
    return str(UUID(value)).upper()


def load(path):
    try:
        record = json.loads(path.read_bytes())
    except FileNotFoundError:
        return None
    if not isinstance(record, dict) or not record:
        raise ValueError(f"Invalid metadata in {path.name}")
    return record


def game_state(root, key, shot):
    """Resolve the two-phase game write without promoting a pending stroke."""
    game = shot.get("game")
    staged = shot.get("stagedGame")
    if staged is not None:
        rid = uid(shot.get("roundID"))
        if uid(staged["stroke"]["id"]) != key:
            raise ValueError("Wrong staged stroke")
        session = load(root / "SwingScope" / "Sessions" / (rid + ".json"))
        if session is None:
            return "game_unknown"
        if uid(session.get("id")) != rid:
            raise ValueError("Wrong session")
        receipt = (session.get("gameReceipts") or {}).get(key)
        if receipt and uid(receipt) == uid(staged.get("receipt")):
            game = staged["stroke"]
    if game is not None:
        if uid(game.get("id")) != key:
            raise ValueError("Wrong game stroke")
        if game.get("source") == "capture" and not game.get("mulligan"):
            return "committed"
    return "no_commit_evidence"


def launch_values(values):
    if (
        not isinstance(values, list)
        or len(values) != 3
        or not all(type(x) in (float, int) and math.isfinite(x) for x in values)
    ):
        raise ValueError("Incomplete launch")
    return values


def evidence(root, key, position):
    shot = load(root / "SwingScope" / key / "shot.json") or {}
    folder = root / "FullSwings" / key
    clip = load(folder / "capture.json")
    side = load(folder / (MODEL + ".json"))
    burst = load(root / "Strike" / key / "capture.json")
    if not any((shot, clip, side, burst)):
        return {"missing_metadata": 1}
    if (clip or side) and position != "behind" or burst and position != "lead":
        raise ValueError("Position conflicts with saved folder")
    if shot:
        if (shot.get("portraitClipID") is not None) != (position == "behind") or (
            shot.get("impactCamera") != ("lead" if position == "lead" else None)
        ):
            raise ValueError("Position conflicts with shot")
        session = (burst or {}).get("sessionID") or (
            (clip or {}).get("automatic") or {}
        ).get("session")
        if session and shot.get("roundID") and uid(session) != uid(shot["roundID"]):
            raise ValueError("Conflicting capture and shot sessions")
        if shot.get("portraitClipID") and uid(shot["portraitClipID"]) != key:
            raise ValueError("Wrong portrait clip")
        if shot.get("calibration", {}).get("foam"):
            raise ValueError("Expected regulation play")
    for record in (clip, shot):
        if record and (uid(record.get("id")) != key or record["capture"]["demo"]):
            raise ValueError("Mismatched or demo capture")
    if (
        (clip or {}).get("foam")
        or (burst or {}).get("practiceBall")
        or (burst or {}).get("close")
    ):
        raise ValueError("Expected regulation capture")
    if side:
        if uid(side.get("clipID")) != key or side.get("model") != MODEL:
            raise ValueError("Mismatched portrait sidecar")
        if side["manual"]:
            side = None  # A manually chosen impact frame cannot verify live play.

    counts = {"saved_metadata": 1, game_state(root, key, shot): 1}
    analysis = shot.get("analysis") or {}
    records = [r for r in (analysis, side, burst) if r and r.get("live3D") is not None]
    if not records:
        counts["unknown"] = 1
        return counts
    native = records[0]["live3D"]
    if any(r["live3D"] != native for r in records):
        raise ValueError("Conflicting copies of live 3D evidence")
    if (
        uid(native.get("shotID")) != key
        or native.get("position") != position
        or native.get("model") != MODEL
    ):
        raise ValueError("Wrong native shot, position or model")
    counts["live3D"] = 1
    if native.get("calibration") == "Ball":
        counts["ball_setup"] = 1
    digest = native.get("weightsSHA256")
    if digest is not None:
        if not re.fullmatch("[0-9a-f]{64}", digest):
            raise ValueError("Invalid detector digest")
        counts["weights:" + digest] = 1
    else:
        counts["missing_weights_id"] = 1

    # A stored fit may be tentative. Count only explicit launch evidence.
    launches = []
    if analysis.get("live3D") and (hit := analysis.get("launch")) is not None:
        launches.append(
            launch_values([hit.get(k) for k in ("mph", "elevation", "direction")])
        )
    if side and side.get("live3D") and side.get("values"):
        launches.append(launch_values(side["values"]))
    if launches:
        if native.get("issue") is not None or launches[0] != launches[-1]:
            raise ValueError("Conflicting launch evidence")
        counts["read"] = 1
    elif native.get("issue") is not None:
        counts["no_read"] = 1
    else:
        counts["unknown"] = 1
    return counts


def audit(root, roster):
    if not any((root / d).is_dir() for d in ("SwingScope", "FullSwings", "Strike")):
        raise ValueError("Expected a Dimple library root")
    attempts, captures = set(), set()
    result = {view: {k: Counter() for k in ("strike", "control")} for view in POSITIONS}
    rows = csv.DictReader(roster)
    if rows.fieldnames != COLUMNS:
        raise ValueError("Use columns " + ",".join(COLUMNS))
    for row in rows:
        if None in row or any(v is None or v.strip() != v for v in row.values()):
            raise ValueError("Invalid roster row")
        attempt, position, outcome, capture = (row[k] for k in COLUMNS)
        if not attempt or attempt in attempts:
            raise ValueError("Empty or duplicate attempt")
        attempts.add(attempt)
        if position not in result or outcome not in result[position]:
            raise ValueError("Unknown position or outcome")
        panel = result[position][outcome]
        panel["attempts"] += 1
        if not capture:
            panel["unlinked"] += 1
            continue
        key = uid(capture)
        if key in captures:
            raise ValueError("Duplicate capture")
        captures.add(key)
        panel.update(evidence(root, key, position))
    if not attempts:
        raise ValueError("Empty roster")
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("library", type=Path)
    parser.add_argument("roster", type=Path)
    args = parser.parse_args()
    with args.roster.open(newline="", encoding="utf-8-sig") as stream:
        print(json.dumps(audit(args.library, stream), indent=2, sort_keys=True))
