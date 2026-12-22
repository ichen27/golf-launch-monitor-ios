"""Count evidence in one local Dimple library against a prelogged roster."""

import argparse
import csv
import json
import math
import re
import subprocess
from collections import Counter
from pathlib import Path
from uuid import UUID

POSITIONS = ("behind", "trail", "lead")
COLUMNS = ["attempt", "position", "outcome", "capture"]
MODEL = "ball-3d-v1"
LEAD_MODEL = "lead-uw-temporal-v1"
PAIRING = COLUMNS + [
    "recorded_at_utc",
    "club",
    "tee_mm",
    "lens",
    "focal_source",
    "calibration",
    "result",
    "burst_frames",
    "burst_gaps",
    "raw_luma",
    "movie",
    "movie_gaps",
    "matched_frames",
    "max_delta_ms",
    "trackman_session_id",
    "measurement_id",
]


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


def lead_movie(folder, clip, burst, row):
    """Anchor the camera clocks at the last sighting, never at assumed contact."""
    from .recorded_camera import probe_movie, video_clock

    movie = folder / "swing.mov"
    if clip and (clip.get("interrupted") or clip.get("mountChanged")):
        return "interrupted"
    if not clip or not movie.is_file():
        return "missing" if burst.get("requestedClipID") else "not_requested"
    if not burst:
        return "no_burst"
    if not clip.get("clock"):
        return "missing_clock"
    try:
        video = video_clock("lead", clip, probe_movie(movie))
    except subprocess.CalledProcessError:
        return "unreadable"
    if not video["verified_clock"]:
        raise ValueError("Missing movie time stamps")
    pts = video["pts"]
    times = [(p - pts[0]) / video["timescale"] for p in pts]
    reference = burst["detections"][0]["time"]
    offset = clip["automatic"]["offsetSeconds"]
    if reference not in burst["timesSeconds"] or not 0 <= offset <= times[-1]:
        raise ValueError("Lead trigger lies outside the recording")
    desired = [offset + (t - reference) for t in burst["timesSeconds"]]
    errors = [min(abs(t - p) for p in times) for t in desired]
    matched = sum(error <= 0.0005 for error in errors)
    row.update(
        matched_frames=matched,
        movie_gaps=len(video["gap_after"]),
        max_delta_ms=round(1000 * max(errors), 4),
    )
    return "aligned" if matched == len(errors) else "partial"


def lead_evidence(root, key, native, burst, shot, clip, row):
    lens = native.get("leadOptics") or {}
    source = lens.get("focalSource")
    if (
        lens.get("isUltraWide") is not True
        or (lens["width"], lens["height"], lens["fps"]) != (1920, 1080, 240)
        or source not in {"frame", "format", "correctedFormat"}
        or (burst and burst.get("leadOptics") != lens)
        or (shot and shot["capture"].get("leadOptics") != lens)
    ):
        raise ValueError("Conflicting Lead optics")
    counts = {"ultra_wide": 1, "focal_source:" + source: 1}
    if burst.get("requestedClipID") and uid(burst["requestedClipID"]) != key:
        raise ValueError("Wrong Lead movie request")
    if clip:
        c = clip["capture"]
        k = c.get("leadOptics") or {}
        if (
            clip.get("mount") != "landscape"
            or clip.get("impactPosition") != "Lead side"
            or (c["width"], c["height"], c["fps"]) != (1920, 1080, 240)
            or clip["automatic"].get("reviewOnly") is not True
            or (burst and uid(clip["automatic"]["session"]) != uid(burst["sessionID"]))
            or any(
                k.get(x) != lens[x]
                for x in (
                    "isUltraWide",
                    "width",
                    "height",
                    "fps",
                    "distortionCorrection",
                )
            )
            or any(not 0.99 < k[x] / lens[x] < 1.01 for x in ("fx", "fy"))
            or any(not abs(k[x] - lens[x]) < 4 for x in ("cx", "cy"))
        ):
            raise ValueError("Wrong Lead companion movie")
        counts["companion_metadata"] = 1
    if row is None:
        return counts
    row.update(lens="0.5x", focal_source=source, calibration=native.get("calibration"))
    if burst:
        times = burst["timesSeconds"]
        if (
            (burst["width"], burst["height"]) != (960, 540)
            or not 1 <= len(times) <= 52
            or not all(math.isfinite(t) for t in times)
            or any(t <= p for p, t in zip(times, times[1:]))
        ):
            raise ValueError("Invalid Lead burst clock or dimensions")
        raw = root / "Strike" / key / "frames.gray"
        complete = raw.is_file() and raw.stat().st_size == len(times) * 960 * 540
        row.update(
            burst_frames=len(times),
            burst_gaps=sum(t - p > 1.5 / 240 for p, t in zip(times, times[1:])),
            raw_luma="complete" if complete else "missing_or_partial",
        )
    row["movie"] = lead_movie(root / "FullSwings" / key, clip, burst, row)
    counts["movie:" + row["movie"]] = 1
    return counts


def evidence(root, key, position, pairing=None):
    shot = load(root / "SwingScope" / key / "shot.json") or {}
    folder = root / "FullSwings" / key
    clip = load(folder / "capture.json")
    side = load(folder / (MODEL + ".json"))
    burst = load(root / "Strike" / key / "capture.json")
    if not any((shot, clip, side, burst)):
        return {"missing_metadata": 1}
    lead_clip = position == "lead" and (clip or {}).get("impactPosition") == "Lead side"
    if (
        (side or (clip and not lead_clip))
        and position != "behind"
        or burst
        and position != "lead"
    ):
        raise ValueError("Position conflicts with saved folder")
    if pairing is not None and burst:
        pairing.update(
            recorded_at_utc=burst.get("recordedAt"),
            club=burst.get("club"),
            tee_mm=burst.get("teeMM"),
            lens="1x"
            if burst.get("leadOptics", {}).get("isUltraWide") is False
            else "",
        )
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
        or native.get("model")
        not in ((MODEL, LEAD_MODEL) if position == "lead" else (MODEL,))
    ):
        raise ValueError("Wrong native shot, position or model")
    if native["model"] == LEAD_MODEL:
        counts.update(
            lead_evidence(root, key, native, burst or {}, shot, clip, pairing)
        )
    elif (
        lead_clip
        or native.get("leadOptics")
        or (burst or {}).get("leadOptics", {}).get("isUltraWide")
    ):
        raise ValueError("Wrong model for Lead camera")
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


def audit(root, roster, *, lead_rows=None):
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
        pairing = None
        if position == "lead" and lead_rows is not None:
            pairing = dict(row)
            lead_rows.append(pairing)
        if not capture:
            panel["unlinked"] += 1
            if pairing is not None:
                pairing["result"] = "unlinked"
            continue
        key = uid(capture)
        if key in captures:
            raise ValueError("Duplicate capture")
        captures.add(key)
        counts = evidence(root, key, position, pairing)
        panel.update(counts)
        if pairing is not None:
            pairing["result"] = next(
                flag
                for flag in ("missing_metadata", "read", "no_read", "unknown")
                if flag in counts
            )
    if not attempts:
        raise ValueError("Empty roster")
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("library", type=Path)
    parser.add_argument("roster", type=Path)
    parser.add_argument(
        "--lead-pairing",
        type=Path,
        help="Check Lead movies with ffprobe and write a new TrackMan pairing worksheet",
    )
    args = parser.parse_args()
    lead_rows = [] if args.lead_pairing else None
    with args.roster.open(newline="", encoding="utf-8-sig") as stream:
        report = audit(args.library, stream, lead_rows=lead_rows)
    if args.lead_pairing:
        with args.lead_pairing.open("x", newline="", encoding="utf-8") as output:
            writer = csv.DictWriter(output, fieldnames=PAIRING)
            writer.writeheader()
            writer.writerows(lead_rows)
    print(json.dumps(report, indent=2, sort_keys=True))
